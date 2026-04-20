//! Commit branch of `POST /v1/context`.
//!
//! Implements step 2 of PLAN §3.6 "Query Service flow": for each
//! `commit_sha` in the request, query the `commit_to_sessions` GSI, pull
//! session rows, score each by how many of the requested commits it covers
//! (the `normalized_commit_score`), and return one
//! [`ContextResult`] per match with `reason = "commit"`.
//!
//! The merge step (union with the semantic branch + rerank + excerpt
//! decoration) is M3-4 — it lives in [`crate::routes::post_context`] once
//! both branches return their slices. This module intentionally stops at
//! "here's the commit-hit list, sorted by coverage, highest first."

use crate::ddb_client::DdbSessionsClient;
use crate::types::{ContextRequest, ContextResult};

/// Run the commit retrieval branch.
///
/// Pipeline:
/// 1. Short-circuit on empty `commit_shas` — no DDB work to do, return an
///    empty vec. This is the common case when the caller is purely semantic
///    (no candidate commits to pivot on).
/// 2. One call into [`DdbSessionsClient::query_sessions_by_commits`] which
///    fans out N GSI queries, dedupes `session_ids`, filters by repo, and
///    enriches with the base-table `BatchGetItem`.
/// 3. For each returned [`crate::ddb_client::SessionMatch`], compute the
///    normalized coverage score:
///    `matched_commits.len() as f32 / request.commit_shas.len() as f32`.
///    Bounded to `[0.0, 1.0]` by construction since a match is a subset of
///    the request.
/// 4. Build a [`ContextResult`] with `reason = "commit"`, `source_type =
///    "session_summary"` (a commit hit always points at a session; the
///    `source_id` is the session ULID), score = coverage, and the
///    `SessionMatch`'s `matched_commits` / `started_at` / `s3_prefix`
///    propagated through.
/// 5. Sort by `score` descending so M3-4's merge step sees commit hits in
///    strongest-coverage-first order even before rerank runs.
///
/// # Errors
/// Propagates [`crate::ddb_client::DdbError`] wrapped in `anyhow::Error` so
/// the handler converts to a uniform 500 response alongside the semantic
/// branch's `SearchError`.
pub async fn run_commit_branch(
    ddb: &dyn DdbSessionsClient,
    request: &ContextRequest,
) -> Result<Vec<ContextResult>, anyhow::Error> {
    if request.commit_shas.is_empty() {
        return Ok(Vec::new());
    }

    // `commit_shas.len()` is bounded by the PLAN-imposed request cap; the
    // `as f32` cast is exact at these magnitudes and the clippy precision
    // warning is a false positive here.
    #[allow(clippy::cast_precision_loss)]
    let total_requested = request.commit_shas.len() as f32;
    let matches = ddb
        .query_sessions_by_commits(&request.commit_shas, &request.repo)
        .await
        .map_err(|e| anyhow::anyhow!("ddb commit-branch query failed: {e}"))?;

    let mut results: Vec<ContextResult> = matches
        .into_iter()
        .map(|m| {
            #[allow(clippy::cast_precision_loss)]
            let matched_count = m.matched_commits.len() as f32;
            let coverage = matched_count / total_requested;
            // S3 URL placeholder: M3-4 populates this from the S3 excerpt
            // fetch. We stash the `s3_prefix` here so the merge step has
            // somewhere to pivot on without a second DDB read.
            let s3_url = m.s3_prefix.clone().unwrap_or_default();
            ContextResult {
                // Commit hits always point at a session; the Query
                // Service's downstream callers expect `source_id` to be
                // the session ULID. `source_type = "session_summary"` is
                // the canonical decorator per PLAN §3.6.
                source_type: "session_summary".to_string(),
                source_id: m.session_id,
                score: coverage,
                reason: "commit".to_string(),
                commits: m.matched_commits,
                // Decoration (real excerpt fetch) is M3-4.
                summary_excerpt: String::new(),
                s3_url,
                started_at: m.started_at,
            }
        })
        .collect();

    // Sort by score desc. `partial_cmp` on f32 can return None for NaN but
    // coverage is always a ratio of finite counts, so we treat NaN as
    // "equal" defensively rather than unwrap.
    results.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ddb_client::{MockDdbSessionsClient, SessionMatch};

    fn req(commits: &[&str]) -> ContextRequest {
        ContextRequest {
            prompt: "what changed in these commits?".into(),
            commit_shas: commits.iter().map(|s| (*s).to_string()).collect(),
            repo: "rodesai/pachyderm".into(),
            k: 10,
            include_issues: true,
        }
    }

    fn sm(session_id: &str, commits: &[&str]) -> SessionMatch {
        SessionMatch {
            session_id: session_id.into(),
            repo: "rodesai/pachyderm".into(),
            matched_commits: commits.iter().map(|c| (*c).to_string()).collect(),
            started_at: "2026-04-19T00:00:00Z".into(),
            s3_prefix: Some(format!("session/rodesai/pachyderm/{session_id}/")),
            tags: vec!["worker-1".into()],
        }
    }

    #[tokio::test]
    async fn should_return_empty_commit_results_when_commit_shas_empty() {
        // given
        let ddb = MockDdbSessionsClient::new();

        // when — no commit_shas in request → no DDB work.
        let out = run_commit_branch(&ddb, &req(&[])).await.expect("ok");

        // then
        assert!(out.is_empty());
        // Mock must NOT have been called.
        assert!(ddb.calls().is_empty());
    }

    #[tokio::test]
    async fn should_return_commit_hits_from_ddb_gsi_when_commits_provided() {
        // given — two sessions matching the two input commits.
        let ddb = MockDdbSessionsClient::new()
            .with_sessions(vec![sm("01JS_A", &["sha-aaa"]), sm("01JS_B", &["sha-bbb"])]);

        // when
        let out = run_commit_branch(&ddb, &req(&["sha-aaa", "sha-bbb"]))
            .await
            .expect("ok");

        // then
        assert_eq!(out.len(), 2);
        for r in &out {
            assert_eq!(r.reason, "commit");
            assert!((r.score - 0.5).abs() < 1e-6, "1/2 coverage");
        }
        let ids: Vec<&str> = out.iter().map(|r| r.source_id.as_str()).collect();
        assert!(ids.contains(&"01JS_A"));
        assert!(ids.contains(&"01JS_B"));
    }

    #[tokio::test]
    async fn should_score_sessions_by_commit_coverage() {
        // given — one session covers 2 of the 3 requested commits.
        let ddb = MockDdbSessionsClient::new()
            .with_sessions(vec![sm("01JS_COV", &["sha-aaa", "sha-bbb"])]);

        // when
        let out = run_commit_branch(&ddb, &req(&["sha-aaa", "sha-bbb", "sha-ccc"]))
            .await
            .expect("ok");

        // then — 2/3 = 0.6666...
        assert_eq!(out.len(), 1);
        assert!(
            (out[0].score - (2.0_f32 / 3.0_f32)).abs() < 1e-6,
            "2/3 coverage, got {}",
            out[0].score
        );
    }

    #[tokio::test]
    async fn should_sort_commit_results_by_score_desc() {
        // given — A covers 1/2, B covers 2/2. B must come first.
        let ddb = MockDdbSessionsClient::new().with_sessions(vec![
            sm("01JS_A", &["sha-aaa"]),
            sm("01JS_B", &["sha-aaa", "sha-bbb"]),
        ]);

        // when
        let out = run_commit_branch(&ddb, &req(&["sha-aaa", "sha-bbb"]))
            .await
            .expect("ok");

        // then
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].source_id, "01JS_B");
        assert!((out[0].score - 1.0).abs() < 1e-6);
        assert_eq!(out[1].source_id, "01JS_A");
        assert!((out[1].score - 0.5).abs() < 1e-6);
    }

    #[tokio::test]
    async fn should_propagate_ddb_error_as_anyhow() {
        // given
        let ddb = MockDdbSessionsClient::new().fail("simulated DDB outage");

        // when
        let err = run_commit_branch(&ddb, &req(&["sha-aaa"]))
            .await
            .expect_err("must error");

        // then
        let msg = format!("{err}");
        assert!(msg.contains("ddb commit-branch"), "got {msg}");
    }

    #[tokio::test]
    async fn should_populate_s3_url_from_session_match_s3_prefix() {
        // given
        let ddb = MockDdbSessionsClient::new().with_sessions(vec![sm("01JS_X", &["sha-a"])]);

        // when
        let out = run_commit_branch(&ddb, &req(&["sha-a"])).await.expect("ok");

        // then
        assert_eq!(out[0].s3_url, "session/rodesai/pachyderm/01JS_X/");
    }
}
