//! `recall log` — append a timestamped message to a session's `log.md`.
//!
//! Resolves the target session (explicit `--session` or newest by mtime under
//! `<repo_root>/<dir>/`), validates its `metadata.json` against the frozen
//! schema, then delegates the actual filesystem append to
//! [`crate::session::append_to_log`]. Keeping this module IO-light means the
//! append logic is independently testable without shelling out to `git`.

use std::fs;
use std::path::PathBuf;

use anyhow::{anyhow, Context};
use clap::{ArgGroup, Args};
use recall_schema::{parse_ulid, validate_session_metadata_bytes};

use crate::git;
use crate::session::{self, resolve_latest_session};

/// Default session-root directory, relative to the repo root. Mirrors
/// `commands::init`'s default so `init`/`log` agree out of the box.
const DEFAULT_DIR: &str = ".agent-sessions";

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
#[command(group(
    ArgGroup::new("source")
        .required(true)
        .args(["message", "file"]),
))]
pub struct LogArgs {
    /// Inline log text. Mutually exclusive with `--file`.
    pub message: Option<String>,

    /// Path to a file whose contents are the log message. Mutually exclusive
    /// with the positional `message`.
    #[arg(long = "file")]
    pub file: Option<PathBuf>,

    /// Explicit target session ULID. When omitted, the most recently modified
    /// valid-ULID-named subdirectory under `<repo_root>/<dir>/` is used.
    #[arg(long = "session")]
    pub session: Option<String>,

    /// Session-root directory, relative to the repo root. Must not be absolute.
    #[arg(long, default_value = DEFAULT_DIR, value_parser = parse_relative_path)]
    pub dir: PathBuf,
}

/// Entry point dispatched from [`crate::cli::run`]. `LogArgs` is consumed in
/// line with the other subcommand runners (see `commands::init::run`) — the
/// caller has no reason to retain it after dispatch.
#[allow(clippy::needless_pass_by_value)]
pub fn run(args: LogArgs) -> anyhow::Result<()> {
    let repo_root = git::repo_root().context("determine git repo root")?;
    let sessions_root = repo_root.join(&args.dir);

    let session_dir = match args.session.as_deref() {
        Some(ulid) => {
            // Validate shape before we probe the filesystem, so a
            // `--session not-a-ulid` fails with a clear message.
            parse_ulid(ulid).with_context(|| format!("invalid --session {ulid:?}"))?;
            let candidate = sessions_root.join(ulid);
            if !candidate.is_dir() {
                return Err(anyhow!(
                    "session directory not found: {}",
                    candidate.display()
                ));
            }
            candidate
        }
        None => resolve_latest_session(&sessions_root).with_context(|| {
            format!(
                "resolve most-recent session under {}",
                sessions_root.display()
            )
        })?,
    };

    // Validate metadata.json before touching log.md so we never append to an
    // off-schema session and quietly corrupt it further.
    let metadata_path = session_dir.join("metadata.json");
    let metadata_bytes =
        fs::read(&metadata_path).with_context(|| format!("read {}", metadata_path.display()))?;
    validate_session_metadata_bytes(&metadata_bytes).with_context(|| {
        format!(
            "metadata.json failed schema validation: {}",
            metadata_path.display()
        )
    })?;

    let message = read_message(&args)?;
    session::append_to_log(&session_dir, &message)
        .with_context(|| format!("append to log.md in {}", session_dir.display()))?;

    tracing::info!(path = %session_dir.display(), "log appended");
    println!("{}", session_dir.display());
    Ok(())
}

/// Resolve the message body: either the positional arg or the contents of
/// `--file`. Clap's `ArgGroup` guarantees exactly one is present, but we still
/// handle the impossible case defensively.
fn read_message(args: &LogArgs) -> anyhow::Result<String> {
    match (&args.message, &args.file) {
        (Some(msg), None) => Ok(msg.clone()),
        (None, Some(path)) => {
            fs::read_to_string(path).with_context(|| format!("read --file {}", path.display()))
        }
        // Defensive: the ArgGroup should make both other arms unreachable.
        (Some(_), Some(_)) => Err(anyhow!(
            "--file and positional message are mutually exclusive"
        )),
        (None, None) => Err(anyhow!(
            "exactly one of positional message or --file is required"
        )),
    }
}

/// clap value-parser: reject absolute paths. Same rationale as `init`'s parser —
/// a session root outside the worktree makes the commit-stamping story incoherent.
fn parse_relative_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return Err(format!("--dir must be a repo-relative path, got {raw:?}"));
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_reject_absolute_dir() {
        // given an absolute path
        let err = parse_relative_path("/tmp/sessions").expect_err("absolute must be rejected");

        // then the error mentions the constraint
        assert!(err.contains("repo-relative"), "unexpected error: {err}");
    }
}
