# M1-7 — Compose integration test: `recall push` round-trip to DDB row

## Outcome

Scaffolded the end-to-end compose smoke on branch
`recall/compose-integration-test` off main @ `17ae922`.

- New binary-only crate `compose-smoke/` (added to workspace members).
- `.github/workflows/ci.yml`: compose-smoke job now builds the workspace
  binaries, starts ingestion-service + recall-consumer as background
  processes (via `nohup cargo run ... &` with PID-file capture), runs
  `cargo run --bin compose-smoke`, uploads logs on failure, and tears
  everything down in `if: always()` steps.
- `compose/smoke.sh`: one-command local reproduction.
- Unit tests: 6 added (timeout retry, stdout JSON parse, cargo-chatter
  tolerance, session-id mismatch rejection, row-shape assertion, attr
  error path).
- `compose/docker-compose.yml` untouched (Rust-service containerization
  is deferred to M1-8 per task spec).

## Gates

- `cargo build -p compose-smoke`: green.
- `cargo clippy --workspace --all-targets -- -D warnings`: green.
- `cargo fmt -- --check`: clean.
- `cargo test --workspace`: **283 passed, 0 failed** (baseline 277 +6
  new compose-smoke tests).
- `python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"`:
  OK; introspection confirms 2 jobs + 15 steps in compose-smoke.

## Caveats

- The dev sandbox can't reliably run Docker, so the first true
  end-to-end exercise happens in GitHub Actions on the PR for this
  branch. `cargo build` + yaml.safe_load are the local validations;
  actionlint is not available in-sandbox.
- opendata-vector placeholder image is still unpublished upstream; the
  smoke emits a warning and proceeds if vector isn't healthy so the S3 +
  DDB half of the round-trip still runs. M2-3 will flip vector from
  tolerated to required.
- Branch NOT pushed; no PR opened (per task spec).
