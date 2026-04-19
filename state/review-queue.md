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

- branch `recall/cli-link-commits-all-on-branch` @ `2d901eb` (M5-1b `recall link-commits --all-on-branch` + CLAUDE.md touch-up, owner: worker-1). **APPROVED** by reviewer tick-009 (session `01JSBZ4REV9RKP7MQXY0BV1F6B`). Gates: `cargo fmt --all -- --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test --workspace` = 147 passed / 0 failed (138 baseline + 9 new: 3 inline unit in `cli/src/git.rs` + 6 integration in `cli/tests/integration.rs`). All six §5-plus-M5-1b checks pass: two separate ArgGroup exclusion tests (shas+all_on_branch, since+all_on_branch); `--main-branch` defaults to "main" with explicit `rev-parse --verify` pre-flight; detached HEAD rejected via purpose-built error (not a git stderr dump); HEAD==merge-base returns empty vec and `--append` preserves sentinel SHAs as a clean no-op; `log_shas_range` uses `--reverse --no-merges` for author-order (asserted by `should_list_shas_in_author_order_via_reverse_flag`); CwdGuard+Mutex are `#[cfg(test)]`-confined, and the Mutex is warranted because `std::env::set_current_dir` is process-wide so cargo's multi-threaded runner would race without it. CLAUDE.md updates land the `--session <ulid>` init block, promote `--all-on-branch [--append]` as the worker-PR default, demote `--since` to advanced, and replace the stale `--session --append` revalidator tip with a general re-validate note. Worker session `01JSBY1W1CMBRKNPMQRXY3VF0B` is present, schema-valid, and stamped with the impl commit SHA `f84a615` via the new flag (first dogfood run). Ready to merge.

## Needs changes

(none)
