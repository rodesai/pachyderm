# Log

## 2026-04-19T22:38:10Z

M0-8 start: toolchain 1.88 → 1.94 bump. Host has rustup; 1.94.0-x86_64-unknown-linux-gnu installed successfully. Updated rust-toolchain.toml (1.88.0 → 1.94.0), Cargo.toml (workspace rust-version 1.88 → 1.91; MSRV claim, not toolchain), .github/workflows/ci.yml (1.88.0 → 1.94.0). Resolver remains 3. No literal version refs in CLAUDE.md.

## 2026-04-19T22:42:26Z

Cargo.lock regenerated (rm + cargo check --workspace). Clippy 1.94 lint cloned_ref_to_slice_refs triggered in crates/recall-embed/src/mock.rs:147; fixed narrowly by switching to std::slice::from_ref(&chunk). Sanity gates: fmt clean, clippy clean, cargo test --workspace = 176 passed (matches M1-4 baseline exactly).

## 2026-04-19T22:42:33Z

Verified M0-8 intent per step 6: temporarily added 'opendata-ingest = { workspace = true }' to consumer/Cargo.toml [dependencies], ran 'cargo check -p opendata-ingest' — compiled clean through opendata-common + opendata-ingest @ de7dbd9. Confirms duration_constructors is available on 1.94. Reverted the Cargo.toml edit; consumer does not ship with opendata-ingest (that's M1-5). Also cleaned up the now-stale 'our pinned 1.88 toolchain rejects' comment in consumer/Cargo.toml since M0-8 resolves it.

## 2026-04-19T22:42:39Z

state/blocked.md updated: open M1-3b duration_constructors entry moved to Resolved with pointer to this commit; closing symmetry per step 9 since I wrote the open entry during my earlier M1-3b session (01JSCA1W1RCHWBRKNPMQRNTVF0). No other state/ files touched per Do-NOT fence.
