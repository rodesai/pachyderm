//! Request and response shapes for `POST /v1/context`.
//!
//! Mirrors the contract in `PLAN.md` section 3.6. The `source_type` field on
//! [`ContextResult`] is a string (not an enum) at this layer so the handler can
//! pass through whatever the underlying vector row carries — in practice that
//! means `snake_case` values matching `recall_common::ChunkSource`
//! (`session_summary`, `session_prompt`, `session_log_chunk`, `issue`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Inbound `POST /v1/context` body.
#[derive(Debug, Deserialize)]
pub struct ContextRequest {
    /// The natural-language prompt to search against. Non-empty.
    pub prompt: String,
    /// Candidate commit SHAs that scope the `commit` retrieval branch.
    /// Optional — an empty vec is valid and simply skips that branch.
    #[serde(default)]
    pub commit_shas: Vec<String>,
    /// `owner/name` repo slug. Non-empty.
    pub repo: String,
    /// Number of results to return. Defaults to 10; clamped to 1..=100 by
    /// [`ContextRequest::validate`].
    #[serde(default = "default_k")]
    pub k: usize,
    /// Include GitHub issues alongside sessions when set.
    #[serde(default)]
    pub include_issues: bool,
}

/// Outbound `POST /v1/context` body.
#[derive(Debug, Serialize)]
pub struct ContextResponse {
    pub results: Vec<ContextResult>,
}

/// One ranked hit in [`ContextResponse::results`].
///
/// `source_type` carries the `snake_case` discriminant written by the
/// ingestion pipeline — e.g. `session_summary`, `session_prompt`,
/// `session_log_chunk`, `issue`. `reason` is one of `vector`, `commit`, or
/// `both` per `PLAN.md` section 3.6.
#[derive(Debug, Serialize, Deserialize)]
pub struct ContextResult {
    pub source_type: String,
    pub source_id: String,
    pub score: f32,
    pub reason: String,
    pub commits: Vec<String>,
    pub summary_excerpt: String,
    pub s3_url: String,
    pub started_at: String,
}

fn default_k() -> usize {
    10
}

/// Validation failures for [`ContextRequest`]. Handler converts these into
/// `400 {"error":"invalid_request","reason":"..."}`.
#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("prompt must not be empty")]
    EmptyPrompt,
    #[error("repo must not be empty")]
    EmptyRepo,
    #[error("k must be between 1 and 100 (got {0})")]
    KOutOfRange(usize),
}

impl ContextRequest {
    /// Cheap structural checks that run before any lookup work. Handlers call
    /// this first so they can short-circuit on obviously bad input without
    /// paying for an embedding round-trip.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.prompt.trim().is_empty() {
            return Err(ValidationError::EmptyPrompt);
        }
        if self.repo.trim().is_empty() {
            return Err(ValidationError::EmptyRepo);
        }
        if self.k == 0 || self.k > 100 {
            return Err(ValidationError::KOutOfRange(self.k));
        }
        Ok(())
    }
}
