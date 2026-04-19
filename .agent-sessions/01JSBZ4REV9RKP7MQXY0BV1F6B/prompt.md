# Reviewer tick 009 — M5-1b `recall link-commits --all-on-branch`

Drain queue entry: branch `recall/cli-link-commits-all-on-branch` @ `2d901eb`
(M5-1b, owner: worker-1). Two commits past main: impl (`f84a615`) + SHA-stamp
(`2d901eb`).

Fixes the `--since metadata.started_at` timing gap via option-B (branch-derived
SHAs through `git rev-list --reverse --no-merges <merge-base>..HEAD`), revises
CLAUDE.md to promote `--all-on-branch` as worker-PR default and mention
`--session <ulid>` from M5-1a.

Per EXECUTION.md §5: inspect → run cargo fmt/clippy/test in detached
worktree at `/tmp/review-m5-1b` → apply §5 checklist (task fit, conventions,
security, scope, session artifact, ULID) → decide. Do NOT merge, do NOT amend
worker branch, leave main clean.

Checklist-specific to M5-1b:
- Two separate ArgGroup exclusion tests (shas + all_on_branch; since +
  all_on_branch).
- `--main-branch` defaults to `"main"` and errors loudly if ref missing.
- Detached HEAD rejection with a useful message (not a git stderr dump).
- Merge-base no-op: HEAD == main returns empty list, `--append` no-ops.
- `log_shas_range` uses `--reverse` (author order) — asserted by
  `should_list_shas_in_author_order_via_reverse_flag`.
- CwdGuard + Mutex pattern confined to `#[cfg(test)]`; Mutex warranted
  because `std::env::set_current_dir` is process-wide.

CLAUDE.md:
- Init dance mentions `--session`.
- `--since` kept as documented-but-advanced.
- Stale `log --file /dev/null` revalidator tip removed.
