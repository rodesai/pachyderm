# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/claude-md-session-workflow` @ `630eeeb` (M5-1 CLAUDE.md session artifact workflow, owner: worker-1). Doc-only PR; no Rust changes. Worker-1 dogfooded the M0 CLI end-to-end (init → log → summarize → link-commits) to produce its own session artifact — first time a worker genuinely exercised the whole pipeline. Two non-blocking UX observations worker flagged in summary (no --session flag on init; --file /dev/null creates ugly empty log blocks so the doc now recommends `link-commits --append` as a no-op revalidator).

## Approved (ready to merge)

(none)

## Needs changes

(none)
