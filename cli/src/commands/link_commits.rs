//! `recall link-commits` — stamp git SHAs into a session's `metadata.json`.
//!
//! Closes the M0 CLI stable alongside `init` / `log` / `summarize`.
//!
//! Resolution order for the target session: explicit `--session <ULID>` → newest
//! by mtime under `<repo_root>/<dir>/` (see [`crate::session::resolve_latest_session`]).
//! Validates `metadata.json` against the frozen schema before and after writing,
//! so a mid-flight drift can never leak a bad artifact.
//!
//! Source-of-truth rules for the new SHA list:
//!
//! 1. If positional `shas` are given, use them verbatim (after per-SHA format
//!    validation), preserving caller order and dropping later duplicates.
//! 2. Otherwise compute via `git log --format=%H --since=<cutoff> HEAD` in the
//!    repo root. The cutoff is `--since` if set, else `metadata.started_at`.
//!    git log is newest-first by default, so the resulting list is too; this
//!    is load-bearing because the replace-by-default mode persists that order.
//! 3. `--append` unions the derived list into `metadata.commit_shas`, keeping
//!    the existing positions intact and appending only previously-unseen
//!    entries. The default (no `--append`) replaces wholesale.
//!
//! Keeping the IO thin here — the subcommand resolves inputs, then delegates
//! read-modify-validate-write to [`crate::session::stamp_commit_shas`].

use std::fs;
use std::path::PathBuf;

use anyhow::{anyhow, Context};
use clap::Args;
use recall_schema::{parse_ulid, validate_session_metadata_bytes};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::git;
use crate::session::{self, resolve_latest_session};

/// Default session-root directory, relative to the repo root. Mirrors the
/// other subcommands so `init` / `log` / `summarize` / `link-commits` agree
/// out of the box.
const DEFAULT_DIR: &str = ".agent-sessions";

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct LinkCommitsArgs {
    /// Explicit commit SHAs to stamp. Each must match the schema's
    /// `^[0-9a-f]{7,40}$` pattern. If omitted, `recall link-commits` derives
    /// the list from `git log --format=%H --since=<cutoff> HEAD`.
    pub shas: Vec<String>,

    /// Explicit target session ULID. When omitted, the most recently modified
    /// valid-ULID-named subdirectory under `<repo_root>/<dir>/` is used.
    #[arg(long = "session")]
    pub session: Option<String>,

    /// Session-root directory, relative to the repo root. Must not be absolute.
    #[arg(long, default_value = DEFAULT_DIR, value_parser = parse_relative_path)]
    pub dir: PathBuf,

    /// Union the derived SHAs into the existing `commit_shas` list instead of
    /// replacing it. Existing entries keep their positions; new entries not
    /// already present are appended in order.
    #[arg(long = "append", default_value_t = false)]
    pub append: bool,

    /// Override the "since" cutoff used when no positional SHAs are given.
    /// ISO-8601 / RFC 3339. Defaults to the target session's `started_at`.
    #[arg(long = "since")]
    pub since: Option<String>,
}

/// Entry point dispatched from [`crate::cli::run`]. Consumes `LinkCommitsArgs`
/// to match the other subcommand runners.
#[allow(clippy::needless_pass_by_value)]
pub fn run(args: LinkCommitsArgs) -> anyhow::Result<()> {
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

    // Validate + parse metadata.json before touching it, so we never write
    // atop an already-corrupt artifact.
    let metadata_path = session_dir.join("metadata.json");
    let metadata_bytes =
        fs::read(&metadata_path).with_context(|| format!("read {}", metadata_path.display()))?;
    let metadata = validate_session_metadata_bytes(&metadata_bytes).with_context(|| {
        format!(
            "metadata.json failed schema validation: {}",
            metadata_path.display()
        )
    })?;

    let new_shas = if args.shas.is_empty() {
        // Default path: derive SHAs from git log since the cutoff.
        let cutoff = match args.since.as_deref() {
            Some(raw) => {
                parse_rfc3339_cutoff(raw).with_context(|| format!("parse --since {raw:?}"))?
            }
            None => parse_rfc3339_cutoff(&metadata.started_at).with_context(|| {
                format!(
                    "parse metadata.started_at {:?} as RFC 3339",
                    metadata.started_at
                )
            })?,
        };
        git::log_shas_since(&repo_root, &cutoff).context("enumerate commits via git log")?
    } else {
        // Explicit-argv path: format-validate each, dedup in-order.
        validate_and_dedupe_shas(&args.shas)?
    };

    let returned = session::stamp_commit_shas(&session_dir, &new_shas, args.append)
        .with_context(|| format!("stamp commit_shas for session {}", session_dir.display()))?;

    tracing::info!(
        path = %returned.display(),
        count = new_shas.len(),
        append = args.append,
        "commit_shas stamped"
    );
    println!("{}", returned.display());
    Ok(())
}

/// Format-validate each SHA against the schema's `^[0-9a-f]{7,40}$` pattern
/// and dedup in-order. Callers rely on argv order being preserved.
fn validate_and_dedupe_shas(raw: &[String]) -> anyhow::Result<Vec<String>> {
    let mut out: Vec<String> = Vec::with_capacity(raw.len());
    for sha in raw {
        if !session::is_valid_commit_sha(sha) {
            return Err(anyhow!(
                "invalid commit SHA {sha:?}: must match ^[0-9a-f]{{7,40}}$"
            ));
        }
        if !out.iter().any(|existing| existing == sha) {
            out.push(sha.clone());
        }
    }
    Ok(out)
}

/// Parse an ISO-8601 / RFC 3339 timestamp into an `OffsetDateTime`. Accepts
/// the canonical second-precision shape our schema emits
/// (`YYYY-MM-DDTHH:MM:SSZ`) as well as any RFC 3339 form `time` understands.
fn parse_rfc3339_cutoff(raw: &str) -> anyhow::Result<OffsetDateTime> {
    OffsetDateTime::parse(raw, &Rfc3339)
        .with_context(|| format!("not a valid RFC 3339 timestamp: {raw:?}"))
}

/// clap value-parser: reject absolute paths. Same rationale as `init` / `log`
/// — a session root outside the worktree makes the commit-stamping story
/// incoherent.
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

    #[test]
    fn should_dedupe_explicit_shas_preserving_argv_order() {
        // given: an argv list with one duplicate and distinct entries
        let raw = vec![
            "aaaaaaa".to_owned(),
            "bbbbbbb".to_owned(),
            "aaaaaaa".to_owned(),
            "ccccccc".to_owned(),
        ];

        // when: we validate + dedupe
        let out = validate_and_dedupe_shas(&raw).expect("valid shas");

        // then: argv order is preserved, the second `aaaaaaa` is dropped
        assert_eq!(
            out,
            vec![
                "aaaaaaa".to_owned(),
                "bbbbbbb".to_owned(),
                "ccccccc".to_owned(),
            ]
        );
    }

    #[test]
    fn should_reject_malformed_explicit_shas() {
        // given: argv that contains a 5-char short-hash (too short per the schema)
        let raw = vec!["abc12".to_owned()];

        // when: we validate
        let err = validate_and_dedupe_shas(&raw).expect_err("5-char must be rejected");

        // then: the error names the pattern
        let msg = format!("{err:#}");
        assert!(
            msg.contains("7,40") || msg.contains("[0-9a-f]"),
            "error should cite the SHA pattern: {msg}"
        );
    }

    #[test]
    fn should_parse_canonical_iso8601_cutoff() {
        // given: the canonical shape our metadata writer emits
        let cut = parse_rfc3339_cutoff("2026-04-19T18:00:00Z").expect("parse");

        // then: we get the expected instant back
        assert_eq!(cut.year(), 2026);
        assert_eq!(cut.hour(), 18);
    }
}
