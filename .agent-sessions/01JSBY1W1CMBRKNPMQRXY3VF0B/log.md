# Log

## 2026-04-19T20:31:25Z

Read cli/src/{commands/link_commits,git,session}.rs + CLAUDE.md + reviewer tick-008 commit (a99cc08) for option-B rationale. Confirmed: option B derives SHAs from git merge-base HEAD main + rev-list merge-base..HEAD, independent of started_at timestamps — fixes the 'commit seconds before recall init' sharp edge.

## 2026-04-19T20:31:31Z

Implemented cli/src/git.rs helpers: pub fn merge_base(a, b) shells out to git merge-base, trimmed SHA; pub fn log_shas_range(from, to) shells out to git rev-list --reverse --no-merges <from>..<to>. Both operate in process cwd to match existing log_shas_since's shell-out pattern. Empty stdout -> empty vec (no-op for HEAD == merge-base).

## 2026-04-19T20:31:37Z

Added --all-on-branch and --main-branch flags to LinkCommitsArgs with ArgGroup('source') making shas / all_on_branch / since mutually exclusive. derive_all_on_branch pre-flight: rejects detached HEAD via git branch --show-current, verifies main-branch via rev-parse --verify, then chains git::merge_base + git::log_shas_range. Default behavior unchanged: no flags still runs --since metadata.started_at (back-compat).

## 2026-04-19T20:31:48Z

Added 3 inline unit tests (should_return_merge_base_for_divergent_branches, should_fail_when_no_common_ancestor, should_list_shas_in_author_order_via_reverse_flag) in cli/src/git.rs — CwdGuard RAII serializes process-wide cwd across threads, anchors to CARGO_MANIFEST_DIR on drop so a dropped tempdir never leaves cwd dangling. Had to differentiate root commits across repos (ROOT_MARKER file + label-specific message) so git init + commit --allow-empty don't collide on identical SHAs within the same wall-clock second.

## 2026-04-19T20:31:56Z

Added 6 integration tests in cli/tests/integration.rs: should_stamp_all_branch_commits_with_all_on_branch_flag (3 commits on feature, oldest-first order asserted); should_use_custom_main_branch_name (trunk repo + default --main-branch=main failure sanity check); should_reject_explicit_shas_and_all_on_branch_together; should_reject_since_and_all_on_branch_together; should_noop_when_head_is_at_merge_base (sentinel SHA preserved by --append); should_reject_all_on_branch_in_detached_head.

## 2026-04-19T20:32:14Z

CLAUDE.md touch-up on ## Session artifacts (dogfood): added an Orchestrator-supplied ULIDs block promoting init --session <ulid> (unblocked by M5-1a); rewrote the link-commits bullet to recommend --all-on-branch as the default ergonomic for worker PRs; demoted --since to an advanced/custom-window alternative; removed the stale M5-1 revalidator tip and reframed the re-validate dogfood rule around --all-on-branch --append merging/no-op-ing when SHAs are already known.

## 2026-04-19T20:32:43Z

Green: cargo fmt --check clean; cargo clippy --workspace --all-targets -- -D warnings clean; cargo test --workspace reports 147 total tests passing (+9 vs post-M5-1a 138 baseline: 3 unit in git.rs + 6 integration for link-commits --all-on-branch). Ready to commit and SHA-stamp via recall link-commits --all-on-branch --append.
