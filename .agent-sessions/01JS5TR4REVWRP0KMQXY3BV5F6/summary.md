# Reviewer summary — tick 001

First-wave review for the Recall Phase 1 RLM loop. Drained all three
entries from `state/review-queue.md`; approved all three with nit-level
follow-ups captured inline in the queue file.

## Verdicts

| Branch | Tip | Task | Verdict |
|---|---|---|---|
| `recall/bootstrap-cargo-workspace` | `111179a` | M0-0 Cargo workspace + CLAUDE.md | Approve |
| `recall/schema-session-v1` | `1c98a2c` | M0-1 session.v1.json + fixtures | Approve |
| `recall/compose-skeleton` | `032d96a` | M1-1 compose skeleton + CI stub | Approve |

## Cargo results (M0-0 only; the other branches add no Rust)

- `cargo fmt -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings` (post `cargo clean`): clean.
- `cargo test --workspace`: 0 tests, green (placeholder crate).

`rust-toolchain.toml` pins 1.82.0 and rustup honors it — matches the
`actions-rust-lang/setup-rust-toolchain@v1` version in M1-1's CI.

## M0-1 fixture validation

Python `jsonschema` 4.10.3 (Draft202012Validator) run against
`schemas/session.v1.json` + `schemas/fixtures/*`: all five fixtures
produce the expected verdict (two valid, three invalid for the
documented reasons — bad ULID prefix, missing required `commit_shas`,
extra top-level property blocked by `additionalProperties: false`).

## Key findings

- **Cross-branch tag-pattern nit.** M0-1 introduces a tag pattern
  `^[a-z0-9][a-z0-9-_]{0,63}$` that rejects uppercase. Both M0-0 and
  M1-1 embed uppercase tags (`M0-0`, `M1-1`) in their session
  `metadata.json`. Not a merge blocker since the validator crate
  (M0-2) does not yet exist, but queued as a drive-by fix for M0-2 or
  a tiny follow-up.
- **M1-1 CI smoke risk.** `ghcr.io/opendata-oss/opendata-vector:latest`
  is an unpublished placeholder. `compose-smoke` will likely fail on
  every PR until M2-3 lands real upstream artifacts. Flagged as
  `[request-changes, non-blocking]`; Orchestrator should schedule a
  small follow-up to exclude `opendata-vector` from the wait-for-
  healthy gating (not from the compose file itself).
- **Scope fence.** All three branches clean — no `infra/`,
  no `deploy.yml`, no Pulumi, no AWS SDK deps. The only "secret" in
  the diff is `changeme-local-only` in `compose/.env.example` under a
  do-not-commit header, which is an acceptable local sentinel.
- **Session artifacts.** Present and well-formed on every branch.
  M0-1's metadata dogfood-validates against the schema it introduces.

## State changes

- `state/review-queue.md`: moved the three entries to a new
  `## Approved (ready to merge)` section above `## Awaiting review`
  and `## Needs changes` (both empty). Inlined per-branch nits.
- `state/roadmap.md`: untouched (per EXECUTION.md, the Orchestrator
  flips `[R]` -> `[x]` on merge).
- `state/decisions.md`: untouched (no new architectural disputes or
  rejections to record).

## What I did not do

- Did not merge any branch (Orchestrator's job).
- Did not amend or push to any worker branch.
- Did not touch `state/assignments.md`, `state/blocked.md`, or
  `state/changelog.md`.
