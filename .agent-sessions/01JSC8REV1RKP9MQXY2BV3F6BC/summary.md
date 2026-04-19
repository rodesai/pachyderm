# Summary

## Reviewed
- `recall/toolchain-bump-185` @ `b5d234f` (M0-7 Rust toolchain bump
  1.82.0 → 1.88.0 + edition-2024 workaround removal).
- Provenance: Orchestrator-sealed commit (worker-1's API died mid-run
  with work complete in the working tree). Per `state/decisions.md`
  provenance rule, treated as a normal review.

## Verdict
**APPROVE-WITH-NOTE.**

Code-review pass:
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean on
  rustc 1.88.0.
- `cargo test --workspace`: 161 passed (matches the prior baseline).
- `cargo doc --workspace --no-deps`: 2 warnings, both pre-existing on
  `main` in M1-2/M1-3 code, NOT introduced by this PR.

M0-7 specifics confirmed:
- `rust-toolchain.toml` channel = `1.88.0` with `["rustfmt", "clippy"]`.
  rustup honors the pin.
- `[workspace.package].rust-version = "1.88"` (worker chose 1.88 not
  1.85 — a touch tighter than the floor; reasonable since the toolchain
  selects 1.88. PLAN.md doesn't constrain MSRV claim policy).
- `Cargo.lock` regenerated cleanly. All 8 prior `cargo update --precise`
  workarounds unwind naturally:
  - clap 4.5.20 → 4.6.1
  - time 0.3.37 → 0.3.47
  - uuid 1.11.0 → 1.23.1
  - idna_adapter 1.2.0 → 1.2.1
  - reserve-port 2.2.0 → 2.4.0
  - getrandom 0.4.1 → 0.4.2
  - indexmap 2.7.0 → 2.14.0
  - async-compression 0.4.18 → 0.4.41
- `reqwest = "0.12"` in `[workspace.dependencies]`; workaround comment
  block dropped.
- `wiremock = "0.6"` in `issue-poller/Cargo.toml` (was `=0.6.2`); now
  resolves to 0.6.5.
- `recall-schema/Cargo.toml`: `once_cell` dropped.
- `recall-schema/src/session.rs`: `Lazy` → `LazyLock` (stable since
  1.80, well below 1.88).
- `cli/src/git.rs` CwdGuard: `impl<'a> CwdGuard<'a>` → `impl CwdGuard<'_>`
  is correct per clippy 1.85+ `needless_lifetimes`.
- `cli/src/session.rs` and `crates/recall-chunk/tests/integration.rs`:
  `format!`-into-`push_str` → `writeln!`. Whitespace-equivalent in both
  cases; tests still pass.
- `.github/workflows/ci.yml`: `rust-version: 1.88.0` matches
  `rust-toolchain.toml`.
- `opendata-ingest`: still declared in `[workspace.dependencies]`,
  still unconsumed by any member crate; NOT in `Cargo.lock`. M1-3b will
  wire it. `cargo fetch` does not pull it.

Worker session artifact `01JSC6W1TKCBRKNPMQRSXY4VFB`:
- 26 chars Crockford Base32, no I/L/O/U.
- `metadata.json` validates via
  `recall_schema::validate_session_metadata_bytes`: Ok.
- `prompt.md` / `log.md` / `summary.md` are bare placeholders. The
  worker created the directory and wrote a valid `metadata.json` but
  did not get to fill in the narrative files before the API died. Per
  the provenance rule, not penalized.

## The note (for the merging Orchestrator)
Two stale comment blocks survive on the branch that the worker would
likely have caught in a final pass:
- `ingestion-service/src/lib.rs` lines ~30-36: `router()` doc-comment
  still says "the upstream crate requires `edition = \"2024\"` which needs
  Rust ≥ 1.85, and our toolchain is pinned at 1.82.0" and references
  `state/blocked.md`. Worker updated the parallel comment in
  `ingestion-service/Cargo.toml` but missed this one.
- `ingestion-service/src/main.rs` lines ~27-33 + the `tracing::warn!`
  body: same stale "blocked on edition2024" framing, including the log
  message string.

Orchestrator should drop these comment blocks during pre-merge cleanup
(or assign as a follow-up trivial-fix task — they ship as comments in
the M1-3b "wire OpendataIngestor" task naturally if not done sooner).
Also: `state/blocked.md` still has the M1-3 edition2024 open entry that
this PR materially resolves; Orchestrator should move it to "Resolved"
on merge. Neither item blocks merge.

## What I did NOT change
- `state/roadmap.md`, `state/blocked.md`: untouched per instructions.
- `state/decisions.md`: no entry — toolchain-bump cadence is a one-time
  correction, not a durable rule. The existing `decisions.md` provenance
  entry already covers Orchestrator-sealed commits.
- Did not merge, did not amend the worker branch. main left clean.

## Open questions
None.
