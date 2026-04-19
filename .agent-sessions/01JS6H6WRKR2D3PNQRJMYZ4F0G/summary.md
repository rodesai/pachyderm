# M1-1a — CI `compose-smoke` tolerance for unpublished `opendata-vector`

Follow-up from the Reviewer's non-blocking request on M1-1: relaxed the
per-PR `compose-smoke` gate so the unpublished
`ghcr.io/opendata-oss/opendata-vector:latest` placeholder image cannot
red every PR until M2-3 lands real upstream artifacts. Reviewer's
recommended option (a) — exclude from the wait loop, not from the
compose file itself — is what shipped.

**`.github/workflows/ci.yml`** — `compose-smoke` job:

- The wait-for-healthy step now iterates a whitelist
  `required=(recall-minio recall-dynamodb)` instead of all three
  containers. `minio-init` is a one-shot (`mc mb`) and is not gated.
  Step renamed to "Wait for required services to be healthy"; timeout
  and success log lines updated to match.
- Added a new step "Check opendata-vector placeholder (tolerated)"
  marked `continue-on-error: true`. Runs
  `docker compose ps opendata-vector` and `docker inspect
  recall-opendata-vector`, accepts `healthy` or `running`, otherwise
  annotates with `::warning::opendata-vector placeholder image not
  healthy — revisit after M2-3` and exits non-zero. Because of
  `continue-on-error`, the job as a whole still succeeds.
- `Show compose state` and `Tear down (docker compose down -v)` remain
  `if: always()`.
- The `rust` job (fmt / clippy / test) is untouched.

**`compose/docker-compose.yml`** — untouched. The reviewer explicitly
rejected commenting the service out.

**`compose/README.md`** — appended one sentence to the existing
`opendata-vector` bullet under "Assumptions / open items" pointing to
M2-3 and the CI tolerance.

**Tooling.** `actionlint`, `yamllint`, and `act` were all unavailable
in the runner. Fallback: visual review plus `yaml.safe_load` parse of
the rewritten workflow — clean.

**Session artifacts** under
`.agent-sessions/01JS6H6WRKR2D3PNQRJMYZ4F0G/` (truncated from a
27-char typo in the Orchestrator brief — fixed at merge time per the
`decisions.md` ULID policy). Tags lowercase (`worker-2`, `phase-1`,
`m1-1a`) per the schema's tag pattern. First commit's short SHA
stamped into `commit_shas` via a second commit (EXECUTION.md rule:
never amend).
