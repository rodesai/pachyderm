# Prompt — Worker-3 M4-1

**Task:** Create a new binary crate `issue-poller` that fetches issues from a
GitHub repo via the REST API and writes normalized issue JSON to stdout
(or a configurable sink).

**Scope fence:** just the polling logic + normalization + local-file
watermark + JSON output. M4-2 adds `POST /v1/issues` to the ingestion
service; M4-3 wires this poller to it. Don't touch either in this task.

**Deliverables:**
1. `issue-poller/Cargo.toml` — binary crate inheriting workspace package
   metadata; deps anyhow / thiserror / serde / serde_json / tokio /
   tracing / tracing-subscriber / clap / time. New `reqwest = "0.12"`
   with `rustls-tls` (no native-tls / OpenSSL) promoted to workspace
   deps, with 0.11 fallback if 1.82 MSRV blocks 0.12.
2. Update root `Cargo.toml` — add `issue-poller` to `[workspace.members]`
   and `reqwest` to `[workspace.dependencies]`.
3. `src/main.rs` — clap-derive CLI: `--repo` (strict parse), `--token`
   (env-fallback `GITHUB_TOKEN`), `--watermark` (default
   `./.recall/issue-poller-<repo-slug>.watermark`, URL-encoded slug),
   `--per-page` default 100, `--max-pages` default 10 (error when
   exceeded), `--dry-run`, `--output` default `-` (stdout).
4. `src/lib.rs` — `client`, `normalize`, `watermark`, `poll` modules.
5. `src/client.rs` — `GithubClient` with bearer token + User-Agent,
   `list_issues_page`, X-RateLimit-Remaining/Reset respect, 404 /
   401-or-403 / other-5xx error variants.
6. `src/normalize.rs` — raw GH issue to canonical
   `{issue_number, repo, title, body, state, labels, assignees, author,
   created_at, updated_at, closed_at, html_url, dedupe_key}`; skip PRs.
7. `src/watermark.rs` — `read` (returns None when missing) + `write`
   (atomic tmp-rename, parent dirs).
8. `src/poll.rs` — `run(cfg) -> PollStats`; pages until empty /
   older-than-since / max_pages; advances watermark unless dry-run.
9. Tests: inline unit tests + `tests/poll_integration.rs` with
   `wiremock`. **Never** hit the real GitHub API. Given/when/then,
   `should_*` names.
10. Session artifact at
    `.agent-sessions/01JS8V3WR3KPN4TKQMPR5BVWXY/` (26-char ULID, no
    I/L/O/U, validated via `recall_schema::validate_session_metadata_bytes`).

**Branch:** `recall/issue-poller` from `main` tip `a9cd4bc`.

**Don't:**
- Implement M4-2 (`POST /v1/issues`) or M4-3 (poller-to-ingestion
  wire).
- Use native-tls / system OpenSSL.
- Hit real GitHub in any test.
- Cache GH tokens to disk.
- Exceed max-pages silently.
- Touch `cli/`, `crates/`, `ingestion-service/`, `query-service/`,
  `schemas/`, `compose/`, `.github/`, `state/`.
- Push or open a PR.
