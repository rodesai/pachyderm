//! `recall summarize --from-log` — draft `summary.md` from a session's `log.md`.
//!
//! This is the non-AI path only: a deterministic transform over the log's
//! timestamped sections. A later task wires in an optional Claude-backed path;
//! the `--from-log` flag is required today so the subcommand stays future-proof
//! without speculative abstractions (an un-flagged invocation errors out
//! pointing at the future AI path).
//!
//! Resolves the target session (explicit `--session` or newest by mtime under
//! `<repo_root>/<dir>/`), validates its `metadata.json` against the frozen
//! schema, then delegates the actual filesystem work to
//! [`crate::session::summarize_log`]. Keeping this module IO-light means the
//! transform is independently testable without shelling out to `git`.

use std::fs;
use std::path::PathBuf;

use anyhow::{anyhow, Context};
use clap::Args;
use recall_schema::{parse_ulid, validate_session_metadata_bytes};

use crate::git;
use crate::session::{self, resolve_latest_session};

/// Default session-root directory, relative to the repo root. Mirrors
/// `commands::init`'s default so `init`/`log`/`summarize` agree out of the box.
const DEFAULT_DIR: &str = ".agent-sessions";

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct SummarizeArgs {
    /// Explicit target session ULID. When omitted, the most recently modified
    /// valid-ULID-named subdirectory under `<repo_root>/<dir>/` is used.
    #[arg(long = "session")]
    pub session: Option<String>,

    /// Session-root directory, relative to the repo root. Must not be absolute.
    #[arg(long, default_value = DEFAULT_DIR, value_parser = parse_relative_path)]
    pub dir: PathBuf,

    /// Use the deterministic log-derived summary. REQUIRED in this release —
    /// an AI-assisted path lands in a later task. Keeping the flag required
    /// today means adding the AI path is purely additive.
    #[arg(long = "from-log", required = true)]
    pub from_log: bool,

    /// Overwrite an existing non-default `summary.md`. Without this flag, a
    /// summary file that already has user content is left untouched and the
    /// subcommand errors out.
    #[arg(long = "overwrite", default_value_t = false)]
    pub overwrite: bool,
}

/// Entry point dispatched from [`crate::cli::run`]. Consumes `SummarizeArgs`
/// to match the other subcommand runners (`commands::init::run`,
/// `commands::log::run`).
#[allow(clippy::needless_pass_by_value)]
pub fn run(args: SummarizeArgs) -> anyhow::Result<()> {
    // Belt-and-braces: clap enforces `required = true` on `--from-log`, but
    // re-check here so a caller invoking the library entry point directly
    // still gets the intended error.
    if !args.from_log {
        return Err(anyhow!(
            "`recall summarize` requires `--from-log` today; the AI-assisted path lands in a later task"
        ));
    }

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

    // Validate metadata.json before touching summary.md so we never overwrite
    // an off-schema session and quietly corrupt it further.
    let metadata_path = session_dir.join("metadata.json");
    let metadata_bytes =
        fs::read(&metadata_path).with_context(|| format!("read {}", metadata_path.display()))?;
    validate_session_metadata_bytes(&metadata_bytes).with_context(|| {
        format!(
            "metadata.json failed schema validation: {}",
            metadata_path.display()
        )
    })?;

    session::summarize_log(&session_dir, args.overwrite)
        .with_context(|| format!("summarize log for session {}", session_dir.display()))?;

    tracing::info!(path = %session_dir.display(), "summary drafted");
    println!("{}", session_dir.display());
    Ok(())
}

/// clap value-parser: reject absolute paths. Same rationale as `init`/`log`'s
/// parser — a session root outside the worktree makes the commit-stamping
/// story incoherent.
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
        // given: an absolute path
        let err = parse_relative_path("/tmp/sessions").expect_err("absolute must be rejected");

        // then: the error mentions the constraint
        assert!(err.contains("repo-relative"), "unexpected error: {err}");
    }
}
