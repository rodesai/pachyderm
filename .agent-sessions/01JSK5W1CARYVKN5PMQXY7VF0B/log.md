# Log

## 2026-04-20T11:19:44Z

M3-6: branching from main 5d82ceb; reading CLAUDE.md, PLAN.md §3.7, query-service/src/types.rs + routes.rs, cli/src/cli.rs, push.rs, link_commits.rs, git.rs. Baseline test count 365. Plan: scaffold cli/src/commands/query.rs with local type redefinitions of ContextRequest/ContextResponse/ContextResult, mirror the push.rs runtime+reqwest pattern, add clap plumbing, 5 unit + 9 integration tests via wiremock.

## 2026-04-20T11:29:27Z

Built cli/src/commands/query.rs (569 lines): QueryArgs struct with SHA regex + k 1..=100 at parse-time, repo from origin via git::origin_repo_slug, local wire-compatible redefinitions of ContextRequest/ContextResponse/ContextResult. Mirrors push.rs's resolve_endpoint > env > default pattern, same one-shot tokio current-thread runtime, same handle_response 2xx/4xx/5xx split. Unit tests: 8 pass + 1 ignored (cwd-race seam). Integration: 9 new wiremock tests. Renamed 3 to should_query_* to avoid name collision with push tests. Clippy clean after switching push_str(&format!) to writeln! and hand-picking score table to avoid usize-as-f32. Total 382 passing vs 365 baseline = +17.

## 2026-04-20T11:29:37Z

Design choice: redefined types locally rather than path-dep on query-service. The alternative (add query-service = { path = "../query-service" } to cli/Cargo.toml) would invert the dependency DAG — the CLI is upstream of services, not downstream. Redefining the 3 structs (ContextRequest/ContextResponse/ContextResult) matches the wire contract exactly; any future field drift surfaces as an immediate serde_json::from_slice failure in the integration tests. Worth the ~40 lines of duplication. Smoke test: 'recall query ... --endpoint http://localhost:19999' returns a clear 'Connection refused' error chain through the anyhow context.
