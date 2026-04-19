# Summary — Reviewer tick 012 (M0-8 toolchain bump 1.88 → 1.94)

**Verdict: APPROVE.** PR is ready to merge.

**What I reviewed.** `recall/toolchain-bump-194` @ `a860b0c` (worker-1,
session `01JSCD1W1TKCM5RKNPMQRVF0BX`). Three commits, +97/-12 across 12
files. Production changes: toolchain pin 1.88 → 1.94
(`rust-toolchain.toml`, `.github/workflows/ci.yml`), workspace MSRV claim
1.88 → 1.91 (deliberately not 1.94 — that's the toolchain, not the
floor), one narrow clippy 1.94 fix, one stale-comment tidy in
`consumer/Cargo.toml`, and the `state/blocked.md` Resolved-section move.

**Key verifications.**

- *Cargo.lock byte-identical*: confirmed via `git rev-parse
  main:Cargo.lock` vs `a860b0c:Cargo.lock` — both
  `b8f8064cff5e3585dbe0765a41d728d2e4fa0612`. Zero new transitive deps.
  Security check trivial.

- *`consumer/Cargo.toml` verification revert complete*: final branch tree
  has no `opendata-ingest` under `[dependencies]`. The worker's
  consume-and-revert for `cargo check -p opendata-ingest` did not leak
  into the commit. Offline/fresh-clone builds are safe.

- *Clippy fix semantically equivalent*: `&[chunk.clone()]` →
  `std::slice::from_ref(&chunk)` in the determinism test
  (`should_produce_identical_vectors_for_identical_chunks`) is a
  borrow-vs-clone swap on a 1-element slice. `MockEmbedder`'s hash seed
  is derived from chunk content bytes, not from slice identity — no
  stability change.

- *CLAUDE.md grep*: no literal `1.82`/`1.85`/`1.88` matches; worker
  claim stands.

- *`state/blocked.md`*: M1-3b `duration_constructors` entry moved to
  Resolved with pointer to this commit. Closing symmetry preserved.

**Gates (run in /tmp/review-m0-8, worktree then removed).**

- `cargo --version`: `cargo 1.94.0 (85eff7c80 2026-01-15)` ✓
- `cargo fmt --all -- --check`: clean ✓
- `cargo clippy --workspace --all-targets -- -D warnings`: clean ✓
- `cargo test --workspace`: **176 passed, 0 failed** (matches M1-4
  baseline) ✓

Main left clean at `be3156b`. Worker branch not amended. Not merged —
Orchestrator will merge on next tick.

**Unblocks.** M1-3b (the hot path), M1-5, M4-2b all become ready once
this lands — they gated on 1.91+ for `duration_constructors`.
