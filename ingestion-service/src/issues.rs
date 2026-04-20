//! `POST /v1/issues` handler.
//!
//! Accepts a JSON body matching [`types::IssueIngestRequest`], validates it
//! structurally via [`IssueIngestRequest::validate`], then delegates to the
//! configured [`RecallIngestor::ingest_issue`]. On success returns 202
//! Accepted with the freshly-minted `document_id` echoed back; on ingestor
//! failure returns a generic 500 — the internal error is logged via
//! `tracing` but never leaked to the client.
//!
//! The request is re-serialized to JSON inside the handler before being
//! handed to the ingestor. That re-serialization IS the canonical storage
//! form: the client's on-the-wire shape might carry unknown extra fields
//! or differ in property ordering; running it through the typed Rust
//! struct normalizes it to exactly the field set documented in PLAN §3.3.
//! The consumer (PLAN §3.5) can deserialize the stored bytes with
//! `serde_json` confident in the shape.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use serde_json::json;
use time::OffsetDateTime;

use crate::ingestor::{IngestError, IssueMetadata};
use crate::sessions::IngestorState;
use crate::types::IssueIngestRequest;

/// Handler for `POST /v1/issues`. See module docs.
pub async fn post_issues(
    State(state): State<IngestorState>,
    Json(req): Json<IssueIngestRequest>,
) -> Response {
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

    // Re-serialize through the typed struct so storage sees the canonical
    // field set, not whatever extra keys the client may have sent. Failure
    // here would mean one of our `String`/`u64`/etc. fields can't be
    // serialized — which serde_json cannot fail for — so we treat it as a
    // 500 defensively rather than panicking.
    let json_bytes = match serde_json::to_vec(&req) {
        Ok(v) => Bytes::from(v),
        Err(e) => {
            tracing::error!(error = %e, "serialize normalized issue JSON failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "ingest_failed" })),
            )
                .into_response();
        }
    };

    let metadata = IssueMetadata {
        repo: req.repo.clone(),
        issue_number: req.issue_number,
        ingestion_time_ms: now_ms(),
    };

    let repo = req.repo;
    let issue_number = req.issue_number;

    match state.ingestor.ingest_issue(json_bytes, metadata).await {
        Ok(document_id) => (
            StatusCode::ACCEPTED,
            Json(json!({
                "status": "accepted",
                "document_id": document_id,
                "repo": repo,
                "issue_number": issue_number,
            })),
        )
            .into_response(),
        Err(IngestError::Backend(inner)) => {
            tracing::error!(
                repo = %repo,
                issue_number,
                error = %inner,
                "ingest_issue backend failure",
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "ingest_failed" })),
            )
                .into_response()
        }
    }
}

/// Current time in milliseconds since the Unix epoch, as `u64`. Negative
/// values aren't possible post-1970; a hypothetical overflow past
/// `u64::MAX` would be in the year 584 million or so — we saturate rather
/// than panic.
fn now_ms() -> u64 {
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
    u64::try_from(nanos / 1_000_000).unwrap_or(u64::MAX)
}
