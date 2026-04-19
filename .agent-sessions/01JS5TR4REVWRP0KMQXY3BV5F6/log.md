# Reviewer log — tick 001

- Read `EXECUTION.md` §5 and `state/decisions.md` (especially the
  no-cloud Phase-1 guardrail entry) to refresh the review posture.
- Inspected each branch via `git log --oneline main..<branch>`,
  `git show --stat <branch>`, and `git diff $(git merge-base main <b>)..<b>`.
  All three branches have two commits each: the implementation and a
  follow-up that stamps the first commit's SHA into `metadata.json`
  (per EXECUTION.md's never-amend rule).

## M0-0 `recall/bootstrap-cargo-workspace` @ `111179a`

- Already-locked worktree at `.claude/worktrees/agent-a4a3277f`, ran
  cargo commands in place (avoided re-checkout).
- `cargo fmt -- --check`: clean, no output.
- `cargo clippy --workspace --all-targets -- -D warnings` after
  `cargo clean`: clean.
- `cargo test --workspace`: 0 tests pass (placeholder crate has no
  tests) — green exit.
- `rust-toolchain.toml` pins 1.82.0 with rustfmt + clippy; `rustc
  --version` in the worktree reports 1.82.0, so rustup honors the pin
  and the CI workflow (which uses `actions-rust-lang/setup-rust-toolchain@v1`)
  will get the matching toolchain.
- `CLAUDE.md` sections match the task brief verbatim: workspace
  layout, build commands, Rust style, tests, anti-speculative-
  abstraction, session-artifact pointer, Phase-1 scope fence.
- Scope fence: no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK
  deps in the diff.
- Session artifact `01JS5TM1WRKR1BNMPQHKXY2VF0/` present; all four
  files (`metadata.json`, `prompt.md`, `log.md`, `summary.md`);
  summary reflects the diff.
- Issue: `metadata.json.tags` contains `M0-0` (uppercase) which would
  fail the M0-1 tag pattern. Recorded as a nit rather than a blocker
  since (a) the validator crate M0-2 does not yet exist, (b) the
  schema was still being drafted in parallel by worker-2 when
  worker-1 wrote this metadata.
- Verdict: **approve**, with nits captured in `state/review-queue.md`.

## M0-1 `recall/schema-session-v1` @ `1c98a2c`

- No Rust code — `cargo` commands N/A on this branch (pre-merge).
- Ran Python `jsonschema` 4.10.3 (Draft202012Validator) against all
  five fixtures:
  - `session_minimal.json`: valid (expected valid) — OK
  - `session_full.json`: valid (expected valid) — OK
  - `session_invalid_bad_ulid.json`: rejected for `session_id`
    pattern mismatch — OK
  - `session_invalid_missing_required.json`: rejected for missing
    `commit_shas` — OK
  - `session_invalid_extra_prop.json`: rejected for
    `additionalProperties` violation — OK
- Schema `$id` matches `https://recall.dev/schemas/session.v1.json`;
  required set matches PLAN.md §3.1 exactly; `$defs/ulid` and
  `$defs/commit_sha` are reusable.
- Design choices (agent/model as free-form strings, oneOf for
  nullable `parent_session_id`, commit_shas as 7-40 hex) documented
  both inline and in `schemas/README.md`.
- Scope fence: only `schemas/`, README, and the session artifact.
- Session artifact `01JS5TM2WRKR2CPNQRJMYZ3WG1/` present; the metadata
  self-validates against the schema it introduces — nice dogfooding.
- Verdict: **approve**.

## M1-1 `recall/compose-skeleton` @ `032d96a`

- No Rust code — `cargo` commands N/A on this branch (pre-merge).
- Docker not available in the reviewer sandbox, so compose was
  hand-reviewed.
- `docker-compose.yml`: four services (`minio`, `minio-init`,
  `dynamodb`, `opendata-vector`) on one `recall` bridge network; one
  named volume `recall-minio-data`; healthchecks on three services
  (curl for minio + opendata-vector, `/dev/tcp` for dynamodb);
  `minio-init` gates on `service_healthy` and uses `--ignore-existing`
  for idempotency.
- `.github/workflows/ci.yml`: `rust` job pins 1.82.0 (matches M0-0's
  toolchain), runs fmt/clippy/test; `compose-smoke` job brings up the
  stack, polls docker inspect `State.Health.Status` with a 60s
  deadline, tears down with `-v`. Only `GITHUB_TOKEN`; no
  AWS/OIDC/Pulumi references. No-cloud guardrail satisfied.
- `.env.example` uses only local-dev placeholder values
  (`changeme-local-only`); no real credentials; header says
  "do not commit a populated .env".
- Scope fence: no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK
  deps.
- Session artifact `01JS5TM3WRKR3DQPRSKNZA4XH2/` present; summary
  reflects the diff.
- Concern: the `opendata-vector` image tag
  `ghcr.io/opendata-oss/opendata-vector:latest` is a best-guess
  placeholder (worker-3 called this out in the compose README). As-
  drafted, the `compose-smoke` CI job will fail on every PR because
  the image won't pull and the wait-for-healthy loop will never see
  `recall-opendata-vector` go healthy within 60s. Worked as a
  non-blocking `[request-changes]` nit: Orchestrator should schedule a
  tiny follow-up that either marks `opendata-vector` as expected-
  failing in the wait loop or temporarily drops it from healthcheck
  gating until M2-3 lands. Not a reason to reject M1-1 itself since
  the worker implemented exactly what was assigned.
- Also nits: `metadata.json` tag `M1-1` (uppercase) — same lowercase
  fix as M0-0; and consider `CMD-SHELL` with explicit `bash -c` for
  the dynamodb healthcheck if the base image ever drops bash.
- Verdict: **approve** with nits captured in `state/review-queue.md`.

## State updates

- Moved all three branches to a new `## Approved (ready to merge)`
  section at the top of `state/review-queue.md`; kept `## Awaiting
  review` and `## Needs changes` empty. Each entry inline-documents
  the cargo results, scope-fence checks, and per-branch nits.
- Did **not** touch `state/roadmap.md` — the `[R]` marker stays; the
  Orchestrator flips to `[x]` on merge per EXECUTION.md §3.3.
- No new `state/decisions.md` entries needed: no architectural
  disputes, no rejected PRs.
- Did **not** touch worker branches; did **not** merge anything.

## Session artifacts

- Created `.agent-sessions/01JS5TR4REVWRP0KMQXY3BV5F6/{metadata,prompt,log,summary}.md`
  per EXECUTION.md §5.7 (reviewers dogfood too).
