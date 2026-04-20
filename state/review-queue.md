# Review queue

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/claude-md-query-kickoff` @ `61f776f` (M5-2 CLAUDE.md `recall query` kickoff, worker-1). **APPROVED** reviewer tick-019. Doc-only; 382 workspace tests green (no code change); `cargo fmt` / `cargo clippy --workspace --all-targets -- -D warnings` clean in `/tmp/review-m5-2`. Every flag documented in the new subsection matches an actual flag in `cli/src/commands/query.rs` (`--repo`, `--k`, `--include-issues`, `--endpoint` with env `RECALL_QUERY_URL`, `--auth-secret` with env `RECALL_QUERY_AUTH_SECRET`, `--timeout-secs`, `--json`). Tone matches the rest of CLAUDE.md. Replaces the M5-1 placeholder "Context fetching — To land in M5-2 once `recall query` ships" with the real content. No speculative flags. Safe to merge in any order relative to M5-3.

- branch `recall/compose-smoke-e2e` @ `1efa1ec` (M5-3 end-to-end dogfood smoke, worker-2). **APPROVED** reviewer tick-019. 392 workspace tests (+10); `cargo fmt` / `cargo clippy --workspace --all-targets -- -D warnings` clean. Extends `compose-smoke` binary with the full pipeline per PLAN §6 exit criteria: wait-for-Consumer-drain → vector-upsert poll → `recall query --json` subprocess + `source_id` match + non-empty excerpt + bounded score → `recall query --commits` subprocess + commit-branch hit assertion. CI `ci.yml` adds the `vector_preflight` step to detect opendata-vector image availability (upstream still unpublished today per worker's direct registry probe — CI short-circuits the vector-assertion half via `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` env); when the image ships, the gate flips from tolerated to required. Query-service now starts as a nohup background process alongside ingestion-service + consumer; teardown kills all three PIDs (SIGTERM→SIGKILL). `compose/smoke.sh` mirrors CI step-for-step. The M5-3a `repo` attribute bug worker-2 surfaced is correctly scoped OUT of M5-3 (the smoke's step-7 direct vector poll filters on source_type + matches document_id client-side so it's independent of the query-service filter bug; M5-3a will fix the semantic branch once opendata-vector is live).

## Needs changes

(none)

## Phase 2 handoff notes (for the next Orchestrator tick)

When wave-21 merges + M5-3a resolves, EXECUTION.md §7 requires the Orchestrator to open the Phase 2 handoff PR. The author of that PR should flag:
1. **opendata-vector image publish status** — still unpublished at Phase 1 exit. Phase 2 should confirm or vendor alongside ECR-backed Fargate.
2. **reqwest / toolchain drift window** — we hold rustc 1.94 + reqwest 0.12; Phase 2's longer lifecycle needs a plan for when upstream bumps.
3. **CLI↔service layering rule** — types redefined locally in `cli/`; Phase 2's deploy workflow will need to re-verify the contract if the services ever break compat.
4. **S3 trait split** — `S3ExcerptClient` vs `S3RawClient` in query-service; future Phase 2 work (e.g., the Voyage embedder) may surface a third narrow client trait under the same "S3 read paths separate when contracts differ" decision.
