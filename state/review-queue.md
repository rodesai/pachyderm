# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-link-commits-all-on-branch` @ `2d901eb` (M5-1b `recall link-commits --all-on-branch` + CLAUDE.md touch-up, owner: worker-1). Worker-1 reports 147 workspace tests (+9 new: 3 unit git-helpers + 6 integration covering happy path, custom main-branch name, both ArgGroup conflicts, merge-base no-op, and detached-HEAD rejection). Dogfooded using the new `--session` flag and `--all-on-branch --append` — "cleanest dogfood run yet." Two testing surprises worker flagged (non-blocking): needed a cwd-serializing RAII guard to prevent tempdir-drop cross-contamination between git helper tests; and needed distinct root-commit content in `should_fail_when_no_common_ancestor` to avoid byte-identical SHAs when git's identity + wall-clock collide within the same second.

## Approved (ready to merge)

(none)

## Needs changes

(none)
