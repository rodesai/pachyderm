# Summary

Reviewer tick-018. Reviewed `recall/cli-query` @ ff939a8 (M3-6 `recall query` CLI, worker-1).

**Verdict: approve-with-note.**

The M3-6 deliverable itself is clean:
- Local wire-compatible redefinitions of ContextRequest/ContextResponse/ContextResult match query-service types field-for-field.
- `--auth-secret` hidden from help + hides env values, `--k` clamped to 1..=100 at parse-time (matches server validate), SHA regex reuses schema's `^[0-9a-f]{7,40}$`, `--repo` auto-derived from origin, pretty-print matches brief spec, 401 carries RECALL_QUERY_AUTH_SECRET hint, 5xx carries retry hint.
- 9 wiremock integration tests + 8 unit tests. Wiremock tests decode against CLI-local types only (no cross-check against `query_service::types`); this is acceptable given the layering choice but means silent wire drift would surface at compose-smoke time rather than in CLI tests.
- One `#[ignore]`d cwd-race test for `origin_repo_slug` — accepted as a follow-up seam rather than scope-creep here; the parser half already has unit coverage and the 9 integration tests bypass the derive path by passing `--repo` explicitly.
- `cargo clippy --workspace -- -D warnings` clean. `cargo test --workspace`: 382 passed / 1 ignored / 0 failed (+17 vs baseline, matches worker's claim).

**Note for Orchestrator at merge time:** the branch contains out-of-scope edits to `query-service/src/main.rs` and `query-service/tests/api.rs` that collapse rustfmt-formatted multiline calls into single long lines, breaking `cargo fmt --all -- --check` (4 chunks total). Main is fmt-clean at the same rustfmt version. Before squash-merging, either drop those query-service/ chunks (`git checkout main -- query-service/src/main.rs query-service/tests/api.rs`) or run `cargo fmt --all` post-merge. This matches the approve-with-note pattern already established in decisions.md for mechanical one-shot Orchestrator cleanup.

No new decisions.md entry — the approve-with-note pattern is already precedent, and "CLI redefines service types locally to preserve layering" is documented as a code comment in query.rs:20-25 and in the worker's summary; codifying it would be redundant given it follows directly from the one-directional CLI→services dependency DAG already understood.

Worktree /tmp/review-m3-6/wt removed. Main left clean.
