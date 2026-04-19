# Initial prompt

Worker-1, task M0-8 on branch `recall/toolchain-bump-194`. Identical in shape
to M0-7 (b197fb4) — bump the pin one level higher.

**Scope.** Rust toolchain 1.88.0 → 1.94.0 (matching upstream opendata-oss/
opendata's own Dockerfile). Workspace `rust-version` claim 1.88 → 1.91 (the
minimum needed for `duration_constructors`, stabilized in 1.91 — pick 1.91
not 1.94 since rust-version is the MSRV claim, not the toolchain).

**Why.** After M0-7 cleared the `edition2024` floor at 1.88, M1-3b surfaced
a second upstream blocker: `opendata-ingest@de7dbd9` uses
`Duration::from_mins` / `from_hours`, gated behind the unstable
`duration_constructors` / `duration_constructors_lite` features. Those
stabilized in Rust 1.91. Upstream's Dockerfile already targets 1.94
(opendata-oss/opendata#408), so matching 1.94 is the path of least
resistance for future upstream syncs.

**Deliverables.** (1) `rust-toolchain.toml` channel 1.88.0 → 1.94.0,
(2) root `Cargo.toml` workspace rust-version 1.88 → 1.91, (3) fresh
`Cargo.lock` (rm + cargo check), (4) CI yml pin synced to 1.94.0,
(5) CLAUDE.md version literals (none, per grep), (6) verify intent via
temporary `opendata-ingest = { workspace = true }` under `consumer/`
then revert — `cargo check -p opendata-ingest` must succeed, proving
the duration_constructors blocker is cleared, (7) keep any leftover
opendata-ingest entries in Cargo.lock if cargo doesn't prune them on
revert, (8) sanity gates green (expect ≥ 176 tests), (9) move the
M1-3b blocked.md entry to Resolved.

**Do NOT** wire `opendata_ingest::Ingestor` — that's M1-3b. Do NOT leave
the consumer/Cargo.toml test edit in place. Do NOT touch `cli/` or
`crates/recall-*` src unless a 1.94 clippy lint forces it.

**Commit message.**
`recall[M0-8]: toolchain bump 1.88 → 1.94 (unblock duration_constructors for opendata-ingest)`

**Session ULID.** `01JSCD1W1TKCM5RKNPMQRVF0BX` (orchestrator-supplied, 26
chars, no I/L/O/U).
