//! `recall` CLI library crate.
//!
//! The binary (`src/main.rs`) is a thin wrapper that parses `Cli` and dispatches
//! to [`run`]. All testable logic — git-state probing, session-dir materialization,
//! subcommand implementations — lives here so it can be exercised from unit and
//! integration tests without spawning a subprocess.
//!
//! Subcommand modules live under `commands::*`. M0-3 (this crate's first landing)
//! only ships `init`; M0-4/M0-5/M0-6 will each add another module under `commands/`
//! and a corresponding variant on [`Command`].

pub mod cli;
pub mod commands {
    pub mod init;
}
pub mod git;
pub mod session;

pub use cli::{run, Cli, Command};
