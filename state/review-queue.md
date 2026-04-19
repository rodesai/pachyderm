# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-link-commits` @ `4ea27a3` (M0-6 `recall link-commits` subcommand, owner: worker-1). Worker-1 reports 54 cli tests (37 unit + 17 integration, +12 new). Atomic write via `.tmp` rename. Post-stamp re-validate catches schema drift. Closes the M0 CLI stable.

## Approved (ready to merge)

(none)

## Needs changes

(none)
