# M0-0 — Cargo workspace + CLAUDE.md conventions

Bootstrapped the Rust workspace for the Recall / pachyderm repo. Five
deliverables land with this session.

**`Cargo.toml`** — virtual workspace (resolver 2) with `[workspace.package]`
inheritance fields (edition 2021, MSRV 1.75, dual MIT/Apache license,
GitHub repo URL), shared lint tables (`rust` unused/dead_code at warn;
`clippy::all` + `clippy::pedantic` at warn with the usual service-code
exceptions — `too_many_lines`, `must_use_candidate`, `missing_errors_doc`,
`missing_panics_doc`), and `[workspace.dependencies]` for anyhow, thiserror,
serde/serde_json, tokio, bytes, tracing + tracing-subscriber, and ulid.
Deliberately excluded `opendata-ingest` and `opendata-vector` — those pin
with M1-2 / M2-3.

**`rust-toolchain.toml`** pins 1.82.0 with rustfmt and clippy for
deterministic builds across workers.

**`.gitignore`** covers `target/`, editor dirs, `.DS_Store`, `*.swp`, and
`.env`. `Cargo.lock` is intentionally tracked — this workspace ships
binaries, not just libs.

**`CLAUDE.md`** is a terse operational doc: layout pointer to `PLAN.md` §8,
the three canonical build/test commands, Rust style rules (`bytes::Bytes`,
`thiserror` vs `anyhow`, no `println!` in libs), test conventions
(given/when/then, `should_<behavior>` names, real integration tests over
mocks), an anti-speculative-abstraction clause, a session-artifact pointer,
and a loud Phase 1 scope fence (no `infra/`, no `deploy.yml`, no Pulumi, no
AWS SDK deps).

**Fallback triggered:** empty `members = []` fails `cargo check`. Added a
placeholder `crates/recall-common/` (inherits workspace metadata,
`publish = false`, body is `pub fn _placeholder() {}`). `cargo check`,
`cargo fmt`, and `cargo clippy --workspace --all-targets -- -D warnings`
all green.

Session artifacts land under `.agent-sessions/01JS5TM1WRKR1BNMPQHKXY2VF0/`.
Commit SHAs stamped in a follow-up commit (never amend).
