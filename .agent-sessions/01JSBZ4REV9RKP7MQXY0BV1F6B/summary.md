# Summary

Reviewer tick 009 — drained one queue entry and issued APPROVE.

## Scope
Branch `recall/cli-link-commits-all-on-branch` @ `2d901eb` (M5-1b, owner: worker-1). Two commits: impl `f84a615` + self-stamp `2d901eb`. 8 files, +762/-23 vs merge-base with main.

## Verdict
APPROVE.

## Gates
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: 147 passed / 0 failed (138 baseline + 9 new: 3 inline unit in `cli/src/git.rs` + 6 integration in `cli/tests/integration.rs`).

## Checklist
- Task fit: only M5-1b landed (`--all-on-branch` + CLAUDE.md). No drift.
- Conventions: fmt/clippy clean; given/when/then; `should_xxx` names.
- Security: all git subprocess args hardcoded literals / Rust-typed argv. No shell interpolation.
- ArgGroup: `source` group rejects both conflict pairs (shas+all_on_branch; since+all_on_branch) — two tests.
- `--main-branch` defaults to `"main"` via `DEFAULT_MAIN_BRANCH` const; missing-ref case asserted inside `should_use_custom_main_branch_name`.
- Detached HEAD: pre-flight `git branch --show-current`, purpose-built error (detached SHA + main-branch name). Not a git stderr dump.
- HEAD == merge-base: empty vec; `--append` preserves sentinel (`should_noop_when_head_is_at_merge_base`).
- `--reverse` verified by `should_list_shas_in_author_order_via_reverse_flag`.
- `CwdGuard` + `Mutex` are `#[cfg(test)]`-confined. Library code unaffected. Mutex warranted: `std::env::set_current_dir` is process-wide (not thread-local), so cargo's multi-threaded test runner would race on cwd without it. A Drop-only RAII guard would not serialize threads.

## CLAUDE.md
- Init dance adds the `--session <ulid>` Orchestrator-ULID block.
- `link-commits` bullet promotes `--all-on-branch [--append]` as default.
- `--since` demoted to documented-but-advanced.
- Stale revalidator tip replaced with a general re-validate note that promotes `link-commits --all-on-branch --append`.

## decisions.md
No new entry. CwdGuard is a localized test helper; `--all-on-branch` as default is already documented in CLAUDE.md. Neither warrants a durable cross-task rule.

## Authority
No merge. No amend. Main left clean. Temp worktree `/tmp/review-m5-1b` added detached at `2d901eb` (branch already checked out in a locked agent worktree) and removed after CI gates.
