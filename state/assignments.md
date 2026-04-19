# Active assignments

One line per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)`.
Empty block means the worker is idle and the Orchestrator may pick them up.

- worker-1 → **idle** (just shipped M1-3 partial; next move depends on toolchain decision)
- worker-2 → **idle** (M4-2b is unblockable via the same RecallIngestor-trait pattern, but the Orchestrator wants the toolchain decision first to avoid pre-committing to the partial pattern)
- worker-3 → **idle** (M1-4 Consumer needs `opendata_ingest::Collector` — same toolchain blocker; cannot use the trait-seam workaround because Consumer is a separate binary, not a service handler)

**Pending decision**: see `state/blocked.md` — toolchain bump
(rustc 1.85+) is the unblock for M1-3b, M1-4, M1-5+, and removes
~8 accumulated `cargo update --precise` workarounds. Recommendation:
bump.
