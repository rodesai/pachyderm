# Reviewer log — M0-8 toolchain bump 1.88 → 1.94

- 2026-04-19T22:48Z — Inspected branch. `git log --oneline main..recall/toolchain-bump-194` shows three commits: `2f9b91f` (toolchain bump + clippy fix + state update), `38721fe` (stamp commit SHA into M0-8 session metadata.json), `a860b0c` (append second commit SHA). Diff stat: 12 files, +97/-12. Production code touched: `rust-toolchain.toml`, `Cargo.toml` (workspace.package.rust-version), `.github/workflows/ci.yml`, `consumer/Cargo.toml` (comment tidy), `crates/recall-embed/src/mock.rs` (narrow clippy fix). State: `state/blocked.md` moved M1-3b entry to Resolved. Session artifact at `.agent-sessions/01JSCD1W1TKCM5RKNPMQRVF0BX/` — 26-char ULID, valid.

- 2026-04-19T22:49Z — Cargo.lock byte-identical check: blob SHA on both sides = `b8f8064cff5e3585dbe0765a41d728d2e4fa0612`. Confirmed. Zero new transitive deps, zero security surface change.

- 2026-04-19T22:49Z — `CLAUDE.md` grep for `1\.82|1\.85|1\.88` → no matches. Worker claim verified.

- 2026-04-19T22:49Z — `consumer/Cargo.toml` final state on branch: `[dependencies]` block contains no `opendata-ingest` entry; only the doc-comment pointer at lines 31–35 remains, with the stale "our pinned 1.88 toolchain rejects duration_constructors" paragraph removed. The verification revert is complete — no offline-build breakage risk. M1-4-aligned language ("CollectorSource lands alongside M1-5") preserved.

- 2026-04-19T22:49Z — Clippy fix at `crates/recall-embed/src/mock.rs:147`: `&[chunk.clone()]` → `std::slice::from_ref(&chunk)`. Both forms produce a 1-element `&[Chunk]` containing the same logical value. The test is `should_produce_identical_vectors_for_identical_chunks`; it calls `embed_batch(&[chunk.clone()])` then `embed_batch(&[chunk])`. The first call now borrows `chunk` instead of cloning, and the second call moves it. Deterministic hash seed is derived from chunk content bytes (not from clone identity), so behavior is identical. Clippy lint satisfied without a blanket allow. No seed-stability risk.

- 2026-04-19T22:49Z — state/blocked.md diff: open M1-3b `duration_constructors` entry removed from the top section, placeholder `(none)` added; a new Resolved entry added at the bottom pointing to this commit. Closing symmetry preserved (same worker who opened it in session `01JSCA1W1RCHWBRKNPMQRNTVF0` closes it here).

- 2026-04-19T22:50Z — Set up /tmp/review-m0-8 via `git worktree add --detach /tmp/review-m0-8 a860b0c` (recall/toolchain-bump-194 was already checked out by worker's locked worktree at `.claude/worktrees/agent-a2253389`). `cargo --version` → `cargo 1.94.0 (85eff7c80 2026-01-15)`. `rustc --version` → `rustc 1.94.0 (4a4ef493e 2026-03-02)`. Rust-toolchain.toml pin working.

- 2026-04-19T22:50Z — `cargo fmt --all -- --check`: clean (no output).

- 2026-04-19T22:51Z — `cargo clippy --workspace --all-targets -- -D warnings`: clean. Full workspace compiled under 1.94 without any new warnings beyond the single already-fixed `cloned_ref_to_slice_refs`.

- 2026-04-19T22:54Z — `cargo test --workspace`: **176 passed, 0 failed**. Matches worker claim exactly; matches M1-4 baseline exactly. Bump introduces no behavior regression.

- 2026-04-19T22:55Z — Removed review worktree (`rm -rf /tmp/review-m0-8 && git worktree prune`). Main left clean (tip still `be3156b`).

- 2026-04-19T22:55Z — **Verdict: APPROVE**. All gates green. All worker claims verified. No changes requested.
