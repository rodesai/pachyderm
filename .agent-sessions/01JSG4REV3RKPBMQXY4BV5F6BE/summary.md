# Tick 013 — dogfood session artifact

**M1-3b** `recall/ingestion-opendata-ingestor-2` @ `74a76c9`: APPROVE. 177/177 tests. fmt/clippy clean. `should_construct_opendata_ingestor_from_env` runs offline (exit 0 confirmed). Prost tags 1..5 stable and match consumer decoder. No secrets logged. `router()` panic message is actionable; `MockIngestor` correctly public for cross-crate test consumption.

**M1-5** `recall/consumer-s3-ddb` @ `f2a8f8e`: APPROVE-WITH-NOTE. 194/194 tests. fmt/clippy clean. S3 -> DDB ordering verified via `should_write_raw_to_s3_before_ddb_row` + partial-state `MockCall { did_s3: true, did_ddb: false }`. Failure cases withhold ack correctly. AWS SDK versions are current stable. No secrets logged.

**Note = CLAUDE.md scope-fence rewrite.** Current wording bans "AWS SDK / `aws-sdk-*` dependencies" which contradicts PLAN.md §3.5 (`s3.put_object` + `ddb.put_item` against MinIO/DDB-Local). Codified in new `decisions.md` entry for durability.

Main left clean at `fb5fb9b`. Worker branches not amended. Temp worktree `/tmp/review-m1-3b` removed.
