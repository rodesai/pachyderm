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

**Orchestrator-supplied ULIDs.** When the Orchestrator hands you a 26-char
ULID in your task brief, pass it through with `--session <ulid>`:

```
cargo run -p recall-cli -- init --session 01JSBY1W1CMBRKNPMQRXY3VF0B --tag worker-1
```

The session directory is named after the pinned ULID and
`metadata.session_id` matches in one shot — no `init` + `mv` + `sed`
three-step dance. The `--session` value-parser rejects malformed ULIDs at
argv time, so a typo fails loudly before anything touches the filesystem.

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
cargo run -p recall-cli -- link-commits --all-on-branch [--append]
```

For a worker PR on a feature branch, `--all-on-branch` is the default
ergonomic choice. It derives SHAs from `git rev-list --reverse --no-merges
<merge-base(HEAD, main)>..HEAD` — every commit on your branch past main, in
the order you committed them, independent of wall-clock timestamps. Pair it
with `--append` so re-running the command merges with existing
`commit_shas` and no-ops when the SHAs are already known. The branch's
main-branch name defaults to `main`; use `--main-branch <NAME>` for repos
that call it `master` or `trunk`.

Alternative source-of-truth strategies (mutually exclusive via a clap
`ArgGroup`):

- **Explicit SHAs.** Pass positional `<sha>...` (each matching
  `^[0-9a-f]{7,40}$`). Overrides the derivation entirely — useful when
  cherry-picking specific commits into a session that crosses branches.
- **Custom window with `--since`.** `--since <rfc3339>` (or bare, no flag)
  runs `git log --format=%H --since=<cutoff> HEAD`. Defaults to
  `metadata.started_at` when no flag is set. Advanced: the `started_at`
  cutoff post-dates any commit made seconds before `recall init` ran, so
  prefer `--all-on-branch` for the worker-PR case; `--since` is for custom
  windows that don't align with a branch's lifetime.

`--append` unions any derivation into the existing `commit_shas` instead of
replacing — existing entries keep their positions, new ones are appended in
order. Without `--append`, the list is replaced wholesale.

**Dogfood rules.**

- Don't edit session files with `cat >` or `sed` — go through the CLI so
  the `recall-schema` validator runs.
- ULIDs are Orchestrator-supplied for Worker/Reviewer/Orchestrator sessions
  (26-char Crockford Base32, no `I`/`L`/`O`/`U`); let `recall init` generate
  them otherwise.
- Don't delete existing session dirs; a future nightly cleanup job handles
  retention (`PLAN.md` §3.2).
- `log` / `summarize` / `link-commits` all re-validate `metadata.json`
  before writing, so any of them doubles as a no-op revalidator if a
  hand-edit ever slipped in. `recall link-commits --all-on-branch
  --append` is the cleanest of the three — `--append` merges with existing
  and no-ops when SHAs are already known.

**Schema reference.** `schemas/session.v1.json` is the frozen v1 contract
(`$defs` for ULID + `commit_sha` shapes). The M0-2 validator crate
`recall-schema` is reusable library code: downstream services that need to
validate a session dir should depend on it rather than reimplement.

**Context fetching.** Per `PLAN.md` §3.7: "At the start of a non-trivial
task, run `recall query` …". POST your task prompt before writing code,
read the top results, and prefer session summaries over full logs — only
fetch a full log when a summary looks highly relevant.

```
cargo run -p recall-cli -- query "<prompt>" \
    $(git rev-list -n 5 HEAD -- <relevant-dirs> | xargs -n1 printf -- '--commits %s\n')
```

`git rev-list -n 5 HEAD -- <paths>` (or `git blame -l <file> | awk '{print $1}'`)
is the commit-branch scoping hint — a handful of recent SHAs touching the
files you're about to edit. `--commits` is repeatable (one SHA per flag
occurrence), so shell-expand one `--commits <sha>` per line.

Flags that matter (authoritative list: `cli/src/commands/query.rs`):

- `--k 10` is the default; clamped to `1..=100` at parse time.
- `--include-issues` is off by default; pass it to fold GitHub issues in.
- `--repo owner/name` is derived from `git remote get-url origin` when
  omitted; override with the flag or `$RECALL_QUERY_REPO`.
- Endpoint: `--endpoint` > `$RECALL_QUERY_URL` > `http://localhost:8081`
  (compose default).
- Auth: `$RECALL_QUERY_AUTH_SECRET` (the `--auth-secret` flag is hidden so
  the secret stays out of `/proc/<pid>/cmdline`).
- `--json` re-emits the raw `ContextResponse` for piping into `jq`.

For the full body of a highly-relevant hit, fetch
`GET <endpoint>/v1/sessions/{id}` directly — no dedicated CLI subcommand
yet.

## Phase 1 scope fence

**Phase 1 is compose-only.** Local Docker Compose stack + the Rust services
and schemas it wires together. That is it.

Do NOT add, in any Phase 1 PR:
- `infra/` directory
- `.github/workflows/deploy.yml`
- Pulumi programs or IaC of any kind
- AWS cloud wiring — real AWS accounts, IAM roles, real S3 buckets,
  real DynamoDB tables, ECR, Fargate, RDS, Secrets Manager, or any
  other resource backed by AWS billing
- Any code path that requires real cloud credentials at runtime

AWS SDK **client libraries** (`aws-sdk-s3`, `aws-sdk-dynamodb`,
`aws-config`) pointed at compose-local MinIO / DynamoDB-Local via
endpoint-URL overrides **are in scope** — PLAN.md §3.5 and §5.1
prescribe exactly this shape for the Consumer's S3 puts and DDB row
writes. The fence is about "no AWS cloud wiring", not "no SDK
libraries."

Those Phase-2 items land behind a separate execution prompt.
Reviewers reject Phase 1 PRs that touch them.
