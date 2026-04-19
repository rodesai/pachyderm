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

/// Return the best common ancestor SHA of two refs via `git merge-base <a> <b>`.
///
/// Operates in the current process working directory, matching every other
/// shell-out in this module. Errors out if git exits non-zero — the common
/// failure mode is "no common ancestor", which is what callers need to surface
/// (e.g. `--all-on-branch` with a main-branch name that points at an unrelated
/// history).
pub fn merge_base(a: &str, b: &str) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(["merge-base", a, b])
        .output()
        .context("failed to spawn `git merge-base`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`git merge-base {a} {b}` failed (no common ancestor?): {}",
            stderr.trim()
        ));
    }

    let sha = String::from_utf8(output.stdout)
        .context("`git merge-base` produced non-UTF8 output")?
        .trim()
        .to_owned();

    if sha.is_empty() {
        return Err(anyhow!("`git merge-base {a} {b}` returned empty output"));
    }

    Ok(sha)
}

/// Return the SHAs on `<from>..<to>`, oldest-first, excluding merge commits.
///
/// Shells out to `git rev-list --reverse --no-merges <from>..<to>`. The
/// `--reverse` flag is load-bearing: callers (notably `--all-on-branch`) want
/// the SHAs in the order the commits were authored, not git's default
/// newest-first — "the SHAs for the work of this branch, in the order I
/// committed them" is what workers mean.
///
/// Empty stdout (HEAD == merge-base, i.e. no commits on the branch) returns
/// an empty vec without error — callers treat that as a clean no-op.
pub fn log_shas_range(from: &str, to: &str) -> anyhow::Result<Vec<String>> {
    let range = format!("{from}..{to}");
    let output = Command::new("git")
        .args(["rev-list", "--reverse", "--no-merges", &range])
        .output()
        .context("failed to spawn `git rev-list`")?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow!(
            "`git rev-list --reverse --no-merges {range}` failed: {}",
            stderr.trim()
        ));
    }

    let stdout =
        String::from_utf8(output.stdout).context("`git rev-list` produced non-UTF8 output")?;
    Ok(parse_log_shas(&stdout))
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

    // ─────────────── helpers shared by merge_base / log_shas_range tests ───────────────
    //
    // `merge_base` and `log_shas_range` both shell out in the current process
    // working directory (matching `log_shas_since`'s signature fence, which the
    // CLI reaches via its binary's cwd). Cargo runs unit tests across multiple
    // threads in one process, so tests that `set_current_dir` must serialize
    // against each other or they race on the process-wide cwd.

    use std::sync::Mutex;

    /// Guard the process-wide cwd across git-subprocess tests in this module.
    /// Poisoning is ignored — a panicking test may leave the cwd pointing at
    /// its (about-to-be-dropped) tempdir. The guard's `Drop` impl restores cwd
    /// to a known-good anchor (`CARGO_MANIFEST_DIR`) so the *next* test that
    /// acquires the guard starts from a valid directory.
    static CWD_GUARD: Mutex<()> = Mutex::new(());

    /// RAII guard: acquire the cwd mutex, chdir to `target`, and on drop
    /// restore cwd to the crate's manifest dir (a guaranteed-still-present
    /// directory). Using a stable anchor rather than "whatever cwd was before"
    /// keeps us robust against a prior test whose tempdir got cleaned up.
    struct CwdGuard<'a> {
        _mutex: std::sync::MutexGuard<'a, ()>,
    }

    impl<'a> CwdGuard<'a> {
        fn enter(target: &Path) -> Self {
            let mutex = CWD_GUARD
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Always anchor cwd to a stable, existing dir first so the chdir
            // below has a valid "undo" target that can't have been swept up
            // by a prior test's tempdir drop.
            std::env::set_current_dir(env!("CARGO_MANIFEST_DIR"))
                .expect("anchor cwd to CARGO_MANIFEST_DIR");
            std::env::set_current_dir(target).unwrap_or_else(|e| panic!("chdir {target:?}: {e}"));
            CwdGuard { _mutex: mutex }
        }
    }

    impl Drop for CwdGuard<'_> {
        fn drop(&mut self) {
            // Restore to the anchor before the tempdir is dropped; if this
            // fails we can't do much besides let the next test's enter() fail
            // loudly (which is informative on its own).
            let _ = std::env::set_current_dir(env!("CARGO_MANIFEST_DIR"));
        }
    }

    /// Run a plain `git` command in `dir`, asserting success.
    fn run_git_in(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(dir)
            .status()
            .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
        assert!(status.success(), "git {args:?} failed in {dir:?}");
    }

    /// Run a git command in `dir` and return trimmed stdout.
    fn git_stdout_in(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
        assert!(
            out.status.success(),
            "git {args:?} failed in {dir:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    /// Initialize a minimal git repo with a single commit on `main`.
    /// `root_marker` differentiates the root commit so two independently-built
    /// repos end up with different root SHAs (same tree + same user ident +
    /// same message within the same second would otherwise collide).
    fn init_repo_with_marker(dir: &Path, root_marker: &str) {
        run_git_in(dir, &["init", "-b", "main"]);
        run_git_in(dir, &["config", "user.email", "test@example.com"]);
        run_git_in(dir, &["config", "user.name", "Test"]);
        // A non-empty, label-specific first commit guarantees the root SHA
        // differs across independently-initialized repos even when they
        // run in the same wall-clock second.
        std::fs::write(dir.join("ROOT_MARKER"), root_marker).expect("write ROOT_MARKER");
        run_git_in(dir, &["add", "ROOT_MARKER"]);
        run_git_in(dir, &["commit", "-m", root_marker]);
    }

    /// Default marker for tests that only need one repo.
    fn init_repo(dir: &Path) {
        init_repo_with_marker(dir, "root-default");
    }

    /// Add `name` with `body`, commit with `msg`, and return the resulting HEAD SHA.
    fn commit_file(dir: &Path, name: &str, body: &str, msg: &str) -> String {
        std::fs::write(dir.join(name), body).expect("write");
        run_git_in(dir, &["add", name]);
        run_git_in(dir, &["commit", "-m", msg]);
        git_stdout_in(dir, &["rev-parse", "HEAD"])
    }

    #[test]
    fn should_return_merge_base_for_divergent_branches() {
        // given: a repo with a root commit, a `feature` branch with one commit
        // on top, and one additional commit on `main` past the fork — so
        // merge-base(main, feature) is the fork point (the root commit)
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        init_repo(dir);
        let fork = git_stdout_in(dir, &["rev-parse", "HEAD"]);
        run_git_in(dir, &["checkout", "-b", "feature"]);
        commit_file(dir, "f1.txt", "f1\n", "feature-1");
        run_git_in(dir, &["checkout", "main"]);
        commit_file(dir, "m1.txt", "m1\n", "main-1");

        // when: we pin cwd to the tempdir and ask for the merge-base
        let cwd = CwdGuard::enter(dir);
        let got = merge_base("main", "feature").expect("merge-base must succeed");
        drop(cwd);

        // then: the returned SHA is the fork point (not either tip)
        assert_eq!(got, fork, "merge-base must be the fork commit");
    }

    #[test]
    fn should_fail_when_no_common_ancestor() {
        // given: two repos with entirely independent histories, merged into
        // one object database via `git fetch`. Because each root commit has a
        // different tree (different ROOT_MARKER content) *and* a different
        // message, the two repos' root SHAs diverge even when they run in the
        // same wall-clock second — so the histories share no ancestor.
        let tmp = tempfile::tempdir().expect("tempdir");
        let host = tmp.path().join("host");
        let other = tmp.path().join("other");
        std::fs::create_dir_all(&host).expect("mk host");
        std::fs::create_dir_all(&other).expect("mk other");
        init_repo_with_marker(&host, "host-root");
        init_repo_with_marker(&other, "other-root");

        // Fetch the `other` repo's main into `host` as a disjoint ref.
        run_git_in(
            &host,
            &[
                "fetch",
                other.to_str().expect("utf8"),
                "main:refs/heads/disjoint",
            ],
        );

        // Sanity: the two root SHAs must actually differ; otherwise the test
        // is testing the wrong thing (a shared root = shared ancestor).
        let host_root = git_stdout_in(&host, &["rev-parse", "main"]);
        let other_root = git_stdout_in(&host, &["rev-parse", "disjoint"]);
        assert_ne!(
            host_root, other_root,
            "test precondition: the two roots must differ",
        );

        // when: we ask for merge-base of two refs with no shared history
        let cwd = CwdGuard::enter(&host);
        let err = merge_base("main", "disjoint").expect_err("must fail");
        drop(cwd);

        // then: the error calls out the no-common-ancestor case
        let msg = format!("{err:#}");
        assert!(
            msg.contains("merge-base") || msg.contains("common ancestor"),
            "error should name merge-base / ancestor: {msg}"
        );
    }

    #[test]
    fn should_list_shas_in_author_order_via_reverse_flag() {
        // given: a `feature` branch with three commits on top of `main`, in a
        // known author order a → b → c (so git's default newest-first would
        // return c, b, a; the `--reverse` flag flips it back to a, b, c)
        let tmp = tempfile::tempdir().expect("tempdir");
        let dir = tmp.path();
        init_repo(dir);
        let base = git_stdout_in(dir, &["rev-parse", "HEAD"]);
        run_git_in(dir, &["checkout", "-b", "feature"]);
        let sha_a = commit_file(dir, "a.txt", "a\n", "a");
        let sha_b = commit_file(dir, "b.txt", "b\n", "b");
        let sha_c = commit_file(dir, "c.txt", "c\n", "c");

        // when: we list `base..HEAD`
        let cwd = CwdGuard::enter(dir);
        let shas = log_shas_range(&base, "HEAD").expect("range must resolve");
        drop(cwd);

        // then: order is a, b, c — the "order I committed them" mental model
        assert_eq!(shas, vec![sha_a, sha_b, sha_c]);
    }
}
