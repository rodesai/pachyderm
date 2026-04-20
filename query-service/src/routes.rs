use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use futures::future::join_all;
use serde_json::json;

use crate::commit_branch::run_commit_branch;
use crate::merge::merge_branches;
use crate::s3_client::S3ExcerptClient;
use crate::semantic::run_semantic_branch;
use crate::types::{ContextRequest, ContextResponse, ContextResult};
use crate::AppState;

pub async fn healthz() -> &'static str {
    "ok"
}

/// `POST /v1/context`.
///
/// Validates the request shape, runs the semantic + commit branches
/// concurrently, merges + reranks per PLAN §3.6 (`source_id` union,
/// `max(semantic, commit) + 0.1` bonus when both branches contributed,
/// sort desc, truncate to `k`), then decorates each surviving result with
/// an excerpt fetched in parallel from S3. S3 fetch failures degrade
/// gracefully — the result is returned with an empty `summary_excerpt`
/// rather than failing the whole request.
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

    let pre_merge = semantic.len() + commit.len();
    let mut merged = merge_branches(semantic, commit, req.k);

    // Excerpt decoration per PLAN §3.6 step 4. We fan out one
    // `fetch_excerpt` per surviving result and await them concurrently
    // via `futures::future::join_all`. Per-result failure logs a `warn!`
    // and leaves the excerpt empty — the response still surfaces the
    // doc, the consumer of the API is no worse off than a missing
    // ingest.
    decorate_with_excerpts(&*state.s3_client, &req.repo, &mut merged).await;

    tracing::info!(
        repo = %req.repo,
        k = req.k,
        commit_shas = req.commit_shas.len(),
        include_issues = req.include_issues,
        hit_count = merged.len(),
        pre_merge_count = pre_merge,
        "context served (semantic+commit merged + excerpt-decorated)"
    );

    Json(ContextResponse { results: merged }).into_response()
}

/// Concurrently fetch an excerpt from S3 for each result and populate the
/// `summary_excerpt` field in-place. S3 is the source of truth for the
/// raw doc body — we mirror the consumer's S3 key shape
/// (`{type}/{repo}/{source_id}/{document_id}.json`) via
/// [`crate::HttpS3ExcerptClient::build_key`]. The `source_id` here is the
/// session ULID (or issue dedupe-key for issues), which matches the
/// `source_id` segment in the consumer's key.
///
/// **Note on `document_id`**: the commit branch carries
/// `source_id == session_id` but doesn't propagate the underlying
/// `document_id` (the `session_id` IS the `source_id`; a session has
/// multiple documents — summary, prompt, log — under the same
/// `session_id` prefix). The S3 key requires BOTH `source_id` and
/// `document_id`. For the prototype we collapse: when the result has the
/// same `source_id` and `document_id` semantics (semantic-branch hits set
/// `source_id == document_id` per `semantic::hit_to_context_result`), we
/// use the `source_id` for both. A follow-up task can split these once the
/// `SoR` exposes the "primary document for session" mapping.
async fn decorate_with_excerpts(
    s3: &dyn S3ExcerptClient,
    repo: &str,
    results: &mut [ContextResult],
) {
    let fetches = results.iter().map(|r| {
        let source_type = r.source_type.clone();
        let source_id = r.source_id.clone();
        // For semantic-branch hits, source_id == document_id (set by
        // `semantic::hit_to_context_result` from the vector attribute).
        // For commit-branch hits, source_id == session_id and the summary
        // document lives at the same prefix; using source_id for both
        // segments gives the best-available pointer until the SoR exposes
        // the primary-document mapping.
        let document_id = source_id.clone();
        async move {
            s3.fetch_excerpt(&source_type, repo, &source_id, &document_id)
                .await
        }
    });
    let outcomes = join_all(fetches).await;

    for (r, outcome) in results.iter_mut().zip(outcomes) {
        match outcome {
            Ok(Some(excerpt)) => r.summary_excerpt = excerpt,
            Ok(None) => {
                // NoSuchKey — leave excerpt empty. Don't log: missing
                // objects are an expected steady-state for hits whose
                // backing doc hasn't finished ingesting yet.
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    source_id = %r.source_id,
                    source_type = %r.source_type,
                    "s3 excerpt fetch failed; falling back to empty excerpt"
                );
                r.summary_excerpt = String::new();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::s3_client::MockS3ExcerptClient;
    use std::sync::Arc;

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

    #[tokio::test]
    async fn should_decorate_results_with_excerpts_from_s3() {
        // given — three results; mock client seeded with a body for one of
        // them. The other two get NoSuchKey → empty excerpt.
        let s3: Arc<dyn S3ExcerptClient> = Arc::new(MockS3ExcerptClient::new().with_body(
            "session_summary",
            "rodesai/pachyderm",
            "01JS_X",
            "01JS_X",
            r#"{"summary":"the X session"}"#,
        ));
        let mut results = vec![
            result("vector", "01JS_X", 0.5),
            result("commit", "01JS_Y", 0.4),
            result("vector", "01JS_Z", 0.3),
        ];

        // when
        decorate_with_excerpts(&*s3, "rodesai/pachyderm", &mut results).await;

        // then
        assert_eq!(results[0].summary_excerpt, "the X session");
        assert_eq!(results[1].summary_excerpt, "");
        assert_eq!(results[2].summary_excerpt, "");
    }

    #[tokio::test]
    async fn should_leave_excerpt_empty_when_s3_fetch_fails() {
        // given
        let s3: Arc<dyn S3ExcerptClient> =
            Arc::new(MockS3ExcerptClient::new().fail_for("01JS_BAD", "transient"));
        let mut results = vec![result("vector", "01JS_BAD", 0.5)];

        // when
        decorate_with_excerpts(&*s3, "rodesai/pachyderm", &mut results).await;

        // then
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].summary_excerpt, "");
    }
}
