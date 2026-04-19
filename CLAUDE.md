# Pachyderm / Recall — agent conventions

Terse operational doc for agents working in this repo. Read `PLAN.md` and
`EXECUTION.md` first; this file is the short form of "how we write code here."

## Workspace layout

See `PLAN.md` §8 for the canonical tree. Top-level: `Cargo.toml` workspace,
per-service crates (`cli/`, `ingestion-service/`, `consumer/`, `query-service/`),
`schemas/`, `compose/`, `state/`, `.agent-sessions/`. Phase 2 dirs
(`infra/`, `deploy.yml`) do not exist yet — do not create them.

## Build / test commands

```
cargo fmt
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

All three must be green before opening a PR. CI runs the same commands plus
the compose integration suite.

## Rust style

- Binary payloads: `bytes::Bytes`, not `Vec<u8>`.
- Imports at module top; one `use` per logical group (std, third-party, crate).
- Library errors: `thiserror`. Application / binary errors: `anyhow`.
- Derive `Debug` on public types.
- No `println!` / `eprintln!` in library code — use `tracing` macros.

## Tests

- Structure tests as given / when / then (blank line between sections is fine).
- Name test functions `should_<behavior>`, e.g. `should_reject_missing_session_id`.
- Prefer real integration tests against the compose stack over mocking.
  Mocked DB behavior has bitten us before — it hides driver-level and
  serialization bugs. Unit-test pure logic only.

## No speculative abstractions

Do not add traits, feature flags, or config knobs for hypothetical future
work. When a trait is warranted (e.g. `Embedder` has a local and a remote
impl), call out the single concrete type that ships with it in the PR
description. If there is only one impl and no immediate second one, use a
struct.

## Session artifacts

Every agent session writes to `.agent-sessions/<ulid>/` with `metadata.json`,
`prompt.md`, `log.md`, `summary.md`. Schema: `PLAN.md` §3.1.

The `recall` CLI that would create these does not exist yet — it lands in
M0-3 (`recall init`) and M0-5 (`recall link-commits`). Until then, hand-create
the directory and stamp `commit_shas` manually after committing.

## Phase 1 scope fence

**Phase 1 is compose-only.** Local Docker Compose stack + the Rust services
and schemas it wires together. That is it.

Do NOT add, in any Phase 1 PR:
- `infra/` directory
- `.github/workflows/deploy.yml`
- Pulumi programs or IaC of any kind
- AWS SDK / `aws-sdk-*` dependencies
- Fargate, ECR, RDS, or any cloud-resource wiring

Those land in Phase 2 behind a separate execution prompt. Reviewers reject
Phase 1 PRs that touch them.
