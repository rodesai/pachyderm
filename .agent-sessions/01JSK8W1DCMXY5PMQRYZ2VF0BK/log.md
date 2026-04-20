# Log

## 2026-04-20T12:39:26Z

read CLAUDE.md, cli/src/commands/query.rs, and PLAN.md §3.7 to confirm the flag inventory for M3-6's recall query

## 2026-04-20T12:39:33Z

replaced the Context fetching placeholder in CLAUDE.md with 30 lines covering the PLAN §3.7 quote, a concrete git rev-list/xargs shell-out for repeatable --commits, the --k 10 default and 1..=100 clamp, --include-issues off by default, endpoint and auth env-var precedence, --json for scripted use, and a pointer to GET /v1/sessions/{id} for full-body fetches

## 2026-04-20T12:39:38Z

cargo fmt / clippy --all-targets -D warnings / test --workspace all green — doc-only change, no code touched (382+ tests passed across the workspace)
