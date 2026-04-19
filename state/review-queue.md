# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/cli-init-session-flag` @ `abe6f53` (M5-1a `recall init --session <ulid>` flag, owner: worker-2). Worker-2 reports 138 workspace tests (+4 new). Dogfooded the flag to produce its own session artifact — confirmed the 3-step-to-1 collapse. Worker flagged a second ergonomic observation worth the Reviewer's attention: `recall link-commits --since metadata.started_at` can miss a commit created seconds *before* `recall init` ran (because `started_at` is recorded at init time, which post-dates the commit). Worker-2 worked around with explicit positional SHAs; worth scheduling an M5-1b or tweaking `link-commits` to allow a small grace window. Reviewer should recommend follow-up action.

## Approved (ready to merge)

(none)

## Needs changes

(none)
