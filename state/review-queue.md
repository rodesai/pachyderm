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

- branch `recall/toolchain-bump-185` @ `b5d234f` (M0-7 toolchain bump 1.82 → 1.88 + edition-2024 workaround removal, owner: worker-1, reviewer session `01JSC8REV1RKP9MQXY2BV3F6BC`). **APPROVED-WITH-NOTE**. On rustc 1.88.0 (selected by `rust-toolchain.toml`): `cargo fmt` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` 161 passed (matches baseline), `cargo doc --workspace --no-deps` 2 warnings pre-existing on main (NOT regressions). All 8 prior `cargo update --precise` workarounds unwind naturally: clap 4.5.20→4.6.1, time 0.3.37→0.3.47, uuid 1.11.0→1.23.1, idna_adapter 1.2.0→1.2.1, reserve-port 2.2.0→2.4.0, getrandom 0.4.1→0.4.2, indexmap 2.7.0→2.14.0, async-compression 0.4.18→0.4.41. wiremock now 0.6.5 (no `=0.6.2` exact pin). reqwest 0.12.28. once_cell→`std::sync::LazyLock`. CwdGuard lifetime-elision and `format!`→`writeln!` clippy fixes are correct and whitespace-equivalent. ci.yml pin synced to 1.88.0. `opendata-ingest` declared in workspace.deps but unconsumed and absent from Cargo.lock (M1-3b will wire). Worker session `01JSC6W1TKCBRKNPMQRSXY4VFB` validates via `recall_schema::validate_session_metadata_bytes`; `prompt.md`/`log.md`/`summary.md` are bare placeholders (worker API died before narrative fill) — per the provenance rule in `state/decisions.md`, not penalized.

  **Pre-merge cleanup the Orchestrator should apply** (none blocks merge; all are mechanical comment-only edits the worker would have caught in a final pass):
  1. `ingestion-service/src/lib.rs` lines ~30-36: drop the `router()` doc-comment paragraph that says the upstream crate requires `edition = "2024"` / Rust ≥ 1.85 and the toolchain is pinned at 1.82.0; the situation has changed. Replace with a one-liner pointing at M1-3b for the `OpendataIngestor` wire-up.
  2. `ingestion-service/src/main.rs` lines ~27-33 + the `tracing::warn!` body: same stale "blocked on edition2024" framing in the inline comment AND in the log-message string (`"opendata-ingest wiring blocked on edition2024 — see state/blocked.md"`). Update both to "MockIngestor pending M1-3b wire-up" or equivalent.
  3. `state/blocked.md`: the open M1-3 entry naming "edition2024 / Rust 1.85" as the blocker is materially resolved by this PR. Move it to the "Resolved" section on merge with a pointer to commit `b5d234f` and to M1-3b in `state/roadmap.md`.

## Needs changes

(none)
