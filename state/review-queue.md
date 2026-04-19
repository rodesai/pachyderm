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

- branch `recall/cli-init-session-flag` @ `abe6f53` (M5-1a `recall init
  --session <ulid>` flag, owner: worker-2). **APPROVED** by Reviewer at
  tick-008 (session `01JSBX4REV8RKP6MQXY9BV0F6B`). `cargo fmt`,
  `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test --workspace` (138 tests, +4 new) all green on the
  branch's locked worktree. Value-parser reuses
  `recall_schema::parse_ulid` (no hand-rolled regex); empty-string
  `--session ""` is correctly rejected at argv parse (not silently
  treated as "generate"); overwrite test asserts a real error exit
  with no leaked `metadata.json`; `args.session.unwrap_or_else
  (new_ulid)` cleanly skips generation on the explicit path. Security:
  the Crockford pattern `^[0-9A-HJKMNP-TV-Z]{26}$` is alphanumeric-
  only, so path traversal / shell injection via `--session` is
  unreachable. Scope fence clean (no `infra/`, no Pulumi, no AWS SDK).
  Worker-2's session artifact at
  `.agent-sessions/01JSBV2W2CXR5RKNPMQWXY3VF0/` is schema-valid.
  Orchestrator may squash-merge on next tick.

## Recommended follow-up tasks

- **M5-1b `recall link-commits --all-on-branch`** (owner: tbd, branch:
  tbd). Worker-2's second finding on the M5-1a PR: `link-commits`
  defaults to `--since metadata.started_at`, which post-dates any
  commit made seconds before `recall init` ran (init records
  `started_at` as `now()`, but the worker may have committed just
  beforehand). Worker-2 worked around with explicit positional SHAs
  per `CLAUDE.md`'s documented override; the reviewer confirms this
  is a real ergonomic sharp edge.

  **Reviewer recommendation: option B** — add `--all-on-branch` that
  derives commits from `git merge-base main HEAD` + `git rev-list
  merge-base..HEAD`, independent of timestamps. Rationale: option (A)
  `--grace-seconds <N>` leaks wall-clock physics into the CLI and
  hard-codes an arbitrary default; option (C) back-dating
  `started_at` in `recall init` corrupts the semantic of "when the
  session began" (it's a session attribute, not a commit attribute)
  and is brittle against fresh-clone / amend / rebase flows; option
  (D) leaves the workaround cost on every worker forever. Option (B)
  is semantically what workers mean ("SHAs for the work of this
  branch"), costs one `git merge-base` shell-out, and fails loudly
  (non-zero exit) if HEAD has no ancestor on `main` — which is
  itself the signal the worker needs.

  Task should also fold in the deferred `CLAUDE.md` touch-up the
  M5-1a prompt.md explicitly punted on (the `## Session artifacts`
  section still describes the three-step init-rename-edit dance).

## Needs changes

(none)
