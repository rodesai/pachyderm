# Initial prompt

Reviewer tick 006. Single entry in the review queue:
`recall/cli-link-commits` @ `4ea27a3` (M0-6 `recall link-commits`
subcommand, owner: worker-1). Closes the M0 CLI stable.

Per EXECUTION.md §5: inspect (git log / show / diff), run on a
throwaway worktree (`cargo fmt --check`, `cargo clippy --workspace
--all-targets -D warnings`, `cargo test --workspace`), checklist the
task-fit / conventions / code / security / scope / artifact, and
decide approve / approve-with-note / request-changes / reject.

Specific focus areas: default-path using `metadata.started_at` as
`--since`; `--append` replace-vs-union semantics; `--since` ISO-8601
parse; SHA regex `^[0-9a-f]{7,40}$`; post-stamp re-validate; atomic
write via `.tmp` + rename; `--session` resolution (explicit vs
latest-mtime).

Do NOT merge. Do NOT amend worker branches. Main worktree clean at
the end.
