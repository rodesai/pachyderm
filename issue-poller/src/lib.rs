//! GitHub issue poller — fetches issues from a repo, normalizes them into Recall's
//! canonical JSON shape, and emits them as JSON-Lines. Intended to be driven either
//! once (cron) or in a long-running loop.
//!
//! Module layout:
//! - [`client`] — thin `reqwest` wrapper around the GitHub REST issues endpoint.
//! - [`normalize`] — raw GitHub issue JSON to our canonical shape.
//! - [`watermark`] — file-backed `since` timestamp for incremental polling.
//! - [`sink`] — pluggable per-issue destination (`FileSink` for JSONL to disk /
//!   stdout, `HttpSink` for POST to the Ingestion Service, `MockSink` for tests).
//! - [`poll`] — the polling loop that ties the above together.
//!
//! The binary in `main.rs` is a thin clap-derive CLI over [`poll::run`]. The
//! M4-3 wiring lets the caller select the sink at argv time; the poll loop
//! itself is unaware of which concrete sink it's driving.

pub mod client;
pub mod normalize;
pub mod poll;
pub mod sink;
pub mod watermark;
