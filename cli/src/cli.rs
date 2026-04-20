//! Top-level clap derive types and dispatch.

use clap::{Parser, Subcommand};

use crate::commands::init::{self, InitArgs};
use crate::commands::link_commits::{self, LinkCommitsArgs};
use crate::commands::log::{self, LogArgs};
use crate::commands::push::{self, PushArgs};
use crate::commands::query::{self, QueryArgs};
use crate::commands::summarize::{self, SummarizeArgs};

/// `recall` — CLI for managing agent session artifacts.
///
/// Subcommands land in a handful of PRs: M0-3 shipped `init`, M0-4 added
/// `log`, M0-5 added `summarize`, M0-6 added `link-commits`; M1-6 added
/// `push`; M3-6 adds `query`.
#[derive(Debug, Parser)]
#[command(
    name = "recall",
    about = "Recall CLI for agent session artifacts",
    version
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Initialize a new `.agent-sessions/<ulid>/` directory with a validated
    /// `metadata.json` and empty prompt/log/summary stubs.
    #[command(about = "Initialize a new agent session directory")]
    Init(InitArgs),

    /// Append a timestamped message to a session's `log.md`.
    #[command(about = "Append a message to a session's log.md")]
    Log(LogArgs),

    /// Draft `summary.md` from the session's `log.md`. The AI-assisted path
    /// is a future task; the `--from-log` flag is required today.
    #[command(about = "Draft summary.md from log.md")]
    Summarize(SummarizeArgs),

    /// Stamp git commit SHAs into a session's `metadata.json.commit_shas`.
    /// Defaults to `git log --since=<metadata.started_at>` when no SHAs are
    /// given; replaces the list wholesale unless `--append` is passed.
    #[command(
        name = "link-commits",
        about = "Stamp git commit SHAs into metadata.json"
    )]
    LinkCommits(LinkCommitsArgs),

    /// Tar up a session dir and POST it to the Ingestion Service.
    /// Phase-1 local-testing shortcut; Phase 2 replaces this with a
    /// CI-driven push on merge to `main` (see PLAN.md §3.2).
    #[command(about = "Push a session to the Ingestion Service (local testing)")]
    Push(PushArgs),

    /// POST a prompt + optional commit SHAs to the Query Service and
    /// pretty-print the ranked results (or `--json` the raw response).
    #[command(about = "Query the Query Service for ranked context")]
    Query(QueryArgs),
}

/// Dispatch a parsed CLI invocation to the appropriate subcommand.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Init(args) => init::run(args),
        Command::Log(args) => log::run(args),
        Command::Summarize(args) => summarize::run(args),
        Command::LinkCommits(args) => link_commits::run(args),
        Command::Push(args) => push::run(args),
        Command::Query(args) => query::run(args),
    }
}
