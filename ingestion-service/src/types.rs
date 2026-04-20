//! Request shapes for `POST /v1/issues` and `POST /v1/sessions`.
//!
//! `/v1/issues` mirrors the normalized issue JSON emitted by the M4-1 poller
//! (`issue_poller::normalize::NormalizedIssue`) and documented in
//! `PLAN.md` section 3.3. The two types intentionally live in two different
//! crates: the poller shape is the producer contract, and this one is the
//! consumer contract for the ingestion HTTP API. Keeping them decoupled means
//! the poller can evolve its internal representation (e.g. add new fields)
//! without forcing the HTTP contract to change.
//!
//! `/v1/sessions` accepts a raw tarball body (PLAN §3.4) plus a
//! `X-Recall-Session-Id` header carrying the session ULID. The
//! [`SessionIngestRequest`] type wraps those two inputs and exposes a cheap
//! `validate` method that runs structural checks before any real work.
//!
//! Validation mirrors the cheap-checks-up-front pattern from
//! `query_service::types::ContextRequest::validate`.

use bytes::Bytes;
use serde::{Deserialize, Serialize};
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
///
/// `Serialize` is implemented so the handler can re-emit the typed struct
/// as canonical JSON before handing it to the ingestor — that's the form
/// the consumer reads back, with only the documented fields and no stray
/// extras that may have been on the wire.
#[derive(Debug, Deserialize, Serialize)]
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
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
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

// ----- POST /v1/sessions -----

/// Maximum accepted body size for `POST /v1/sessions`: 64 MiB. Anything
/// larger is almost certainly a bug (or an attempted OOM) — real session
/// tarballs are a few hundred KiB at most.
pub const MAX_SESSION_TARBALL_BYTES: usize = 64 * 1024 * 1024;

/// HTTP header carrying the session ULID.
pub const SESSION_ID_HEADER: &str = "x-recall-session-id";

/// Bundle of inbound `/v1/sessions` inputs: the raw tarball body and the
/// session ULID extracted from `X-Recall-Session-Id`. Constructed by the
/// handler and validated before any ingestion work.
#[derive(Debug)]
pub struct SessionIngestRequest {
    pub session_id: String,
    pub tarball: Bytes,
}

/// Validation failures for [`SessionIngestRequest`]. Handler converts these
/// into `400 {"error":"invalid_request","reason":"..."}` responses (or
/// `413` for `BodyTooLarge`).
#[derive(Debug, Error)]
pub enum SessionValidationError {
    #[error("missing {SESSION_ID_HEADER} header")]
    MissingSessionId,
    #[error("session_id {0:?} is not a valid ULID")]
    MalformedSessionId(String),
    #[error("body must be a tarball (gzipped `.tar.gz` or bare `.tar`); got a body that does not match either signature")]
    NotATarball,
    #[error("body size {actual} exceeds cap of {max} bytes")]
    BodyTooLarge { actual: usize, max: usize },
}

impl SessionIngestRequest {
    /// Cheap structural checks: ULID parses, body size is under the cap,
    /// body starts with a recognized tarball magic. Short-circuits before
    /// any real ingestion work happens.
    pub fn validate(&self) -> Result<(), SessionValidationError> {
        if recall_schema::parse_ulid(&self.session_id).is_err() {
            return Err(SessionValidationError::MalformedSessionId(
                self.session_id.clone(),
            ));
        }

        if self.tarball.len() > MAX_SESSION_TARBALL_BYTES {
            return Err(SessionValidationError::BodyTooLarge {
                actual: self.tarball.len(),
                max: MAX_SESSION_TARBALL_BYTES,
            });
        }

        if !looks_like_tarball(&self.tarball) {
            return Err(SessionValidationError::NotATarball);
        }

        Ok(())
    }
}

/// Heuristic: accept either a gzip stream (`1f 8b` magic, the `.tar.gz`
/// common case) or a bare POSIX `ustar` archive (`ustar` magic at offset
/// 257). We deliberately don't fully parse the archive here — that's the
/// consumer's job; the handler just rejects obviously wrong content types.
#[must_use]
pub fn looks_like_tarball(bytes: &[u8]) -> bool {
    if bytes.len() >= 2 && bytes[0] == 0x1f && bytes[1] == 0x8b {
        return true;
    }
    // POSIX tar: "ustar" at offset 257 (inside the first 512-byte header block).
    if bytes.len() >= 262 && &bytes[257..262] == b"ustar" {
        return true;
    }
    false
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

    // ----- SessionIngestRequest -----

    /// Produces a minimal valid `.tar.gz` header by prefixing the gzip magic.
    /// We don't need a real tar; the handler only checks magic + hands the
    /// bytes to the ingestor, which does the real parse.
    fn gzip_body() -> Bytes {
        let mut v = Vec::with_capacity(16);
        v.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00]);
        v.extend_from_slice(b"payload");
        Bytes::from(v)
    }

    /// Produces a bare-tar body by writing "ustar" at offset 257 inside a
    /// zeroed 512-byte block. Matches the POSIX ustar magic check.
    fn ustar_body() -> Bytes {
        let mut v = vec![0u8; 512];
        v[257..262].copy_from_slice(b"ustar");
        Bytes::from(v)
    }

    fn valid_session() -> SessionIngestRequest {
        SessionIngestRequest {
            session_id: "01JSC1W1RCHWATKPBQMPRNVF0B".into(),
            tarball: gzip_body(),
        }
    }

    #[test]
    fn should_accept_valid_gzip_tarball() {
        // given
        let req = valid_session();

        // when
        let result = req.validate();

        // then
        assert!(result.is_ok(), "expected Ok, got {result:?}");
    }

    #[test]
    fn should_accept_bare_ustar_tarball() {
        // given
        let mut req = valid_session();
        req.tarball = ustar_body();

        // when / then
        assert!(req.validate().is_ok());
    }

    #[test]
    fn should_reject_non_tarball_body() {
        // given: plain JSON body — neither gzip nor ustar magic
        let mut req = valid_session();
        req.tarball = Bytes::from_static(b"{\"not\":\"a tarball\"}");

        // when / then
        assert!(matches!(
            req.validate(),
            Err(SessionValidationError::NotATarball)
        ));
    }

    #[test]
    fn should_reject_malformed_session_id() {
        // given: a 26-char string containing a forbidden `I` (Crockford excludes I/L/O/U)
        let mut req = valid_session();
        req.session_id = "01JSC1W1RCHWATKPBQMPRNVFIB".into();

        // when / then
        assert!(matches!(
            req.validate(),
            Err(SessionValidationError::MalformedSessionId(_))
        ));
    }

    #[test]
    fn should_reject_body_over_cap() {
        // given: a body pretending to be just over 64 MiB
        let mut v = vec![0x1f, 0x8b];
        v.resize(MAX_SESSION_TARBALL_BYTES + 1, 0);
        let req = SessionIngestRequest {
            session_id: "01JSC1W1RCHWATKPBQMPRNVF0B".into(),
            tarball: Bytes::from(v),
        };

        // when / then
        assert!(matches!(
            req.validate(),
            Err(SessionValidationError::BodyTooLarge { .. })
        ));
    }

    #[test]
    fn should_detect_gzip_magic_via_looks_like_tarball() {
        // given / when / then
        assert!(looks_like_tarball(&[0x1f, 0x8b, 0x00, 0x00]));
        assert!(!looks_like_tarball(&[0x1f]));
        assert!(!looks_like_tarball(b"PK\x03\x04"));
    }
}
