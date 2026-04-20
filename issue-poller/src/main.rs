//! `issue-poller` binary — thin clap-derive wrapper over [`issue_poller::poll::run`].
//!
//! Scope (M4-3): poll → normalize → hand each issue to a pluggable sink.
//! Sinks ship in two flavours (`FILE` for JSONL to stdout / file, `HTTP` for
//! a POST to the Ingestion Service); the choice is made at argv time via
//! `--sink` and is then opaque to the poll loop.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, ValueEnum};
use reqwest::Url;
use tracing_subscriber::EnvFilter;

use issue_poller::client::GithubClient;
use issue_poller::poll::{self, PollConfig};
use issue_poller::sink::{FileSink, HttpSink, IssueSink};

/// Which sink the poll loop hands each normalized issue to. `FILE` is the
/// M4-1 behavior; `HTTP` is M4-3's Ingestion-Service wiring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SinkKind {
    File,
    Http,
}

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

    /// Where each issue goes. `FILE` writes JSONL to `--output`; `HTTP`
    /// POSTs to `<--ingestion-endpoint>/v1/issues` with bearer auth.
    #[arg(long, value_enum, default_value_t = SinkKind::File)]
    sink: SinkKind,

    /// FILE-sink target. `-` (the default) means stdout, any other value
    /// is a filesystem path opened in create-or-append mode.
    #[arg(long, default_value = "-")]
    output: String,

    /// HTTP-sink base URL (Ingestion Service endpoint). The `/v1/issues`
    /// path is appended by the sink — pass just scheme + host + port.
    /// Defaults to the compose stack's published port.
    #[arg(
        long = "ingestion-endpoint",
        env = "RECALL_INGESTION_URL",
        default_value = "http://localhost:8080"
    )]
    ingestion_endpoint: String,

    /// Shared-secret bearer token for the Ingestion Service. Hidden from
    /// `--help` and from `--help`'s env-values listing to nudge users
    /// toward setting `RECALL_INGESTION_AUTH_SECRET` once and forgetting
    /// about it. Required when `--sink HTTP`.
    #[arg(
        long = "ingestion-auth-secret",
        env = "RECALL_INGESTION_AUTH_SECRET",
        hide = true,
        hide_env_values = true
    )]
    ingestion_auth_secret: Option<String>,

    /// HTTP-sink request timeout in seconds. Covers the whole round-trip
    /// (connect + body upload + response read).
    #[arg(long = "http-timeout-secs", default_value_t = 30)]
    http_timeout_secs: u64,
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
        .clone()
        .unwrap_or_else(|| default_watermark_path(&args.repo));

    let client = GithubClient::new(args.token.clone()).context("build GithubClient")?;

    let sink: Arc<dyn IssueSink> = match args.sink {
        SinkKind::File => {
            let file_sink = FileSink::from_cli(&args.output).context("open output sink")?;
            Arc::new(file_sink)
        }
        SinkKind::Http => {
            let secret = args.ingestion_auth_secret.clone().ok_or_else(|| {
                anyhow::anyhow!(
                    "--sink HTTP requires --ingestion-auth-secret (or the \
                     RECALL_INGESTION_AUTH_SECRET env var)"
                )
            })?;
            let endpoint = Url::parse(&args.ingestion_endpoint).with_context(|| {
                format!(
                    "--ingestion-endpoint is not a valid URL: {}",
                    args.ingestion_endpoint
                )
            })?;
            let http_sink = HttpSink::new(
                endpoint,
                secret,
                Duration::from_secs(args.http_timeout_secs),
            );
            Arc::new(http_sink)
        }
    };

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
