//! Thin wrappers around the `git` subprocess.
//!
//! Using `std::process::Command` rather than `git2` keeps the binary free of a
//! C dependency; the three calls we need here are short-lived and trivially
//! mockable via shell (the integration tests drive a real `git` binary in a
//! tempdir). If we ever need fine-grained object-DB access we can revisit.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, Context};
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Return the absolute path to the current git repository's worktree root.
pub fn repo_root() -> anyhow::Result<PathBuf> {
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .context("failed to spawn `git rev-parse --show-toplevel`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`git rev-parse --show-toplevel` failed: {}",
            stderr.trim()
        ));
    }

    let path = String::from_utf8(output.stdout)
        .context("`git rev-parse --show-toplevel` produced non-UTF8 output")?
        .trim()
        .to_owned();

    if path.is_empty() {
        return Err(anyhow!(
            "`git rev-parse --show-toplevel` returned empty path"
        ));
    }

    Ok(PathBuf::from(path))
}

/// Return the current branch name, or an error if HEAD is detached.
pub fn current_branch() -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(["branch", "--show-current"])
        .output()
        .context("failed to spawn `git branch --show-current`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`git branch --show-current` failed: {}",
            stderr.trim()
        ));
    }

    let branch = String::from_utf8(output.stdout)
        .context("`git branch --show-current` produced non-UTF8 output")?
        .trim()
        .to_owned();

    if branch.is_empty() {
        return Err(anyhow!(
            "`git branch --show-current` returned empty output (detached HEAD?)"
        ));
    }

    Ok(branch)
}

/// Return the `owner/name` slug extracted from `origin`'s URL, or `Ok(None)` if
/// no `origin` remote is configured.
pub fn origin_repo_slug() -> anyhow::Result<Option<String>> {
    let output = Command::new("git")
        .args(["remote", "get-url", "origin"])
        .output()
        .context("failed to spawn `git remote get-url origin`")?;

    if !output.status.success() {
        // Missing remote is the common case; treat it as `None` rather than an
        // error so callers can fall back to a local-prefixed slug.
        return Ok(None);
    }

    let url = String::from_utf8(output.stdout)
        .context("`git remote get-url origin` produced non-UTF8 output")?
        .trim()
        .to_owned();

    if url.is_empty() {
        return Ok(None);
    }

    Ok(parse_origin_slug(&url))
}

/// Run `git log --format=%H --since=<rfc3339> HEAD` in the given repo root and
/// return the 40-char SHAs, newest-first (git's default order).
///
/// `since` is formatted as RFC 3339; git accepts this directly as a commit
/// filter. Empty lines are skipped. Fails loud if git exits non-zero.
pub fn log_shas_since(repo_root: &Path, since: &OffsetDateTime) -> anyhow::Result<Vec<String>> {
    let since_str = since
        .format(&Rfc3339)
        .context("format `since` as RFC 3339")?;
    let output = Command::new("git")
        .args(["log", "--format=%H", "--since", &since_str, "HEAD"])
        .current_dir(repo_root)
        .output()
        .context("failed to spawn `git log --format=%H --since=<ts> HEAD`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`git log --format=%H --since={} HEAD` failed: {}",
            since_str,
            stderr.trim()
        ));
    }

    let stdout = String::from_utf8(output.stdout).context("`git log` produced non-UTF8 output")?;
    Ok(parse_log_shas(&stdout))
}

/// Parse newline-separated SHAs, filtering empties. Extracted for unit-testing
/// without spawning git.
fn parse_log_shas(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Extract an `owner/name` slug from a GitHub-style remote URL.
///
/// Accepts:
///   - `https://github.com/<owner>/<name>.git`
///   - `https://github.com/<owner>/<name>`
///   - `git@github.com:<owner>/<name>.git`
///
/// Returns `None` for anything else — the caller falls back to `"local/<dir>"`.
pub(crate) fn parse_origin_slug(url: &str) -> Option<String> {
    // Strip scheme / ssh prefix to get a `host/path` or `host:path` form, then
    // normalize to `path` = "<owner>/<name>[.git]".
    let path = if let Some(rest) = url.strip_prefix("https://") {
        rest.split_once('/').map(|(_, p)| p.to_owned())?
    } else if let Some(rest) = url.strip_prefix("http://") {
        rest.split_once('/').map(|(_, p)| p.to_owned())?
    } else if let Some(rest) = url.strip_prefix("git@") {
        // `git@github.com:owner/name.git` → split on the first `:`.
        rest.split_once(':').map(|(_, p)| p.to_owned())?
    } else if let Some(rest) = url.strip_prefix("ssh://git@") {
        rest.split_once('/').map(|(_, p)| p.to_owned())?
    } else {
        return None;
    };

    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);

    // Must be exactly `owner/name` (two segments, both non-empty).
    let mut parts = path.split('/');
    let owner = parts.next()?;
    let name = parts.next()?;
    if parts.next().is_some() || owner.is_empty() || name.is_empty() {
        return None;
    }
    Some(format!("{owner}/{name}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_parse_github_https_remote_slug() {
        // given an HTTPS GitHub URL with trailing `.git`
        let url = "https://github.com/rodesai/pachyderm.git";

        // when parsed
        let slug = parse_origin_slug(url);

        // then we get the owner/name slug
        assert_eq!(slug.as_deref(), Some("rodesai/pachyderm"));
    }

    #[test]
    fn should_parse_github_ssh_remote_slug() {
        // given a git@ SSH GitHub URL
        let url = "git@github.com:rodesai/pachyderm.git";

        // when parsed
        let slug = parse_origin_slug(url);

        // then we get the owner/name slug
        assert_eq!(slug.as_deref(), Some("rodesai/pachyderm"));
    }

    #[test]
    fn should_strip_trailing_git_suffix() {
        // given URLs that differ only in the `.git` suffix
        let with = parse_origin_slug("https://github.com/rodesai/pachyderm.git");
        let without = parse_origin_slug("https://github.com/rodesai/pachyderm");

        // then both normalize to the same slug
        assert_eq!(with, without);
        assert_eq!(with.as_deref(), Some("rodesai/pachyderm"));
    }

    #[test]
    fn should_reject_non_github_style_urls() {
        // given an unrecognized URL form
        let slug = parse_origin_slug("file:///tmp/somewhere");

        // then we refuse to guess a slug
        assert_eq!(slug, None);
    }

    #[test]
    fn should_parse_multiline_git_log_output_into_shas() {
        // given: canonical stdout from `git log --format=%H` — one SHA per
        // line, trailing newline, newest-first
        let stdout = "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef\n\
                      cafebabecafebabecafebabecafebabecafebabe\n\
                      0123456789abcdef0123456789abcdef01234567\n";

        // when: we parse it
        let shas = parse_log_shas(stdout);

        // then: three SHAs, in input order, no empties
        assert_eq!(
            shas,
            vec![
                "deadbeefdeadbeefdeadbeefdeadbeefdeadbeef".to_owned(),
                "cafebabecafebabecafebabecafebabecafebabe".to_owned(),
                "0123456789abcdef0123456789abcdef01234567".to_owned(),
            ]
        );
    }

    #[test]
    fn should_return_empty_vec_when_no_commits_since_cutoff() {
        // given: git emits just a blank line (or nothing) when no commits
        // match the `--since` filter
        let stdout = "";
        let also_stdout = "\n\n";

        // when: we parse both forms
        let a = parse_log_shas(stdout);
        let b = parse_log_shas(also_stdout);

        // then: empty vec in both cases
        assert!(a.is_empty(), "bare empty must yield []: {a:?}");
        assert!(b.is_empty(), "whitespace-only must yield []: {b:?}");
    }
}
