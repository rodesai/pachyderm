//! Session-metadata struct + JSON Schema validator for `schemas/session.v1.json`.

use std::sync::LazyLock;

use jsonschema::JSONSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// The authoritative v1 session-metadata JSON Schema, embedded at compile time.
///
/// Sourced from `schemas/session.v1.json` at the workspace root. Per M0-1, the JSON
/// file is the single source of truth — we embed it rather than re-derive from the
/// Rust type so the two can't drift.
pub const EMBEDDED_SCHEMA: &str = include_str!("../../../schemas/session.v1.json");

/// Compiled JSON Schema used by the validator. Built once on first use.
///
/// `expect` is acceptable here: the schema is embedded at compile time and a
/// malformed schema would be a build-time bug, not a runtime input error.
static COMPILED_SCHEMA: LazyLock<JSONSchema> = LazyLock::new(|| {
    let value: Value =
        serde_json::from_str(EMBEDDED_SCHEMA).expect("embedded session.v1.json must parse as JSON");
    JSONSchema::compile(&value).expect("embedded session.v1.json must compile as JSON Schema")
});

/// Parsed, validated session metadata. Field set matches `schemas/session.v1.json`
/// exactly. The schema itself is the authoritative source for constraints; this
/// struct is the convenient Rust-side view.
///
/// `tags` is `Vec<String>` with `#[serde(default)]` rather than `Option<Vec<String>>`
/// because callers treat "no tags" and "empty tags" identically; collapsing the two
/// into a single empty vec removes an `Option` from every downstream match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct SessionMetadata {
    pub session_id: String,
    pub schema_version: u32,
    pub agent: String,
    pub model: String,
    pub started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    pub commit_shas: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    pub repo: String,
    pub branch: String,
    #[serde(default)]
    pub tags: Vec<String>,
    pub ingested: bool,
}

/// Error returned by the session-metadata validator.
#[derive(Debug, Error)]
pub enum ValidationError {
    /// Input bytes were not valid JSON.
    #[error("failed to parse session metadata JSON: {0}")]
    Parse(#[source] serde_json::Error),
    /// JSON parsed but did not satisfy `schemas/session.v1.json`. Each string is one
    /// human-readable violation; the vec contains all violations, not just the first.
    #[error("session metadata failed schema validation: {}", .0.join("; "))]
    Schema(Vec<String>),
    /// JSON validated against the schema but could not be deserialized into
    /// `SessionMetadata` (e.g., a future schema revision loosened a field).
    #[error("failed to deserialize validated session metadata: {0}")]
    Deserialize(#[source] serde_json::Error),
}

/// Validate raw bytes against the embedded schema and deserialize into `SessionMetadata`.
///
/// Collects all schema violations rather than short-circuiting on the first — the CLI
/// and ingestion service both want to show the full list to the user.
pub fn validate_session_metadata_bytes(bytes: &[u8]) -> Result<SessionMetadata, ValidationError> {
    let value: Value = serde_json::from_slice(bytes).map_err(ValidationError::Parse)?;

    validate_session_metadata_value(&value)?;

    serde_json::from_value(value).map_err(ValidationError::Deserialize)
}

/// Validate an already-parsed `serde_json::Value` against the embedded schema.
///
/// Convenience for callers that have a `Value` in hand; intentionally does not
/// deserialize into `SessionMetadata` (some callers only need to confirm validity).
pub fn validate_session_metadata_value(value: &Value) -> Result<(), ValidationError> {
    let result = COMPILED_SCHEMA.validate(value);
    if let Err(errors) = result {
        let messages: Vec<String> = errors
            .map(|err| format!("{} at {}", err, err.instance_path))
            .collect();
        return Err(ValidationError::Schema(messages));
    }
    Ok(())
}
