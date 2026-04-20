# Initial prompt

Worker-1 — Task M1-3b (re-take). Branch `recall/ingestion-opendata-ingestor-2` from `main@2ae1faa`.

Land the production `OpendataIngestor` behind the existing `RecallIngestor` trait seam, wire it into `ingestion-service`'s `router()` via a new `RECALL_S3_BUCKET_INGEST` env var, and keep the 7 `MockIngestor`-driven integration tests in `tests/api.rs` green. Prior M1-3b session (`01JSCA1W1RCHWBRKNPMQRNTVF0`) stopped correctly on the rustc-1.88 duration_constructors blocker; M0-8 bumped the toolchain to 1.94 so upstream now compiles.

See task brief in the worker harness for full deliverables + artifact ID constraints.
