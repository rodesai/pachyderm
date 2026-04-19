# Summary

M0-3: scaffolded `cli/` crate and landed `recall init` subcommand.

Binary `recall` + lib `recall-cli`. Layout: `cli::{Cli, Command, run}`,
`commands::init`, pure `session::create`, thin `git` subprocess wrappers.
Module split keeps env/git reads in `commands/init.rs` and makes
`session::create` trivially testable. Belt-and-braces schema re-validation in
`session::create` catches future struct/schema drift before filesystem writes.

Decisions: `std::process::Command` over `git2` (no C dep); `tempfile` + raw
`Command` over `assert_cmd` (fewer dev-deps); tag validation at clap
`value_parser` layer per the schema pattern; stdout is the session-dir path,
tracing goes to stderr so `cd $(recall init)` works.

14 unit tests + 4 integration tests, all given/when/then, all `should_*`.
`cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test --workspace` green.
