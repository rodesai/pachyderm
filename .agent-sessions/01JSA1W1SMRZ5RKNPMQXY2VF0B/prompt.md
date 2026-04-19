# Initial prompt

Task M0-5 on branch `recall/cli-summarize`: ship the non-AI `recall summarize --from-log` stub. `main` tip is `652392d`.

Deliverables:

- `cli/src/commands/summarize.rs`: `SummarizeArgs` with `--session`, `--dir`, `--from-log` (required), `--overwrite`. Resolve session via `session::resolve_latest_session` or explicit `--session`, validate `metadata.json` via `recall_schema::validate_session_metadata_bytes`, delegate to `session::summarize_log`.
- `cli/src/session.rs`: `pub fn summarize_log(session_dir, overwrite) -> Result<PathBuf>` wrapping read -> transform -> write. Deterministic transform: count `^## YYYY-MM-DDTHH:MM:SSZ$` headings, extract first non-empty body line of each as a bullet, emit summary with ISO-8601 "generated on" banner. Empty log gets a friendly pointer at `recall log`.
- Wire `Summarize(SummarizeArgs)` into `cli/src/cli.rs`.
- Unit + integration tests, `should_*` naming, given/when/then structure.
- Session artifact at `.agent-sessions/01JSA1W1SMRZ5RKNPMQXY2VF0B/` with the four files; tags `["worker-1", "phase-1", "m0-5"]`; branch `recall/cli-summarize`.

No network calls, no Claude, no API keys. The AI-assisted path lands in a later task.
