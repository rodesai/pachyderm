# Session log — M0-0

- Worktree branch was `worktree-agent-a4a3277f` at commit `61b8439` (two
  commits behind `main`). Hard-reset to `main` (d11f8ac) and branched
  `recall/bootstrap-cargo-workspace` from there.
- Wrote `Cargo.toml` with workspace package metadata, shared lints
  (`rust` + `clippy::all/pedantic` at warn, pedantic exceptions allowed for
  `too_many_lines`, `must_use_candidate`, `missing_errors_doc`,
  `missing_panics_doc`), and workspace dependencies for anyhow, thiserror,
  serde, serde_json, tokio, bytes, tracing, tracing-subscriber, ulid.
  Explicitly did NOT include opendata-ingest / opendata-vector — those
  arrive with M1-2 / M2-3.
- Wrote `rust-toolchain.toml` pinning 1.82.0 with rustfmt + clippy.
- Wrote `.gitignore` (target, editor dirs, OS cruft, `.env`). `Cargo.lock`
  intentionally left tracked — this workspace will ship binaries.
- Wrote `CLAUDE.md` covering layout pointer, build commands, Rust style,
  test conventions, anti-speculative-abstraction rule, session-artifact
  pointer, and a loud Phase 1 scope fence.
- First `cargo check --workspace` failed: virtual workspaces with empty
  `members = []` are rejected. Per task brief fallback, created
  `crates/recall-common/` with `Cargo.toml` (inherits workspace metadata,
  `publish = false`) and `src/lib.rs` containing `pub fn _placeholder() {}`,
  added it to `members`. Re-ran `cargo check` — clean.
- `cargo fmt` — no changes. `cargo clippy --workspace --all-targets -- -D warnings`
  — clean.
- Wrote session artifacts (this file, `metadata.json`, `prompt.md`,
  `summary.md`). Will stamp commit SHAs into `metadata.json` in a follow-up
  commit (EXECUTION.md rule: never amend).
- Committed as `1e80a72` (`recall[M0-0]: Cargo workspace + CLAUDE.md
  conventions`). Stamped the short SHA into `metadata.json` and created a
  second commit for the stamp (EXECUTION.md: never amend).
