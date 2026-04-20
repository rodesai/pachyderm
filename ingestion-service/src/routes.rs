//! Non-ingest HTTP routes (healthz). The ingest handlers live next to
//! their state in dedicated modules — `sessions::ingest_session` and
//! `issues::post_issues`. The old M4-2a `issues_stub` was removed in M4-2b
//! when the real handler landed; this module is now just healthz.

pub async fn healthz() -> &'static str {
    "ok"
}
