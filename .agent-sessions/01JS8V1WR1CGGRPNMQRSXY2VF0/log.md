# Log

## 2026-04-19T17:30:00Z

Branched `recall/cli-log` from main `a9cd4bc`. Read CLAUDE.md, PLAN.md
§3.7, and the three cli source files. Confirmed init/session patterns:
`run()` takes `InitArgs` by value, `session::create` consumes its plan,
`commands/init.rs` is the sole env/git entry point.

## 2026-04-19T17:34:00Z

Implemented `commands/log.rs` with `LogArgs` (positional `message`,
`--file`, `--session`, `--dir`) and a clap `ArgGroup(required=true,
args=[message, file])`. Resolution path: explicit ULID uses
`parse_ulid` + `is_dir`; otherwise delegate to
`session::resolve_latest_session`. Metadata is always read and passed
through `validate_session_metadata_bytes` before the append.

## 2026-04-19T17:36:00Z

Added `session::append_to_log` (opens `log.md` in append+create mode,
writes `\n## <iso8601>\n\n<message>\n`) and
`session::resolve_latest_session` (walks entries, filters by
`parse_ulid(name).is_ok()`, picks max mtime). Inline unit tests cover
timestamp formatting, content preservation, mtime ordering, and
non-ULID skipping.

## 2026-04-19T17:38:00Z

Integration tests extending `cli/tests/integration.rs`: explicit
`--session`, most-recent fallback, empty-sessions reject, ArgGroup
conflict reject, `--file` append. Clippy flagged
`needless_pass_by_value` on `commands::log::run` and
`module_name_repetitions` on `resolve_latest_session`; both silenced
with targeted `#[allow]` matching the pattern `commands/init.rs`
already uses.

## 2026-04-19T17:42:00Z

Full workspace build green: `cargo fmt`, clippy, and
`cargo test --workspace` all pass. Smoke-ran `recall init --tag smoke`
then `recall log "test message"`; `log.md` contains the exact expected
block shape. Removed the smoke session dir before committing.

## 2026-04-19T17:44:00Z

Hand-created this session artifact at `01JS8V1WR1CGGRPNMQRSXY2VF0`
(26 chars, Crockford). Validated `metadata.json` by running `recall log
--session 01JS8V1WR1CGGRPNMQRSXY2VF0 --file /dev/null` successfully
(which exercises `validate_session_metadata_bytes` as its precondition).
This session's `commit_shas` stays `[]` until the second, stamp-only
commit in the follow-up step — then it gets `[<M0-4 commit sha>]`.

## 2026-04-19T17:46:00Z

Stamped `7348113` (the M0-4 commit) into `metadata.json.commit_shas`
and re-validated via `recall log --session 01JS8V1WR1CGGRPNMQRSXY2VF0
--file /dev/null` (exit 0 means the array-of-SHA form still passes the
schema). Committing the stamp as a second, no-amend commit per the task
step 5 rule.
