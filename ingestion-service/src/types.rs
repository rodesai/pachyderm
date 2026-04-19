//! Request shape for `POST /v1/issues`.
//!
//! Mirrors the normalized issue JSON emitted by the M4-1 poller
//! (`issue_poller::normalize::NormalizedIssue`) and documented in
//! `PLAN.md` section 3.3. The two types intentionally live in two different
//! crates: the poller shape is the producer contract, and this one is the
//! consumer contract for the ingestion HTTP API. Keeping them decoupled means
//! the poller can evolve its internal representation (e.g. add new fields)
//! without forcing the HTTP contract to change.
//!
//! Validation mirrors the cheap-checks-up-front pattern from
//! `query_service::types::ContextRequest::validate`.

use serde::Deserialize;
use thiserror::Error;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// `owner/name` repo slug. Redefined locally (not imported from
/// `recall-schema`) so the ingestion service doesn't cross-depend on the
/// session schema crate purely for one validator — per the task spec.
/// Kept byte-identical to the `repo` pattern in `schemas/session.v1.json`.
const REPO_PATTERN: &str = "^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$";

/// Inbound `POST /v1/issues` body. Field set and semantics mirror the
/// canonical shape in `PLAN.md` section 3.3.
#[derive(Debug, Deserialize)]
pub struct IssueIngestRequest {
    pub issue_number: u64,
    /// `owner/name` slug. Validated against [`REPO_PATTERN`].
    pub repo: String,
    pub title: String,
    /// Issue body. GitHub returns `null` for empty bodies; the poller
    /// collapses that to `""`. Defaults to `""` here so either shape on the
    /// wire is accepted (missing field or explicit empty string).
    #[serde(default)]
    pub body: String,
    pub state: IssueState,
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub assignees: Vec<String>,
    pub author: String,
    /// ISO-8601 / RFC 3339 timestamp. Validated via `time::OffsetDateTime`.
    pub created_at: String,
    pub updated_at: String,
    /// `None` means the issue is still open; `Some(ts)` is an RFC 3339
    /// timestamp validated the same way as `created_at`/`updated_at`.
    #[serde(default)]
    pub closed_at: Option<String>,
    pub html_url: String,
    /// `<repo>#<issue_number>@<updated_at>`. We verify all three components
    /// match the corresponding fields — catches confused-deputy client bugs
    /// cheaply.
    pub dedupe_key: String,
}

/// Mirrors the GitHub `state` field for issues. Restricted to the two values
/// GH actually returns on issues today (PRs have more; PRs are filtered out
/// upstream in the poller and never reach this endpoint).
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum IssueState {
    Open,
    Closed,
}

/// Validation failures for [`IssueIngestRequest`]. Handler converts these
/// into `400 {"error":"invalid_request","reason":"..."}`.
#[derive(Debug, Error)]
pub enum ValidationError {
    #[error("title must not be empty")]
    EmptyTitle,
    #[error("repo must match `{REPO_PATTERN}` (got {0:?})")]
    MalformedRepo(String),
    #[error("created_at is not a valid RFC 3339 timestamp: {0}")]
    InvalidCreatedAt(String),
    #[error("updated_at is not a valid RFC 3339 timestamp: {0}")]
    InvalidUpdatedAt(String),
    #[error("closed_at is not a valid RFC 3339 timestamp: {0}")]
    InvalidClosedAt(String),
    #[error("dedupe_key {actual:?} does not match expected {expected:?} derived from repo/issue_number/updated_at")]
    DedupeKeyMismatch { actual: String, expected: String },
}

impl IssueIngestRequest {
    /// Cheap structural checks that run before any ingestion work. Handler
    /// calls this first so it can short-circuit on obviously bad input.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.title.trim().is_empty() {
            return Err(ValidationError::EmptyTitle);
        }

        if !is_valid_repo(&self.repo) {
            return Err(ValidationError::MalformedRepo(self.repo.clone()));
        }

        OffsetDateTime::parse(&self.created_at, &Rfc3339)
            .map_err(|e| ValidationError::InvalidCreatedAt(e.to_string()))?;
        OffsetDateTime::parse(&self.updated_at, &Rfc3339)
            .map_err(|e| ValidationError::InvalidUpdatedAt(e.to_string()))?;
        if let Some(ref closed) = self.closed_at {
            OffsetDateTime::parse(closed, &Rfc3339)
                .map_err(|e| ValidationError::InvalidClosedAt(e.to_string()))?;
        }

        let expected_dedupe = format!("{}#{}@{}", self.repo, self.issue_number, self.updated_at);
        if self.dedupe_key != expected_dedupe {
            return Err(ValidationError::DedupeKeyMismatch {
                actual: self.dedupe_key.clone(),
                expected: expected_dedupe,
            });
        }

        Ok(())
    }
}

/// Validates `owner/name` without pulling in the `regex` crate for one
/// pattern. Equivalent to `^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$`: one or more
/// repo-name chars, a single `/`, and one or more repo-name chars.
fn is_valid_repo(s: &str) -> bool {
    let Some((owner, name)) = s.split_once('/') else {
        return false;
    };
    if owner.is_empty() || name.is_empty() {
        return false;
    }
    // Ensure there's only one `/` by checking the name half doesn't contain one.
    if name.contains('/') {
        return false;
    }
    let is_repo_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    owner.chars().all(is_repo_char) && name.chars().all(is_repo_char)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> IssueIngestRequest {
        IssueIngestRequest {
            issue_number: 1,
            repo: "owner/name".into(),
            title: "hello".into(),
            body: String::new(),
            state: IssueState::Open,
            labels: vec![],
            assignees: vec![],
            author: "alice".into(),
            created_at: "2026-04-19T00:00:00Z".into(),
            updated_at: "2026-04-19T00:00:00Z".into(),
            closed_at: None,
            html_url: "https://github.com/owner/name/issues/1".into(),
            dedupe_key: "owner/name#1@2026-04-19T00:00:00Z".into(),
        }
    }

    #[test]
    fn should_accept_valid_request() {
        // given
        let req = valid();

        // when
        let result = req.validate();

        // then
        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }

    #[test]
    fn should_reject_empty_title() {
        // given
        let mut req = valid();
        req.title = "   ".into();

        // when / then
        assert!(matches!(req.validate(), Err(ValidationError::EmptyTitle)));
    }

    #[test]
    fn should_reject_malformed_repo() {
        // given: no slash
        let mut req = valid();
        req.repo = "not-a-repo".into();
        req.dedupe_key = format!("{}#1@{}", req.repo, req.updated_at);

        // when / then
        assert!(matches!(
            req.validate(),
            Err(ValidationError::MalformedRepo(_))
        ));
    }

    #[test]
    fn should_reject_repo_with_space() {
        // given: space is not in [A-Za-z0-9._-]
        let mut req = valid();
        req.repo = "owner/bad name".into();
        req.dedupe_key = format!("{}#1@{}", req.repo, req.updated_at);

        // when / then
        assert!(matches!(
            req.validate(),
            Err(ValidationError::MalformedRepo(_))
        ));
    }

    #[test]
    fn should_reject_invalid_created_at() {
        // given
        let mut req = valid();
        req.created_at = "not-a-timestamp".into();

        // when / then
        assert!(matches!(
            req.validate(),
            Err(ValidationError::InvalidCreatedAt(_))
        ));
    }

    #[test]
    fn should_reject_dedupe_key_mismatch() {
        // given: dedupe_key disagrees with issue_number
        let mut req = valid();
        req.dedupe_key = "owner/name#999@2026-04-19T00:00:00Z".into();

        // when / then
        assert!(matches!(
            req.validate(),
            Err(ValidationError::DedupeKeyMismatch { .. })
        ));
    }

    #[test]
    fn should_validate_closed_at_when_present() {
        // given
        let mut req = valid();
        req.closed_at = Some("bogus".into());

        // when / then
        assert!(matches!(
            req.validate(),
            Err(ValidationError::InvalidClosedAt(_))
        ));
    }
}
