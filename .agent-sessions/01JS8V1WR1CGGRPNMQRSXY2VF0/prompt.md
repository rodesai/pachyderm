# Prompt

## Worker-1 / M0-4 — `recall log` subcommand

Extend the `cli` crate shipped in M0-3 with a second subcommand, `recall log`,
that appends a timestamped message to `log.md` of a resolved session
directory. Session resolution: explicit `--session <ulid>` or the
most-recently-modified valid-ULID-named subdirectory under
`<repo_root>/<dir>/`. Message source: positional arg or `--file <path>`,
mutually exclusive via a clap `ArgGroup`. Validate `metadata.json` against
the frozen session schema before every append so a stale or off-schema
artifact fails loud.

Deliverables: `cli/src/commands/log.rs`, `Log(LogArgs)` variant + dispatch in
`cli/src/cli.rs`, `append_to_log` + `resolve_latest_session` helpers in
`cli/src/session.rs`, four unit tests + five integration tests. `cargo fmt`,
`cargo clippy --workspace --all-targets -- -D warnings`, and
`cargo test --workspace` all green. Smoke-run `recall init` + `recall log`
locally before committing.

## Resolved role

Worker-1 execution of wave-4 task M0-4 on branch `recall/cli-log`, branched
from `main` at `a9cd4bc`. Parent session: `01JS8R4RCHW4TKN5QMPR6BV1AX`
(orchestrator tick 004 that assigned this wave).
