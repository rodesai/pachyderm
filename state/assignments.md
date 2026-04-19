# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → M5-1b `recall link-commits --all-on-branch` + CLAUDE.md touch-up (since 2026-04-19 20:15Z) — branch `recall/cli-link-commits-all-on-branch`
- worker-2 → **idle** (just shipped M5-1a; no new unblocked cli work)
- worker-3 → **idle** (pending M1-3 upstream decision in `state/blocked.md`)

**After M5-1b merges, the loop is done until the M1-3 decision.**
