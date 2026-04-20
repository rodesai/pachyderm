Reviewer tick 015 — drain wave-17.

Three branches in `state/review-queue.md`:
1. `recall/query-semantic-branch` @ `68674f6` — M3-2 Query Service semantic branch (worker-1). 256 tests (+22).
2. `recall/consumer-commit-gsi` @ `3e33ed1` — M2-4 DDB fan-out + commit_to_sessions GSI (worker-2). 242 tests (+8).
3. `recall/poller-ingestion-sink` @ `3759de9` — M4-3 poller → ingestion HTTP sink (worker-3). 247 tests (+13).

Per EXECUTION.md §5: inspect diff, run gates in temp worktrees, confirm task fit / conventions / security / scope fence / session artifacts.

M3-2 specific: confirm upstream search contract against opendata commit de7dbd9; verify k*3 over-fetch; verify session_log_chunk excluded; verify AppState migration preserves M3-1 tests.
M2-4 specific: verify DDB schema + GSI projection matches PLAN §3.5; verify TooManyCommits test asserts variant; sanity-check sentinel; verify ensure_tables idempotency.
M4-3 specific: field-for-field NormalizedIssue → IssueIngestRequest; IssueSink trait shape; auth-secret redaction; idempotency claim.

Cross-branch check: Cargo.lock diff minimality; merge order independence.
