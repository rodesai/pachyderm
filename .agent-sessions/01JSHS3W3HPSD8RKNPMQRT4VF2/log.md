# Log

## 2026-04-20T08:11:05Z

M4-3 — wire poller HTTP sink. Split poll.rs sink trait into sink.rs with FileSink/HttpSink/MockSink. Async IssueSink trait. IssueSink::write POSTs to /v1/issues with Bearer auth. NormalizedIssue -> IssueIngestRequest is a field-for-field serde match (no translation layer needed).

## 2026-04-20T08:11:13Z

cargo fmt + clippy --workspace --all-targets -- -D warnings: green. cargo test --workspace: 247 passed (was 234 baseline, +13 new = 2 sink unit + 7 http_sink integration + 4 URL/debug sanity). All 7 spec-required http_sink tests pass. Original 16 M4-1 tests migrated to new IssueSink/Arc shape.

## 2026-04-20T08:12:25Z

summary.md finalized; metadata.json revalidated.
