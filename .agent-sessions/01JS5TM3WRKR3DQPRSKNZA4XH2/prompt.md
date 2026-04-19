# Initial prompt

Worker-3, Phase 1 RLM loop, task **M1-1** on branch
`recall/compose-skeleton`.

Create five deliverables and nothing else:

1. `compose/docker-compose.yml` — Phase 1 local stack with services
   `minio` (pinned tag, healthchecked, ports 9000/9001, `minio-data`
   volume), `minio-init` (`minio/mc` one-shot that creates the
   `recall-ingest` and `recall-raw` buckets), `dynamodb`
   (`amazon/dynamodb-local:2.5.2`, `-inMemory -sharedDb`, TCP healthcheck
   on 8000), `opendata-vector` (placeholder
   `ghcr.io/opendata-oss/opendata-vector:latest`, port 7700, HTTP
   `/healthz`). One `recall` bridge network, one `minio-data` volume.
2. `compose/README.md` — up/down, endpoints, reset, and a note that the
   `opendata-vector` image tag is a guess that M2-3 must revisit.
3. `compose/.env.example` — placeholder vars
   (`RECALL_INGESTION_AUTH_SECRET`, `RECALL_S3_*`, `RECALL_DDB_ENDPOINT`,
   `RECALL_VECTOR_ENDPOINT`, `RUST_LOG`) with a do-not-commit header.
4. `.github/workflows/ci.yml` — two jobs, `rust` (fmt/clippy/test on
   Rust 1.82.0) and `compose-smoke` (up, wait-for-healthy with 60s
   backoff, down -v). Triggers: `pull_request` → `main` and
   `push` on `main`. No AWS/OIDC secrets.
5. `.agent-sessions/01JS5TM3WRKR3DQPRSKNZA4XH2/{metadata,prompt,log,summary}.md`
   session artifact.

Do **not** write Rust, touch `state/`, or add anything Phase-2-shaped
(Pulumi, `infra/`, `deploy.yml`, AWS SDK).
