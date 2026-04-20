# Initial prompt

Worker-3, task M4-3 on branch `recall/poller-ingestion-sink` (cut from main
tip `839ea78`).

M4-1 wrote normalized issue JSON to a file/stdout sink. M4-3 adds an HTTP
sink that POSTs each normalized issue to the ingestion-service's
`/v1/issues` endpoint with the expected bearer auth.

## Deliverables

1. `issue-poller/src/sink.rs` new module with:
   - `pub trait IssueSink: Send + Sync { async fn write(&self, issue: &NormalizedIssue) -> Result<(), SinkError>; }`.
   - `FileSink` (JSONL to stdout or file path).
   - `HttpSink { client, endpoint, auth_secret, timeout }` — POST to
     `<endpoint>/v1/issues` with `Authorization: Bearer <secret>` +
     `Content-Type: application/json`. 202 -> Ok. Non-2xx ->
     `SinkError::Upstream { status, body }`. NO retry-on-transient.
   - `MockSink` for tests.

2. `issue-poller/src/main.rs`:
   - `--sink FILE|HTTP` flag.
   - `--ingestion-endpoint` (env `RECALL_INGESTION_URL`, default
     `http://localhost:8080`).
   - `--ingestion-auth-secret` (env `RECALL_INGESTION_AUTH_SECRET`,
     `hide = true`, `hide_env_values = true`), required when
     `--sink HTTP`.
   - `--http-timeout-secs <N>` default 30.

3. Dedupe: rely on the M4-1 `dedupe_key` — no separate dedupe in `HttpSink`.

4. Tests:
   - Migrate the M4-1 tests to the new sink trait shape.
   - New tests in `issue-poller/tests/http_sink.rs` (wiremock):
     `should_post_issue_to_ingestion_endpoint_with_auth`,
     `should_fail_on_401_from_ingestion`,
     `should_fail_on_500_from_ingestion`,
     `should_fail_on_timeout`,
     `should_serialize_issue_to_ingestion_service_contract_shape`,
     `should_include_auth_bearer_header`,
     `should_fail_when_http_sink_endpoint_unreachable`.
   - Unit in `sink.rs`:
     `should_write_all_issues_via_mock_sink_in_order`,
     `should_propagate_mock_sink_error_to_poll_loop`.

5. Session artifact at `.agent-sessions/01JSHS3W3HPSD8RKNPMQRT4VF2/`.

## Do NOT

- Retry-on-transient logic (M4-3b).
- Change `NormalizedIssue` shape.
- Hit real ingestion-service or real GitHub.
- Touch other crates / services (except this crate's own files).
- Push or open a PR.
