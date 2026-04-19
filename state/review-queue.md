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

- branch `recall/schema-validator-crate` @ `b1a6438` (M0-2 validator + ULID
  helper crate, owner: worker-1) — **APPROVED** (reviewer tick-002).
  - Verdict rationale: task fit is exact (JSON Schema validator + ULID
    helper). `cargo fmt` clean; `cargo clippy --workspace --all-targets
    -- -D warnings` clean; `cargo test --workspace` → 8 passed / 0 failed
    (2 ulid unit + 6 fixture integration, incl. `should_validate_own_session_metadata`).
  - Conventions: given/when/then, `should_*` names, `thiserror` for the
    library crate, no `println!` in lib code, imports at top, `#[serde(default)]`
    on `tags` collapses Some-empty / None to one empty-vec branch.
  - Embedded schema via `include_str!` prevents drift between the JSON
    source of truth and the Rust validator — good.
  - Clippy `#[allow(clippy::module_name_repetitions)]` waivers are
    acceptable: one is an item-scope allow on `SessionMetadata` (the
    public name is pinned by the task spec and commented inline); the
    other is module-scope in `ulid.rs` covering `UlidError`,
    `new_ulid`, `parse_ulid`, `ULID_REGEX` — names pinned by the spec
    and re-exported unprefixed from `lib.rs`. Narrow, justified, not
    speculative. Matches the CLAUDE.md anti-speculation spirit.
  - Session artifacts complete (log/metadata/prompt/summary);
    `session_id` is a valid 26-char ULID (`01JS6H5WRKR1V2XBNMPQHKYZ3F`);
    `commit_shas` references the implementation commit `ac0bf97`.
  - No scope violations (no infra/, no deploy.yml, no Pulumi, no AWS SDK).

- branch `recall/ci-vector-tolerance` @ `70a37c6` (M1-1a CI compose-smoke
  tolerance, owner: worker-2) — **APPROVED-WITH-NOTE** (reviewer tick-002).
  - Verdict rationale: YAML change is exactly scoped. The wait-loop gates
    only `recall-minio` and `recall-dynamodb` via the `required=(…)`
    whitelist; a separate `Check opendata-vector placeholder (tolerated)`
    step with `continue-on-error: true` surfaces the placeholder state
    as a warning. compose/README.md doc addendum is likewise scoped.
  - No scope violations; no Rust code to lint.
  - **Cleanup note for Orchestrator (carry into merge-tick):** the
    `session_id` on this branch is 27 characters
    (`01JS6H6WRKR2D3PNQRJMYZ4F0G1`) and therefore fails the newly-landed
    `schemas/session.v1.json` ULID pattern. Root cause is an Orchestrator
    brief typo (not a worker error; worker followed the literal brief).
    Reviewer confirmed the failure empirically by running the M0-2
    validator against this branch's `metadata.json` —
    `"01JS6H6WRKR2D3PNQRJMYZ4F0G1" does not match "^[0-9A-HJKMNP-TV-Z]{26}$" at /session_id`.
    Fix at merge time (Orchestrator-owned): drop the trailing char (e.g.
    `01JS6H6WRKR2D3PNQRJMYZ4F0` → re-roll to a valid 26-char ULID, or
    simply slice to the first 26 chars since both candidate truncations
    still lie inside the Crockford alphabet — pick one and keep it). The
    rename is: (a) move the session directory from
    `.agent-sessions/01JS6H6WRKR2D3PNQRJMYZ4F0G1/` to the corrected 26-char
    directory, and (b) edit `metadata.json.session_id` to match. See
    `state/decisions.md` entry "2026-04-19: Session ULIDs…" for the
    durable rule.

- branch `recall/ingestion-service-skeleton` @ `8970172` (M1-2
  ingestion-service skeleton, owner: worker-3) — **APPROVED-WITH-NOTE**
  (reviewer tick-002).
  - Verdict rationale: task fit is exact (axum skeleton, `/healthz`
    unprotected, `/v1/sessions` behind bearer-auth middleware, 501 stub
    for M1-3). `cargo fmt` clean; `cargo clippy --workspace --all-targets
    -- -D warnings` clean; `cargo test --workspace` → 5 passed / 0 failed
    (integration tests cover 200 on /healthz, 401 on missing / wrong /
    malformed auth, 501 on authenticated stub).
  - Security check — auth middleware:
      - Constant-time compare via `subtle::ConstantTimeEq::ct_eq` on
        byte slices. Correct.
      - 401 on missing header / non-UTF-8 header / missing `Bearer `
        prefix / secret mismatch. No timing leak in the branch structure
        because the only variable-time early-returns happen *before* the
        secret is involved; the actual secret comparison is uniformly
        `ct_eq`.
      - No secret in logs: `main.rs` only logs `%addr`; `lib.rs` reads
        the env var without logging it; `auth.rs` never prints the
        secret. (Minor sub-finding: `AuthState` derives `Debug`, which
        would expose the secret if ever `debug!`-logged. No current call
        site does so. Non-blocking; an M1-3 follow-up could replace
        `derive(Debug)` with a manual `Debug` impl that elides the
        secret.)
  - Conventions: given/when/then test layout, `should_*` names, `anyhow`
    in the binary, `thiserror`-style error handling absent because the
    lib's only fallible path is env-var reads at boot (handled via
    `expect` / `anyhow::Context`) — acceptable for a skeleton.
  - No scope violations (no infra/, no deploy.yml, no Pulumi, no AWS SDK).
  - Worker-3's flagged dep pins sanity-checked and reasonable given the
    frozen 1.82 toolchain:
      - `axum-test = "16"` (not 17): correct — axum-test 17.x requires
        axum 0.8, and the workspace pins axum = 0.7. Inline comment
        documents this.
      - Cargo.lock transitive pins on `time = 0.3.37`, `reserve-port =
        2.2.0`, `idna_adapter = 1.2.0`: these avoid edition-2024 crates
        that rustc 1.82 can't parse. They vanish when the toolchain
        bumps (no manifest pin). No functional regression — full build
        + tests succeed.
  - Session artifacts complete (log/metadata/prompt/summary).
  - **Cleanup note for Orchestrator (carry into merge-tick):** same as
    M1-1a — `session_id` on this branch is 27 characters
    (`01JS6H7WRKR3E4QPRSKNZA5G1H2`) and fails the schema ULID pattern.
    Reviewer confirmed empirically via the M0-2 validator:
    `"01JS6H7WRKR3E4QPRSKNZA5G1H2" does not match "^[0-9A-HJKMNP-TV-Z]{26}$" at /session_id`.
    Fix at merge time by dropping the trailing char / re-rolling to a
    valid 26-char ULID and renaming the session directory + editing
    `metadata.json.session_id`.

## Needs changes

(none)
