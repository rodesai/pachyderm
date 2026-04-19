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

- branch `recall/toolchain-bump-194` @ `a860b0c` (M0-8 toolchain bump 1.88 → 1.94, owner: worker-1). **APPROVED** by reviewer session `01JSCE4REV2RKPAMQXY3BV4F6B` on 2026-04-19. Gates in `/tmp/review-m0-8` all green: `cargo --version` = 1.94.0; `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` = 176 passed / 0 failed (matches M1-4 baseline exactly). Verified: (a) Cargo.lock truly byte-identical (both sides blob `b8f8064cff5e3585dbe0765a41d728d2e4fa0612`, zero new transitive deps, security surface unchanged); (b) `consumer/Cargo.toml` final state has NO `opendata-ingest` under `[dependencies]` — worker's consume-and-revert for `cargo check -p opendata-ingest` is complete, no offline/fresh-clone breakage; (c) the clippy 1.94 fix (`&[chunk.clone()]` → `std::slice::from_ref(&chunk)` at `crates/recall-embed/src/mock.rs:147`) is semantically equivalent — same 1-element `&[Chunk]`, and `MockEmbedder`'s hash seed derives from chunk content bytes so determinism is preserved. `CLAUDE.md` grep for `1.82` / `1.85` / `1.88` returned zero matches as claimed. `state/blocked.md` M1-3b `duration_constructors` entry correctly moved to Resolved with pointer to `2f9b91f`. Review worktree removed; main tip unchanged at `be3156b`. Orchestrator to merge next tick.

## Needs changes

(none)
