# Session log — M1-1a

- Worktree was on `worktree-agent-a13400cb` at `61b8439` (pre-bootstrap).
  Created `recall/ci-vector-tolerance` from main's tip `7030ade` so the
  M1-1 compose + CI workflow files would be visible to edit.
- Read `.github/workflows/ci.yml` end-to-end. Current wait loop iterates
  all three containers (`recall-minio`, `recall-dynamodb`,
  `recall-opendata-vector`) and requires `healthy` on each. `minio-init`
  is a one-shot, so it was already excluded from the wait whitelist.
- Read `compose/docker-compose.yml` to confirm service names. The
  `opendata-vector` service uses `container_name: recall-opendata-vector`
  and has a curl-based healthcheck on `http://localhost:7700/healthz`
  that will never pass while the upstream image is unpublished.
- Read the Reviewer's `summary.md` under
  `.agent-sessions/01JS5TR4REVWRP0KMQXY3BV5F6/` — confirmed option (a)
  was the recommendation: exclude from wait-for-healthy, do not touch
  the compose file.
- Edited the wait step:
  - Renamed to "Wait for required services to be healthy".
  - `required=(recall-minio recall-dynamodb)` — opendata-vector dropped.
  - Kept the 60s deadline, 3s poll cadence, and docker-inspect health
    fallback (returns `none` if the service has no healthcheck).
  - Updated the timeout + success log lines to say "required services".
- Added a new step "Check opendata-vector placeholder (tolerated)" with
  `continue-on-error: true`. Runs `docker compose ps opendata-vector`
  and `docker inspect` on `recall-opendata-vector`, accepts either
  `healthy` or `running` (the container may be up without a passing
  healthcheck), and otherwise emits the required workflow warning
  `::warning::opendata-vector placeholder image not healthy — revisit
  after M2-3`. Exits non-zero so the step is visibly "failed" in the
  UI but the job continues because of `continue-on-error`.
- Left `Show compose state` + `Tear down` as `if: always()` per brief.
- Left the `rust` job untouched.
- Updated `compose/README.md` — appended a single sentence to the
  existing `opendata-vector` bullet under "Assumptions / open items":
  "CI's `compose-smoke` job currently ignores the health of the
  `opendata-vector` service because the upstream image is unpublished;
  M2-3 will flip this to required once the real image exists."
- `actionlint` was not available (`which actionlint` → exit 1). Neither
  was `yamllint` or `act`. Fell back to visual review plus
  `python3 -c "import yaml; yaml.safe_load(...)"` which parsed the
  workflow without error.
- Validated the schema tag pattern `^[a-z0-9][a-z0-9-_]{0,63}$` against
  `worker-2`, `phase-1`, `m1-1a` — all three match. Wrote session
  artifacts (this file, `metadata.json`, `prompt.md`, `summary.md`).
- Will commit `.github/workflows/ci.yml`, `compose/README.md`, and the
  new session dir under one commit, then stamp the SHA in a second
  commit (EXECUTION.md rule: never amend).
- Note: the `session_id` supplied in the task brief
  (`01JS6H6WRKR2D3PNQRJMYZ4F0G1`) was 27 characters; the schema's ULID
  pattern requires exactly 26. Worker honored the brief's explicit
  value rather than silently mutating it, flagged to the Reviewer, who
  approved-with-note. Orchestrator fixed at merge time by truncating
  to `01JS6H6WRKR2D3PNQRJMYZ4F0G` (first 26 chars — all still valid
  Crockford Base32) and renaming the session directory. See
  `state/decisions.md` entry "2026-04-19: Session ULIDs are
  Orchestrator-supplied…" for the durable rule.
