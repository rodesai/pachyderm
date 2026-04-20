# Log

## 2026-04-20T00:00:00Z

Tick-018 reviewer. Inspecting `recall/cli-query` @ ff939a8 (M3-6, worker-1). Main tip 8b8a26c. Branch has 3 commits: 57eb21b (implementation), 49196c6 + ff939a8 (session metadata commit-SHA linkage).

## 2026-04-20T00:01:00Z

Diff-stat: +1312/-25 across 12 files. The M3-6 deliverables — cli/src/commands/query.rs (+724), cli/tests/integration.rs (+530), cli/src/cli.rs/lib.rs wiring, and the .agent-sessions/ artifact dir — all look on-scope and match the brief.

## 2026-04-20T00:02:00Z

Found scope drift: the branch also touches `query-service/src/main.rs` and `query-service/tests/api.rs` with purely stylistic edits that **collapse** correctly-rustfmt-formatted multiline calls into single long lines. These are un-rustfmt-able and make `cargo fmt --all -- --check` FAIL. Main is fmt-clean at the same rustfmt version (1.8.0-stable, toolchain 1.94.0). These are out-of-scope edits the worker's log and summary never mention.

## 2026-04-20T00:03:00Z

Gates in /tmp/review-m3-6/wt (git worktree add --detach, separate from the worker's locked worktree):
- `cargo fmt --all -- --check`: **FAIL** (4 chunks: query-service/src/main.rs:5 + query-service/tests/api.rs:1266, 1295, 1396). All 4 chunks are reverts-to-main.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean after full build.
- `cargo test --workspace`: 382 passed / 1 ignored / 0 failed. Matches the worker's claim of 382 (+17).

## 2026-04-20T00:04:00Z

M3-6 code checks (all confirmed):
- Local ContextRequest/ContextResponse/ContextResult match query-service/src/types.rs field-for-field; all 5 request fields (prompt, commit_shas, repo, k, include_issues) and all 8 result fields (source_type, source_id, score, reason, commits, summary_excerpt, s3_url, started_at) line up.
- Wiremock tests decode against the CLI-local types only. Mock response bodies are hand-rolled `serde_json::json!(...)`; captured request bodies parse to `serde_json::Value`. No import of `query_service::types` anywhere in cli/tests. So a silent wire drift where query-service adds a required field would NOT surface until the compose smoke (M1-7 / M2-6). Acceptable given the layering but worth naming.
- `--auth-secret` has `env = ENV_AUTH_SECRET`, `hide = true`, `hide_env_values = true` (query.rs:110-115).
- `--k` clamps to 1..=100 at parse-time (query.rs:339-347), matches query_service::types::ContextRequest::validate (types.rs:82).
- SHA regex reuses the schema pattern 7..=40 lowercase hex (query.rs:352-368).
- `--repo` derives via `git::origin_repo_slug()` when omitted (query.rs:308-319).
- Pretty-print format matches the brief's block spec (query.rs:422-475).
- 401 response → Err with RECALL_QUERY_AUTH_SECRET hint (query.rs:248-258); 5xx → Err with "possibly transient; retry" hint (query.rs:267-273). Both covered by wiremock integration tests.

## 2026-04-20T00:05:00Z

The `#[ignore]`d cwd-race test (`should_derive_repo_from_origin_when_flag_omitted`, query.rs:567) is a judgment call. `origin_repo_slug` reads process-global cwd; exposing an `origin_repo_slug_in(path)` seam would cost ~20 lines of plumbing + a trait-less refactor, is scope-creep relative to M3-6's brief, and the parsing half of the logic is already covered by `git::tests::parse_origin_slug`. The 9 wiremock tests all pass `--repo <slug>` explicitly, so the derive path never runs in integration anyway. Seam can land in a follow-up; acceptable here.

## 2026-04-20T00:06:00Z

Verdict: **approve-with-note**. The M3-6 implementation itself is solid. The out-of-scope fmt breakage in query-service/ is 4 chunks of pure reverts-to-main and drops cleanly from the squash merge, matching the approve-with-note precedent in decisions.md (ULID typos + shared-type casing drift). Round-tripping the worker for a cargo-fmt revert would cost a full tick for a mechanical one-command cleanup. Note: Orchestrator must run `git checkout main -- query-service/src/main.rs query-service/tests/api.rs` (or `cargo fmt --all`) before squash-merging.

## 2026-04-20T00:07:00Z

Worktree /tmp/review-m3-6/wt removed. Main left clean. State file updates: review-queue.md rewritten to "Approved (ready to merge)" with the cleanup note. No new decisions.md entry — the approve-with-note pattern for mechanical out-of-scope cleanup is already covered by the ULID-typo precedent; re-citing it here would be redundant. Committing artifact.
