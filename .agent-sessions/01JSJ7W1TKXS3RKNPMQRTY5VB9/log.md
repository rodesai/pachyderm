# Log

## 2026-04-20T09:09:59Z

M3-3: Query Service commit branch. Adds DdbSessionsClient trait + HttpDdbClient (aws-sdk-dynamodb query + batch_get_item pattern) + MockDdbSessionsClient, commit_branch::run_commit_branch with normalized coverage score = matched_commits.len() / requested.len(), and tokio::join! in post_context to run semantic + commit concurrently. truncate_to_k helper concatenates for now; M3-4 replaces with real merge/rerank.

## 2026-04-20T09:10:07Z

Test coverage: 300 workspace tests green (baseline 277 + 23 new). 55 query-service tests total (26 lib + 29 integration). Added 8 new tests: should_return_empty_commit_results_when_commit_shas_empty, should_return_commit_hits_from_ddb_gsi_when_commits_provided, should_score_sessions_by_commit_coverage, should_dedupe_sessions_across_commit_hits, should_filter_commit_hits_by_repo, should_return_500_when_ddb_query_fails, should_run_semantic_and_commit_branches_concurrently, should_truncate_to_k_results.

## 2026-04-20T09:10:15Z

Deferred per task brief: M3-4 merge/rerank (concat + truncate only here, TODO(M3-4) comment in routes.rs), M3-5 secondary endpoints, M3-6 recall query CLI. No real DDB hit — MockDdbSessionsClient drives tests.
