# Recall local compose stack (Phase 1)

This directory holds the Docker Compose stack that powers Recall's Phase 1
local development and CI environments. Everything runs on a single
`recall` bridge network so the Recall services added in later milestones
can reach their dependencies by service name (`minio`, `dynamodb`,
`opendata-vector`).

Phase 1 is **local-only**: no AWS, no Pulumi, no cloud credentials.
`PLAN.md` §5 has the full rationale.

## Bring up

```sh
docker compose -f compose/docker-compose.yml up -d
```

On first boot this pulls images, starts MinIO, creates the `recall-ingest`
and `recall-raw` buckets via the one-shot `minio-init` container, starts
DynamoDB Local, and starts the placeholder `opendata-vector` container.

## Tear down

```sh
# Stop containers, keep volumes.
docker compose -f compose/docker-compose.yml down

# Full reset: stop containers, drop volumes (MinIO state wiped).
docker compose -f compose/docker-compose.yml down -v
```

## Endpoints

| Service          | URL                             | Notes                                          |
|------------------|---------------------------------|------------------------------------------------|
| MinIO S3 API     | http://localhost:9000           | `minioadmin` / `minioadmin`                    |
| MinIO console    | http://localhost:9001           | `minioadmin` / `minioadmin`                    |
| DynamoDB Local   | http://localhost:8000           | `-inMemory -sharedDb` (state lost on restart)  |
| opendata-vector  | http://localhost:7700           | See assumption below                           |

## Buckets

`minio-init` creates these on every boot (idempotent, `--ignore-existing`):

- `recall-ingest` — opendata-ingest staging.
- `recall-raw` — Consumer-written immutable raw docs.

## `.env`

`.env.example` lists the environment variables future Recall services
will read. Copy it to `.env` (also in this directory) and edit locally;
**never commit a populated `.env`**.

```sh
cp compose/.env.example compose/.env
```

## Assumptions / open items

- **`opendata-vector` image tag.** The upstream
  [opendata-oss/opendata](https://github.com/opendata-oss/opendata)
  organization has not yet published a container image for
  `opendata-vector` as of M1-1. We provisionally pin
  `ghcr.io/opendata-oss/opendata-vector:latest` and expose port 7700.
  Both the image reference and the port will almost certainly need to be
  revised when M2-3 lands and the upstream tags a real release. Until
  then, expect the `compose up` to fail on that one service when pulling
  — MinIO + DynamoDB will still come up cleanly and are sufficient for
  M1-2's work. CI's `compose-smoke` job currently ignores the health of
  the `opendata-vector` service because the upstream image is unpublished;
  M2-3 will flip this to required once the real image exists.
- **DynamoDB Local is in-memory.** State is wiped on container restart;
  that matches Phase 1's "reset is cheap" posture.
- **MinIO volume.** `minio-data` persists across `down`; use `down -v`
  for a clean slate.
