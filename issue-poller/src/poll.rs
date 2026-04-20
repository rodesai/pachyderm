//! The polling loop: read watermark → page through GitHub → dispatch each
//! normalized issue to an [`IssueSink`] → advance the watermark on success.
//!
//! The loop is sink-agnostic: the choice of `FileSink` vs `HttpSink` (or
//! `MockSink` for tests) is made one layer up in `main.rs`. See
//! [`crate::sink`] for the available impls.

use std::path::PathBuf;
use std::sync::Arc;

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::client::GithubClient;
use crate::normalize;
use crate::sink::IssueSink;
use crate::watermark;

/// Configuration for a single `run` invocation.
///
/// `sink` is `Arc<dyn IssueSink>` so the caller can keep a clone for
/// inspection (primarily test sinks like `MockSink`) while still moving
/// ownership into `PollConfig`. The trait requires `Send + Sync`, so
/// cloning an `Arc` is cheap and safe.
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct PollConfig {
    pub client: GithubClient,
    pub repo: String,
    pub watermark_path: PathBuf,
    pub per_page: u32,
    pub max_pages: u32,
    pub dry_run: bool,
    pub sink: Arc<dyn IssueSink>,
}

/// Statistics returned from a successful `run`. Mainly useful for CLI output
/// and smoke-test assertions.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct PollStats {
    pub issues_emitted: u64,
    pub pull_requests_skipped: u64,
    pub pages_fetched: u32,
    /// Highest `updated_at` observed across all emitted issues, if any. This
    /// is what the watermark gets advanced to on success (unless `dry_run`).
    pub highest_updated_at: Option<OffsetDateTime>,
}

/// Drive the poll: read watermark, page through GitHub, hand each
/// normalized issue to the sink, advance the watermark on success.
///
/// Stops when any of the following holds:
/// - the server returned an empty page;
/// - the first entry on a page has `updated_at` older than `since`
///   (defensive — shouldn't happen with `sort=updated&direction=asc`);
/// - `max_pages` has been fetched (in which case we return an error);
/// - the sink returned an error (in which case the watermark is NOT
///   advanced — a re-run will replay from the last successful tick).
pub async fn run(cfg: PollConfig) -> anyhow::Result<PollStats> {
    let since = watermark::read(&cfg.watermark_path)?;
    tracing::info!(
        repo = %cfg.repo,
        since = ?since.map(|t| t.format(&Rfc3339).unwrap_or_default()),
        per_page = cfg.per_page,
        max_pages = cfg.max_pages,
        dry_run = cfg.dry_run,
        "starting poll"
    );

    let mut stats = PollStats {
        issues_emitted: 0,
        pull_requests_skipped: 0,
        pages_fetched: 0,
        highest_updated_at: None,
    };

    let mut page: u32 = 1;
    loop {
        if page > cfg.max_pages {
            anyhow::bail!(
                "exceeded max_pages={} while paging issues for {} — raise --max-pages or widen the watermark window",
                cfg.max_pages,
                cfg.repo
            );
        }

        let raw_page = cfg
            .client
            .list_issues_page(&cfg.repo, since, page, cfg.per_page)
            .await?;
        stats.pages_fetched += 1;

        if raw_page.is_empty() {
            tracing::info!(page, "empty page, stopping");
            break;
        }

        // Defensive guard: if the first entry on the page is older than
        // `since`, we're paging backwards for some reason — stop.
        if let Some(first) = raw_page.first() {
            if let (Some(since_ts), Some(first_ts)) = (since, issue_updated_at(first)) {
                if first_ts < since_ts {
                    tracing::warn!(
                        first_updated_at = %first_ts,
                        since = %since_ts,
                        "first entry on page older than since; stopping"
                    );
                    break;
                }
            }
        }

        let page_len = raw_page.len();
        for raw in raw_page {
            match normalize::from_raw(&raw, &cfg.repo)? {
                Some(norm) => {
                    if let Some(ts) = parse_updated_at(&norm.updated_at) {
                        stats.highest_updated_at = Some(match stats.highest_updated_at {
                            Some(cur) if cur >= ts => cur,
                            _ => ts,
                        });
                    }
                    cfg.sink.write(&norm).await?;
                    stats.issues_emitted += 1;
                }
                None => {
                    stats.pull_requests_skipped += 1;
                }
            }
        }

        // Short page — we've reached the tail. Cast via `try_from` because
        // per_page is a u32; a page length that doesn't fit in u32 would
        // mean GitHub returned >= 4 billion entries in one response, which
        // is a "something is very wrong" signal we treat as stop.
        let page_len_u32 = u32::try_from(page_len).unwrap_or(u32::MAX);
        if page_len_u32 < cfg.per_page {
            tracing::info!(page, page_len, "short page, stopping");
            break;
        }

        page += 1;
    }

    if cfg.dry_run {
        tracing::info!("dry-run: watermark not advanced");
    } else if let Some(ts) = stats.highest_updated_at {
        watermark::write(&cfg.watermark_path, ts)?;
        tracing::info!(highest = %ts, "advanced watermark");
    } else {
        tracing::info!("no issues emitted; watermark unchanged");
    }

    Ok(stats)
}

fn issue_updated_at(raw: &serde_json::Value) -> Option<OffsetDateTime> {
    raw.get("updated_at")
        .and_then(serde_json::Value::as_str)
        .and_then(parse_updated_at)
}

fn parse_updated_at(s: &str) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(s, &Rfc3339).ok()
}
