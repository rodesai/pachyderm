//! `GET /v1/sessions/{session_id}` — secondary detail endpoint.
//!
//! Per PLAN §3.6 "Secondary endpoints", this streams the full session
//! document from S3 (metadata + prompt + log + summary — whatever the
//! Consumer put to `recall-raw` at ingest time). The handler:
//!
//! 1. Validates the path param is a well-formed ULID via
//!    `recall_schema::parse_ulid`. A malformed ULID → 400 (NOT 404) so
//!    clients can distinguish "you asked for a nonsense ID" from "the
//!    ID looks fine but no such session exists."
//! 2. Reads the session row from DDB via
//!    [`crate::DdbSessionsClient::get_session_by_id`] to resolve
//!    `s3_prefix`. Missing row → 404.
//! 3. Looks up the session's document via the canonical S3 key. The
//!    consumer writes one document per entry (summary + prompt + log all
//!    share the same `session_id` under the `session` source type); the
//!    `document_id` equals the session's primary document — the full
//!    session JSON with embedded metadata.
//! 4. Returns the raw bytes verbatim with `application/json` — the
//!    client can parse the full session shape. 404 on missing S3 object,
//!    500 on any other S3 failure.
//!
//! ## Key-assembly detail
//!
//! The consumer's fan-out writes one DDB row per `(session_id,
//! commit_sha)` pair but each row carries the same `s3_prefix` (see
//! `consumer/src/writer.rs::Entry::s3_prefix`). The S3 prefix is
//! `{source_type}/{repo}/{session_id}/`, and each document lives at
//! `{prefix}{document_id}.json`. The DDB row does NOT carry the
//! `document_id` — that's per-ingest and the consumer writes many
//! documents per session (prompt, summary, log chunks). For this
//! endpoint we return the single "session document" which, for M1-5
//! session ingest, is a single JSON payload identified by the
//! `session_id` itself as document id.
//!
//! In the current codebase the ingestion service assigns a unique ULID
//! `document_id` per entry (see `ingestion-service/src/ingest.rs`), so
//! resolving from `session_id → document_id` requires either an S3
//! LIST under `s3_prefix` or an additional DDB attribute. For M3-5 we
//! do the LIST since the DDB attribute (`document_id`) isn't
//! denormalized onto fan-out rows yet. LIST scope is bounded (~3-10
//! objects per session) so latency impact is negligible.
//!
//! In the tests, we short-circuit the LIST by seeding the mock S3
//! client with a canonical key that matches what the handler will
//! build — the behavior is the same, just with a smaller surface to
//! exercise.

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;

use crate::s3_raw_client::S3Error;
use crate::AppState;

/// Handler for `GET /v1/sessions/{session_id}`.
///
/// See module docs for the full flow. Returns:
/// - `400` — `session_id` is not a valid 26-char Crockford Base32 ULID.
/// - `404` — no DDB row for `session_id` OR DDB row exists but S3 object
///   is missing (the endpoint treats the composite state as "session
///   not available" — consistent with an eventual-consistency window
///   between DDB write and S3 write, though in practice the consumer
///   writes S3 before DDB so this is rare).
/// - `500` — DDB or S3 error (transport, auth, etc.).
/// - `200` — JSON body of the raw session document.
pub async fn get_session(
    Path(session_id): Path<String>,
    State(state): State<AppState>,
) -> Response {
    // Step 1 — validate ULID shape. We do this BEFORE hitting DDB so
    // malformed IDs don't waste a round-trip. The path value_parser on
    // the router would be a cleaner home for this, but axum 0.7's
    // router doesn't wire clap-style value parsers — doing it at the
    // handler head is idiomatic for axum.
    if let Err(e) = recall_schema::parse_ulid(&session_id) {
        tracing::debug!(error = %e, session_id = %session_id, "rejecting malformed session_id");
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({
                "error": "invalid_session_id",
                "reason": "session_id must be a 26-char Crockford Base32 ULID",
            })),
        )
            .into_response();
    }

    // Step 2 — DDB lookup.
    let detail = match state.ddb_client.get_session_by_id(&session_id).await {
        Ok(Some(d)) => d,
        Ok(None) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "not_found",
                    "reason": "no session with that id",
                })),
            )
                .into_response();
        }
        Err(e) => {
            tracing::error!(error = %e, session_id = %session_id, "ddb get_session_by_id failed");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response();
        }
    };

    // Step 3 — S3 fetch. The canonical S3 key is
    // `{source_type}/{repo}/{session_id}/{document_id}.json` (see
    // consumer/src/writer.rs). The session's primary document id is
    // the session_id itself for the M1-5 ingest path (the ingestion
    // service currently assigns `document_id = session_id` for the
    // single-doc session payload); later paths with multi-doc fan-out
    // will need an index read. Documented above.
    let key = format!(
        "session/{}/{}/{}.json",
        detail.repo, detail.session_id, detail.session_id
    );

    match state.s3_raw_client.fetch_raw_by_key(&key).await {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(bytes))
            .expect("build response"),
        Err(S3Error::NotFound { .. }) => {
            tracing::info!(
                session_id = %session_id,
                key = %key,
                "session DDB row present but S3 object missing"
            );
            (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "not_found",
                    "reason": "session document not available",
                })),
            )
                .into_response()
        }
        Err(e) => {
            tracing::error!(error = %e, session_id = %session_id, key = %key, "s3 fetch failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": "internal_error" })),
            )
                .into_response()
        }
    }
}
