# Log — reviewer tick-002

- 2026-04-19 Read EXECUTION.md §5 and state/decisions.md (two prior
  entries: M0 split, compose-only scope fence).
- Read state/review-queue.md. Three entries, two flagged for 27-char
  session_id problem (workers 2/3), all carrying Orchestrator pre-flight
  notes. Confirmed main tip at `d1d2a7f`.
- Tried `git worktree add /tmp/review-<name> <branch>` — fails because
  worker worktrees already hold those branches exclusively. Retried with
  `--detach` — success. Created three detached-HEAD worktrees for
  cargo runs; planned to remove before commit.
- **M0-2 inspection:** `git log main..recall/schema-validator-crate` →
  two commits (implementation `ac0bf97` + metadata-sha stamp `b1a6438`),
  matches the "never amend" rule. Diff: +1998 / -1, mostly Cargo.lock.
  Read `crates/recall-schema/src/{lib,session,ulid}.rs` and the fixture
  integration test. Schema embedded via `include_str!("../../../schemas/session.v1.json")`
  — good, prevents drift. `ValidationError` is `thiserror` with three
  variants (Parse / Schema / Deserialize), collecting all violations
  rather than short-circuiting. ULID module is a thin wrapper with a
  `UlidError::Invalid { input, source }` that preserves the offending
  input for log context.
- **M0-2 clippy allow waivers:** two total.
  - `crates/recall-schema/src/session.rs:34` — item-scope on
    `SessionMetadata` with inline comment "public name is fixed by the
    task spec". Reasonable.
  - `crates/recall-schema/src/ulid.rs:8` — module-scope on the whole
    `ulid` module. Covers `UlidError`, `new_ulid`, `parse_ulid`,
    `ULID_REGEX` — all re-exported unprefixed from `lib.rs`; names
    pinned by spec; file header comment explains. Narrow enough.
- **M0-2 cargo runs:** fmt clean; clippy clean; test → 8 passed
  (2 ulid unit + 6 fixture integration, incl. the
  `should_validate_own_session_metadata` regression guard).
- **M1-1a inspection:** YAML diff replaces `services=(recall-minio
  recall-dynamodb recall-opendata-vector)` with `required=(recall-minio
  recall-dynamodb)`; adds a second step titled "Check opendata-vector
  placeholder (tolerated)" with `continue-on-error: true` that surfaces
  the state as `::warning::` instead of failing the job. compose/README
  picks up a matching paragraph. Exactly the intent described in the
  orchestrator brief.
- **M1-1a session artifact:** `session_id` is
  `01JS6H6WRKR2D3PNQRJMYZ4F0G1` — 27 chars; fails the M0-2 validator.
  Confirmed empirically by writing a throwaway test in the M0-2 worktree
  (`tests/adhoc_worker_validate.rs`) that runs the validator on
  `/tmp/worker2-metadata.json` and `/tmp/worker3-metadata.json`. Both
  assert `ValidationError::Schema` with the expected message
  `"…27-char-id…" does not match "^[0-9A-HJKMNP-TV-Z]{26}$" at /session_id`.
  Removed the throwaway test and the two tmp files before worktree
  removal.
- **M1-2 inspection:** axum 0.7 skeleton. `main.rs` fails fast if
  `RECALL_INGESTION_AUTH_SECRET` unset; binds 0.0.0.0:${PORT:-8080};
  uses `anyhow::Context` for error wrapping. `lib.rs` exposes `router()`
  (env-driven) and `router_with_state(AuthState)` (test-only), with the
  protected sub-router built via `route_layer(middleware::from_fn_with_state)`
  so `/healthz` is provably outside the auth layer. `auth.rs` uses
  `subtle::ConstantTimeEq::ct_eq` for secret compare; 401 responses are
  uniform JSON `{"error":"unauthorized"}` on missing header / non-UTF-8 /
  non-`Bearer ` / mismatch. `routes.rs` has `healthz` returning "ok" and
  `sessions_stub` returning 501 + `{"status":"not_implemented","task":"M1-3"}`.
- **M1-2 security sub-finding (non-blocking):** `AuthState` derives
  `Debug`, which would expose the secret if ever `debug!`-logged. No
  call site currently does so. Suggested for an M1-3 follow-up: replace
  `derive(Debug)` with a manual `Debug` impl that elides the secret.
  Not blocking — approval stands.
- **M1-2 Cargo.lock pins sanity check:**
  - `axum-test = "16"` (dev-dep) — correct for axum 0.7; 17.x requires
    axum 0.8. Inline comment documents.
  - Transitive pins: `time = 0.3.37`, `reserve-port = 2.2.0`,
    `idna_adapter = 1.2.0` — all avoid edition-2024 crates rustc 1.82
    can't parse. No manifest pins, so they vanish on toolchain bump.
    Full build + 5/5 tests pass, so no functional regression.
- **M1-2 cargo runs:** fmt clean; clippy clean; test → 5 passed
  (200 /healthz; 401 missing / wrong / malformed auth; 501 on stub).
- **M1-2 session artifact:** `session_id` is
  `01JS6H7WRKR3E4QPRSKNZA5G1H2` — 27 chars; same failure mode as M1-1a.
  Same mitigation applies.
- **Verdicts:**
  - M0-2 → APPROVED (clean across the board; own-metadata validator
    test is a nice touch).
  - M1-1a → APPROVED-WITH-NOTE (ULID fix pre-merge).
  - M1-2 → APPROVED-WITH-NOTE (ULID fix pre-merge; optional Debug
    impl follow-up).
- Removed the three temp worktrees (`git worktree remove
  /tmp/review-m0-2 /tmp/review-m1-1a /tmp/review-m1-2`). Confirmed main
  `git worktree list` back to original state. Removed
  `/tmp/worker2-metadata.json` and `/tmp/worker3-metadata.json`.
- Wrote the updated `state/review-queue.md` (entries moved to `##
  Approved (ready to merge)`; notes inline); appended durable entry to
  `state/decisions.md` ("Session ULIDs are Orchestrator-supplied…");
  wrote the four reviewer session-artifact files under
  `.agent-sessions/01JS6HRVRE2RKP0MQXY3BV5F6A/`.
