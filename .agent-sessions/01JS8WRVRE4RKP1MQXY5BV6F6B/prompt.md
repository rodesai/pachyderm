# Reviewer — tick 004 — wave-4 review

Reviewer for the Recall prototype's Phase 1 RLM loop. Drain the wave-4 queue.

## Queue

1. `recall/cli-log` @ `0f1a1e1` — M0-4 `recall log` (worker-1).
2. `recall/query-service-skeleton` @ `eabfd63` — M3-1 query-service skeleton (worker-2).
3. `recall/issue-poller` @ `d19418a` — M4-1 GitHub issue poller (worker-3).

## Key checks

- Per branch: `git log`, `git diff merge-base..branch`, `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test
  --workspace`.
- §5 checklist: task fit; conventions; security (auth middleware on M3-1,
  token handling on M4-1, rustls-tls only, no native-tls); scope fence.
- Session artifact validation against `recall_schema::validate_session_metadata_bytes`.
- M4-1 specifically: scrutinize the reqwest 0.11 pin. Verify lockfile pins
  are mechanical (unwind on toolchain bump). Confirm `wiremock = "=0.6.2"` is
  dev-dep only and that tests make zero real-GitHub calls.
- Cross-wave: check merge conflicts (Cargo.toml members + Cargo.lock).

## Authority

Do not merge. Do not amend worker branches. Main worktree stays clean.
