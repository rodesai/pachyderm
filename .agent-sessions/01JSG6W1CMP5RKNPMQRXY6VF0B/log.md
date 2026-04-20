# Log

## 2026-04-20T07:17:33Z

M1-6: recall push — tar up session dir, POST to ingestion-service. New cli/src/push.rs (build_tarball pure fn + 3 unit tests), new cli/src/commands/push.rs (PushArgs + run + 3 unit tests), 8 wiremock integration tests in cli/tests/integration.rs. Deps: tar/flate2/wiremock promoted to workspace; cli adds reqwest/bytes/tokio/tar/flate2 + wiremock dev-dep.

## 2026-04-20T07:17:40Z

Determinism: tar entries sorted, mtime/uid/gid zeroed, flate2 Compression::default() (level 6). Entries live at archive root (no top-level dir). Pre-flight checks all 4 files exist before compressing. 64 MiB body cap enforced server-side (unchanged).

## 2026-04-20T07:17:47Z

Test count: 195 baseline → 209 total (14 new: 3 unit build_tarball + 3 unit push subcommand + 8 wiremock integration). cargo fmt + clippy --all-targets -D warnings green. cargo test --workspace green. No live ingestion-service smoke (MinIO absent) — wiremock tests are authoritative per brief.
