# Summary — Reviewer tick 004

**Role:** Reviewer. Wave-4 queue drained.

## Verdicts

- **M0-4 `recall log`** (branch `recall/cli-log` @ `0f1a1e1`, worker-1):
  **APPROVE.** fmt/clippy clean, 65 workspace tests pass (+9 new: 4 unit,
  5 integration). Clean cli-only scope. Uses `tracing::info!` for the
  "log appended" audit trail; the single `println!` is the session-dir
  stdout contract (mirrors M0-3 init). ULID 01JS8V1WR1CGGRPNMQRSXY2VF0
  is 26 chars, no I/L/O/U; metadata.json validates.

- **M3-1 query-service skeleton** (branch `recall/query-service-skeleton`
  @ `eabfd63`, worker-2): **APPROVE.** fmt/clippy clean, 10 new tests
  pass. AuthState Debug-redacted (proactively fixes M1-2's non-blocking
  nit). Port 8081 disjoint from ingestion 8080. Types use snake_case
  serde per the 2026-04-19 recall-common decision. Contract matches
  PLAN section 3.6. ULID 01JS8V2WR2QRYRV3MBPNKNXY4F validates.

- **M4-1 issue-poller** (branch `recall/issue-poller` @ `d19418a`,
  worker-3): **APPROVE-WITH-NOTE.** fmt/clippy clean, 71 workspace
  tests pass (+16 new, all wiremock-backed). Zero real GitHub traffic
  (`api.github.com` grep finds only the production default URL in
  `client.rs:43`; tests aim `GithubClient::with_base` at
  `Url::parse(server.uri())`). `wiremock = "=0.6.2"` is dev-dep only.
  rustls-tls only, no native-tls. Tokens never logged (tracing::debug
  uses `%url` / Display; no Debug printing of GithubClient anywhere).
  ULID 01JS8V3WR3KPN4TKQMPR5BVWXY validates.

  **Note, non-blocking:** `GithubClient` in `client.rs:30` derives
  `Debug` while holding `token: String`. No call site Debug-prints it
  today, so nothing leaks, but a future `tracing::debug!(?client, ...)`
  or panic-on-struct would spill the token. Exact same class of nit
  M1-2 had (that M3-1 fixed proactively). Worth a 3-line manual Debug
  impl as a post-merge follow-up task, scoped to worker-3.

## reqwest 0.11 pin verdict: JUSTIFIED.

Independently reproduced worker-3's claim by scaffolding
/tmp/reqwest-12-test with a rust-toolchain.toml pinned at 1.82.0
and reqwest 0.12. cargo build fails on indexmap 2.14.0 then on
wiremock 0.6.5 then on a cascade of "rustc 1.82.0 is not supported":
async-compression (1.83), compression-codecs (1.83), hyper-rustls 0.27.9
(1.85), and the full icu_* chain (1.86). 10+ --precise pins across
TLS and locale trees to unblock 0.12 on rustc 1.82 — not a one-liner.
Worker-3's choice of reqwest 0.11 is correct until the toolchain lifts.

The branch's lockfile pins (indexmap 2.7.0, async-compression 0.4.18,
wiremock 0.6.2) are natural resolver outputs given the manifest, not
manually pinned in Cargo.toml (only the wiremock "=0.6.2" dev-dep is a
manifest pin). On a toolchain bump to 1.85+, cargo update unwinds them
mechanically — worker-3's characterization holds.

## Cross-wave merge impact

- M0-4 cli-log: no Cargo.toml/Cargo.lock edits. Merges trivially.
- M3-1 query-service: "query-service" insert + 20-line Cargo.lock bump.
- M4-1 issue-poller: "issue-poller" insert + 6-line workspace dep +
  717-line Cargo.lock bump.

M3-1 and M4-1 both insert a new member at the same textual position
(line 9 of root Cargo.toml) — textual conflict, mechanical to resolve
(keep both lines, preserve alphabetical order). Cargo.lock fight is
additive and Orchestrator-resolvable in a single cargo generate-lockfile
+ cargo check --workspace. Whoever lands last regenerates Cargo.lock;
don't hand-edit it.

## Session artifact validation

All four session metadata.json files validate via
recall_schema::validate_session_metadata_bytes (ran via scratch bin at
/tmp/validate-scratch built against Cargo.lock from main to dodge the
edition2024 frontier). Each session dir has the four required files.
All session_ids are 26-char Crockford with no I/L/O/U.

## decisions.md entry added

None. rustc-1.82 compat pinning is already captured (M0-2 playbook +
worker-3's own summary); nothing novel surfaced this tick.

## State written

- state/review-queue.md rewritten: 3 entries under Approved (ready to
  merge), M4-1 flagged with the follow-up note. No Needs changes.
- state/decisions.md: unchanged.
- state/roadmap.md: not touched (Orchestrator's file).
