# Log

## 2026-04-19T21:30:30Z

Read EXECUTION.md §5, state/decisions.md, state/blocked.md,
state/review-queue.md. Confirmed main tip f372011 ("recall: mark M1-3
[R] (partial) and queue for review"). Branch tip d9258b5; merge-base
a2ec5d2; 3 commits ahead.

## 2026-04-19T21:31:10Z

Diff stat: 15 files changed, +888/-34. Notable additions:
ingestion-service/src/{ingestor.rs (165), sessions.rs (165), types.rs (+186)},
tests/api.rs (+214). Notable deletions: routes::sessions_stub (-7).
Worker's `state/blocked.md` append documents the edition2024 blocker
with the concrete cargo error message and three resolution options —
out of Reviewer scope per brief.

## 2026-04-19T21:33:40Z

Worktree at /tmp/recall-review-m1-3 (recall/ingestion-sessions-wiring).
`cargo fmt --all -- --check`: clean (no output). `cargo check
--workspace`: PASS (41s, all crates checked including ingestion-service).
This confirms an unconsumed `opendata-ingest = { workspace = true,
git = ... }` declaration does NOT trigger a member-crate compile —
cargo only fetches the git source for the lockfile. Safe to leave
declared per the unblock decision while wiring is deferred.

## 2026-04-19T21:35:50Z

`cargo clippy --workspace --all-targets -- -D warnings`: clean (15s).
`cargo test --workspace`: 161 passed / 0 failed. Matches the worker's
self-reported number and matches the queue entry's "expect 161"
guidance.

## 2026-04-19T21:37:00Z

Validated session artifact .agent-sessions/01JSC1W1RCHWATKPBQMPRNVF0B/
metadata.json via `recall_schema::validate_session_metadata_bytes`:
PASS, session_id 26 chars, matches dir name. Worker's commit_shas
array contains 9146e33 + eadb0c4 (the two stamp commits), correctly
re-stamped via the M0-6 `--append` flag.

## 2026-04-19T21:38:30Z

Inspected source files individually:

- `ingestor.rs` — `RecallIngestor` trait is narrow (single async method
  `ingest_session(Bytes, SessionMetadata) -> Result<String,
  IngestError>`), `Send + Sync + 'static` bound is present and required
  for `Arc<dyn>` in axum State. `IngestError::Backend(String)` is the
  only variant — matches CLAUDE.md "no speculative abstractions". Mock
  uses `Arc<Mutex<MockInner>>` — `.calls()` snapshot + `.fail_with()`
  configurator, both `#[must_use]`. The mock is `pub` (compiled into
  the binary) but it's only constructed in main's `router()` per the
  partial-delivery design — see lib.rs comment.

- `sessions.rs` — Handler validates body-size pre-cap, then header,
  then `SessionIngestRequest::validate` (which re-checks size + magic
  + ULID). `recall_schema::new_ulid` mints `document_id`. 500 path
  emits `tracing::error!(... error = %inner ...)` and returns generic
  `{"error":"ingest_failed"}` — no inner string in the JSON body.

- `types.rs` — `looks_like_tarball` checks gzip magic (offsets 0,1
  for `0x1f 0x8b`) and ustar magic (offsets 257..262 for `b"ustar"`).
  Both correct per POSIX tar header spec. Tests cover gzip-accept,
  ustar-accept, JSON-reject, malformed-ULID-reject, body-over-cap-reject,
  and the magic-byte matrix.

- `lib.rs` — `router()` wires `Arc::new(MockIngestor::new())` as the
  default ingestor (with a doc-comment explaining why). The leading
  comment cites state/blocked.md. `DefaultBodyLimit::max(64 MiB +
  4 KiB)` raises axum's built-in 2 MiB cap so the handler's 413 JSON
  beats axum's silent cutoff. Layered only on `/v1/sessions`, not the
  global router — good scoping.

- `main.rs` — Adds `RECALL_INGESTION_REPO_DEFAULT` env var requirement
  via `anyhow::Context`. Emits `tracing::warn!` at startup explaining
  the MockIngestor stand-in. Wins on observability over a silent fall-
  through.

- `routes.rs` — Removed `sessions_stub` (dead code). `issues_stub`
  retained — explicitly out of scope per worker's prompt + queue note.

No protobuf encoding lives in the diff yet — the
`opendata_ingest::queue::Metadata` mention is in a doc comment only.
Confirms no speculative abstraction.

## 2026-04-19T21:40:00Z

Verdict: APPROVE. The trait seam is the right shape, the partial is
independently merge-worthy, the deferred work (M1-3b) is one file
away. Toolchain decision is the Orchestrator's. No `decisions.md`
entry needed — the "ship a trait seam when the concrete impl is
blocked upstream" pattern is well-trodden and does not warrant a
durable architectural rule. Removed temp worktree; main is clean.

## 2026-04-19T21:41:00Z

Rewrote state/review-queue.md to move the entry to "Approved (ready
to merge)" with a one-line note flagging the `state/blocked.md` touch
(worker edited a state file outside the strict per-task scope, but
the queue entry explicitly licensed it and the brief's prompt.md
called it a "sanctioned exception"). Committing reviewer artifact +
queue update with the trailer.
