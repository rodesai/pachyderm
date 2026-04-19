# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/ingestion-sessions-wiring` @ `d9258b5` (M1-3 **partial**, owner: worker-1) — **APPROVED** by Reviewer tick-010. 161 workspace tests pass; `cargo fmt`/`cargo clippy --workspace --all-targets -- -D warnings`/`cargo test --workspace` all green in temp worktree (removed). The partial ships the `RecallIngestor` trait + `MockIngestor` + `IngestorState` + `POST /v1/sessions` handler + 7 named integration tests + unit tests. Trait shape is narrow (single `ingest_session(Bytes, SessionMetadata) -> Result<String, IngestError>`, `Send + Sync + 'static`), tarball magic checks (`0x1f 0x8b` at 0/1; `ustar` at 257..262) are correct, the 64 MiB cap is defensively enforced both at axum's extractor (`DefaultBodyLimit::max(MAX + 4 KiB)`) and in-handler so the structured 413 JSON beats axum's bare cutoff, the 500 path logs the inner error via `tracing::error!` and returns generic `{"error":"ingest_failed"}` (asserted by `should_return_500_when_ingestor_fails`). Session artifact `.agent-sessions/01JSC1W1RCHWATKPBQMPRNVF0B/` validates via `recall_schema::validate_session_metadata_bytes`. No protobuf encoding speculation — the `opendata_ingest::queue::Metadata` reference lives in a doc comment only. The unconsumed `opendata-ingest` workspace dep was confirmed safe (cargo only fetches the lockfile entry on Rust 1.82, no compile attempt). **Note for Orchestrator merge:** worker also appended a fresh entry to `state/blocked.md` describing the `edition2024 / Rust 1.85` toolchain decision they owe; that entry is in scope per the worker brief's "state/blocked.md is a sanctioned exception" carve-out and travels with the merge. The toolchain decision itself (bump to ≥1.85 vs SHA pin vs vendor) remains for the Orchestrator to surface to the human — Reviewer does not decide it. M1-3b follow-up (one new file `ingestion-service/src/opendata_ingestor.rs` + a one-line swap of `MockIngestor` for `OpendataIngestor` in `lib.rs::router`) is trivial once the toolchain lifts; the trait seam was the right choice.

## Needs changes

(none)
