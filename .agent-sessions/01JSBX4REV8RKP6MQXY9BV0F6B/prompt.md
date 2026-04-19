# Initial prompt

Reviewer / tick-008 on branch `main` at tip `e2a5b47`.

Single queue entry: `recall/cli-init-session-flag` @ `abe6f53` — **M5-1a**
`recall init --session <ulid>` flag (worker-2).

Small PR: adds `Option<String>` `--session` to `InitArgs` so
Orchestrator-pinned ULIDs don't require the init-generate-rename-edit
dance. Worker-2 dogfooded the flag to produce its own session artifact.
Worker also flagged a second ergonomic observation: `link-commits
--since metadata.started_at` can miss a commit made seconds before
`recall init` ran.

Per EXECUTION.md §5:
1. Inspect diff + 3 commits (impl, session artifact, SHA-stamp).
2. Run `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace` on the branch.
3. Checklist: task fit, conventions, code quality, security of
   user-controlled `--session` ULID, scope fence, session artifact validates.
4. M5-1a specifics: reuses `recall_schema::parse_ulid`? argv-parse before
   FS? overwrite rejection actual error? clean skip of `new_ulid()`?
   empty-string edge case?
5. Decide link-commits timing-gap follow-up (A/B/C/D).
6. Approve / Approve-with-note / Request changes / Reject.

Do NOT merge. Do NOT amend worker branch. Leave main clean.
