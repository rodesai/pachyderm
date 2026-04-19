# Task M0-0: Cargo workspace + CLAUDE.md conventions

Worker-1, Phase 1 RLM loop, branch `recall/bootstrap-cargo-workspace`.

Create:
1. `Cargo.toml` — workspace manifest (resolver 2, shared lints, shared deps).
2. `rust-toolchain.toml` — pin 1.82.0 with rustfmt + clippy.
3. `.gitignore` — Rust + editor + `.env`; keep `Cargo.lock` tracked.
4. `CLAUDE.md` — terse project conventions.
5. `.agent-sessions/01JS5TM1WRKR1BNMPQHKXY2VF0/` — metadata, prompt, log, summary.

Verify with `cargo check --workspace`, `cargo fmt`, `cargo clippy`. Commit with
message `recall[M0-0]: Cargo workspace + CLAUDE.md conventions`. Do not push.
