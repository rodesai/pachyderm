# Log — M1-1 compose skeleton + CI workflow stub

## 2026-04-19 — orientation

- Worktree at `/home/ubuntu/pachyderm/.claude/worktrees/agent-a0b91c0a`
  started on branch `worktree-agent-a0b91c0a` off `main`
  (tip `61b8439 agent execution/plan`). Created task branch
  `recall/compose-skeleton`.
- Read `PLAN.md` cover to cover with extra attention to §5 (Local
  Infrastructure) and §6 (Phased Roadmap). Key constraints:
  Phase 1 is compose-local only; no Pulumi, no AWS SDK, no `infra/`.
  CI is a single `ci.yml` doing cargo + compose integration.
- Confirmed `state/`, `Cargo.toml`, `schemas/` are out of scope for this
  task — they belong to sibling M1 tasks.

## Tooling availability

- `docker` and `docker compose` are **not** installed in this sandbox.
  Therefore I cannot run `docker compose -f compose/docker-compose.yml
  config` to validate the YAML. I hand-checked the file instead:
  indentation, service references, healthcheck syntax, and the
  `depends_on` condition form all match the Compose v2 schema.
- No `yamllint` / `docker`-less alternative is on PATH either; noting
  this as an explicit limitation so the orchestrator can spot-check in
  an environment that has docker before M1-2 starts building on top of
  it.

## Decisions

- **MinIO tag**: `minio/minio:RELEASE.2024-10-13T13-34-11Z` as suggested
  by the task prompt.
- **mc tag**: pinned `minio/mc:RELEASE.2024-10-08T09-37-26Z` (paired to
  the same MinIO release train) rather than `:latest` to keep the
  one-shot bucket creation reproducible.
- **opendata-vector**: kept `ghcr.io/opendata-oss/opendata-vector:latest`
  and port 7700 per task prompt; flagged as a guess in both the compose
  file's inline comment and the README. `compose up` of the other
  services will still succeed even if that one image 404s on pull.
- **DynamoDB healthcheck**: the `amazon/dynamodb-local` image has no
  `curl`/`wget`; used bash `/dev/tcp/localhost/8000` for a portable TCP
  probe.
- **Network + volume**: single `recall` bridge network, single
  `minio-data` named volume. All services attach to the network at the
  service level so they resolve each other by name.
- **CI rust version**: pinned `1.82.0` per prompt. Jobs run on
  `ubuntu-latest`; `docker compose` ships preinstalled on GH's Ubuntu
  runners, so `compose-smoke` needs no extra setup step.
- **CI wait loop**: 60s deadline polling `docker inspect` for the
  `.State.Health.Status` of each service; fail closed with `ps` + `logs
  --tail=100` dumped for debuggability.

## Out-of-scope checks

- Did not create `state/tick-001.md`, `EXECUTION.md` edits, or any Rust
  file. Stayed inside `compose/`, `.github/`, `.agent-sessions/`.

## Commit plan

1. First commit (`recall[M1-1]: compose skeleton + CI workflow stub`)
   stages the five deliverables and an empty `commit_shas` in
   `metadata.json`.
2. Second commit stamps the first commit's SHA into `metadata.json` per
   EXECUTION.md's "do NOT amend" rule.
