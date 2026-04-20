# Review queue

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/cli-query` @ `ff939a8` (M3-6 `recall query` CLI, worker-1). **APPROVED-WITH-NOTE** by reviewer tick-018. 382 tests (+17), clippy clean, all M3-6 checks pass (local types match query-service field-for-field; `--auth-secret` hidden; `--k` 1..=100; SHA regex reuse; `--repo` derive; 401/5xx error hints). The `#[ignore]`d cwd-race test for `origin_repo_slug` is accepted as a follow-up seam. Wiremock integration tests decode against CLI-local types only (not cross-checked against `query_service::types`) — acceptable given layering but silent wire drift would surface at compose-smoke time rather than CLI test time.

  **Pre-merge cleanup required by Orchestrator:** the branch contains out-of-scope edits in `query-service/src/main.rs` and `query-service/tests/api.rs` that collapse rustfmt-formatted multiline calls into single long lines, breaking `cargo fmt --all -- --check` (4 chunks total; main is fmt-clean at rustfmt 1.8.0-stable / toolchain 1.94.0). Before squash-merging, run one of:
  - `git checkout main -- query-service/src/main.rs query-service/tests/api.rs` (preferred; the chunks are pure reverts-to-main and unrelated to M3-6), or
  - `cargo fmt --all` after merge and amend the merge commit.

  Precedent for approve-with-note + pre-merge Orchestrator cleanup: `state/decisions.md` 2026-04-19 (ULID typos, shared-type casing drift).

## Needs changes

(none)
