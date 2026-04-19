# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/cli-link-commits` @ `4ea27a3` (M0-6 `recall link-commits` subcommand, owner: worker-1). APPROVED. 54 cli tests (37 unit + 17 integration); 134 total across workspace pass. `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` all green on worktree. Verified: atomic-write via `.tmp` + fsync + rename; post-stamp re-validate catches malformed SHA drift (proven by `should_fail_when_result_would_violate_schema`); `--append` preserves existing order and dedupes (proven by `should_append_and_dedupe_with_flag` + `should_preserve_existing_order_when_appending`); SHA regex `^[0-9a-f]{7,40}$` matches schema via hand-rolled `is_valid_commit_sha`; `--since` RFC 3339 parse covered by unit test; `--session` resolution exercised both ULID-explicit and latest-mtime paths; git subprocess args hardcoded, no shell interpolation; no secret logging; scope fenced (only cli/ + session artifact). ULID `01JSB1W1CMKRKNPMQXY3VF0BMZ` is 26 chars, no I/L/O/U. Closes the M0 CLI stable. Safe to merge. Nit (non-blocking, informational only, do NOT round-trip): `should_write_atomically` proves happy-path cleanup of `.tmp` but doesn't exercise a mid-write failure injection — the implementation (fsync + rename) is correct POSIX atomic-replace, and a fault-injection test would be a nice-to-have, not a merge gate.

## Needs changes

(none)
