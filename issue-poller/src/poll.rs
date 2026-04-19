//! The polling loop: read watermark → page through GitHub → emit JSONL →
//! advance watermark.
//!
//! M4-3 will replace the `Sink` with an HTTP POST to `/v1/issues`; that swap
//! happens here, not in the client.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::client::GithubClient;
use crate::normalize::{self, NormalizedIssue};
use crate::watermark;

/// Configuration for a single `run` invocation.
///
/// `sink` is boxed because the JSONL path (`Path` / stdout) and the future
/// HTTP POST path will be different concrete types. Hiding it behind a
/// trait object avoids forcing `run` to be generic over a type that only
/// M4-3 will instantiate differently.
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct PollConfig {
    pub client: GithubClient,
    pub repo: String,
    pub watermark_path: PathBuf,
    pub per_page: u32,
    pub max_pages: u32,
    pub dry_run: bool,
    pub sink: Box<dyn Sink + Send>,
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

/// A JSONL destination: one call per normalized issue. Impls must be
/// idempotent w.r.t. re-polling the same issue — the `dedupe_key` on the
/// normalized payload carries enough info for the M4-2 server to dedupe
/// server-side.
pub trait Sink {
    fn emit(&mut self, issue: &NormalizedIssue) -> anyhow::Result<()>;
}

/// Sink that writes JSONL to an arbitrary `Write`. Used by the binary to
/// target either stdout or a file.
pub struct JsonlSink<W: Write + Send> {
    inner: W,
}

impl<W: Write + Send> JsonlSink<W> {
    pub fn new(inner: W) -> Self {
        Self { inner }
    }
}

impl<W: Write + Send> Sink for JsonlSink<W> {
    fn emit(&mut self, issue: &NormalizedIssue) -> anyhow::Result<()> {
        let line = serde_json::to_string(issue)?;
        self.inner.write_all(line.as_bytes())?;
        self.inner.write_all(b"\n")?;
        Ok(())
    }
}

/// Convenience: a sink writing to a path, or stdout if `path == "-"`.
///
/// Returns a `Box<dyn Sink + Send>` so `PollConfig` can take it directly.
pub fn sink_from_path(path: &str) -> anyhow::Result<Box<dyn Sink + Send>> {
    if path == "-" {
        Ok(Box::new(JsonlSink::new(io::stdout())))
    } else {
        let p = Path::new(path);
        if let Some(parent) = p.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let f = OpenOptions::new().create(true).append(true).open(p)?;
        Ok(Box::new(JsonlSink::new(f)))
    }
}

/// Test-only sink that captures emitted issues in memory. Public because
/// `tests/poll_integration.rs` (an integration test, i.e., separate crate)
/// needs to see it.
#[derive(Default, Clone)]
pub struct CaptureSink {
    inner: Arc<Mutex<Vec<NormalizedIssue>>>,
}

impl CaptureSink {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clone the captured issues out of the sink.
    pub fn items(&self) -> Vec<NormalizedIssue> {
        self.inner
            .lock()
            .expect("CaptureSink mutex poisoned")
            .clone()
    }
}

impl Sink for CaptureSink {
    fn emit(&mut self, issue: &NormalizedIssue) -> anyhow::Result<()> {
        let mut guard = self.inner.lock().expect("CaptureSink mutex poisoned");
        guard.push(issue.clone());
        Ok(())
    }
}

/// Drive the poll: read watermark, page through GitHub, emit normalized
/// JSONL, advance the watermark on success.
///
/// Stops when any of the following holds:
/// - the server returned an empty page;
/// - the first entry on a page has `updated_at` older than `since`
///   (defensive — shouldn't happen with `sort=updated&direction=asc`);
/// - `max_pages` has been fetched (in which case we return an error).
pub async fn run(mut cfg: PollConfig) -> anyhow::Result<PollStats> {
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
                    cfg.sink.emit(&norm)?;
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
