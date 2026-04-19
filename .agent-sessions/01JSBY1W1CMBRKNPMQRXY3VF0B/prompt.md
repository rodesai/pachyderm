# Initial prompt

## Worker-1 · Task M5-1b · Branch `recall/cli-link-commits-all-on-branch`

Fixes the timing sharp edge worker-2 surfaced on M5-1a: `--since
metadata.started_at` skips commits made seconds *before* `recall init` ran.
Option B (per Reviewer tick-008): derive SHAs from the branch's commit range
instead of timestamps.

### Deliverables

1. `cli/src/git.rs` — add `merge_base(a, b)` and `log_shas_range(from, to)`
   helpers. The latter shells out to `git rev-list --reverse --no-merges
   <from>..<to>` so SHAs come back oldest-first (author-commit order).
2. `cli/src/commands/link_commits.rs` — add `--all-on-branch` and
   `--main-branch <NAME>` flags, with a clap `ArgGroup` making
   `--all-on-branch`, positional SHAs, and `--since` mutually exclusive.
   Error loudly on detached HEAD and on a missing main-branch ref. Empty
   derivation (HEAD == merge-base) is a clean no-op.
3. Tests: three inline unit tests in `git.rs`
   (`should_return_merge_base_for_divergent_branches`,
   `should_fail_when_no_common_ancestor`,
   `should_list_shas_in_author_order_via_reverse_flag`) plus six integration
   tests covering the happy path, `--main-branch trunk`, both ArgGroup
   conflicts, the no-op at HEAD == merge-base, and the detached-HEAD
   rejection.
4. `CLAUDE.md` touch-up on the `## Session artifacts (dogfood)` section:
   promote `--all-on-branch` as the default for worker PRs, demote `--since`
   to "advanced / custom window", drop the stale M5-1 revalidator workaround,
   and add an explicit `--session <ulid>` block (unblocked by M5-1a).

### Don't

- Touch anything outside `cli/`, `CLAUDE.md`, and `.agent-sessions/`.
- Change the default behavior of `link-commits` — no flags must still use
  `--since metadata.started_at` for back-compat.
- Add new workspace deps.

### Dogfood

Since M5-1a landed, use the new `--session` flag so init + ULID stay in
lock-step in one command. Then log + summarize + commit + `recall
link-commits --all-on-branch --append` to stamp SHAs. Should be the cleanest
dogfood run yet — both the Orchestrator-pinned ULID and the branch-derived
commit list stay out of the way.
