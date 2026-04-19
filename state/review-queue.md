# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/claude-md-session-workflow` @ `630eeeb` (M5-1
  `CLAUDE.md` session artifact workflow, owner: worker-1).
  APPROVED — tick-007. Doc-only PR; no Rust changes. Regression on
  branch: `cargo fmt --all -- --check` clean,
  `cargo clippy --workspace --all-targets -- -D warnings` clean,
  `cargo test --workspace` 134 passed / 0 failed / 0 ignored. Doc
  verified flag-by-flag against
  `cli/src/commands/{init,log,summarize,link_commits}.rs`; does not
  document the deferred `recall query` (M5-2) or `recall push` (M1-6);
  identifier backticking clean; M5-2 placeholder is appropriately
  non-committal. Dogfood artifact at
  `.agent-sessions/01JSBT1W1CMXY3RKNPMQVF0BPW/` validates via
  `recall_schema::validate_session_metadata_bytes`, has 26-char
  Crockford ULID, lowercase tags `["worker-1","phase-1","m5-1"]`,
  `commit_shas` carries full 40-char SHA
  `47055d4124cca43f4403115bee4e46af7b0d46c0` (the M5-1 doc commit),
  and `summary.md` is human-edited.
  **Recommended follow-up for Orchestrator (schedule as M5-1a):**
  add `recall init --session <ulid>` flag. Rationale: the
  `2026-04-19: Session ULIDs are Orchestrator-supplied` decision
  makes the init-generate-then-rename dance the normal path for
  every worker, so a first-class `--session` flag on `init` would
  remove a recurring typo surface and the ~5 extra shell commands
  worker-1 documented in path (a). Small change (a few lines in
  `InitArgs` + a short value-parser reusing `recall_schema::parse_ulid`).
  Worker-1's second UX observation (`log --file /dev/null` leaves
  empty blocks) does NOT need a follow-up — the doc already
  recommends `link-commits --append` as the cleaner no-op
  revalidator, and the `log` behavior itself is correct.

## Needs changes

(none)
