# Initial prompt

## M5-1 — CLAUDE.md session artifact workflow

Worker-1. Branch `recall/claude-md-session-workflow` from `main` tip
`92e03c6`. Doc-only task: append a `## Session artifacts (dogfood)`
section to `CLAUDE.md` that teaches agents the
`init → log → summarize → link-commits` flow. Scope is the four-
subcommand M0 stable; `recall query` (M5-2) and `recall push` (M1-6)
are explicitly deferred.

Dogfood the doc I'm writing: use `recall init` / `log` / `summarize` /
`link-commits` to produce this session artifact. Brief pins session
ULID `01JSBT1W1CMXY3RKNPMQVF0BPW`; the CLI picks a random ULID, so
path (a) is: run `recall init`, rename the generated dir, update
`session_id`, then re-run `recall log --session <ULID>` to confirm
validation still passes.
