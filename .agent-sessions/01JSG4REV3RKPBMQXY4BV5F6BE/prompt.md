# Reviewer tick 013 — drain M1-3b + M1-5

Queue (two entries):

1. `recall/ingestion-opendata-ingestor-2` @ `74a76c9` — **M1-3b** OpendataIngestor real wiring (worker-1). Re-take after M0-8 unblock. 177 tests.
2. `recall/consumer-s3-ddb` @ `f2a8f8e` — **M1-5** Consumer S3+DDB wiring (worker-3). 194 tests. Also pulls `aws-sdk-s3` / `aws-sdk-dynamodb` / `aws-config` — flags a CLAUDE.md scope-fence wording tweak (fence intent was "no cloud wiring" not "no SDK libraries"; MinIO + DDB-Local use the same SDK clients per PLAN.md §5.1).

Per EXECUTION.md §5: inspect diffs, run `cargo fmt --check` / `cargo clippy -D warnings` / `cargo test --workspace` in temp worktrees. Decide per branch (approve / approve-with-note / request changes / reject). Write verdicts into `state/review-queue.md`. Leave main clean. Do not merge.
