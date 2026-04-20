# Summary

Reviewer tick 014 drained all three wave-16 entries. Ran
fmt/clippy/tests against detached worktrees for each branch; all
three green with test counts matching worker claims (M1-6 209,
M4-2b 200, M2-3 215).

**M1-6 `recall/cli-push` — approved.** Deterministic tarball
(sorted entries, zeroed mtime/uid/gid, pinned gzip level) with a
dedicated determinism test. `RECALL_INGESTION_AUTH_SECRET` is
redacted in every observable path: `hide = true` keeps `--auth-secret`
out of `--help` entirely, `hide_env_values = true` stops clap from
echoing values on error, no call site debug-prints `PushArgs`.
413 handling: non-zero exit + server body surfaced on stderr;
server cap (64 MiB in M1-3) is the authoritative gate. Eight
wiremock tests cover 202 / 401 / 413 / custom endpoint / timeout /
Authorization header / X-Recall-Session-Id header / gzip magic
bytes via a `Match` closure. No real HTTP in the test suite. Dep
promotion (tar/flate2/wiremock to workspace) is justified and
isolated.

**M4-2b `recall/ingestion-issues-real` — approved.**
`RecallIngestor` gains `ingest_issue(Bytes, IssueMetadata)` —
shape symmetric with `ingest_session` as specified. Parallel prost
`IssueIngestMetadata` (tags 1..5 mirror `SessionIngestMetadata`)
pins `type = "issue"` at the struct level so callers cannot
mis-discriminate. `IssueIngestRequest` now derives `Serialize`; the
handler re-serializes to canonical JSON before handoff, and test
`should_store_normalized_issue_json_in_ingestor_call` confirms
unknown client fields are dropped at the canonicalization boundary.
The M4-2a 501 `issues_stub` is deleted; `routes.rs` references it
only in doc comments. 500 path leaks no internal detail. Response
shape includes a freshly-minted 26-char ULID `document_id`.

**M2-3 `recall/consumer-embed-vector` — approved.** Thin
reqwest-based `HttpVectorClient` behind a `VectorClient` trait,
rolled because upstream's `opendata-vector` Rust lib pulls SlateDB
+ full storage stack. Upstream HTTP contract grounded on upstream's
`server/request.rs` (`JsonWriteRequest`, `rename_all = camelCase`)
and `response.rs` (body sniffer requires `application/protobuf+json`
for ProtoJSON parsing). Confidence: reasonable, confirmable against
upstream's source, not hand-wave. Per-commit fan-out follows
PLAN §3.8 option (b): N×M vectors (chunk-major), single-vector
fallback when `commit_shas` is empty. Pipeline order S3 → embed →
vector → DDB; failure at any step withholds the ack (same
leaky-orphan tradeoff as M1-5 — M2-5 addresses). `Entry.chunk_source`
defaults to `SessionLogChunk`; worker's "safe superset" note holds
functionally (TokenWindow collapses to 1 chunk for short bodies),
though the emitted `source_type` attribute would still read
`session_log_chunk` until M1-3b routes the discriminator from
per-entry metadata — follow-up is named, not lost.

**Cross-branch:** no root-Cargo.toml field overlap across the
three. Only M1-6 touches workspace deps; M4-2b + M2-3 extend service
manifests only. Merge order M1-6 → M4-2b → M2-3 (already noted by
the Orchestrator) remains safe.

**decisions.md:** added entry
`2026-04-20: Roll thin HTTP clients when upstream's Rust lib is too
heavy` to codify the M2-3 pattern as a reusable rule.

Worktrees `/tmp/review-m16`, `/tmp/review-m42b`, `/tmp/review-m23`
removed. Main clean. `review-queue.md` rewritten with all three in
`## Approved (ready to merge)` and `## Needs changes` empty.
