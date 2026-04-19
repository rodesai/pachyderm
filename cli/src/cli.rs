//! Top-level clap derive types and dispatch.

use clap::{Parser, Subcommand};

use crate::commands::init::{self, InitArgs};

/// `recall` — CLI for managing agent session artifacts.
///
/// Subcommands are added in later PRs (M0-4 `log`, M0-5 `summarize`,
/// M0-6 `link-commits`). Today the only variant is [`Command::Init`].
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
}

/// Dispatch a parsed CLI invocation to the appropriate subcommand.
pub fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::Init(args) => init::run(args),
    }
}
