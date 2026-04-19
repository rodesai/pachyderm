# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/cli-summarize` @ `692b347` (M0-5 `recall summarize --from-log` stub, owner: worker-1). **APPROVED** by Reviewer tick-005. fmt/clippy clean; `cargo test --workspace` = 100 passed, 0 failed. `extract_sections` heading regex correctly length-gates non-timestamp `##` headings (verified by `should_ignore_non_timestamp_markdown_headers_in_log`). Session artifact `01JSA1W1SMRZ5RKNPMQXY2VF0B` validates via `recall_schema::validate_session_metadata_bytes`.
- branch `recall/github-client-debug-redact` @ `4f78d92` (M4-1a GithubClient Debug redact, owner: worker-2). **APPROVED** by Reviewer tick-005. fmt/clippy clean; `cargo test --workspace` = 92 passed, 0 failed. `should_redact_token_from_debug_output` exercises both required assertions: sentinel `SECRET-TOKEN-THAT-MUST-NOT-APPEAR` does NOT appear in `{:?}` AND `<redacted>` DOES appear. Session artifact `01JSA2W2DBGK5RKNPMQRSXY3WG` validates.
- branch `recall/ingestion-issues-stub` @ `304a268` (M4-2a POST /v1/issues stub, owner: worker-3). **APPROVED** by Reviewer tick-005. fmt/clippy clean; `cargo test --workspace` = 107 passed, 0 failed. `ValidationError` has 6 variants (not 7 as the reviewer brief speculated) and all 6 are covered by tests — `InvalidUpdatedAt` shares the RFC-3339 parse path with `InvalidCreatedAt`, which has a direct assertion, so coverage is effective (no blocker). `dedupe_key` equality is byte-exact against `{repo}#{issue_number}@{updated_at}`, so `issue_number=0` and URL-unsafe chars in `updated_at` are both handled correctly (the latter bounded upstream by the RFC-3339 parse). No secrets logged. Session artifact `01JSA3W3XQEP5RKN4PMQNZ3XH2` validates. Cargo.lock: single `+ time` line under `ingestion-service` — disjoint from the other two branches.

## Needs changes

(none)
