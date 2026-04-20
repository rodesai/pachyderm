//! `DynamoDB` client for the Query Service commit branch.
//!
//! M3-3 scope: read side of the `recall_sessions` table + `commit_to_sessions`
//! GSI that the consumer writes (see `consumer/src/ddb_schema.rs` and
//! `consumer/src/writer.rs`). The commit half of `POST /v1/context` queries
//! the GSI once per requested `commit_sha`, unions `session_ids`, and enriches
//! each with a `BatchGetItem` against the base table.
//!
//! ## Trait seam
//!
//! [`DdbSessionsClient`] is the seam exercised by [`crate::commit_branch`].
//! [`HttpDdbClient`] is the single production impl — really an
//! `aws_sdk_dynamodb::Client` wrapper, not HTTP in the reqwest sense, but
//! the naming mirrors [`crate::HttpVectorSearchClient`] so the two halves
//! of the state-of-record + vector-DB split read consistently.
//! [`MockDdbSessionsClient`] backs the unit + integration tests without
//! requiring DDB-Local.
//!
//! ## Base-table vs GSI access pattern
//!
//! - **GSI `commit_to_sessions`** — PK `commit_sha`, SK `started_at`. The
//!   consumer projects `session_id, repo` onto the GSI (see
//!   `consumer/src/ddb_schema.rs::build_gsi`), so a single `Query` gives us
//!   enough to filter by repo before any base-table read happens.
//! - **Base table** — PK `session_id`, SK `commit_sha`. After the GSI
//!   unions `session_ids` across the requested commits we issue one
//!   `BatchGetItem` to pull the `s3_prefix, tags, started_at, repo`
//!   attributes we need for [`crate::types::ContextResult`].
//!
//! The base-table SK is `commit_sha` and each session fans out N rows (one
//! per linked commit). We pick ONE row per session for the enrichment —
//! we don't know the session's commits up front, but any of its rows
//! carries the same `repo / s3_prefix / tags / started_at` (they're
//! denormalized on every fan-out row per `consumer/src/writer.rs`). We use
//! the `commit_sha` that matched on the GSI as the SK for the batch get
//! to avoid a scan.

#![allow(clippy::module_name_repetitions)]

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use aws_config::{BehaviorVersion, Region};
use aws_sdk_dynamodb::types::{AttributeValue, KeysAndAttributes};
use thiserror::Error;

/// GSI name the consumer materializes. Kept as a literal rather than
/// importing from `recall-consumer` because we do NOT want the query-service
/// to depend on the consumer crate — the schema contract is stable per
/// PLAN.md §3.5 and mirroring the literal is cheaper than a cross-crate
/// dependency.
const COMMIT_TO_SESSIONS_INDEX: &str = "commit_to_sessions";

/// Enriched session row returned by [`DdbSessionsClient::query_sessions_by_commits`].
///
/// Fields are exactly what [`crate::commit_branch::run_commit_branch`] needs
/// to populate a [`crate::types::ContextResult`] — nothing more. Additional
/// base-table attributes (like `finished_at` or `vector_ids`) live on the
/// DDB item but aren't surfaced here until a caller actually needs them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionMatch {
    pub session_id: String,
    pub repo: String,
    /// Subset of the requested `commit_shas` this session actually carries.
    /// Populated from the GSI query results. Count drives
    /// `normalized_commit_score` in the commit branch.
    pub matched_commits: Vec<String>,
    pub started_at: String,
    pub s3_prefix: Option<String>,
    pub tags: Vec<String>,
}

/// Full session-row shape returned by [`DdbSessionsClient::get_session_by_id`].
///
/// Superset of [`SessionMatch`] — carries the same `repo / started_at /
/// s3_prefix / tags` plus the per-session attributes the secondary
/// `GET /v1/sessions/{id}` endpoint surfaces. Used by
/// [`crate::sessions_endpoint`] to look up where in S3 the full document
/// lives before streaming it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionDetail {
    pub session_id: String,
    pub repo: String,
    /// All commit SHAs this session was linked to — merged across the
    /// session's fan-out rows. Empty when the session carries no commits
    /// (e.g. a WIP session).
    pub commit_shas: Vec<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub s3_prefix: Option<String>,
    pub tags: Vec<String>,
}

/// Full issue-row shape returned by [`DdbSessionsClient::get_issue_by_repo_and_number`].
///
/// Mirrors the `recall_issues` table in PLAN.md §3.5. The issues ingestion
/// path (M4-2b → upstream → Consumer) does not yet populate this table —
/// the secondary issues endpoint therefore always returns 404 until that
/// path lands. See `crate::issues_endpoint` for the full rationale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssueDetail {
    pub repo: String,
    pub issue_number: u64,
    pub state: String,
    pub labels: Vec<String>,
    pub updated_at: String,
    pub s3_key: String,
}

/// Errors surfaced by a [`DdbSessionsClient`] impl.
#[derive(Debug, Error)]
pub enum DdbError {
    /// GSI `Query` failed for a specific `commit_sha`.
    #[error("ddb query on {index} for commit {commit_sha} failed: {source}")]
    Query {
        index: String,
        commit_sha: String,
        #[source]
        source: anyhow::Error,
    },
    /// Base-table `BatchGetItem` failed.
    #[error("ddb batch_get_item on {table} failed: {source}")]
    BatchGet {
        table: String,
        #[source]
        source: anyhow::Error,
    },
    /// A response from DDB was missing an attribute we expected to be
    /// populated. Surfaces as a soft warning at the handler level — the
    /// commit branch logs + skips rather than poisoning the response.
    #[error("ddb item missing attribute {attribute} on {table}")]
    MissingAttribute { table: String, attribute: String },
}

/// Client seam between the Query Service commit branch and DDB.
///
/// Scope creep note: this trait now carries three methods (commit-branch
/// GSI query + two secondary-endpoint point lookups). Per the task brief
/// we intentionally extend [`DdbSessionsClient`] rather than introduce a
/// second trait — all three methods are reads of the same DDB table
/// (sessions base table + GSI), and the production impl shares a single
/// `aws_sdk_dynamodb::Client`. If the issues path in M4-x later needs a
/// separate DDB table connection, we'll split at that point.
#[async_trait]
pub trait DdbSessionsClient: Send + Sync {
    /// Query the `commit_to_sessions` GSI for every entry in `commits`,
    /// union `session_ids`, filter by `repo`, and enrich with a single
    /// `BatchGetItem` against the base table. Returns one [`SessionMatch`]
    /// per unique matching session.
    async fn query_sessions_by_commits(
        &self,
        commits: &[String],
        repo: &str,
    ) -> Result<Vec<SessionMatch>, DdbError>;

    /// Point-lookup the session identified by `session_id` on the base
    /// table. Returns `Ok(None)` when no row carries that PK — the
    /// sessions endpoint maps that to a 404. The consumer fans out one
    /// row per `(session_id, commit_sha)` pair (see
    /// `consumer/src/writer.rs::build_session_commit_item`); this method
    /// merges the fan-out rows back into a single [`SessionDetail`] whose
    /// `commit_shas` is the union across rows.
    async fn get_session_by_id(&self, session_id: &str) -> Result<Option<SessionDetail>, DdbError>;

    /// Point-lookup an issue by `(repo, issue_number)` on the
    /// `recall_issues` table. The consumer does NOT yet populate this
    /// table (M1-5 focused on sessions; the issues ingestion path via
    /// M4-2b → consumer is still in-flight), so this call currently
    /// always resolves to `Ok(None)` in production. The mock seeds
    /// canned rows for tests covering the endpoint scaffold; once the
    /// issues write-path lands the production impl will do a real
    /// `GetItem` — same interface.
    async fn get_issue_by_repo_and_number(
        &self,
        repo: &str,
        issue_number: u64,
    ) -> Result<Option<IssueDetail>, DdbError>;
}

/// Default request timeout for the DDB SDK.
///
/// Base-table `BatchGetItem` + N GSI `Query` calls are all well under a
/// second against a healthy DDB endpoint; 10s lets us surface wedged
/// endpoints loudly without breaking local compose cold-start.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

/// Production impl. Despite the `Http` prefix (matching
/// [`crate::HttpVectorSearchClient`]'s naming), this wraps the AWS
/// SDK's `aws_sdk_dynamodb::Client` rather than a raw reqwest client.
/// The trait-seam pattern is the same: one real impl, one mock, narrow
/// surface.
pub struct HttpDdbClient {
    client: aws_sdk_dynamodb::Client,
    table: String,
}

impl std::fmt::Debug for HttpDdbClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpDdbClient")
            .field("table", &self.table)
            .field("client", &"<aws_sdk_dynamodb::Client>")
            .finish()
    }
}

impl HttpDdbClient {
    /// Construct from a pre-built DDB client + table name. Exposed for
    /// composition / tests that inject a pre-configured client.
    pub fn new(client: aws_sdk_dynamodb::Client, table: impl Into<String>) -> Self {
        Self {
            client,
            table: table.into(),
        }
    }

    /// Build a client from process environment. Mirrors
    /// `consumer::writer::Writer::from_env` for the DDB half — same env
    /// vars (`RECALL_DDB_ENDPOINT`, `RECALL_DDB_SESSIONS_TABLE`) so one
    /// config seeds both services.
    ///
    /// # Errors
    /// Errors if `RECALL_DDB_ENDPOINT` is unset / empty.
    pub async fn from_env() -> anyhow::Result<Self> {
        let endpoint = std::env::var("RECALL_DDB_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_DDB_ENDPOINT must be set (e.g. http://dynamodb:8000)")
        })?;
        if endpoint.trim().is_empty() {
            anyhow::bail!("RECALL_DDB_ENDPOINT must be a non-empty URL");
        }
        let table = std::env::var("RECALL_DDB_SESSIONS_TABLE")
            .unwrap_or_else(|_| "recall_sessions".to_string());
        let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());

        // Same fail-fast creds check as consumer — otherwise the SDK
        // retries credentials discovery for ~60s which is a painful
        // misconfig diagnostic.
        for key in ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"] {
            if std::env::var(key).is_err() {
                anyhow::bail!("{key} must be set (dummy values are fine for local DynamoDB-Local)");
            }
        }

        let shared = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(region))
            .load()
            .await;
        let cfg = aws_sdk_dynamodb::config::Builder::from(&shared)
            .endpoint_url(&endpoint)
            .build();
        let client = aws_sdk_dynamodb::Client::from_conf(cfg);

        // Timeout config lives on the operation not the client in the SDK
        // 1.x line; we let each call use the default of ~30s. A narrower
        // per-call budget would need `.timeout_config(...)` plumbing, not
        // warranted for the Phase-1 compose-local deployment.
        let _ = DEFAULT_TIMEOUT; // documented intent; timeout tuning lands later.

        Ok(Self::new(client, table))
    }
}

#[async_trait]
impl DdbSessionsClient for HttpDdbClient {
    async fn query_sessions_by_commits(
        &self,
        commits: &[String],
        repo: &str,
    ) -> Result<Vec<SessionMatch>, DdbError> {
        // Step 1 — one GSI Query per requested commit. Accumulates into a
        // `session_id -> HashSet<commit_sha>` map so we both dedupe
        // duplicate session hits and collect the `matched_commits` list
        // for scoring.
        let mut matches_by_session: HashMap<String, GsiSessionEntry> = HashMap::new();
        for commit in commits {
            let out = self
                .client
                .query()
                .table_name(&self.table)
                .index_name(COMMIT_TO_SESSIONS_INDEX)
                .key_condition_expression("#c = :c")
                .expression_attribute_names("#c", "commit_sha")
                .expression_attribute_values(":c", AttributeValue::S(commit.clone()))
                .send()
                .await
                .map_err(|e| DdbError::Query {
                    index: COMMIT_TO_SESSIONS_INDEX.to_string(),
                    commit_sha: commit.clone(),
                    source: anyhow::Error::new(e),
                })?;

            for item in out.items() {
                let Some(session_id) = get_s(item, "session_id") else {
                    continue;
                };
                // Repo is projected onto the GSI — filter in-memory
                // rather than pushing a FilterExpression down. With a
                // bounded commit fan-in (PLAN caps `commit_shas` count)
                // the item-count stays small.
                let item_repo = get_s(item, "repo").unwrap_or_default();
                if item_repo != repo {
                    continue;
                }
                let entry = matches_by_session
                    .entry(session_id.to_string())
                    .or_insert_with(|| GsiSessionEntry {
                        repo: item_repo.to_string(),
                        matched_commits: Vec::new(),
                    });
                // Avoid double-pushing if the same (session, commit) pair
                // comes back twice (defensive; shouldn't happen given the
                // GSI keys, but cheap).
                if !entry.matched_commits.iter().any(|c| c == commit) {
                    entry.matched_commits.push(commit.clone());
                }
            }
        }

        if matches_by_session.is_empty() {
            return Ok(Vec::new());
        }

        // Step 2 — enrich via a single BatchGetItem on the base table.
        // PK = session_id, SK = commit_sha. Use the first matched commit
        // as the SK (every fan-out row for a session carries identical
        // `repo / s3_prefix / tags / started_at`).
        let keys: Vec<HashMap<String, AttributeValue>> = matches_by_session
            .iter()
            .filter_map(|(sid, entry)| {
                let sk = entry.matched_commits.first()?.clone();
                let mut m = HashMap::new();
                m.insert("session_id".to_string(), AttributeValue::S(sid.clone()));
                m.insert("commit_sha".to_string(), AttributeValue::S(sk));
                Some(m)
            })
            .collect();

        let keys_and_attrs = KeysAndAttributes::builder()
            .set_keys(Some(keys))
            .build()
            .map_err(|e| DdbError::BatchGet {
                table: self.table.clone(),
                source: anyhow::Error::new(e),
            })?;

        let mut req_items = HashMap::new();
        req_items.insert(self.table.clone(), keys_and_attrs);

        let resp = self
            .client
            .batch_get_item()
            .set_request_items(Some(req_items))
            .send()
            .await
            .map_err(|e| DdbError::BatchGet {
                table: self.table.clone(),
                source: anyhow::Error::new(e),
            })?;

        let base_rows: BTreeMap<String, HashMap<String, AttributeValue>> = resp
            .responses()
            .and_then(|r| r.get(&self.table))
            .map(|items| {
                items
                    .iter()
                    .filter_map(|row| {
                        let sid = get_s(row, "session_id")?.to_string();
                        Some((sid, row.clone()))
                    })
                    .collect()
            })
            .unwrap_or_default();

        // Step 3 — weave GSI matches with base-table enrichment into the
        // public `SessionMatch` shape. Missing base-table row → degrade
        // gracefully (emit a match with no s3_prefix / empty tags); the
        // ContextResult is still useful for downstream ranking.
        let mut out = Vec::with_capacity(matches_by_session.len());
        for (sid, entry) in matches_by_session {
            let started_at = base_rows
                .get(&sid)
                .and_then(|r| get_s(r, "started_at"))
                .unwrap_or("")
                .to_string();
            let s3_prefix = base_rows
                .get(&sid)
                .and_then(|r| get_s(r, "s3_prefix"))
                .map(str::to_string);
            let tags = base_rows
                .get(&sid)
                .map(get_string_list_tags)
                .unwrap_or_default();
            out.push(SessionMatch {
                session_id: sid,
                repo: entry.repo,
                matched_commits: entry.matched_commits,
                started_at,
                s3_prefix,
                tags,
            });
        }
        Ok(out)
    }

    async fn get_session_by_id(&self, session_id: &str) -> Result<Option<SessionDetail>, DdbError> {
        // The base table has composite PK `(session_id, commit_sha)` with one
        // row per linked commit. We `Query` the base table for the PK and
        // collapse the fan-out rows into a single detail struct. Every
        // fan-out row carries identical `repo / s3_prefix / started_at /
        // finished_at / tags` (denormalized in the consumer), so we read
        // those from the first row and union `commit_sha` across rows.
        let out = self
            .client
            .query()
            .table_name(&self.table)
            .key_condition_expression("#sid = :sid")
            .expression_attribute_names("#sid", "session_id")
            .expression_attribute_values(":sid", AttributeValue::S(session_id.to_string()))
            .send()
            .await
            .map_err(|e| DdbError::BatchGet {
                table: self.table.clone(),
                source: anyhow::Error::new(e),
            })?;

        // Filter out the `__CHECKPOINT__` sentinel row if it ever appears
        // with a session_id PK (it doesn't under the current schema, but
        // defensively skip anything without repo / s3_prefix).
        let items: Vec<&HashMap<String, AttributeValue>> = out
            .items()
            .iter()
            .filter(|item| get_s(item, "repo").is_some())
            .collect();

        if items.is_empty() {
            return Ok(None);
        }

        let first = items[0];
        let repo = get_s(first, "repo").unwrap_or("").to_string();
        let started_at = get_s(first, "started_at").unwrap_or("").to_string();
        let finished_at = get_s(first, "finished_at").map(str::to_string);
        let s3_prefix = get_s(first, "s3_prefix").map(str::to_string);
        let tags = get_string_list_tags(first);

        // Union commit_shas across fan-out rows, preserving first-seen
        // order and dropping the COMMIT_SHA_NONE sentinel the consumer
        // writes for sessions with no commits.
        let mut commit_shas: Vec<String> = Vec::new();
        for item in &items {
            if let Some(sha) = get_s(item, "commit_sha") {
                if sha.is_empty() || sha.starts_with("__") {
                    continue;
                }
                if !commit_shas.iter().any(|c| c == sha) {
                    commit_shas.push(sha.to_string());
                }
            }
        }

        Ok(Some(SessionDetail {
            session_id: session_id.to_string(),
            repo,
            commit_shas,
            started_at,
            finished_at,
            s3_prefix,
            tags,
        }))
    }

    async fn get_issue_by_repo_and_number(
        &self,
        _repo: &str,
        _issue_number: u64,
    ) -> Result<Option<IssueDetail>, DdbError> {
        // Issues ingestion + DDB write is a future milestone (see
        // crate::issues_endpoint docs). Production resolves to `None`
        // rather than hitting a table that doesn't exist — that yields
        // a 404 at the endpoint, which is the correct "not found yet"
        // behavior until the issues write-path lands.
        Ok(None)
    }
}

#[derive(Debug, Default)]
struct GsiSessionEntry {
    repo: String,
    matched_commits: Vec<String>,
}

/// Read a string attribute out of a DDB item, returning `None` if absent
/// or non-string.
fn get_s<'a>(item: &'a HashMap<String, AttributeValue>, key: &str) -> Option<&'a str> {
    item.get(key)
        .and_then(|v| v.as_s().ok())
        .map(String::as_str)
}

/// Read the `tags` attribute as a list of strings. The consumer writes
/// `tags` as `AttributeValue::L(Vec<AttributeValue::S(...)>)` (see
/// `consumer/src/writer.rs::build_session_commit_item`), so we decode in
/// the same shape. Missing / wrong-type attribute yields an empty vec.
fn get_string_list_tags(item: &HashMap<String, AttributeValue>) -> Vec<String> {
    let Some(av) = item.get("tags") else {
        return Vec::new();
    };
    let Ok(list) = av.as_l() else {
        return Vec::new();
    };
    list.iter().filter_map(|v| v.as_s().ok().cloned()).collect()
}

// ---------------- Mock ----------------

/// Recorded call against [`MockDdbSessionsClient`]. Tests assert on
/// `commits` / `repo` to lock in per-commit fan-out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MockDdbCall {
    pub commits: Vec<String>,
    pub repo: String,
}

/// In-memory client for tests. Seeded with a canned list of
/// [`SessionMatch`] rows; every `query_sessions_by_commits` call returns
/// the subset whose `repo` matches and whose `matched_commits` intersect
/// the requested commit set. Supports a configurable failure mode.
#[derive(Clone, Debug, Default)]
pub struct MockDdbSessionsClient {
    inner: Arc<Mutex<MockInner>>,
}

#[derive(Debug, Default)]
struct MockInner {
    calls: Vec<MockDdbCall>,
    seeded: Vec<SessionMatch>,
    seeded_details: Vec<SessionDetail>,
    seeded_issues: Vec<IssueDetail>,
    fail: Option<String>,
}

impl MockDdbSessionsClient {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Seed the mock with sessions. The mock filters these by repo and
    /// by commit-intersection on each `query_sessions_by_commits` call,
    /// so one seeding covers many call shapes.
    #[must_use]
    pub fn with_sessions(self, sessions: Vec<SessionMatch>) -> Self {
        self.inner.lock().expect("mock lock").seeded = sessions;
        self
    }

    /// Seed the mock with [`SessionDetail`] rows for the
    /// `GET /v1/sessions/{id}` endpoint. Each detail is looked up by
    /// `session_id` on [`DdbSessionsClient::get_session_by_id`].
    #[must_use]
    pub fn with_session_details(self, details: Vec<SessionDetail>) -> Self {
        self.inner.lock().expect("mock lock").seeded_details = details;
        self
    }

    /// Seed the mock with [`IssueDetail`] rows for the
    /// `GET /v1/issues/{repo}/{number}` endpoint. Each issue is looked
    /// up by `(repo, issue_number)`.
    #[must_use]
    pub fn with_issues(self, issues: Vec<IssueDetail>) -> Self {
        self.inner.lock().expect("mock lock").seeded_issues = issues;
        self
    }

    /// Configure the mock so every subsequent call fails with `msg`.
    #[must_use]
    pub fn fail(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").fail = Some(msg.into());
        self
    }

    #[must_use]
    pub fn calls(&self) -> Vec<MockDdbCall> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl DdbSessionsClient for MockDdbSessionsClient {
    async fn query_sessions_by_commits(
        &self,
        commits: &[String],
        repo: &str,
    ) -> Result<Vec<SessionMatch>, DdbError> {
        let mut inner = self.inner.lock().expect("mock lock");
        inner.calls.push(MockDdbCall {
            commits: commits.to_vec(),
            repo: repo.to_string(),
        });
        if let Some(msg) = &inner.fail {
            return Err(DdbError::Query {
                index: COMMIT_TO_SESSIONS_INDEX.to_string(),
                commit_sha: commits.first().cloned().unwrap_or_default(),
                source: anyhow::anyhow!("{msg}"),
            });
        }
        let requested: HashSet<&str> = commits.iter().map(String::as_str).collect();
        let out: Vec<SessionMatch> = inner
            .seeded
            .iter()
            .filter(|s| s.repo == repo)
            .filter_map(|s| {
                let matched: Vec<String> = s
                    .matched_commits
                    .iter()
                    .filter(|c| requested.contains(c.as_str()))
                    .cloned()
                    .collect();
                if matched.is_empty() {
                    return None;
                }
                Some(SessionMatch {
                    session_id: s.session_id.clone(),
                    repo: s.repo.clone(),
                    matched_commits: matched,
                    started_at: s.started_at.clone(),
                    s3_prefix: s.s3_prefix.clone(),
                    tags: s.tags.clone(),
                })
            })
            .collect();
        Ok(out)
    }

    async fn get_session_by_id(&self, session_id: &str) -> Result<Option<SessionDetail>, DdbError> {
        let inner = self.inner.lock().expect("mock lock");
        if let Some(msg) = &inner.fail {
            return Err(DdbError::BatchGet {
                table: "recall_sessions".to_string(),
                source: anyhow::anyhow!("{msg}"),
            });
        }
        Ok(inner
            .seeded_details
            .iter()
            .find(|d| d.session_id == session_id)
            .cloned())
    }

    async fn get_issue_by_repo_and_number(
        &self,
        repo: &str,
        issue_number: u64,
    ) -> Result<Option<IssueDetail>, DdbError> {
        let inner = self.inner.lock().expect("mock lock");
        if let Some(msg) = &inner.fail {
            return Err(DdbError::BatchGet {
                table: "recall_issues".to_string(),
                source: anyhow::anyhow!("{msg}"),
            });
        }
        Ok(inner
            .seeded_issues
            .iter()
            .find(|i| i.repo == repo && i.issue_number == issue_number)
            .cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sm(session_id: &str, commits: &[&str]) -> SessionMatch {
        SessionMatch {
            session_id: session_id.into(),
            repo: "rodesai/pachyderm".into(),
            matched_commits: commits.iter().map(|c| (*c).to_string()).collect(),
            started_at: "2026-04-19T00:00:00Z".into(),
            s3_prefix: Some(format!("session/rodesai/pachyderm/{session_id}/")),
            tags: vec!["worker-1".into()],
        }
    }

    #[tokio::test]
    async fn should_record_calls_on_mock() {
        // given
        let client = MockDdbSessionsClient::new();

        // when
        let _ = client
            .query_sessions_by_commits(&["abc".into()], "rodesai/pachyderm")
            .await;

        // then
        let calls = client.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].commits, vec!["abc".to_string()]);
        assert_eq!(calls[0].repo, "rodesai/pachyderm");
    }

    #[tokio::test]
    async fn should_return_intersecting_matches_from_seeded_mock() {
        // given
        let client = MockDdbSessionsClient::new().with_sessions(vec![
            sm("01JS_SESSION_A", &["sha-aaa", "sha-bbb"]),
            sm("01JS_SESSION_B", &["sha-ccc"]),
        ]);

        // when — request one commit, expect only session A (has sha-aaa).
        let out = client
            .query_sessions_by_commits(&["sha-aaa".into()], "rodesai/pachyderm")
            .await
            .expect("ok");

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].session_id, "01JS_SESSION_A");
        assert_eq!(out[0].matched_commits, vec!["sha-aaa".to_string()]);
    }

    #[tokio::test]
    async fn should_filter_by_repo_on_mock() {
        // given — two sessions in different repos on the same commit.
        let other = SessionMatch {
            repo: "acme/widgets".into(),
            ..sm("01JS_OTHER", &["sha-aaa"])
        };
        let client = MockDdbSessionsClient::new()
            .with_sessions(vec![sm("01JS_SESSION_A", &["sha-aaa"]), other]);

        // when
        let out = client
            .query_sessions_by_commits(&["sha-aaa".into()], "rodesai/pachyderm")
            .await
            .expect("ok");

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].session_id, "01JS_SESSION_A");
    }

    #[tokio::test]
    async fn should_return_error_when_mock_configured_to_fail() {
        // given
        let client = MockDdbSessionsClient::new().fail("boom");

        // when
        let err = client
            .query_sessions_by_commits(&["sha-aaa".into()], "rodesai/pachyderm")
            .await
            .expect_err("fails");

        // then
        assert!(matches!(err, DdbError::Query { .. }));
        // call still recorded
        assert_eq!(client.calls().len(), 1);
    }

    #[test]
    fn should_decode_tags_list_attribute() {
        // given — a DDB item with tags=["a","b"].
        let mut item = HashMap::new();
        item.insert(
            "tags".to_string(),
            AttributeValue::L(vec![
                AttributeValue::S("a".into()),
                AttributeValue::S("b".into()),
            ]),
        );

        // when
        let tags = get_string_list_tags(&item);

        // then
        assert_eq!(tags, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn should_return_empty_tags_when_attribute_missing() {
        // given
        let item: HashMap<String, AttributeValue> = HashMap::new();

        // when/then
        assert!(get_string_list_tags(&item).is_empty());
    }

    #[test]
    fn should_pass_through_session_id_when_get_s_hits() {
        // given
        let mut item = HashMap::new();
        item.insert("session_id".to_string(), AttributeValue::S("01JSX".into()));

        // when/then
        assert_eq!(get_s(&item, "session_id"), Some("01JSX"));
        assert_eq!(get_s(&item, "missing"), None);
    }
}
