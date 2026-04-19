# Summary

Shipped the non-AI `recall summarize --from-log` stub on branch `recall/cli-summarize` (from main tip `652392d`).

New subcommand `recall summarize` (in `cli/src/commands/summarize.rs`) takes `--from-log` (clap-required), optional `--session <ULID>`, `--dir` (default `.agent-sessions`), and `--overwrite`. It resolves the target session (explicit ULID or newest-by-mtime via the existing `session::resolve_latest_session`), schema-validates `metadata.json` before touching anything, and delegates to a new `session::summarize_log`.

The core transform in `cli/src/session.rs` is pure and deterministic: walk `log.md` line-by-line, recognize `## YYYY-MM-DDTHH:MM:SSZ` headings exactly (non-timestamp `##` headings are ignored), take the first non-empty body line of each section as a bullet, and assemble a summary with an ISO-8601 UTC "generated on" banner. Empty logs yield a one-paragraph pointer at `recall log`. The overwrite guard trims trailing whitespace and compares to `# Summary`, matching the spec's one-byte-newline leniency for the init stub.

Five `should_*` unit tests (bullets, empty log, refuse-without-flag, overwrite-when-flagged, ignore-non-timestamp-headings) plus three integration tests (happy path, missing `--from-log`, latest-session fallback). `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` all green. No network calls, no LLM, no API keys — the AI-assisted path lands in a later task.
