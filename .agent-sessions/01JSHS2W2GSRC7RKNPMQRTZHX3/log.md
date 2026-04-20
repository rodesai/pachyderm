# Log

## 2026-04-20T07:57:28Z

M2-4 kickoff: read PLAN §3.5 + §3.8 (b). Chose Option C single-table fan-out: PK=session_id, SK=commit_sha; GSI commit_to_sessions PK=commit_sha, SK=started_at. __NONE__ sentinel for empty commit_shas. Plan: add ddb_schema.rs (ensure_tables), switch writer's DDB path to TransactWriteItems fan-out, extend tests.

## 2026-04-20T08:14:34Z

Implemented: ddb_schema.rs with ensure_tables (CreateTable + ResourceInUseException fallback + DescribeTable verify), SessionsTableSchema fixture, COMMIT_SHA_NONE='__NONE__' sentinel. Writer: fan-out via build_fan_out_items + TransactWriteItems, new WriteError::TooManyCommits variant capping at 100. MockWriter records ddb_transact_items as a transacted group. Writer::from_env now calls ensure_tables. docker-compose.yml: added comment explaining no init container needed.

## 2026-04-20T08:14:44Z

Verified: cargo fmt clean, cargo clippy --workspace --all-targets -- -D warnings clean, cargo test --workspace 242 passed (baseline 234 + 8 new: 3 ddb_schema unit + 5 writer fan-out tests). TransactWriteItems pattern was clean — aws-sdk-dynamodb 1.107 has a straightforward Put::builder()/TransactWriteItem::builder() pair. One upstream surprise: Put::build() returns Result<Put, BuildError> (fallible), so had to thread it through a small helper.
