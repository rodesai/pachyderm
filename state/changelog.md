# Changelog

One line per merged PR: `YYYY-MM-DD <task> <PR#> <short summary>`.
Written by the Orchestrator on merge. This is the canonical record
of what has actually shipped during the Phase 1 loop.

Phase 1 note: `<PR#>` is a local branch ref + short SHA since the
sandbox has no `gh` CLI and no authenticated remote.

2026-04-19 M0-0 recall/bootstrap-cargo-workspace@0d86543 — Cargo workspace manifest (resolver=2, toolchain 1.82.0, shared [workspace.dependencies]), placeholder recall-common crate, CLAUDE.md conventions, .gitignore, rust-toolchain.toml
2026-04-19 M0-1 recall/schema-session-v1@a646277 — Draft 2020-12 JSON Schema for session metadata + 5 validation fixtures (2 valid, 3 invalid) + README
2026-04-19 M1-1 recall/compose-skeleton@534bfe8 — docker-compose.yml (minio + buckets init + dynamodb-local + opendata-vector placeholder) + .env.example + ci.yml (rust + compose-smoke jobs, no cloud creds)
