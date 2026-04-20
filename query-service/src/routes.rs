use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use serde_json::json;

use crate::commit_branch::run_commit_branch;
use crate::semantic::run_semantic_branch;
use crate::types::{ContextRequest, ContextResponse, ContextResult};
use crate::AppState;

pub async fn healthz() -> &'static str {
    "ok"
}

/// `POST /v1/context`.
///
/// Validates the request shape, runs the semantic + commit branches
/// concurrently, concatenates their results, and truncates to `k`. The
/// real merge / rerank / excerpt-decoration step (M3-4) replaces this
/// concatenation with a `source_id` union + score `max(semantic,
/// normalized_commit) + 0.1 both-branch bonus` + S3 excerpt fetch per
/// PLAN §3.6.
pub async fn post_context(
    State(state): State<AppState>,
    Json(req): Json<ContextRequest>,
) -> impl IntoResponse {
    if let Err(err) = req.validate() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_request",
                "reason": err.to_string(),
            })),
        )
            .into_response();
    }

    // Run both branches concurrently per PLAN §3.6 "parallel fan-out". The
    // commit branch short-circuits on empty `commit_shas`, so the common
    // semantic-only case pays only the `tokio::join!` scheduling overhead.
    let semantic_fut = run_semantic_branch(&*state.embedder, &*state.vector_client, &req);
    let commit_fut = run_commit_branch(&*state.ddb_client, &req);
    let (semantic_res, commit_res) = tokio::join!(semantic_fut, commit_fut);

    let semantic = match semantic_res {
        Ok(hits) => hits,
        Err(e) => {
            // Don't leak the underlying error message to clients — it
            // may contain endpoint URLs or similar. `tracing::error!`
            // captures the detail server-side for debugging.
            tracing::error!(error = %e, repo = %req.repo, "semantic branch failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response();
        }
    };
    let commit = match commit_res {
        Ok(hits) => hits,
        Err(e) => {
            tracing::error!(error = %e, repo = %req.repo, "commit branch failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response();
        }
    };

    // TODO(M3-4): replace this concatenation with the real merge step —
    // `source_id` union, `max(semantic, normalized_commit)` + 0.1 both-
    // branch bonus, then excerpt decoration from S3. For this PR we keep
    // both lists intact (semantic first, commit second) and cap at k.
    let total_hits = semantic.len() + commit.len();
    let results = truncate_to_k(semantic, commit, req.k);

    tracing::info!(
        repo = %req.repo,
        k = req.k,
        commit_shas = req.commit_shas.len(),
        include_issues = req.include_issues,
        hit_count = results.len(),
        pre_truncate = total_hits,
        "context served (semantic + commit branches concatenated; merge lands in M3-4)"
    );

    Json(ContextResponse { results }).into_response()
}

/// Concatenate semantic + commit results and truncate to `k`. Extracted as
/// its own helper so M3-4 can drop a full merge implementation in one
/// place without perturbing the handler wiring. Ordering: semantic first,
/// then commit — matches PLAN §3.6's step ordering so the concat preserves
/// the "semantic is the primary channel" bias until rerank lands.
pub(crate) fn truncate_to_k(
    semantic: Vec<ContextResult>,
    commit: Vec<ContextResult>,
    k: usize,
) -> Vec<ContextResult> {
    let mut out = Vec::with_capacity(semantic.len() + commit.len());
    out.extend(semantic);
    out.extend(commit);
    out.truncate(k);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(reason: &str, source_id: &str, score: f32) -> ContextResult {
        ContextResult {
            source_type: "session_summary".into(),
            source_id: source_id.into(),
            score,
            reason: reason.into(),
            commits: vec![],
            summary_excerpt: String::new(),
            s3_url: String::new(),
            started_at: String::new(),
        }
    }

    #[test]
    fn should_truncate_to_k_results() {
        // given — 3 semantic + 3 commit = 6 total.
        let semantic = vec![
            result("vector", "v1", 0.9),
            result("vector", "v2", 0.8),
            result("vector", "v3", 0.7),
        ];
        let commit = vec![
            result("commit", "c1", 1.0),
            result("commit", "c2", 0.5),
            result("commit", "c3", 0.25),
        ];

        // when — truncate to 4.
        let out = truncate_to_k(semantic, commit, 4);

        // then — semantic-first ordering is preserved.
        assert_eq!(out.len(), 4);
        assert_eq!(out[0].source_id, "v1");
        assert_eq!(out[1].source_id, "v2");
        assert_eq!(out[2].source_id, "v3");
        assert_eq!(out[3].source_id, "c1");
    }

    #[test]
    fn should_return_all_results_when_k_exceeds_total() {
        // given
        let semantic = vec![result("vector", "v1", 0.5)];
        let commit = vec![result("commit", "c1", 1.0)];

        // when
        let out = truncate_to_k(semantic, commit, 50);

        // then
        assert_eq!(out.len(), 2);
    }
}
