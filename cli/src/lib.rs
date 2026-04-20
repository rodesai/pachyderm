//! `recall` CLI library crate.
//!
//! The binary (`src/main.rs`) is a thin wrapper that parses `Cli` and dispatches
//! to [`run`]. All testable logic — git-state probing, session-dir materialization,
//! subcommand implementations — lives here so it can be exercised from unit and
//! integration tests without spawning a subprocess.
//!
//! Subcommand modules live under `commands::*`. M0-3 shipped `init`; M0-4
//! added `log`; M0-5 added `summarize`; M0-6 added `link-commits`; M1-6
//! added `push`; M3-6 adds `query`.

pub mod cli;
pub mod commands {
    pub mod init;
    pub mod link_commits;
    pub mod log;
    pub mod push;
    pub mod query;
    pub mod summarize;
}
pub mod git;
pub mod push;
pub mod session;

pub use cli::{run, Cli, Command};
