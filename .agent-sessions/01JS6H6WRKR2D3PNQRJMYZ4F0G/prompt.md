# Task M1-1a: CI `compose-smoke` tolerance for unpublished `opendata-vector`

Worker-2, Phase 1 RLM loop, branch `recall/ci-vector-tolerance`.

Follow-up from the Reviewer's `[request-changes, non-blocking]` note on
M1-1: the upstream `ghcr.io/opendata-oss/opendata-vector:latest` image is
not yet published, so the `compose-smoke` wait loop would fail on every
PR until M2-3. The reviewer explicitly recommended option (a): exclude
`opendata-vector` from the required-healthy gate, but keep the service
wired in `docker-compose.yml`.

Deliverables:

1. Edit `.github/workflows/ci.yml` — the `compose-smoke` job's wait
   step. Iterate a whitelist of required services (`minio`,
   `dynamodb`). `minio-init` is a one-shot (`mc mb`) and not required
   to reach `healthy`. Add a separate `continue-on-error: true` step
   after the wait loop that runs `docker compose ps opendata-vector`
   and annotates the run with
   `::warning::opendata-vector placeholder image not healthy —
   revisit after M2-3`. Teardown stays unconditional. Do NOT weaken
   the `rust` job.
2. Update `compose/README.md` — one-sentence note under "Assumptions"
   pointing to M2-3 and the CI tolerance.
3. Write session artifact under
   `.agent-sessions/01JS6H6WRKR2D3PNQRJMYZ4F0G/` with
   `metadata.json`, `prompt.md`, `log.md`, `summary.md`. Tags
   lowercase (`worker-2`, `phase-1`, `m1-1a`) to satisfy the schema's
   tag pattern.

Do NOT comment out `opendata-vector` in `docker-compose.yml`. Do NOT
touch any crate, `compose/.env.example`, `schemas/`, or `state/`. Do
NOT add Pulumi, `infra/`, `deploy.yml`, or AWS SDK deps (Phase 2
only).

Commit message: `recall[M1-1a]: CI compose-smoke tolerance for
unpublished opendata-vector`. Stamp the first commit SHA into
`commit_shas` via a second commit (never amend).
