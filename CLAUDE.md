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

## Session artifacts (dogfood)

Every agent session writes structured artifacts to
`.agent-sessions/<session-ulid>/`: `metadata.json`, `prompt.md`, `log.md`,
`summary.md` (schema: `PLAN.md` §3.1, JSON Schema: `schemas/session.v1.json`).
Recall ingests these, so dogfooding the CLI from day one means every Phase-1
build commit ships its own searchable session and seeds the corpus.

**Start of session.** Generate the four files:

```
cargo run -p recall-cli -- init [--agent claude-code] [--tag <tag>]...
```

`recall init` mints a ULID via `recall_schema::new_ulid`, pre-populates all
four files, validates `metadata.json` against `schemas/session.v1.json`, and
prints the session-dir path to stdout (tracing diagnostics go to stderr).
Shell-expand with `$(cargo run -p recall-cli -- init ...)`. Optional flags:
`--model`, `--parent <parent-ulid>`, `--dir` (repo-relative, defaults to
`.agent-sessions`). `--agent` / `--model` also read `RECALL_AGENT` /
`RECALL_MODEL` from the environment.

**During work.** Append a timestamped block to `log.md`:

```
cargo run -p recall-cli -- log "<message>"
cargo run -p recall-cli -- log --file <path>
```

Exactly one of the positional `message` or `--file` is required. `--session
<ulid>` selects a specific session; otherwise the newest-by-mtime valid-ULID
subdirectory under `.agent-sessions/` is used. `metadata.json` is
re-validated before every append.

**Before the first commit.** Draft `summary.md` from the log:

```
cargo run -p recall-cli -- summarize --from-log
```

Deterministic, non-AI-assisted: extracts the first non-empty line of each
timestamped `log.md` section as a bullet. `--from-log` is required in this
release; the AI-assisted path is explicitly additive in a later task, so
invocations without it error out pointing at the future path. `--overwrite`
is required to replace a `summary.md` that already has user content. Review
and hand-edit the generated bullets into a proper summary before committing.

**After each commit.** Stamp git SHAs into `metadata.commit_shas`:

```
cargo run -p recall-cli -- link-commits
```

Default: runs `git log --format=%H --since=<cutoff> HEAD` where `<cutoff>`
is `metadata.started_at` (override with `--since <rfc3339>`) and
replace-writes the resulting list wholesale. Pass positional SHAs to
override the git-log derivation (each must match `^[0-9a-f]{7,40}$`).
`--append` unions the derived list into the existing `commit_shas` instead
of replacing — existing entries keep their positions, new ones are appended
in order.

**Dogfood rules.**

- Don't edit session files with `cat >` or `sed` — go through the CLI so
  the `recall-schema` validator runs.
- ULIDs are Orchestrator-supplied for Worker/Reviewer/Orchestrator sessions
  (26-char Crockford Base32, no `I`/`L`/`O`/`U`); let `recall init` generate
  them otherwise.
- Don't delete existing session dirs; a future nightly cleanup job handles
  retention (`PLAN.md` §3.2).
- If `metadata.json` ever needs a hand-edit, re-run `recall link-commits
  --session <ulid> --append` against the session to re-validate as a
  non-destructive side effect (the `--append` union is a no-op when no new
  SHAs landed). `log` / `summarize` / `link-commits` all re-validate
  `metadata.json` before writing, so pick the one that's closest to a no-op
  for your state.

**Schema reference.** `schemas/session.v1.json` is the frozen v1 contract
(`$defs` for ULID + `commit_sha` shapes). The M0-2 validator crate
`recall-schema` is reusable library code: downstream services that need to
validate a session dir should depend on it rather than reimplement.

**Context fetching.** `recall query` (semantic + commit branches, top-k
ranked results) lands in M5-2 once the Query Service wiring in M3-6 ships.
Docs to follow.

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
