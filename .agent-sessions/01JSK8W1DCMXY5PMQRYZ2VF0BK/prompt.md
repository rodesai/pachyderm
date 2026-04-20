# M5-2 — CLAUDE.md additions: `recall query` in session kickoff

Replace the M5-1 placeholder subsection ("## Context fetching — To land in
M5-2 once `recall query` ships.") inside `## Session artifacts (dogfood)`
with the authoritative dogfood content.

Prescribe `recall query "<prompt>"` at session start (quoting PLAN §3.7),
show the concrete command with a repeatable `--commits` shell-out, and
document the defaults that matter: `--k 10`, `--include-issues` off by
default, endpoint from `$RECALL_QUERY_URL`, auth from
`$RECALL_QUERY_AUTH_SECRET`. Tell agents to prefer summaries over logs and
only fetch a full session via `GET /v1/sessions/{id}` when a summary looks
highly relevant. Mention `--json` for scripted use. Be terse (≤ 30 lines),
match the existing doc tone.

Doc-only. No invented flags or subcommands. No PR. Dogfood +
`link-commits --all-on-branch --append` after the commit lands.
