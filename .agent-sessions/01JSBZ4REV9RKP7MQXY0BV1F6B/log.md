# Log

## 2026-04-19T21:05:10Z inspect
- `git log --oneline main..recall/cli-link-commits-all-on-branch` shows 2 commits as expected: `f84a615` impl + `2d901eb` SHA-stamp.
- `git show --stat 2d901eb` confirms the stamp commit touches only `.agent-sessions/01JSBY1W1CMBRKNPMQRXY3VF0B/metadata.json` (1 file, +3/-1).
- Diff stat vs merge-base `e6f9803`: 8 files changed, +762/-23. Touched scope: 4 session files under 01JSBY1W1CMBRKNPMQRXY3VF0B (impl dogfood), CLAUDE.md, cli/src/commands/link_commits.rs, cli/src/git.rs, cli/tests/integration.rs. Scope-fence OK.

## 2026-04-19T21:06:30Z worktree + CI gates
- Branch already checked out in a locked agent worktree; used `git worktree add --detach /tmp/review-m5-1b 2d901eb` instead.
- `cargo fmt --all -- --check`: clean (no output).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test --workspace`: all green. Sum of per-suite passes: 147 (matches worker claim: 138 post-M5-1a + 9 new).

## 2026-04-19T21:09:00Z code review
- `cli/src/commands/link_commits.rs`: `ArgGroup::new("source").args(["shas","all_on_branch","since"]).multiple(false)` — both conflict cases share one group. `derive_all_on_branch` pre-flights with `git branch --show-current` for detached-HEAD + `git rev-parse --verify <main-branch>` with stderr pass-through. `DEFAULT_MAIN_BRANCH = "main"` const declared.
- `cli/src/git.rs`: `merge_base` and `log_shas_range` both shell out in process cwd (not `repo_root: &Path` like `log_shas_since` does). The module header comment justifies this as "matching every other shell-out in this module." Minor API inconsistency — could have been `repo_root: &Path` and sidestepped the test Mutex — but not wrong. `--reverse --no-merges` verified.
- Security: all subprocess args are hardcoded literals or Rust-typed inputs. No shell interpolation; no `sh -c`. `a` and `b` in `merge_base(a, b)` are `&str` passed directly as argv to `git merge-base`, so git-argv injection would require a malicious main-branch name — and that comes from clap's `--main-branch` which doesn't quote through a shell. Safe.

## 2026-04-19T21:12:15Z M5-1b checklist
- Two separate ArgGroup exclusion tests present: `should_reject_explicit_shas_and_all_on_branch_together` and `should_reject_since_and_all_on_branch_together`. Both pass.
- `--main-branch` default is the const "main"; `should_use_custom_main_branch_name` includes a sanity-check asserting the default fails on a trunk-only repo with stderr naming the missing ref.
- Detached HEAD: `should_reject_all_on_branch_in_detached_head` asserts stderr contains "detached" or "attached HEAD" — not a raw git stderr dump.
- HEAD == merge-base: `should_noop_when_head_is_at_merge_base` seeds a sentinel, runs `--all-on-branch --append`, asserts zero-exit + sentinel preserved. Clean.
- `--reverse`: `should_list_shas_in_author_order_via_reverse_flag` commits a→b→c and asserts `log_shas_range(base, HEAD)` == [a,b,c]. Author order confirmed.
- CwdGuard is inside `#[cfg(test)] mod tests` (line 238-end of git.rs). Library code unaffected. Mutex IS warranted: `std::env::set_current_dir` is a process attribute (chdir syscall), not thread-local — cargo's multi-threaded test runner would race without it. A Drop-only RAII guard would not prevent two threads from both being inside their respective guards with different cwds. Anchor-to-CARGO_MANIFEST_DIR on drop is a nice recovery detail.

## 2026-04-19T21:14:00Z CLAUDE.md diff
- Init dance: new "Orchestrator-supplied ULIDs" block promotes `init --session <ulid>` with an example using worker-1's own ULID. Good.
- `link-commits` bullet rewritten: `--all-on-branch [--append]` is the ergonomic default; `--since` demoted to a "documented-but-advanced" alternative. Two source-strategies (explicit SHAs, --since) listed after.
- Stale `recall link-commits --session <ulid> --append` revalidator bullet REPLACED with a more general "log/summarize/link-commits all re-validate" bullet. The old literal text is gone. (Note: the reviewer prompt mentioned "log --file /dev/null" — the old bullet on main was actually a link-commits revalidator, not a log --file /dev/null one. Either way, the stale bullet is gone and the new phrasing promotes `link-commits --all-on-branch --append`.)

## 2026-04-19T21:15:30Z worker session artifacts
- `.agent-sessions/01JSBY1W1CMBRKNPMQRXY3VF0B/`: metadata.json schema-valid (manually inspected: session_id 26-char Crockford 01JSBY1W1CMBRKNPMQRXY3VF0B ✓, schema_version 1, commit_shas[0] = f84a615... the impl commit, branch = recall/cli-link-commits-all-on-branch). summary.md reflects the diff accurately. prompt.md + log.md present.

## 2026-04-19T21:16:00Z verdict
- APPROVE. No decisions.md entry needed — the CwdGuard testing pattern is a localized test helper, and `--all-on-branch` as default is already documented in CLAUDE.md itself (no need for a durable rule). The --main-branch=main default is conventional and lacks the cross-task implications that decisions.md exists for.
- Remove temp worktree `/tmp/review-m5-1b`, leave main clean.
- Write reviewer session artifacts at `.agent-sessions/01JSBZ4REV9RKP7MQXY0BV1F6B/` (26 chars, no I/L/O/U).

## 2026-04-19T21:03:32Z

reviewer tick-009 session artifact self-validation
