//! `POST /v1/sessions` handler.
//!
//! Accepts a raw tarball body + `X-Recall-Session-Id` header, validates
//! cheaply ([`types::SessionIngestRequest::validate`]), mints a fresh
//! `document_id`, and hands the whole payload to the configured
//! [`RecallIngestor`]. On success returns 202 Accepted with the document
//! id echoed back; on any ingestor failure returns a generic 500 — the
//! internal error is logged via `tracing` but never leaked to the client.
//!
//! The tarball is passed through as a single `Bytes` entry. PLAN §3.4
//! originally described splitting a session into three entries
//! (prompt/summary/log), but that split happens on the consumer side —
//! this service just carries the archive forward. See PLAN §3.5 for the
//! consumer-side parse.

use std::sync::Arc;

use axum::body::Bytes as BodyBytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use bytes::Bytes;
use serde_json::json;
use time::OffsetDateTime;

use crate::auth::AuthState;
use crate::ingestor::{IngestError, RecallIngestor, SessionMetadata};
use crate::types::{
    SessionIngestRequest, SessionValidationError, MAX_SESSION_TARBALL_BYTES, SESSION_ID_HEADER,
};

/// Axum `State` bundle for routes that need an ingestor handle + auth.
///
/// `repo_default` is the repo slug baked into session metadata for
/// ingests that don't carry one inline. In Phase 1 every session belongs
/// to the repo the service was configured for (`RECALL_INGESTION_REPO_DEFAULT`);
/// a per-session `repo` header can be layered on in a later task.
#[derive(Clone)]
pub struct IngestorState {
    pub auth: AuthState,
    pub ingestor: Arc<dyn RecallIngestor>,
    pub repo_default: String,
}

impl IngestorState {
    pub fn new(
        auth: AuthState,
        ingestor: Arc<dyn RecallIngestor>,
        repo_default: impl Into<String>,
    ) -> Self {
        Self {
            auth,
            ingestor,
            repo_default: repo_default.into(),
        }
    }
}

/// Handler for `POST /v1/sessions`.
pub async fn ingest_session(
    State(state): State<IngestorState>,
    headers: HeaderMap,
    body: BodyBytes,
) -> Response {
    // Early body-size gate — extracting the full `Bytes` already buffered
    // the body, so we check its length before any further work.
    if body.len() > MAX_SESSION_TARBALL_BYTES {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            Json(json!({
                "error": "invalid_request",
                "reason": format!(
                    "body size {} exceeds cap of {} bytes",
                    body.len(),
                    MAX_SESSION_TARBALL_BYTES
                ),
            })),
        )
            .into_response();
    }

    let Some(session_id) = headers
        .get(SESSION_ID_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_request",
                "reason": SessionValidationError::MissingSessionId.to_string(),
            })),
        )
            .into_response();
    };

    // Axum's body `Bytes` is `bytes::Bytes` under the hood; the re-import
    // is a belt-and-braces nudge for readers that we hand this to the
    // ingestor unchanged.
    let tarball: Bytes = body;

    let req = SessionIngestRequest {
        session_id: session_id.clone(),
        tarball: tarball.clone(),
    };
    if let Err(err) = req.validate() {
        let status = match err {
            SessionValidationError::BodyTooLarge { .. } => StatusCode::PAYLOAD_TOO_LARGE,
            _ => StatusCode::BAD_REQUEST,
        };
        return (
            status,
            Json(json!({
                "error": "invalid_request",
                "reason": err.to_string(),
            })),
        )
            .into_response();
    }

    // We trust the configured repo default for now (PLAN §3.4 doesn't yet
    // carry a per-session repo on the wire; M4-3 may revisit).
    let document_id = recall_schema::new_ulid();
    let metadata = SessionMetadata {
        type_: "session".into(),
        repo: state.repo_default.clone(),
        source_id: session_id.clone(),
        document_id: document_id.clone(),
        ingestion_time_ms: now_ms(),
    };

    match state.ingestor.ingest_session(tarball, metadata).await {
        Ok(returned_doc_id) => (
            StatusCode::ACCEPTED,
            Json(json!({
                "status": "accepted",
                "document_id": returned_doc_id,
                "session_id": session_id,
            })),
        )
            .into_response(),
        Err(IngestError::Backend(inner)) => {
            // Log the full error; return a generic message to the client.
            tracing::error!(
                session_id = %session_id,
                document_id = %document_id,
                error = %inner,
                "ingest_session backend failure",
            );
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "ingest_failed" })),
            )
                .into_response()
        }
    }
}

fn now_ms() -> i64 {
    // OffsetDateTime::now_utc().unix_timestamp_nanos() is i128; convert via
    // ms and saturate into i64. 2262 is far enough out that this is fine.
    let nanos = OffsetDateTime::now_utc().unix_timestamp_nanos();
    i64::try_from(nanos / 1_000_000).unwrap_or(i64::MAX)
}
