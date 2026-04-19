# Initial prompt

Worker-2 / Task **M5-1a** on branch `recall/cli-init-session-flag`
from main tip `c9fa74b`.

Add an optional `--session <ULID>` flag to `recall init`. The
`2026-04-19` entry in `state/decisions.md` pins session ULIDs to
Orchestrator briefs; today workers have to `init` with a random ULID,
rename the directory, and hand-edit `metadata.json.session_id` — a
three-step dance with recurring typo surface. This flag collapses it
to one command.

## Deliverables

1. `cli/src/commands/init.rs`: add `--session <ULID>` to `InitArgs`.
   Optional. Validate via `recall_schema::parse_ulid` in a clap
   `value_parser` so invalid Crockford / wrong-length input fails at
   argv parse before any filesystem touch. Branch on
   `args.session.as_ref()`: if set, use it as `session_id`; else fall
   back to `recall_schema::new_ulid()`. Keep `InitPlan` and
   `session::create` untouched.
2. Unit tests (inline):
   - `should_accept_valid_explicit_session_ulid`
   - `should_reject_invalid_session_ulid_at_parse_time`
3. Integration tests (`cli/tests/integration.rs`):
   - `should_create_session_dir_at_explicit_ulid_when_session_flag_set`
   - `should_reject_init_when_session_flag_would_overwrite_existing_dir`
4. No `CLAUDE.md` update in this PR — follow-up (M5-1b or folded into
   M5-2).
5. Dogfood the new flag to create this session artifact at
   `.agent-sessions/01JSBV2W2CXR5RKNPMQWXY3VF0/` with tags
   `["worker-2", "phase-1", "m5-1a"]`, then run `log` +
   `summarize --from-log` + hand-edit `summary.md` + `link-commits`.
6. `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings
   && cargo test --workspace` green. Commit
   `recall[M5-1a]: recall init --session <ulid> flag` with the
   Co-Authored-By trailer. SHA-stamp via `recall link-commits`.

## Do NOT

- Revise `CLAUDE.md` (follow-up task).
- Touch anything outside `cli/` and the session dir.
- Change `InitPlan` / `session::create` API.
- Push or open a PR.
