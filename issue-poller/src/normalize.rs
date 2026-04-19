//! Normalize raw GitHub issue JSON into Recall's canonical shape.
//!
//! GitHub's `/repos/{owner}/{name}/issues` endpoint returns both issues *and*
//! pull requests (PRs are modeled as a specialization of issues upstream). A
//! raw entry is a PR iff it contains a `pull_request` key; PRs are skipped.
//!
//! The canonical shape is (per `PLAN.md` §3.3):
//!
//! ```json
//! {
//!   "issue_number": 123,
//!   "repo": "owner/name",
//!   "title": "...",
//!   "body": "",
//!   "state": "open",
//!   "labels": ["bug"],
//!   "assignees": ["alice"],
//!   "author": "bob",
//!   "created_at": "2026-04-19T00:00:00Z",
//!   "updated_at": "2026-04-19T00:00:00Z",
//!   "closed_at": null,
//!   "html_url": "https://github.com/owner/name/issues/123",
//!   "dedupe_key": "owner/name#123@2026-04-19T00:00:00Z"
//! }
//! ```

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A normalized issue ready for ingestion as a JSONL line.
///
/// Field order matches the canonical shape in `PLAN.md` §3.3 so that emitted
/// JSON is stable across runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormalizedIssue {
    pub issue_number: u64,
    pub repo: String,
    pub title: String,
    /// Issue body. GitHub returns `null` for empty bodies; we collapse to `""`
    /// so downstream consumers don't need to branch on null vs empty.
    pub body: String,
    /// `"open"` or `"closed"`. Free-form string to stay forward-compatible with
    /// any future GitHub states.
    pub state: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    /// Login of the issue author, or `""` if the `user` field is missing or
    /// `null` (happens for ghost users / deleted accounts).
    pub author: String,
    pub created_at: String,
    pub updated_at: String,
    pub closed_at: Option<String>,
    pub html_url: String,
    /// `repo#issue_number@updated_at` — see `PLAN.md` §3.3. Stable across
    /// re-polls for the same issue version.
    pub dedupe_key: String,
}

/// Convert a raw GitHub issue JSON value into a [`NormalizedIssue`].
///
/// Returns `None` if the entry has a `pull_request` key (i.e., it's a PR
/// masquerading as an issue on the `/issues` endpoint) — we don't want PRs in
/// Recall.
///
/// Returns `Err` if a required field is missing or the wrong type.
pub fn from_raw(raw: &Value, repo: &str) -> Result<Option<NormalizedIssue>, NormalizeError> {
    if raw.get("pull_request").is_some() {
        return Ok(None);
    }

    let obj = raw.as_object().ok_or(NormalizeError::NotAnObject)?;

    let issue_number = obj
        .get("number")
        .and_then(Value::as_u64)
        .ok_or(NormalizeError::MissingField("number"))?;

    let title = obj
        .get("title")
        .and_then(Value::as_str)
        .ok_or(NormalizeError::MissingField("title"))?
        .to_owned();

    // body is nullable in GH; collapse to "".
    let body = obj
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();

    let state = obj
        .get("state")
        .and_then(Value::as_str)
        .ok_or(NormalizeError::MissingField("state"))?
        .to_owned();

    let labels = obj
        .get("labels")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(label_name).collect())
        .unwrap_or_default();

    let assignees = obj
        .get("assignees")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(user_login).collect())
        .unwrap_or_default();

    let author = obj.get("user").and_then(user_login).unwrap_or_default();

    let created_at = obj
        .get("created_at")
        .and_then(Value::as_str)
        .ok_or(NormalizeError::MissingField("created_at"))?
        .to_owned();

    let updated_at = obj
        .get("updated_at")
        .and_then(Value::as_str)
        .ok_or(NormalizeError::MissingField("updated_at"))?
        .to_owned();

    let closed_at = obj
        .get("closed_at")
        .and_then(Value::as_str)
        .map(str::to_owned);

    let html_url = obj
        .get("html_url")
        .and_then(Value::as_str)
        .ok_or(NormalizeError::MissingField("html_url"))?
        .to_owned();

    let dedupe_key = format!("{repo}#{issue_number}@{updated_at}");

    Ok(Some(NormalizedIssue {
        issue_number,
        repo: repo.to_owned(),
        title,
        body,
        state,
        labels,
        assignees,
        author,
        created_at,
        updated_at,
        closed_at,
        html_url,
        dedupe_key,
    }))
}

/// Errors returned by [`from_raw`]. The GitHub API is a relatively stable
/// contract, but we still fail loudly rather than silently inventing empty
/// values for structural fields like `number` or `created_at`.
#[derive(Debug, thiserror::Error)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub enum NormalizeError {
    #[error("raw issue is not a JSON object")]
    NotAnObject,
    #[error("raw issue is missing required field `{0}`")]
    MissingField(&'static str),
}

fn label_name(v: &Value) -> Option<String> {
    // GH returns labels as either strings or `{ "name": ... }` objects
    // depending on API variant; support both.
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Object(m) => m.get("name").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    }
}

fn user_login(v: &Value) -> Option<String> {
    v.as_object()
        .and_then(|m| m.get("login"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal_issue() -> Value {
        json!({
            "number": 1,
            "title": "Hello",
            "body": null,
            "state": "open",
            "user": { "login": "alice" },
            "labels": [],
            "assignees": [],
            "created_at": "2026-04-19T00:00:00Z",
            "updated_at": "2026-04-19T00:00:00Z",
            "closed_at": null,
            "html_url": "https://github.com/owner/name/issues/1"
        })
    }

    fn full_issue() -> Value {
        json!({
            "number": 42,
            "title": "Serializer crashes on empty input",
            "body": "Steps to reproduce:\n1. ...",
            "state": "closed",
            "user": { "login": "bob" },
            "labels": [
                { "name": "bug" },
                { "name": "p1" }
            ],
            "assignees": [
                { "login": "alice" },
                { "login": "carol" }
            ],
            "created_at": "2026-04-01T09:00:00Z",
            "updated_at": "2026-04-18T11:30:00Z",
            "closed_at": "2026-04-18T11:30:00Z",
            "html_url": "https://github.com/owner/name/issues/42"
        })
    }

    #[test]
    fn should_normalize_minimal_issue() {
        // given
        let raw = minimal_issue();

        // when
        let out = from_raw(&raw, "owner/name").unwrap().unwrap();

        // then
        assert_eq!(out.issue_number, 1);
        assert_eq!(out.repo, "owner/name");
        assert_eq!(out.title, "Hello");
        assert_eq!(out.body, ""); // null collapsed to ""
        assert_eq!(out.state, "open");
        assert_eq!(out.labels, Vec::<String>::new());
        assert_eq!(out.assignees, Vec::<String>::new());
        assert_eq!(out.author, "alice");
        assert_eq!(out.closed_at, None);
        assert_eq!(out.html_url, "https://github.com/owner/name/issues/1");
    }

    #[test]
    fn should_normalize_full_issue_with_labels_and_assignees() {
        // given
        let raw = full_issue();

        // when
        let out = from_raw(&raw, "owner/name").unwrap().unwrap();

        // then
        assert_eq!(out.issue_number, 42);
        assert_eq!(out.state, "closed");
        assert_eq!(out.labels, vec!["bug".to_owned(), "p1".to_owned()]);
        assert_eq!(out.assignees, vec!["alice".to_owned(), "carol".to_owned()]);
        assert_eq!(out.author, "bob");
        assert_eq!(out.closed_at, Some("2026-04-18T11:30:00Z".to_owned()));
    }

    #[test]
    fn should_skip_pull_request_entries() {
        // given: GH's /issues endpoint returns PRs with a `pull_request` key.
        let mut raw = minimal_issue();
        raw.as_object_mut()
            .unwrap()
            .insert("pull_request".to_owned(), json!({ "url": "..." }));

        // when
        let out = from_raw(&raw, "owner/name").unwrap();

        // then
        assert!(out.is_none(), "PRs must be skipped");
    }

    #[test]
    fn should_build_dedupe_key_from_repo_number_updated_at() {
        // given
        let raw = full_issue();

        // when
        let out = from_raw(&raw, "owner/name").unwrap().unwrap();

        // then: per PLAN.md §3.3: (repo, issue_number, updated_at)
        assert_eq!(out.dedupe_key, "owner/name#42@2026-04-18T11:30:00Z");
    }
}
