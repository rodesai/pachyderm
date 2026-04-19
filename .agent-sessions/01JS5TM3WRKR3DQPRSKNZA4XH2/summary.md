# Summary — M1-1 compose skeleton + CI workflow stub

Stood up the skeleton for Recall's Phase 1 local infrastructure and its
per-PR CI workflow. No Rust, no cloud. Everything lives under
`compose/` and `.github/workflows/`.

## What shipped

- `compose/docker-compose.yml` defining four services — `minio`
  (pinned `RELEASE.2024-10-13T13-34-11Z`, ports 9000/9001, healthchecked
  via `curl /minio/health/live`, persistent `minio-data` volume),
  `minio-init` (one-shot `minio/mc` that runs `mc alias set` + `mc mb
  --ignore-existing local/recall-ingest local/recall-raw` once MinIO is
  healthy), `dynamodb` (`amazon/dynamodb-local:2.5.2` with `-inMemory
  -sharedDb`, TCP healthcheck via `/dev/tcp`), and `opendata-vector`
  (placeholder `ghcr.io/opendata-oss/opendata-vector:latest` on 7700
  with `/healthz`). One `recall` bridge network; one named volume.
- `compose/README.md` covering bring-up, teardown, full-reset, default
  endpoints + creds, and an explicit note that the `opendata-vector`
  image reference is a best-guess placeholder until M2-3.
- `compose/.env.example` seeding the env vars future Recall services
  will consume, with a do-not-commit header.
- `.github/workflows/ci.yml` with two jobs: `rust` (fmt, clippy,
  workspace test on Rust 1.82.0 via `actions-rust-lang/setup-rust-toolchain@v1`)
  and `compose-smoke` (up -d, wait-for-healthy loop with 60 s deadline,
  down -v). Triggers: `pull_request` -> `main` and `push` on `main`.
  No AWS / OIDC / Pulumi references.
- Session artifact at `.agent-sessions/01JS5TM3WRKR3DQPRSKNZA4XH2/`
  (this file + `metadata.json`, `prompt.md`, `log.md`).

## Key decisions

- Kept `opendata-vector` best-guess image/port; documented the risk in
  both the compose file and the README so M2-3 inherits a clear TODO.
- Used bash `/dev/tcp` for the DynamoDB Local healthcheck because the
  upstream image ships without `curl` or `wget`.
- Pinned `minio/mc` to a specific release (rather than `:latest`) so
  bucket creation is reproducible.

## Validation

`docker` / `docker compose` are not available in this sandbox, so the
compose file was hand-reviewed rather than validated by `compose config`.
The first runner that has docker (the `compose-smoke` CI job, or the
next worker's machine) will catch any schema nits.
