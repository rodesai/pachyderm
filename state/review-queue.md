# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Approved (ready to merge)

- branch `recall/bootstrap-cargo-workspace` @ `111179a` (M0-0 Cargo workspace + CLAUDE.md, owner: worker-1) — reviewed 2026-04-19 tick 001
  - `cargo fmt -- --check`: clean
  - `cargo clippy --workspace --all-targets -- -D warnings`: clean
  - `cargo test --workspace`: 0 tests (expected — placeholder crate), exits green
  - `rust-toolchain.toml` 1.82.0 resolves via rustup, no pin drift
  - CLAUDE.md covers layout, build commands, Rust style (`bytes::Bytes`, thiserror/anyhow split, no println in libs), given/when/then test conventions, anti-speculative-abstraction rule, session-artifact pointer, and the Phase-1 scope fence — matches task brief
  - Scope fence clean: no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK deps
  - Session artifact `01JS5TM1WRKR1BNMPQHKXY2VF0/` present with all four files; summary reflects the diff
  - [nitpick] `metadata.json` tags contain `M0-0` (uppercase), which fails the tag pattern `^[a-z0-9][a-z0-9-_]{0,63}$` set by the sibling M0-1 schema. Not a blocker since the validator crate (M0-2) does not yet exist, but please lowercase to `m0-0` in the first follow-up touch or as a drive-by in M0-2.
  - [nitpick] `.agent-sessions/01JS5TK8PN9DTWZY2BQ5V04MK0/metadata.json` (a pre-existing Orchestrator session on `main`) has a `notes` field that fails `additionalProperties: false`. Not worker-1's problem — flagged for the Orchestrator to fix when running M0-2 against the historical corpus.
- branch `recall/schema-session-v1` @ `1c98a2c` (M0-1 session.v1.json + fixtures, owner: worker-2) — reviewed 2026-04-19 tick 001
  - Schema is Draft 2020-12, `$id` correct, `additionalProperties: false`, required set matches PLAN.md §3.1 exactly (nine required fields incl. `ingested`)
  - Re-usable `$defs/ulid` and `$defs/commit_sha` are clean and well-scoped
  - All 5 fixtures validate with the expected verdict under Python `jsonschema` 4.10.3 (Draft202012Validator): `session_minimal.json` and `session_full.json` valid; `session_invalid_bad_ulid.json`, `session_invalid_missing_required.json`, `session_invalid_extra_prop.json` rejected for the documented reasons
  - Agent + model are free-form strings (not enums) — good call, documented rationale in schema description and README
  - `schemas/README.md` cites both ajv and jsonschema invocations plus the version policy (additive only; breaking changes bump to `session.v2.json`)
  - No Rust code, no `cargo` commands to run (expected pre-M0-2)
  - Scope fence clean
  - Session artifact `01JS5TM2WRKR2CPNQRJMYZ3WG1/` present, metadata self-validates against the schema it introduces (dogfooding); summary reflects the diff
  - [nitpick] README mentions `ajv-cli` needs `ajv-formats` for `format: date-time` enforcement — correct; consider stating the same for the Python `jsonschema` path (format checking is opt-in there too).
- branch `recall/compose-skeleton` @ `032d96a` (M1-1 compose skeleton + CI workflow stub, owner: worker-3) — reviewed 2026-04-19 tick 001
  - `docker-compose.yml` defines `minio` (pinned tag, curl healthcheck on `/minio/health/live`, named `minio-data` volume, ports 9000/9001), `minio-init` (one-shot `minio/mc` creating `recall-ingest` + `recall-raw` with `--ignore-existing`), `dynamodb` (`amazon/dynamodb-local:2.5.2`, `-inMemory -sharedDb`, `/dev/tcp` TCP healthcheck), and the `opendata-vector` placeholder — all on one `recall` bridge network
  - `.github/workflows/ci.yml` has the two expected jobs (`rust` pins Rust 1.82.0 matching M0-0's toolchain; `compose-smoke` brings up the stack, waits for healthy with a 60s deadline, tears down with `-v`). Triggers `pull_request` → main and `push` on main. Uses only `GITHUB_TOKEN`, no AWS/OIDC/Pulumi secrets — no-cloud guardrail satisfied.
  - `compose/.env.example` flagged do-not-commit, uses `changeme-local-only` placeholder secret (acceptable local-only dev sentinel, not a real credential)
  - Scope fence clean: no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK deps
  - Session artifact `01JS5TM3WRKR3DQPRSKNZA4XH2/` present; summary reflects the diff, key decisions captured (mc pinned version, /dev/tcp for dynamodb, image-tag risk documented)
  - [request-changes, non-blocking] The `opendata-vector` image `ghcr.io/opendata-oss/opendata-vector:latest` is unpublished per worker-3's own README note, which means `compose-smoke` will likely fail on every PR until M2-3. Two acceptable follow-ups: (a) mark `recall-opendata-vector` as expected-failing in the wait-for-healthy loop until M2-3 lands, or (b) temporarily comment out the `opendata-vector` service in compose. Preference: (a) with a `continue-on-error` or a per-service allowlist in the bash wait loop — don't remove the service entirely, just don't gate CI on it. Orchestrator should schedule this as its own tiny task rather than rolling it into M1-1.
  - [nitpick] `metadata.json` tag `M1-1` (uppercase) fails the M0-1 tag pattern. Same fix as M0-0 — lowercase to `m1-1` on the first follow-up touch.
  - [nitpick] The bash `/dev/tcp` healthcheck for dynamodb relies on `/bin/sh` being bash; Amazon Corretto's base image does ship bash, but consider switching to `CMD-SHELL` with an explicit `bash -c` if any future base-image swap surfaces a regression.

## Awaiting review

(none)

## Needs changes

(none)
