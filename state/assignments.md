# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → **idle** (M0 + M5-1 stable complete; no cli work remains until M5-2, which depends on M3-6 still blocked on M1-3)
- worker-2 → M5-1a `recall init --session <ulid>` flag (since 2026-04-19 20:05Z) — branch `recall/cli-init-session-flag`
- worker-3 → **idle** (pending M1-3 upstream decision in `state/blocked.md`)

**After M5-1a merges**, the loop has **zero unblocked worker work** until
the M1-3 upstream decision is made. See `state/blocked.md`.
