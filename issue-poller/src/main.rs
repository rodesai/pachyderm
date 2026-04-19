//! `issue-poller` binary — thin clap-derive wrapper over [`issue_poller::poll::run`].
//!
//! Scope (M4-1): poll → normalize → JSONL to stdout / file, with a
//! file-backed watermark so repeat runs are incremental. M4-3 will swap the
//! JSONL sink for an HTTP POST to the ingestion service.

use std::path::PathBuf;

use anyhow::Context;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use issue_poller::client::GithubClient;
use issue_poller::poll::{self, PollConfig};

/// CLI args. `clap`'s `env` feature lets `--token` fall back to the
/// `GITHUB_TOKEN` environment variable; we never read it from anywhere else.
#[derive(Debug, Parser)]
#[command(
    name = "issue-poller",
    about = "GitHub issue poller (since-watermarked)"
)]
struct Args {
    /// Repository in `owner/name` form. Parsed strictly; a missing slash
    /// is a hard error.
    #[arg(long)]
    repo: String,

    /// GitHub token. Read from `GITHUB_TOKEN` if not provided.
    #[arg(long, env = "GITHUB_TOKEN")]
    token: String,

    /// Path to the watermark file. Defaults to
    /// `./.recall/issue-poller-<repo-slug>.watermark`. Each repo's slug is
    /// URL-encoded so poller instances for different repos don't clobber
    /// each other.
    #[arg(long)]
    watermark: Option<PathBuf>,

    /// Issues per page. GitHub hard-caps this at 100.
    #[arg(long, default_value_t = 100)]
    per_page: u32,

    /// Safety cap on how many pages a single run fetches. Exceeding this
    /// returns an error rather than silently truncating — the watermark
    /// should advance such that subsequent runs don't need this many
    /// pages.
    #[arg(long, default_value_t = 10)]
    max_pages: u32,

    /// Don't advance the watermark on success. Useful for manual smoke
    /// tests against the real GitHub API.
    #[arg(long)]
    dry_run: bool,

    /// Where to write the JSONL. `-` means stdout.
    #[arg(long, default_value = "-")]
    output: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();

    // Strict repo validation. A missing `/` is the common copy-paste error;
    // catch it before we build an invalid URL.
    if !args.repo.contains('/') || args.repo.starts_with('/') || args.repo.ends_with('/') {
        anyhow::bail!("--repo must be in `owner/name` form, got: {}", args.repo);
    }

    let watermark_path = args
        .watermark
        .unwrap_or_else(|| default_watermark_path(&args.repo));

    let client = GithubClient::new(args.token.clone()).context("build GithubClient")?;

    let sink = poll::sink_from_path(&args.output).context("open output sink")?;

    let cfg = PollConfig {
        client,
        repo: args.repo.clone(),
        watermark_path,
        per_page: args.per_page,
        max_pages: args.max_pages,
        dry_run: args.dry_run,
        sink,
    };

    let stats = poll::run(cfg).await?;
    tracing::info!(
        emitted = stats.issues_emitted,
        skipped_prs = stats.pull_requests_skipped,
        pages = stats.pages_fetched,
        "poll finished"
    );
    Ok(())
}

/// `./.recall/issue-poller-<slug>.watermark` where `<slug>` is the repo
/// string with `/` → `%2F` so different owners' repos don't collide on a
/// single host.
fn default_watermark_path(repo: &str) -> PathBuf {
    let slug = repo.replace('/', "%2F");
    PathBuf::from(format!("./.recall/issue-poller-{slug}.watermark"))
}
