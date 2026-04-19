# Reviewer tick 012 — review M0-8 toolchain bump 1.88 → 1.94

Per `EXECUTION.md` §5, drain `state/review-queue.md`:

- `recall/toolchain-bump-194` @ `a860b0c` — M0-8 toolchain bump 1.88 → 1.94
  (owner: worker-1). Follow-up to M0-7 (which was 1.82 → 1.88 but stopped
  short of 1.91, the floor `duration_constructors` needs). Unblocks M1-3b /
  M4-2b / M1-5 by letting `opendata-ingest@de7dbd9` compile (its use of
  `Duration::from_mins` / `from_hours` is stable as of 1.91; 1.94 matches
  upstream's Dockerfile).

Verify specifically:
1. `rust-toolchain.toml` channel = 1.94.0.
2. `[workspace.package].rust-version` = 1.91 (MSRV claim, not 1.94).
3. `Cargo.lock` really is byte-identical to the 1.88 lockfile (worker claim).
4. `.github/workflows/ci.yml` pin synced.
5. `CLAUDE.md` has no literal `1.82` / `1.85` / `1.88` refs (worker claim).
6. The clippy 1.94 `cloned_ref_to_slice_refs` fix in
   `crates/recall-embed/src/mock.rs` is semantically equivalent and
   preserves `MockEmbedder` hash-seed stability.
7. The "tidied stale comment" in `consumer/Cargo.toml` still aligns with
   M1-4's landed state.
8. `state/blocked.md` M1-3b `duration_constructors` entry moved to Resolved.
9. **Crucial**: the verification step's temporary consume-and-revert of
   `opendata-ingest = { workspace = true }` in `consumer/Cargo.toml` is
   truly reverted — the final tree must NOT contain `opendata-ingest`
   under `[dependencies]`, else `cargo check -p opendata-ingest` would
   compile on every build (offline/fresh-clone break).

Gates in /tmp/review-m0-8:
- `cargo --version` confirms 1.94
- `cargo fmt --all -- --check` clean
- `cargo clippy --workspace --all-targets -- -D warnings` clean
- `cargo test --workspace` ≥ 176 passed

Security: toolchain bumps don't introduce code paths, but still skim the
Cargo.lock diff for any suspicious new transitive deps (trivially clean
if lockfile is byte-identical).

Authority gates: do NOT merge. Do NOT amend worker branch. Leave main clean.
