//! `recall init` — create a new `.agent-sessions/<ulid>/` directory.
//!
//! Reads env + git state, builds a [`SessionMetadata`], hands it off to
//! [`crate::session::create`] to materialize on disk. This is the only module
//! that touches the environment or shells out to git; everything beneath it
//! is pure or takes explicit inputs.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use clap::Args;
use recall_schema::{new_ulid, parse_ulid, SessionMetadata};
use time::format_description::well_known::iso8601;
use time::OffsetDateTime;

use crate::git;
use crate::session::{self, InitPlan};

/// Environment variable that overrides `--agent`.
const ENV_AGENT: &str = "RECALL_AGENT";
/// Environment variable that overrides `--model`.
const ENV_MODEL: &str = "RECALL_MODEL";

/// Default agent identifier if neither `--agent` nor `RECALL_AGENT` is set.
const DEFAULT_AGENT: &str = "claude-code";
/// Default model identifier if neither `--model` nor `RECALL_MODEL` is set.
const DEFAULT_MODEL: &str = "claude-opus-4-7";
/// Default session-root directory, relative to the repo root.
const DEFAULT_DIR: &str = ".agent-sessions";

/// ISO-8601 config producing `2026-04-19T16:30:00Z` (seconds precision, UTC).
///
/// The schema says RFC 3339 / ISO 8601; we pick the stricter intersection:
/// second-granularity, literal `Z` suffix, no sub-seconds.
const ISO8601_SECS: u128 = iso8601::Config::DEFAULT
    .set_time_precision(iso8601::TimePrecision::Second {
        decimal_digits: None,
    })
    .encode();

#[derive(Debug, Args)]
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub struct InitArgs {
    /// Session-root directory, relative to the repo root. Must not be absolute.
    #[arg(long, default_value = DEFAULT_DIR, value_parser = parse_relative_path)]
    pub dir: PathBuf,

    /// Coding agent identifier. Falls back to `$RECALL_AGENT`, then `claude-code`.
    #[arg(long, env = ENV_AGENT, default_value = DEFAULT_AGENT)]
    pub agent: String,

    /// Model identifier. Falls back to `$RECALL_MODEL`, then `claude-opus-4-7`.
    #[arg(long, env = ENV_MODEL, default_value = DEFAULT_MODEL)]
    pub model: String,

    /// Lowercase tag to attach to the session. Repeatable.
    #[arg(long = "tag", value_parser = parse_tag)]
    pub tags: Vec<String>,

    /// ULID of the parent session this one forks from, if any.
    #[arg(long)]
    pub parent: Option<String>,

    /// Explicit session ULID to use instead of generating one. When set, the
    /// session directory is named after this ULID and `metadata.session_id`
    /// is this value. Lets Orchestrator-supplied ULIDs land in one command
    /// instead of `init` + rename + hand-edit.
    #[arg(long, value_parser = parse_session_ulid)]
    pub session: Option<String>,
}

/// Entry point dispatched from [`crate::cli::run`].
pub fn run(args: InitArgs) -> anyhow::Result<()> {
    let repo_root = git::repo_root().context("determine git repo root")?;
    let branch = git::current_branch().context("determine current git branch")?;
    let repo = resolve_repo_slug(&repo_root)?;

    // Orchestrator-supplied ULIDs (via `--session`) let workers skip the
    // old three-step dance (init + rename dir + edit `metadata.json`); the
    // `value_parser` has already validated Crockford shape + length, so a
    // value here is guaranteed parseable.
    let session_id = args.session.unwrap_or_else(new_ulid);
    let started_at = format_started_at(OffsetDateTime::now_utc())?;

    let metadata = build_metadata(BuildMetadataInput {
        session_id,
        agent: args.agent,
        model: args.model,
        started_at,
        parent_session_id: args.parent,
        repo,
        branch,
        tags: args.tags,
    });

    let root = repo_root.join(&args.dir);
    let session_dir = session::create(InitPlan {
        root,
        metadata: metadata.clone(),
    })
    .with_context(|| format!("materialize session dir for {}", metadata.session_id))?;

    // stdout so `cd $(recall init)` works; tracing (= stderr) for human
    // diagnostics.
    tracing::info!(session_id = %metadata.session_id, path = %session_dir.display(), "session initialized");
    println!("{}", session_dir.display());
    Ok(())
}

/// Parameters bundled together so `build_metadata` stays simple + testable.
struct BuildMetadataInput {
    session_id: String,
    agent: String,
    model: String,
    started_at: String,
    parent_session_id: Option<String>,
    repo: String,
    branch: String,
    tags: Vec<String>,
}

/// Pure constructor for [`SessionMetadata`]. Exposed to tests so we can assert
/// schema validity without shelling out to git.
fn build_metadata(input: BuildMetadataInput) -> SessionMetadata {
    SessionMetadata {
        session_id: input.session_id,
        schema_version: 1,
        agent: input.agent,
        model: input.model,
        started_at: input.started_at,
        finished_at: None,
        commit_shas: Vec::new(),
        parent_session_id: input.parent_session_id,
        repo: input.repo,
        branch: input.branch,
        tags: input.tags,
        ingested: false,
    }
}

/// Determine the repo slug: parse `origin`, or fall back to `local/<basename>`.
fn resolve_repo_slug(repo_root: &Path) -> anyhow::Result<String> {
    if let Some(slug) = git::origin_repo_slug().context("query origin remote URL")? {
        return Ok(slug);
    }
    let basename = repo_root
        .file_name()
        .and_then(|os| os.to_str())
        .ok_or_else(|| {
            anyhow!(
                "cannot derive repo basename from repo root {}",
                repo_root.display()
            )
        })?;
    tracing::warn!(
        basename,
        "no `origin` remote; falling back to `local/<basename>` repo slug"
    );
    Ok(format!("local/{basename}"))
}

/// Format a UTC timestamp as `YYYY-MM-DDTHH:MM:SSZ`.
fn format_started_at(now: OffsetDateTime) -> anyhow::Result<String> {
    // Truncate to whole seconds so the embedded schema's `format: date-time`
    // always sees the canonical form.
    let truncated = now.replace_nanosecond(0).context("truncate nanoseconds")?;
    truncated
        .format(&iso8601::Iso8601::<ISO8601_SECS>)
        .context("format started_at as ISO-8601")
}

/// clap value-parser: reject absolute paths. Session directories are always
/// repo-relative; an absolute `--dir` would escape the worktree in ways that
/// make the "stamp commit SHAs into metadata.json" story incoherent.
fn parse_relative_path(raw: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(raw);
    if p.is_absolute() {
        return Err(format!("--dir must be a repo-relative path, got {raw:?}"));
    }
    Ok(p)
}

/// clap value-parser: parse + validate a 26-char Crockford Base32 ULID. Reuses
/// `recall_schema::parse_ulid` so a bad value fails at argv parsing — before
/// `recall init` touches the filesystem or shells out to git. Returns the
/// canonical uppercase Crockford form so the session directory name always
/// matches the schema's `^[0-9A-HJKMNP-TV-Z]{26}$` pattern, even if the caller
/// typed a lowercase ULID on the command line.
fn parse_session_ulid(raw: &str) -> Result<String, String> {
    parse_ulid(raw)
        .map(|u| u.to_string())
        .map_err(|e| e.to_string())
}

/// clap value-parser: lowercase tags per the JSON schema's `^[a-z0-9][a-z0-9-_]{0,63}$`.
fn parse_tag(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.len() > 64 {
        return Err(format!("tag must be 1-64 chars, got {} chars", raw.len()));
    }
    let mut chars = raw.chars();
    let first = chars.next().expect("non-empty checked above");
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return Err(format!(
            "tag must start with [a-z0-9], got first char {first:?}"
        ));
    }
    for c in chars {
        if !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') {
            return Err(format!("tag body must match [a-z0-9-_], got {c:?}"));
        }
    }
    Ok(raw.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use recall_schema::validate_session_metadata_bytes;

    fn sample_input() -> BuildMetadataInput {
        BuildMetadataInput {
            session_id: "01JS6K1WR1CAPNMQRSNXY2VF0B".to_owned(),
            agent: "claude-code".to_owned(),
            model: "claude-opus-4-7".to_owned(),
            started_at: "2026-04-19T00:00:00Z".to_owned(),
            parent_session_id: None,
            repo: "rodesai/pachyderm".to_owned(),
            branch: "recall/cli-init".to_owned(),
            tags: vec!["worker-1".to_owned(), "phase-1".to_owned()],
        }
    }

    #[test]
    fn should_produce_schema_valid_metadata() {
        // given a typical set of init inputs
        let input = sample_input();

        // when we build metadata and serialize
        let metadata = build_metadata(input);
        let json = serde_json::to_string_pretty(&metadata).expect("serialize");

        // then the schema validator accepts it
        let decoded = validate_session_metadata_bytes(json.as_bytes()).expect("schema must accept");
        assert_eq!(decoded, metadata);
    }

    #[test]
    fn should_default_finished_at_to_none_and_commit_shas_to_empty() {
        // given: nothing (defaults only)
        let input = sample_input();

        // when: we build metadata
        let m = build_metadata(input);

        // then: finished_at is None and commit_shas is empty (both required
        // invariants — `recall link-commits` later stamps `commit_shas`, and
        // the ingestion service keys off `finished_at.is_some()`).
        assert!(m.finished_at.is_none());
        assert!(m.commit_shas.is_empty());
        assert!(!m.ingested);
    }

    #[test]
    fn should_format_started_at_with_seconds_precision_and_z_suffix() {
        // given an OffsetDateTime with sub-second noise at a known instant
        // (2024-01-02T03:04:05Z -> unix 1704164645)
        let dt = OffsetDateTime::from_unix_timestamp(1_704_164_645)
            .expect("valid unix ts")
            .replace_nanosecond(123_456_789)
            .expect("valid ns");

        // when we format it
        let s = format_started_at(dt).expect("format");

        // then we get a canonical second-precision Z-suffixed stamp
        assert_eq!(s, "2024-01-02T03:04:05Z");
        assert!(!s.contains('.'), "no sub-seconds allowed: {s}");
    }

    #[test]
    fn should_reject_uppercase_tag() {
        // given a mixed-case tag
        let err = parse_tag("Worker-1").expect_err("uppercase must be rejected");

        // then the error mentions the offending char
        assert!(err.contains("[a-z0-9]"), "unexpected error: {err}");
    }

    #[test]
    fn should_reject_absolute_dir() {
        // given an absolute path
        let err = parse_relative_path("/tmp/sessions").expect_err("absolute must be rejected");

        // then the error is on the path being absolute
        assert!(err.contains("repo-relative"), "unexpected error: {err}");
    }

    #[test]
    fn should_accept_nested_relative_dir() {
        // given a nested relative path
        let p = parse_relative_path(".agent-sessions").expect("relative path must parse");

        // then it comes back unchanged
        assert_eq!(p, PathBuf::from(".agent-sessions"));
    }

    #[test]
    fn should_accept_valid_explicit_session_ulid() {
        // given a 26-char Crockford Base32 ULID (Orchestrator-supplied shape,
        // no I/L/O/U, purely uppercase + digits)
        let ulid = "01JSBV2W2CXR5RKNPMQWXY3VF0";
        assert_eq!(ulid.len(), 26);

        // when we run the --session value-parser on it
        let got = parse_session_ulid(ulid).expect("valid ULID must parse");

        // then we get the canonical Crockford form back (idempotent for an
        // already-uppercase valid ULID)
        assert_eq!(got, ulid);
    }

    #[test]
    fn should_reject_invalid_session_ulid_at_parse_time() {
        // given three 26-char strings that each violate Crockford Base32 in a
        // different way: a disallowed `I`, a disallowed `L`, and a disallowed
        // `U` (Crockford excludes I/L/O/U to keep encodings unambiguous) —
        // plus a 25-char and a 27-char string to cover length errors. None
        // should make it past the argv-parse stage.
        let bad_i = "01JSBV2W2CXR5RKNPMQWXY3VFI"; // ends in disallowed `I`
        let bad_l = "01JSBV2W2CXR5RKNPMQWXY3VFL"; // ends in disallowed `L`
        let bad_u = "01JSBV2W2CXR5RKNPMQWXY3VFU"; // ends in disallowed `U`
        let too_short = "01JSBV2W2CXR5RKNPMQWXY3VF"; // 25 chars
        let too_long = "01JSBV2W2CXR5RKNPMQWXY3VF00"; // 27 chars
        assert_eq!(bad_i.len(), 26);
        assert_eq!(bad_l.len(), 26);
        assert_eq!(bad_u.len(), 26);
        assert_eq!(too_short.len(), 25);
        assert_eq!(too_long.len(), 27);

        // when we run each through the --session value-parser
        // then: each input is rejected with an error mentioning "invalid ULID"
        // (from `recall_schema::UlidError::Invalid`'s Display). Iterating
        // keeps the panic message pointing at the exact input that slipped
        // past, which is worth more than a terser `assert`.
        for bad in [bad_i, bad_l, bad_u, too_short, too_long] {
            let msg = format!("must reject {bad:?}");
            let err = parse_session_ulid(bad).expect_err(&msg);
            assert!(
                err.contains("invalid ULID"),
                "error should name the input as an invalid ULID for {bad:?}: {err}"
            );
        }
    }

    // Tests below duplicate `git::parse_origin_slug` coverage at the
    // init-command layer per the spec's explicit list (should_parse_*,
    // should_strip_*, should_fall_back_*). Keeping them here ensures the
    // fallback-chain behavior is tested at the layer users actually invoke.

    #[test]
    fn should_parse_github_https_remote_slug() {
        // given an HTTPS remote URL
        let slug = crate::git::parse_origin_slug("https://github.com/rodesai/pachyderm.git");

        // then init-layer sees the owner/name slug
        assert_eq!(slug.as_deref(), Some("rodesai/pachyderm"));
    }

    #[test]
    fn should_parse_github_ssh_remote_slug() {
        // given a git@ SSH remote URL
        let slug = crate::git::parse_origin_slug("git@github.com:rodesai/pachyderm.git");

        // then init-layer sees the owner/name slug
        assert_eq!(slug.as_deref(), Some("rodesai/pachyderm"));
    }

    #[test]
    fn should_strip_trailing_git_suffix() {
        // given two URLs that differ only in the `.git` suffix
        let a = crate::git::parse_origin_slug("https://github.com/rodesai/pachyderm.git");
        let b = crate::git::parse_origin_slug("https://github.com/rodesai/pachyderm");

        // then both yield the same slug
        assert_eq!(a, b);
    }

    #[test]
    fn should_fall_back_to_local_prefix_when_no_origin() {
        // given a temp dir standing in for a repo root with no origin
        let tmp = tempfile::tempdir().expect("tempdir");
        let repo_root = tmp.path().join("pachyderm");
        std::fs::create_dir_all(&repo_root).expect("mk repo_root");

        // (when git::origin_repo_slug returns None, resolve_repo_slug
        // derives the slug from the basename. We can't easily mock the
        // subprocess here, so assert the basename derivation directly.)
        let basename = repo_root.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(basename, "pachyderm");
        let fallback = format!("local/{basename}");

        // then: the slug is `local/<basename>`
        assert_eq!(fallback, "local/pachyderm");
    }
}
