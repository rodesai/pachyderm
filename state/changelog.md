# Changelog

One line per merged PR: `YYYY-MM-DD <task> <PR#> <short summary>`.
Written by the Orchestrator on merge. This is the canonical record
of what has actually shipped during the Phase 1 loop.

Phase 1 note: `<PR#>` is a local branch ref + short SHA since the
sandbox has no `gh` CLI and no authenticated remote.

2026-04-19 M0-0 recall/bootstrap-cargo-workspace@0d86543 — Cargo workspace manifest (resolver=2, toolchain 1.82.0, shared [workspace.dependencies]), placeholder recall-common crate, CLAUDE.md conventions, .gitignore, rust-toolchain.toml
2026-04-19 M0-1 recall/schema-session-v1@a646277 — Draft 2020-12 JSON Schema for session metadata + 5 validation fixtures (2 valid, 3 invalid) + README
2026-04-19 M1-1 recall/compose-skeleton@534bfe8 — docker-compose.yml (minio + buckets init + dynamodb-local + opendata-vector placeholder) + .env.example + ci.yml (rust + compose-smoke jobs, no cloud creds)
2026-04-19 M0-2 recall/schema-validator-crate@e8e3d23 — crates/recall-schema with jsonschema-backed validate_session_metadata_bytes, SessionMetadata struct, ULID helpers; 8 tests green
2026-04-19 M1-1a recall/ci-vector-tolerance@ca033ab — ci.yml compose-smoke wait loop gates only minio/dynamodb; opendata-vector check moved to a continue-on-error step until M2-3
2026-04-19 M1-2 recall/ingestion-service-skeleton@e50a7ec — ingestion-service/ crate (axum 0.7 + /healthz + bearer-auth middleware with subtle constant-time + 501 stub for /v1/sessions); 5 integration tests green; Cargo.lock pinned for rustc 1.82 compat
2026-04-19 M0-3 recall/cli-init@85bb1f7 — cli/ crate with `recall init` subcommand: generates ULID, probes git for repo slug + branch, builds + validates SessionMetadata via recall-schema, writes .agent-sessions/<ulid>/{metadata,prompt,log,summary}; 18 tests green
2026-04-19 M2-2 recall/chunker@9afb72d — crates/recall-chunk with SingleChunk + TokenWindow (tiktoken-rs cl100k_base, 1000-token/100-overlap); promotes Chunk/ChunkSource into recall-common with snake_case serde matching PLAN.md §3.5; 15 tests green
2026-04-19 M2-1 recall/embedder-mock@539d585 — crates/recall-embed with async Embedder trait + EmbedError + MockEmbedder (sha256+ChaCha20 seed → f32 → L2-norm); Orchestrator-rebased onto recall_common::{Chunk, ChunkSource}; 9 tests green
2026-04-19 M0-4 recall/cli-log@bf62c7a — cli/ `log` subcommand: resolves session dir (explicit --session or most-recent-mtime), validates metadata via recall-schema, appends ISO-8601-timestamped block to log.md; 9 new tests (65 workspace)
2026-04-19 M3-1 recall/query-service-skeleton@500104d — query-service/ crate (axum 0.7 + /healthz + POST /v1/context stub returning empty results; AuthState Debug redacted; port 8081); 10 integration tests green
2026-04-19 M4-1 recall/issue-poller@907da1f — issue-poller/ crate (reqwest 0.11 rustls-tls, GithubClient with bearer auth + rate-limit handling, normalize skipping PRs, file-backed since watermark, JSONL output); 16 wiremock tests; 91 workspace tests total
2026-04-19 M0-5 recall/cli-summarize@1fdb833 — cli/ `summarize --from-log` stub: resolves session, extracts first-line-per-timestamped-section bullets from log.md into summary.md with review-before-committing banner; 8 new tests (100 workspace)
2026-04-19 M4-1a recall/github-client-debug-redact@01bc1a1 — drops derived Debug on GithubClient; manual fmt::Debug prints `token: "<redacted>"`; 1 new test
2026-04-19 M4-2a recall/ingestion-issues-stub@4266c50 — POST /v1/issues endpoint with IssueIngestRequest + 6-variant validation (repo slug, RFC-3339 timestamps, dedupe_key byte-equality); 501 stub until M4-2b; 10 new tests (117 workspace total)
2026-04-19 M0-6 recall/cli-link-commits@2e6d3c0 — cli/ `link-commits` subcommand: accepts SHAs on argv (regex-validated against schema $defs/commit_sha) or computes via `git log --since=metadata.started_at`; --append union+dedupe vs default replace; atomic .tmp+fsync+rename; post-stamp re-validate; 12 new tests (134 workspace). Closes the M0 CLI stable.
2026-04-19 M5-1 recall/claude-md-session-workflow@82e82a6 — CLAUDE.md gains "Session artifacts (dogfood)" section (~80 lines) documenting init/log/summarize/link-commits flow, dogfood rules, and an M5-2 placeholder; worker-1 dogfooded the full M0 CLI to produce its own session artifact; no Rust changes, 134 workspace tests remain green.
2026-04-19 M5-1a recall/cli-init-session-flag@66f1ad6 — `recall init --session <ulid>` flag: clap value-parser via recall_schema::parse_ulid; collapses the Orchestrator-pinned-ULID workflow from 3 steps to 1; 4 new tests (138 workspace).
2026-04-19 M5-1b recall/cli-link-commits-all-on-branch@eded923 — `recall link-commits --all-on-branch`: derives SHAs from `git merge-base <main-branch> HEAD` + `git rev-list --reverse --no-merges`; ArgGroup mutex vs positional SHAs / `--since`; `--main-branch` with `rev-parse --verify` pre-flight; CLAUDE.md dogfood section revised to use `--session` + `--all-on-branch` as worker-PR defaults; 9 new tests (147 workspace).
2026-04-19 M1-3 recall/ingestion-sessions-wiring@d0c6aac — POST /v1/sessions wiring (partial): RecallIngestor trait + MockIngestor + IngestorState plumbing + axum handler with tarball magic detection (gzip + ustar), 64 MiB defensive body cap, X-Recall-Session-Id header validation; 14 new tests (161 workspace). Real opendata_ingest::Ingestor wire-up deferred to M1-3b pending toolchain decision (state/blocked.md).
2026-04-19 M0-7 recall/toolchain-bump-185@b197fb4 — rust-toolchain 1.82 → 1.88: drops all 8 prior cargo-update-precise workarounds (clap/time/uuid/idna_adapter/reserve-port/getrandom/indexmap/async-compression), reqwest 0.11→0.12.28, wiremock =0.6.2→0.6.5, once_cell→std::sync::LazyLock, two clippy 1.85+ lint fixes, stale edition-2024 comments scrubbed from ingestion-service src + blocked.md entry moved to Resolved; 161 workspace tests still green.
2026-04-19 M1-4 recall/consumer-skeleton@dcb5ce8 — consumer/ crate (bin+lib): ConsumerConfig::from_env, BatchSource trait seam (insulates tests from opendata-ingest::Collector), tokio_util CancellationToken-driven run_forever, SIGTERM/SIGINT handlers, 15 new tests (176 workspace); compose note that containerization lands later.
