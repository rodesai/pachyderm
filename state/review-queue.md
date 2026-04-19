# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

- branch `recall/toolchain-bump-194` @ `a860b0c` (M0-8 toolchain bump 1.88 → 1.94, owner: worker-1). 176 workspace tests pass (matches baseline). **Real verification**: worker temporarily added `opendata-ingest = { workspace = true }` to `consumer/Cargo.toml`, confirmed `cargo check -p opendata-ingest` succeeds on 1.94 (proving the `duration_constructors` blocker is cleared), then reverted the consumer Cargo.toml edit. Cargo.lock regenerated fresh — turned out byte-identical to the 1.88 lockfile (no new pins needed). Worker also landed a narrow clippy 1.94 fix (`cloned_ref_to_slice_refs` → `slice::from_ref`) in `crates/recall-embed/src/mock.rs`. Worker moved the M1-3b duration_constructors blocker entry in `state/blocked.md` to Resolved. No CLAUDE.md edits needed — no literal version references found.

## Approved (ready to merge)

(none)

## Needs changes

(none)
