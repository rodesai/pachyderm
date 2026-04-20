# Task H0 — Phase 2 handoff: draft `EXECUTION-PHASE-2.md`

Worker-1, branch `recall/phase-2-handoff`, off `main` at `2fa3e3b`. This
is Phase 1's final worker task per `EXECUTION.md` §7.

## Brief (from Orchestrator tick 024)

Draft `EXECUTION-PHASE-2.md` modeled on `EXECUTION.md`, but with:
- roles adjusted for deploy / rollback authority,
- a Phase-2-only roadmap (D0–D4),
- infra-task specifics: Pulumi preview gating, deploy watching,
  rollback paths from `PLAN.md` §6.

Add one final Phase-1 changelog entry marking Phase 1 complete. Leave
`.agent-sessions/` alone (the corpus is Phase 2's first ingest).

## Deliverables

1. `EXECUTION-PHASE-2.md` at repo root, modeled on `EXECUTION.md`'s
   structure (§0 meta, §1 state, §2 loop, §3–5 roles, §6 kickoff,
   §7 termination). Terse, directive, concrete. Same role-description
   structure.
2. Append one Phase-1-complete entry to `state/changelog.md` — dated
   2026-04-20, mentioning 40 tasks `[x]` + 394 workspace tests, plus
   the pointer to `EXECUTION-PHASE-2.md`.
3. Session artifact under `.agent-sessions/01JSKB1HANDWPMQRYZVF8BCKT0/`
   (this dir; 26 chars verified).

## Constraints

- Prose only — no Rust changes. `cargo fmt && cargo clippy && cargo
  test` should be a no-op.
- Keep `EXECUTION-PHASE-2.md` under ~500 lines (`EXECUTION.md` is 340).
- Phase 2 reopens the AWS cloud wiring the 2026-04-19 "Phase 1 is
  compose-only" decision forbade. Note that explicitly so future
  workers understand the scope fence has shifted.
- Do NOT modify `EXECUTION.md`, `PLAN.md`, `CLAUDE.md`, schemas, or
  any Rust code. Phase 1 artifacts stay as-is.
- Do NOT push or open a PR.

## Authoritative inputs

- `EXECUTION.md` (the model)
- `PLAN.md` §6 Phase 2 — D0–D4 roadmap, target runtime mapping,
  rollback authority clause
- `state/decisions.md` — especially the 2026-04-19 "Phase 1 is
  compose-only, no cloud anywhere" entry (fence relaxes in Phase 2)
- `state/changelog.md` — every Phase 1 entry
