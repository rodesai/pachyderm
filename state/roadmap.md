# Recall — Phase 1 Roadmap

Derived from `PLAN.md` §6 Phase 1. Orchestrator owns further breakdown.
Phase 2 is a separate RLM loop with its own roadmap — do not add D*
tasks here.

Status markers: `[ ]` todo, `[>]` assigned, `[R]` in review, `[x]` done.
Each `[>]`/`[R]`/`[x]` line ends with `(owner: worker-N, branch: recall/…)`.
Dependencies, when present, use the prefix `[depends: M<x>-<y>]`.

## M0 — CLI + schema
- [ ] M0-1 Freeze `schemas/session.v1.json` + JSON Schema validator (§3.1)
- [ ] M0-2 `recall init` subcommand (§3.7)
- [ ] M0-3 `recall log` subcommand (§3.7)
- [ ] M0-4 `recall summarize --from-log` stub, no AI yet (§3.7)
- [ ] M0-5 `recall link-commits` subcommand (§3.7)
