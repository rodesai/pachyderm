# Log — Worker-3 / M1-7 (2026-04-19)

- 09:45Z  Loaded EXECUTION.md + PLAN.md §5.3. Read compose/docker-compose.yml, .github/workflows/ci.yml, cli/src/commands/push.rs, ingestion-service/src/sessions.rs, consumer/src/{main,runner,writer}.rs, crates/recall-schema/src/{lib,session}.rs.
- 09:50Z  Created worktree at /home/ubuntu/pachyderm-m17 on branch `recall/compose-integration-test` from main @ 17ae922.
- 09:55Z  Scaffolded `compose-smoke/` crate (binary-only). Deps: aws-sdk-{s3,dynamodb}, aws-config, anyhow, tokio, reqwest, recall-schema (path), serde_json, tracing. Added to workspace members.
- 10:00Z  Wrote `compose-smoke/src/main.rs` with seven-step round-trip: wait_for_healthz (ingestion + vector — vector tolerated), write_fake_session_files, init_throwaway_git_repo, run_recall_push (shells `cargo run --bin recall -- push --manifest-path ...`), poll_ddb_for_session (scan loop), count_s3_objects.
- 10:15Z  Added six unit tests: should_retry_healthz_up_to_timeout (hits TEST-NET-2 198.51.100.1 for transport-failure branch), should_parse_recall_push_stdout_for_session_id, should_parse_recall_push_stdout_when_cargo_chatter_precedes_json, should_reject_mismatched_session_id_in_push_stdout, should_assert_ddb_row_exists_by_session_id, should_error_attr_s_when_key_missing.
- 10:25Z  Extended `.github/workflows/ci.yml` compose-smoke job: job-level env block; actions-rust-lang/setup-rust-toolchain; pre-build all four bins; two `nohup cargo run ... &` steps for ingestion-service + recall-consumer with PID-file capture; run compose-smoke; upload-artifact on failure; dump logs on failure; teardown via two `if: always()` steps (kill PIDs + compose down -v).
- 10:35Z  Wrote `compose/smoke.sh` mirroring the CI job with a trap-based cleanup + `set -euo pipefail`.
- 10:40Z  `cargo build -p compose-smoke` — green (after removing unused SESSION_ID_HEADER const — push.rs already owns the header name).
- 10:45Z  `cargo clippy -p compose-smoke --all-targets -- -D warnings` — red at first: 15 doc_markdown hits (session_id / commit_sha / s3_prefix need backticks per workspace pedantic lints), one map_unwrap_or on CARGO_TARGET_DIR, one single_char_pattern on `ends_with("/")`. Fixed all.
- 10:50Z  `cargo clippy --workspace --all-targets -- -D warnings` — green across the whole workspace.
- 10:55Z  `cargo fmt` — rustfmt reflowed two long-line format!()s. `cargo fmt -- --check` clean after.
- 11:00Z  `cargo test --workspace` — 283 passed, 0 failed. Baseline was 277; delta +6 matches the compose-smoke unit tests.
- 11:05Z  `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"` — OK. Introspected job shape: 2 jobs (rust, compose-smoke), 15 steps in compose-smoke, 14 env keys.
- 11:10Z  Session artifact at .agent-sessions/01JSJ7W3TKXS5RKNPMQRT7WVB7/ with four v1 files.

Notes on choices:
- Opted for `nohup cargo run --quiet --bin X > log 2>&1 &` + PID-file over `systemd-run`/`start-stop-daemon` because GH Actions runners don't have either set up.
- Background processes run via `cargo run` (not the prebuilt binary path) so cargo handles locating target/debug on its own.
- `recall push` resolves its session dir through `git rev-parse`; we init a throwaway git repo under the temp dir so the outer workspace repo isn't polluted and `--dir .` resolves cleanly.
- DDB `Scan` (not `Query`) because we don't know the fan-out `commit_sha` SK up-front — the test table is empty at job start so O(table) is fine.
- opendata-vector healthz is a warning, not a fail, because the upstream placeholder image isn't published yet (matches existing M1-1a tolerance).

Did NOT:
- Touch any other crate's src/.
- Containerize Rust services (M1-8 scope).
- Push or open a PR.
