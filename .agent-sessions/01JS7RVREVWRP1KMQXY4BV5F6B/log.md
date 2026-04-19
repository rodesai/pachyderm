# Log

- Loaded EXECUTION.md §5, state/decisions.md (through tick-002 ULID policy),
  state/review-queue.md. Main tip confirmed at `0c70365`.
- Session-ID sanity: all four relevant ULIDs
  (`01JS6K1WR1CAPNMQRSNXY2VF0B`, `01JS6K2WR2EMBDCRSKN5PNQXY0`,
  `01JS6K3WR3CHN4TKN6PQRS4XH2`, my own `01JS7RVREVWRP1KMQXY4BV5F6B`) are
  exactly 26 chars, no I/L/O/U. Good.
- `git log --oneline main..<branch>` on each branch: two commits each
  (implementation + commit_shas stamp), matching the wave-3 pattern.
- Reused existing locked worktrees under `.claude/worktrees/agent-*`
  rather than creating new ones — each branch already has a pre-made
  worktree, so I saved disk churn and avoided the locked-conflict error.
- `cargo fmt --all -- --check`: green on all three (exit 0).
- `cargo clippy --workspace --all-targets -- -D warnings`: green on all
  three (exit 0).
- `cargo test --workspace` pass counts (all green, zero failures):
  - `recall/cli-init`: 14 recall_cli unit + 4 integration +
    2 recall_schema unit + 6 validates_fixtures = 26 tests.
  - `recall/embedder-mock`: 5 ingestion-service unit + 7 recall_embed unit
    + 2 embedder_contract + 2 recall_schema unit + 6 validates_fixtures =
    22 tests.
  - `recall/chunker`: 5 ingestion-service + 12 recall_chunk unit + 2
    recall_chunk integration + 2 recall_schema unit + 6 validates_fixtures
    + 1 doc-test = 28 tests.
- Schema validation of each branch's `metadata.json`: ran a scratch
  binary that links `recall-schema` and calls
  `validate_session_metadata_bytes` on the three files. All three
  returned `Ok`. session_id lengths all 26. commit_shas populated with
  the implementation-commit short SHA per the hand-stamp workflow in
  CLAUDE.md.
- Walked `cli/src/commands/init.rs` + `session.rs` + `git.rs`. Git args
  are hardcoded string slices (`["rev-parse", "--show-toplevel"]` etc.),
  spawned via `std::process::Command::new("git").args(...)` — no shell,
  no interpolation. stdout parsing strictly validates UTF-8, trims, and
  rejects empty. No secrets logged. The one `println!` in `init::run`
  is the deliberate stdout contract for `$(recall init)` subshell
  capture; everything else is `tracing::*`. Conventions clean.
- Walked `recall-embed/src/mock.rs`. Hash recipe is `sha256(content ||
  index_le_bytes || kebab_source_tag)`; `source_tag` is a hand-rolled
  `&'static [u8]` matcher rather than leaning on serde's rendered form,
  which keeps the seed stable under enum reordering — nice. ChaCha20Rng
  gen_range(-1.0..1.0) then L2-normalize with a zero-norm guard.
  Empty-batch fails with `EmbedError::EmptyBatch` as specified.
- Walked `recall-chunk/src/chunker.rs` + `strategy.rs`. Token-window
  math: step = max - overlap; while start < len, push tokens[start..min(start+max,len)];
  break if end==len; start += step. Consecutive windows share exactly
  overlap tokens on the u32 ID stream — verified by the integration
  test's explicit tail/head comparison.
- Verified worker-3's "9 chunks for 8001 cl100k tokens at max=1000 /
  overlap=100" claim by hand. step=900. Window starts: 0, 900, 1800,
  2700, 3600, 4500, 5400, 6300, 7200. start=7200 → end=min(8200,8001)=8001,
  end==len → break. Total 9 chunks. Math correct.
- Scope fence: no `infra/`, no `deploy.yml`, no Pulumi, no AWS SDK in
  any of the three branches. All dependencies are pure-Rust local.
- Chunk divergence verdict: M2-2 is the authoritative location +
  casing; the serde snake_case matches PLAN.md §3.5's
  `source_type` filter values ("session_summary"/"session_prompt"/
  "session_log_chunk"/"issue"). M2-1's kebab-case is wrong in
  isolation but the Orchestrator's merge-time rebase plan is
  clean: drop `recall-embed/src/chunk.rs`, re-export from
  `recall-common`, remove the `recall-embed::ChunkSource`
  kebab-case `#[serde(rename_all = ...)]`, update
  `mock::source_tag` to emit the snake_case bytes. Round-tripping
  M2-1 to the worker has a round-trip tick cost that outweighs the
  one-file diff; same logic as the tick-002 ULID policy.
- Decision: approve-with-note on M2-1 (Orchestrator rebases during
  merge), approve M2-2 (authoritative). Approve M0-3.
- Added a new decision entry: shared types straddling crate boundaries
  default to `recall-common` with snake_case serde tags. Short; codifies
  the pattern so future "where does this type go" questions resolve
  without re-litigation.
