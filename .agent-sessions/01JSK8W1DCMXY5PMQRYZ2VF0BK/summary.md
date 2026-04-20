# M5-2 — CLAUDE.md `recall query` kickoff section

Replaced the M5-1 placeholder ("Context fetching — To land in M5-2 once
`recall query` ships. Docs to follow.") inside `## Session artifacts
(dogfood)` with an authoritative 30-line subsection. Doc-only; no code
touched.

The new subsection:

- Quotes `PLAN.md` §3.7 ("At the start of a non-trivial task, run
  `recall query` …") and tells agents to prefer session summaries over
  full logs.
- Shows a concrete `cargo run -p recall-cli -- query` invocation with a
  `git rev-list -n 5 HEAD -- <paths>` shell-out piped through
  `xargs -n1 printf -- '--commits %s\n'` — one `--commits` flag per SHA,
  matching M3-6's repeatable clap signature.
- Notes `git blame -l <file> | awk '{print $1}'` as the single-file
  variant.
- Documents the defaults that matter (verified against
  `cli/src/commands/query.rs`): `--k 10` (clamped `1..=100`),
  `--include-issues` off, `--repo` derived from `git remote get-url
  origin`, endpoint precedence `--endpoint` > `$RECALL_QUERY_URL` >
  `http://localhost:8081`, auth via `$RECALL_QUERY_AUTH_SECRET` (hidden
  `--auth-secret` flag), `--json` for scripted use.
- Points at `GET <endpoint>/v1/sessions/{id}` for full-body fetches of
  highly-relevant hits — no dedicated CLI subcommand exists in M3-6.

Verification: `cargo fmt --check`, `cargo clippy --workspace
--all-targets -- -D warnings`, `cargo test --workspace` all green
(correctness no-op since nothing under `cli/`, `query-service/`, or
`schemas/` was touched). New content measured at 30 lines, matching the
brief's cap. Every documented flag exists in `cli/src/commands/query.rs`;
no invented flags or subcommands.
