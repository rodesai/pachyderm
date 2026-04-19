# Reviewer summary — tick 002 (wave-2 drain)

Drained all three entries from `state/review-queue.md`. One clean
approval (M0-2) and two approve-with-note (M1-1a, M1-2) gated on an
Orchestrator-owned pre-merge directory rename to fix 27-char session
ULIDs on workers 2 and 3.

## Verdicts

| Branch | Tip | Task | Verdict |
|---|---|---|---|
| `recall/schema-validator-crate` | `b1a6438` | M0-2 validator + ULID helper | Approve |
| `recall/ci-vector-tolerance` | `70a37c6` | M1-1a CI compose-smoke tolerance | Approve-with-note |
| `recall/ingestion-service-skeleton` | `8970172` | M1-2 ingestion-service skeleton | Approve-with-note |

## Cargo results

- **M0-2:** `cargo fmt --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` -> 8 passed / 0 failed (2 ulid unit + 6 fixture integration, incl. `should_validate_own_session_metadata`).
- **M1-1a:** no Rust; YAML + README only.
- **M1-2:** `cargo fmt --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` -> 5 passed / 0 failed (integration: 200 /healthz, 401 missing / wrong / malformed, 501 on authenticated stub).

Cargo runs happened in three detached-HEAD temp worktrees under `/tmp/review-*` because the worker worktrees hold the branches exclusively. All three worktrees removed before committing; no tmp files left behind.

## Key findings beyond task-fit

- **Security (M1-2 auth middleware):** constant-time compare via `subtle::ConstantTimeEq::ct_eq`; uniform 401 JSON `{"error":"unauthorized"}` on missing / non-UTF-8 / non-`Bearer ` / mismatch; secret never logged. Sub-finding (non-blocking): `AuthState` derives `Debug`, which would expose the secret if ever `debug!`-logged. No call site currently does so. Suggested M1-3 follow-up: manual `Debug` impl that elides the secret.
- **Cargo.lock pins (M1-2):** `axum-test = 16` correct for axum 0.7 (17.x needs 0.8); transitive pins on `time`, `reserve-port`, `idna_adapter` avoid edition-2024 crates that rustc 1.82 can't parse. Reasonable - no manifest pins, so they vanish on toolchain bump, and full build + tests succeed.
- **Clippy allow waivers (M0-2):** two `#[allow(clippy::module_name_repetitions)]`, both narrow - one item-scope on `SessionMetadata` (name pinned by task spec, commented inline); one module-scope on `ulid.rs` covering `UlidError`/`new_ulid`/`parse_ulid`/`ULID_REGEX` (all intentionally unprefixed re-exports, explained in the file header).
- **Scope fence:** no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK on any of the three branches. Clear.

## The 27-char ULID problem

Orchestrator's wave-2 briefs shipped 27-char `session_id`s to workers 2 and 3. Both (`01JS6H6WRKR2D3PNQRJMYZ4F0G1`, `01JS6H7WRKR3E4QPRSKNZA5G1H2`) fail `schemas/session.v1.json`'s `^[0-9A-HJKMNP-TV-Z]{26}$` pattern. Confirmed empirically with the newly-landed M0-2 validator: `"..." does not match "^[0-9A-HJKMNP-TV-Z]{26}$" at /session_id`.

Went with **approve-with-note** on both: root cause is upstream of the worker, fix is a one-line directory rename + `metadata.json` edit the Orchestrator applies pre-merge, and bouncing to the worker would cost a full tick for zero content change. Specific rename is documented in the `review-queue.md` approval note so the next-tick Orchestrator has a turnkey cleanup plan.

Appended a durable `decisions.md` entry ("Session ULIDs are Orchestrator-supplied; Reviewer approves-with-note on typos, Orchestrator fixes pre-merge") so the policy is on file for future ticks and a repeat offense can be escalated to request-changes.

## What I did NOT do

- Did not merge. Did not touch worker branches. Did not touch `state/roadmap.md` (tasks stay `[R]` until Orchestrator merges).
- Did not re-review my own approvals.

## Session artifacts

- Prompt / log / summary / metadata under `.agent-sessions/01JS6HRVRE2RKP0MQXY3BV5F6A/`. Session ID is a valid 26-char Crockford ULID (verified by `wc -c` and the ULID regex).
