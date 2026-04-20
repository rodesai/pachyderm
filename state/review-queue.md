# Review queue

## Awaiting review

- branch `recall/claude-md-query-kickoff` @ `61f776f` (M5-2 CLAUDE.md `recall query` kickoff section, owner: worker-1). Doc-only replacement of the M5-1 placeholder. 30 lines of concrete dogfood content: `cargo run -p recall-cli -- query ...` invocation with `$(git rev-list -n 5 HEAD -- <paths> | xargs -n1 printf -- '--commits %s\n')`, default flags documented (`--k 10`, `--include-issues` off, endpoint/auth env vars), "prefer summaries over logs" guidance, pointer to `GET /v1/sessions/{id}` for full fetches. Every flag verified against `cli/src/commands/query.rs`. 382 workspace tests still green (doc-only).
- branch `recall/compose-smoke-e2e` @ `1efa1ec` (M5-3 end-to-end smoke, owner: worker-2). 392 workspace tests (+10). Extends `compose-smoke` binary with the full pipeline: wait for Consumer drain → poll opendata-vector for vector upsert → subprocess `recall query --json` + assert `source_id` match + non-empty excerpt + bounded score → subprocess `recall query --commits <sha>` + assert commit-branch hit. CI `ci.yml` starts query-service as a background process alongside ingestion-service + consumer (SIGTERM→SIGKILL teardown). `vector_preflight` step checks `docker manifest inspect ghcr.io/opendata-oss/opendata-vector` → sets `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` so the S3+DDB smoke still runs if the upstream image is still unpublished. yaml.safe_load validated.
  **Latent bug surfaced for follow-up (M5-3a, tracked on roadmap):** `consumer/src/writer.rs::fan_out_vectors` upserts with attributes `{source_type, document_id, commit_sha}` but query-service's `build_filter_json` always applies `eq(repo == <slug>)`. When opendata-vector eventually ships, the M5-3 step-8 query round-trip will fail because the semantic branch finds nothing. Worker-2 deliberately did not fix in M5-3 scope. M5-3a scheduled.
  **Note for Orchestrator:** upstream opendata-vector image is still unpublished (confirmed via direct registry probe `GET ghcr.io/v2/opendata-oss/opendata-vector/tags/list` → `NAME_UNKNOWN`). So the full exit-gate only lights up when upstream ships the image AND M5-3a lands. Meanwhile the S3+DDB half of the round-trip runs.

## Approved (ready to merge)

(none)

## Needs changes

(none)
