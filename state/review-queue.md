# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/bootstrap-cargo-workspace` @ `111179a` (M0-0 Cargo workspace + CLAUDE.md, owner: worker-1)
- branch `recall/schema-session-v1` @ `1c98a2c` (M0-1 session.v1.json + fixtures, owner: worker-2)
- branch `recall/compose-skeleton` @ `032d96a` (M1-1 compose skeleton + CI workflow stub, owner: worker-3)

## Needs changes
