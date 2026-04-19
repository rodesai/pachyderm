//! GitHub issue poller — fetches issues from a repo, normalizes them into Recall's
//! canonical JSON shape, and emits them as JSON-Lines. Intended to be driven either
//! once (cron) or in a long-running loop.
//!
//! Module layout:
//! - [`client`] — thin `reqwest` wrapper around the GitHub REST issues endpoint.
//! - [`normalize`] — raw GitHub issue JSON to our canonical shape.
//! - [`watermark`] — file-backed `since` timestamp for incremental polling.
//! - [`poll`] — the polling loop that ties the above together.
//!
//! The binary in `main.rs` is a thin clap-derive CLI over [`poll::run`]. Task
//! M4-3 will swap the JSONL output sink for an HTTP POST to the ingestion
//! service; that swap happens in `poll` via the `Sink` trait here — nothing in
//! this crate embeds the GitHub-to-ingestion wire directly.

pub mod client;
pub mod normalize;
pub mod poll;
pub mod watermark;
