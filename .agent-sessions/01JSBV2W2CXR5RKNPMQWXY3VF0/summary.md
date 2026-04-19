# Summary

M5-1a: add `--session <ULID>` to `recall init` so Orchestrator-supplied
session ULIDs land in one command instead of the three-step
`init` + rename-dir + hand-edit `metadata.json` dance that the
`2026-04-19` entry in `state/decisions.md` called out.

## What shipped

- New `--session` flag on `InitArgs` with a clap `value_parser` that
  reuses `recall_schema::parse_ulid`. Invalid Crockford Base32 input
  (disallowed `I`/`L`/`O`/`U`, wrong length) fails at argv parsing
  before `recall init` touches the filesystem or shells out to git.
- Good input is normalized to canonical uppercase via `Ulid::to_string`
  so the session directory name always satisfies the schema's
  `^[0-9A-HJKMNP-TV-Z]{26}$` pattern even when the caller typed
  lowercase.
- `run()` branches via `args.session.unwrap_or_else(new_ulid)`; both
  paths feed the same `session_id` into `build_metadata` + session
  creation, so the directory name, `metadata.session_id`, and stdout
  path never diverge.
- `InitPlan` and `session::create` are untouched per the task fence;
  the pre-existing collision guard (refuse to overwrite an existing
  session dir) gives `--session` its safety for free.

## Tests added

- Unit (`cli/src/commands/init.rs`):
  - `should_accept_valid_explicit_session_ulid`
  - `should_reject_invalid_session_ulid_at_parse_time`
    (disallowed `I`/`L`/`U`, 25 chars, 27 chars)
- Integration (`cli/tests/integration.rs`):
  - `should_create_session_dir_at_explicit_ulid_when_session_flag_set`
  - `should_reject_init_when_session_flag_would_overwrite_existing_dir`

## Dogfood

Second dogfood run. `cargo run -p recall-cli -- init --session
01JSBV2W2CXR5RKNPMQWXY3VF0 --tag worker-2 --tag phase-1 --tag m5-1a`
created this session in one command; no directory rename or
`metadata.json` hand-edit was required. Subjectively smoother than
the M5-1 path.

## Build / test

`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
and `cargo test --workspace` all green (138 tests across the
workspace).

## Follow-ups

- `CLAUDE.md` `## Session artifacts` still describes the three-step
  dance. Per the task, that revision is deferred to M5-1b (or folded
  into M5-2's `CLAUDE.md` touch) — intentionally not in this PR.
