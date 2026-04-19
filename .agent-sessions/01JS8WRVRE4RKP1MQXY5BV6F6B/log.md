# Log

## 2026-04-19T17:55:00Z — started tick 004

Read EXECUTION.md §5, state/decisions.md, state/review-queue.md, state/roadmap.md.
Three branches in queue: recall/cli-log, recall/query-service-skeleton,
recall/issue-poller. Each has a dedicated worktree under .claude/worktrees/.

## 2026-04-19T18:00:00Z — recall/cli-log

`git log`: 2 commits (7348113 impl + 0f1a1e1 session sha stamp). Diff stat:
+680 insertions across cli/src/{cli,commands/log,lib,session}.rs +
cli/tests/integration.rs + session artifact. cargo fmt: clean. cargo clippy
--workspace --all-targets -- -D warnings: clean. cargo test --workspace: 65
tests pass (5 new session.rs unit + 5 new cli/tests/integration.rs + ... +
core fresh delta is +9 over main: 4 unit + 5 integration as reported).
`println!` in commands/log.rs:96 is the session-dir stdout contract, not
logging — mirrors M0-3's init pattern. Appropriate.

## 2026-04-19T18:05:00Z — recall/query-service-skeleton

`git log`: 2 commits (52c16e4 impl + eabfd63 sha stamp). +685 lines across
query-service/{Cargo.toml, src/{main,lib,auth,routes,types}, tests/api}.rs
plus Cargo.toml single-line append and 20-line Cargo.lock bump (axum-test 16
+ small deps). cargo fmt: clean. cargo clippy: clean. cargo test: 10
new tests pass. AuthState has manual Debug redaction — fixes the M1-2 nit
proactively. Port 8081 disjoint from ingestion 8080. Types use snake_case
serde per 2026-04-19 recall-common decision. Contract matches PLAN §3.6.

## 2026-04-19T18:10:00Z — recall/issue-poller

`git log`: 2 commits (bb18e91 impl + d19418a sha stamp). Stat: +2323 /
-33 across issue-poller/{Cargo.toml, src/{lib,main,client,normalize,poll,
watermark}.rs, tests/poll_integration.rs} + root Cargo.toml (member +
reqwest 0.11 workspace dep) + Cargo.lock (+717 lines for reqwest 0.11 tree).
cargo fmt: clean. cargo clippy --workspace --all-targets -- -D warnings:
clean. cargo test --workspace: 71 tests pass (16 new).

Searched `api.github.com` in branch tree: only occurrence is the production
default URL in client.rs:43. Tests use `wiremock` + `Url::parse(server.uri())`
so zero real GitHub traffic. `wiremock = "=0.6.2"` is in
[dev-dependencies] only — confirmed via issue-poller/Cargo.toml inspection.

## 2026-04-19T18:15:00Z — reqwest 0.11 pin investigation

Set up a scratch crate at /tmp/reqwest-12-test with rust-toolchain.toml
pinned to 1.82.0 and `reqwest = "0.12"`. `cargo build` fails on
`indexmap 2.14.0 requires edition2024`. Pinned indexmap to 2.13.0:
next failure is wiremock 0.6.5 also requiring edition2024. Pinned wiremock
to 0.6.2: next cascade is `rustc 1.82.0 is not supported by the following
packages: async-compression 0.4.41 (1.83), compression-codecs 0.4.37
(1.83), hyper-rustls 0.27.9 (1.85), icu_collections 2.2.0 (1.86),
icu_locale_core (1.86), icu_normalizer (1.86), icu_normalizer_data x3
(1.86), icu_properties (1.86), icu_properties_data x3 (1.86), icu_provider
(1.86), zerovec (1.83)`. That's 10+ `--precise` pins cascading through the
TLS stack and icu_* time/locale chain. Worker-3's reqwest 0.11 pin is
correct — bumping to 0.12 on rustc 1.82 is a significant manifest
transplant, not a single `--precise`. Decision: pin is justified.

## 2026-04-19T18:18:00Z — Cargo.lock churn in issue-poller

Inspected branch Cargo.lock for indexmap / async-compression / wiremock
entries. indexmap@2.7.0, async-compression@0.4.18, wiremock@0.6.2 — all
natural resolver choices given the toolchain + reqwest 0.11. Only manifest
pin is `wiremock = "=0.6.2"` in issue-poller/Cargo.toml dev-deps (necessary
because future 0.6.x minor bumps already broke compat). On rustc bump to
1.85, `cargo update` unwinds all three to latest naturally. Confirmed
mechanical.

## 2026-04-19T18:20:00Z — cross-wave conflict analysis

M0-4 cli-log: no Cargo.toml/Cargo.lock edits. Merges freely.

M3-1 query-service: Cargo.toml line-9 insert `"query-service",` +
Cargo.lock +20 lines.

M4-1 issue-poller: Cargo.toml line-9 insert `"issue-poller",` +
workspace.dependencies +6 lines reqwest + Cargo.lock +717 lines.

Both M3-1 and M4-1 insert a new member at the same textual position (line 9).
That's a textual conflict — the Orchestrator resolves by keeping both
lines (mechanical). Cargo.lock will also 3-way conflict but purely
additively. Merge order doesn't matter; whichever lands second re-resolves.

## 2026-04-19T18:22:00Z — security / scope fence

`git ls-tree -r --name-only` on each branch: no infra/, no deploy.yml,
no pulumi, no aws_sdk_*. `grep` on *.toml per branch: no native-tls, no
aws-*, no pulumi. `tracing::` calls in issue-poller: debug logs %url
(Display skips auth headers) and info logs rate/timestamps only. Token
never logged. Query-service auth middleware matches ingestion-service
shape + proactively redacts Debug output.

Observation worth flagging (not blocking): GithubClient in issue-poller
derives Debug while holding `token: String`. No current call site
`{:?}`-prints the client, so nothing leaks today, but a future
`tracing::debug!(?client, …)` would dump the token. Same class of nit
as M1-2's original AuthState Debug — M3-1 fixed it proactively; M4-1
mirrored it one commit too early. Recommend approve-with-note + follow-up.

## 2026-04-19T18:25:00Z — session artifact validation

Built a scratch binary at /tmp/validate-scratch that calls
`recall_schema::validate_session_metadata_bytes`. Ran it against the
metadata.json from each of the three branches and my own:

- cli-log 01JS8V1WR1CGGRPNMQRSXY2VF0: OK
- query-service 01JS8V2WR2QRYRV3MBPNKNXY4F: OK
- issue-poller 01JS8V3WR3KPN4TKQMPR5BVWXY: OK
- reviewer 01JS8WRVRE4RKP1MQXY5BV6F6B: OK

Each branch's session dir has all four required files (prompt, log,
summary, metadata). All three session_ids are exactly 26 Crockford chars
with no I/L/O/U.

## 2026-04-19T18:30:00Z — verdicts

- M0-4 cli-log: APPROVE.
- M3-1 query-service-skeleton: APPROVE.
- M4-1 issue-poller: APPROVE-WITH-NOTE (GithubClient Debug-derive leak
  class; reqwest 0.11 pin justified).

## 2026-04-19T18:32:00Z — state updates

Rewrote state/review-queue.md with Approved section populated. No
decisions.md entry added: the rustc-1.82 compat pinning rationale is
already captured in this branch's session summary + in worker-3's
summary, and the M0-2-era playbook is still in force. No cross-wave
novel rule surfaced.
