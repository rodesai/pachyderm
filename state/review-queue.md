# Review queue

## Awaiting review

- branch `recall/query-merge-rerank` @ `74e6984` (M3-4, worker-1). 348 tests (+24). Real merge of semantic + commit branches per PLAN §3.6: union by source_id, score = max(semantic, commit) + 0.1 bonus when both contributed, reason set to "vector"/"commit"/"both". New `S3ExcerptClient` trait + `HttpS3ExcerptClient` (fetch_excerpt returns first ~300 chars of the summary field). Parallel S3 excerpt fetch via `futures::future::join_all`; fetch-error logs + empty-string fallback. `source_id` collapse noted: current prototype uses `session_id` for both semantic document_id + commit-branch session_id; flagged inline for future split. `aws-sdk-s3` + `aws-config` + `futures` added/promoted.
- branch `recall/query-secondary-endpoints` @ `ed7b9be` (M3-5, worker-2). 341 tests (+17). `GET /v1/sessions/{session_id}` and `GET /v1/issues/{repo}/{number}` behind existing auth middleware. Session path streams raw JSON from S3 via new `S3RawClient` trait + `HttpS3RawClient`. 400 on malformed ULID/repo slug; 404 on missing. Issues endpoint is a scaffold returning 404 until the issues-DDB-write path lands (not populated today — flagged as future gap in module docs). Extended `DdbSessionsClient` trait with `get_session_by_id` and `get_issue_by_repo_and_number`.

**Merge-time unification note** (Orchestrator): both branches introduce an S3-reading trait in `query-service/`. M3-4's `S3ExcerptClient` returns summarized excerpts; M3-5's `S3RawClient` returns raw bytes. They serve different purposes (one for merge/rerank decoration, one for streaming full-document reads). **Orchestrator decision**: keep both traits at merge time — different contracts, both cheap, both tested. Just need to reconcile the `AppState` quint-arg constructor once both lib.rs edits land.

## Approved (ready to merge)

(none)

## Needs changes

(none)
