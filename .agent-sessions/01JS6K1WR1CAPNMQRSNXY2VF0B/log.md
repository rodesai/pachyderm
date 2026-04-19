# Log

## 2026-04-19 — M0-3 `recall init`

- Checked out `recall/cli-init` from `main` (945f96a).
- Scaffolded `cli/` crate: `Cargo.toml` with `recall-schema`, workspace
  `anyhow`/`thiserror`/`serde`/`serde_json`/`tracing`/`tracing-subscriber`,
  and new workspace deps `clap = { version = "4", features = ["derive", "env"] }`
  and `time = { version = "0.3", ... }`. Added `"cli"` to workspace members and
  promoted the two new deps to `[workspace.dependencies]`. Dev-dep `tempfile`.
- `src/main.rs`: tiny, initializes `tracing_subscriber` to stderr and parses
  `Cli` → `recall_cli::run`. Wrote tracing to stderr so stdout can stay clean
  for the printed session-dir path.
- `src/cli.rs`: `Cli` + `Command::Init(InitArgs)`. Kept the enum minimal;
  future waves will add variants in their own PRs (no placeholder variants
  left behind — task spec explicitly forbids those).
- `src/git.rs`: three `std::process::Command` helpers. Picked subprocess over
  `git2` to avoid the C dep (task spec nudged toward this). `parse_origin_slug`
  covers HTTPS/HTTP, `git@host:…`, and `ssh://git@…/…`, strips trailing `.git`,
  rejects malformed URLs so the caller can fall back to `local/<basename>`.
- `src/session.rs`: pure constructor. `create(InitPlan)` serializes the
  metadata, re-validates via `recall_schema::validate_session_metadata_bytes`
  (belt-and-braces against future struct/schema drift), refuses to overwrite,
  writes the four stub files.
- `src/commands/init.rs`: owns env/git state. ISO-8601 formatter pinned to
  seconds precision + literal `Z` so `format: date-time` never sees sub-second
  noise. Tag validator enforces the schema's `^[a-z0-9][a-z0-9-_]{0,63}$` at
  parse time (clap value_parser) so bad tags fail before we shell out to git.
- Tests:
  - Unit (14): HTTPS/SSH slug parsing, `.git` strip, absolute-dir refusal,
    tag validation, metadata schema-validation round-trip, ISO-8601 format,
    and a `parse_origin_slug` sanity check at the init-command layer.
  - Integration (4) using `tempfile`: create real session dir, no-origin
    fallback, not-in-git-repo refusal, duplicate-dir guard (invokes
    `session::create` directly against a pre-created dir since the
    natural ULID-collision path is statistically unreachable).
  - Chose `tempfile` + raw `std::process::Command` over `assert_cmd` —
    fewer dev-deps, and the assertions here are straightforward.
- Fixed two clippy nits: `#[allow(clippy::module_name_repetitions)]` on
  `InitArgs` (the name is pinned by the task), and destructured `plan` in
  `session::create` to consume the `InitPlan` visibly.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace` all green.
- Smoke: `RECALL_AGENT=claude-code cargo run -p recall-cli -- init --tag smoke
  --tag test` from inside this worktree produced
  `.agent-sessions/01KPHW0CPG8RZ69HXAJRB6MZRN/` with all four files and
  schema-valid `metadata.json`. Cleaned it up before committing.
- Hand-wrote this session artifact under the literal ULID from the brief
  (`01JS6K1WR1CAPNMQRSNXY2VF0B`, 26 chars, no I/L/O/U).
