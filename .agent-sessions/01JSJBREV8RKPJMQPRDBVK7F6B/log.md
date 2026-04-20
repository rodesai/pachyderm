# Log

## 2026-04-20 — Reviewer tick 017

- Read EXECUTION.md §5, state/decisions.md, state/review-queue.md. Main @ `53a774a`.
- Queue: M3-4 `74e6984` + M3-5 `ed7b9be`, both touching query-service/.
- Cloned main → `/tmp/review-m3-4/repo` and `/tmp/review-m3-5/repo`, checked out each commit.
- M3-4 gates on `/tmp/review-m3-4/repo`:
  - `cargo fmt --all -- --check`: clean.
  - `cargo clippy -p query-service --all-targets -- -D warnings`: clean.
  - `cargo test --workspace`: 348 passed, 0 failed (+24 over main baseline 324).
  - merge.rs unit tests: 10 present (queue said 7; actual coverage is broader —
    union-by-source-id, bonus+max, solo-vector, solo-commit, both-reason, sort-desc,
    truncate-to-k, duplicate-semantic-collapse, bonus-when-semantic-higher,
    merge-commits-union). All cover the PLAN §3.6 math precisely.
  - Reason propagation confirmed: `"vector"` / `"commit"` / `"both"` from the three
    test helpers (should_keep_reason_vector_when_only_semantic_hit, should_keep_
    reason_commit_when_only_commit_hit, should_set_reason_both_when_both_branches_
    contributed).
  - `decorate_with_excerpts`: `join_all` over per-result `fetch_excerpt`; `Ok(None)`
    leaves excerpt empty silently (NoSuchKey == expected steady state), `Err(_)` logs
    a `tracing::warn!` and falls back to empty. Test lock-in:
    `should_decorate_results_with_excerpts_from_s3` +
    `should_leave_excerpt_empty_when_s3_fetch_fails`.
  - `source_id` collapse (semantic.document_id == commit.session_id) — documented
    inline in `routes::decorate_with_excerpts` and flagged in module docs. No test
    depends on the collapse for a correctness assertion; it's just the current
    value passed into `fetch_excerpt`. When they diverge, only the `document_id`
    parameter to `S3ExcerptClient::fetch_excerpt` needs to change; no merge logic
    breaks.
  - `futures = "0.3"` at workspace: necessary. `tokio` does NOT export
    `try_join_all` (that's a `futures` crate function). Even if it did, we want
    `join_all` semantics — collect all outcomes even when some fail — not the
    short-circuit-on-first-Err semantics of `try_join_all`. The per-result `match
    outcome` in the handler would be dead code under try-semantics. Choice is
    correct as-is.
- M3-5 gates on `/tmp/review-m3-5/repo`:
  - `cargo fmt --all -- --check`: clean.
  - `cargo clippy -p query-service --all-targets -- -D warnings`: clean.
  - `cargo test --workspace`: 341 passed, 0 failed (+17 over main baseline 324).
  - `fetch_raw_by_key` is used by BOTH endpoints: `sessions_endpoint.rs:126` (key
    assembled from DDB-returned `repo` + `session_id`) and `issues_endpoint.rs:129`
    (key read directly off `IssueDetail.s3_key` per PLAN §3.5). NOT speculative.
    `fetch_raw_document` is a pure convenience wrapper that builds the key and
    calls `fetch_raw_by_key`; only the mock's tests call it. Both are kept because
    the sessions endpoint can't use the 4-tuple form cleanly (document_id != session_id
    in general; TODO documented), while the issues endpoint gets its explicit
    `s3_key` from DDB. Keeping both methods is sensible — clear intent at callsites.
  - `DdbSessionsClient` now carries three methods. In the module docs (lines 138-145)
    worker-2 consciously chose to extend rather than split into
    `SessionReadClient` + `IssueReadClient`. Rationale: all three are reads of
    the same DDB connection (sessions base table + commit_to_sessions GSI), and
    the production impl shares a single `aws_sdk_dynamodb::Client`. Splitting now
    would require two `Arc`s on `AppState` for what is operationally one resource.
    Acceptable. If M4-x adds a literal second DDB table (recall_issues), the
    split lands at that point.
  - 400-on-malformed input: session_id uses `recall_schema::parse_ulid` — good,
    reuses the canonical validator from M0-2. Repo slug uses inline validation:
    empty-segment rejection + '/' and '..' path-traversal rejection. NO
    schema-level validator for repo slugs in recall-schema. For the current PR
    scope that's acceptable — it catches the obvious malformed cases and the
    real security concern (path traversal). A stronger pattern
    (`^[a-zA-Z0-9_.-]+$`) would be nice-to-have but is out of scope for M3-5.
  - Issues endpoint: scaffold-only until Consumer writes `recall_issues` rows;
    production always resolves to `Ok(None)` → 404. Module docs and task brief
    both flag this clearly. Tests exercise the `Some(...)` path via the mock.
    Acceptable scaffold per the queue note.
- Session-artifact validation for both PRs:
  - M3-4 `.agent-sessions/01JSJAW1XMRGS6RKNPMQRTV8BC/`: 4 files, ULID valid (26 chars).
  - M3-5 `.agent-sessions/01JSJAW2XMEDS7RKNPMQRTV9BD/`: 4 files, ULID valid (26 chars).
- Cross-branch merge preview:
  - `AppState`: M3-4 adds `s3_client: Arc<dyn S3ExcerptClient>`; M3-5 adds
    `s3_raw_client: Arc<dyn S3RawClient>`. Post-merge: 6 fields
    (auth + embedder + vector_client + ddb_client + s3_client + s3_raw_client).
    Orchestrator updates the `AppState::new` signature to take 6 args.
  - `router()`: M3-4 modifies `post_context` wiring; M3-5 adds two GET routes.
    Trivial text union.
  - `Cargo.toml`: both add `aws-sdk-s3` (same version, workspace dep). M3-4
    additionally adds `futures` workspace dep; M3-5 adds `recall-schema` as a
    local path dep. No overlap conflict — just a union.
  - `ddb_client.rs`: M3-4 carries the single-method trait; M3-5 carries the
    three-method extended trait. Orchestrator takes M3-5's version (superset).
- Verdict: Approve both.
- Orchestrator ULID typo: brief asked me to use `01JSJBREV8RKPJMQPRDBVK7F6BM`
  (27 chars); valid ULID is 26. Trimmed final `M` → `01JSJBREV8RKPJMQPRDBVK7F6B`.
  Per decisions.md (2026-04-19: "Session ULIDs are Orchestrator-supplied…"), this
  is approve-with-note territory — flagging in this log and the final summary.
- Candidate decisions.md entry: "S3 read paths get separate traits when contracts
  differ" — the two S3 clients (`S3ExcerptClient` returning truncated text via
  `fetch_excerpt`; `S3RawClient` returning raw `Bytes` via `fetch_raw_by_key`)
  serve genuinely distinct contracts. Excerpt is lossy+bounded+JSON-aware; raw
  is verbatim bytes. Merging them into one `S3DocumentClient` (as worker-2's
  module docs speculated) would force one to carry the other's contract.
  Worth codifying as a future-Reviewer prior.
