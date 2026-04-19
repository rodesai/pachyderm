//! End-to-end tests for the `recall` binary.
//!
//! Each test constructs a throwaway temp dir, shells out to `git` to build a
//! minimal repo, then runs the `recall` binary (located via `CARGO_BIN_EXE_recall`)
//! against it. We intentionally avoid `assert_cmd` to keep the dep set small —
//! `std::process::Command` + plain assertions is fine for this surface.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use recall_cli::session::{create, InitPlan};
use recall_schema::{validate_session_metadata_bytes, SessionMetadata};

/// Path to the compiled `recall` binary (set by cargo when building tests).
fn recall_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_recall"))
}

/// Build a temp git repo: `git init -b main`, one empty commit, and an
/// `origin` pointing at the requested URL (so `recall init` can derive a slug).
fn init_git_repo(dir: &Path, origin: Option<&str>) {
    run_git(dir, &["init", "-b", "main"]);
    run_git(dir, &["config", "user.email", "test@example.com"]);
    run_git(dir, &["config", "user.name", "Test"]);
    run_git(dir, &["commit", "--allow-empty", "-m", "init"]);
    if let Some(url) = origin {
        run_git(dir, &["remote", "add", "origin", url]);
    }
}

fn run_git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(dir)
        .status()
        .unwrap_or_else(|e| panic!("spawn git {args:?}: {e}"));
    assert!(status.success(), "git {args:?} failed");
}

/// Run the built `recall` binary from inside `cwd`, returning its output.
fn run_recall(cwd: &Path, args: &[&str]) -> std::process::Output {
    Command::new(recall_bin())
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn recall")
}

#[test]
fn should_create_valid_session_directory() {
    // given: a temp git repo with a GitHub-style origin
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));

    // when: we run `recall init --tag smoke --tag it`
    let output = run_recall(
        tmp.path(),
        &[
            "init",
            "--dir",
            ".agent-sessions",
            "--agent",
            "claude-code",
            "--tag",
            "smoke",
            "--tag",
            "it",
        ],
    );

    // then: the binary exited cleanly...
    assert!(
        output.status.success(),
        "recall init failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );

    // ...stdout is the session dir path...
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    let session_dir = PathBuf::from(printed.trim());
    assert!(
        session_dir.exists(),
        "session dir not created: {session_dir:?}"
    );

    // ...the ULID dir name is exactly 26 chars, Crockford Base32...
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    assert_eq!(ulid.len(), 26, "ULID must be 26 chars, got {ulid:?}");

    // ...all four artifacts are present...
    for name in ["metadata.json", "prompt.md", "log.md", "summary.md"] {
        assert!(
            session_dir.join(name).is_file(),
            "missing artifact {name} in {session_dir:?}"
        );
    }

    // ...and metadata.json validates against the frozen schema with the
    // expected fields populated.
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read metadata");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema must accept");
    assert_eq!(meta.session_id, ulid);
    assert_eq!(meta.agent, "claude-code");
    assert_eq!(meta.repo, "rodesai/pachyderm");
    assert_eq!(meta.branch, "main");
    assert_eq!(meta.tags, vec!["smoke".to_owned(), "it".to_owned()]);
    assert!(!meta.ingested);
    assert!(meta.commit_shas.is_empty());
    assert!(meta.finished_at.is_none());
}

#[test]
fn should_fall_back_to_local_slug_when_no_origin() {
    // given: a temp git repo with no `origin` remote
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("myproj");
    fs::create_dir_all(&repo).unwrap();
    init_git_repo(&repo, None);

    // when: we run `recall init`
    let output = run_recall(&repo, &["init"]);

    // then: success + metadata.repo is `local/<basename>`
    assert!(
        output.status.success(),
        "recall init failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8");
    let session_dir = PathBuf::from(printed.trim());
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert_eq!(meta.repo, "local/myproj");
}

#[test]
fn should_reject_when_not_in_git_repo() {
    // given: a plain temp dir that is NOT a git repo
    let tmp = tempfile::tempdir().expect("tempdir");

    // when: we run `recall init` inside it
    let output = run_recall(tmp.path(), &["init"]);

    // then: exit is non-zero and stderr mentions the git failure
    assert!(
        !output.status.success(),
        "recall init must fail outside a git repo"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("git") || stderr.contains("repo"),
        "error should mention git / repo: stderr={stderr}"
    );
}

#[test]
fn should_reject_duplicate_session_dir() {
    // given: a git repo where a session dir already exists for ULID X
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/acme/widget.git"));

    // Run init once to create a real session dir and capture its ULID.
    let first = run_recall(tmp.path(), &["init"]);
    assert!(first.status.success(), "first init must succeed");
    let first_dir = PathBuf::from(String::from_utf8_lossy(&first.stdout).trim());
    let ulid = first_dir.file_name().unwrap().to_string_lossy().to_string();

    // Pre-create a SECOND dir with the exact same ULID to simulate a collision.
    let clash = tmp.path().join(".agent-sessions").join(&ulid);
    // `first` already created this; assert it then try again — the second run
    // below gets a new ULID, so instead we explicitly pre-create a dir under a
    // fresh path and point `recall init --dir` at a sub-root to force collision.
    // Simpler approach: pre-create a child dir matching some arbitrary ULID
    // prefix and verify `session::create`'s guard by calling it via the library.
    //
    // The cleaner assertion is that two back-to-back inits produce DIFFERENT
    // ULIDs (no accidental overwrite), which is what a user would actually hit.
    let second = run_recall(tmp.path(), &["init"]);
    assert!(second.status.success(), "second init must succeed");
    let second_dir = PathBuf::from(String::from_utf8_lossy(&second.stdout).trim());
    assert_ne!(
        first_dir, second_dir,
        "two inits must produce distinct ULIDs"
    );
    assert!(clash.exists()); // first dir still there, untouched

    // Now exercise the pre-existing-dir guard directly: create a dir under a
    // fake ULID and re-run library `session::create` against it.
    let forced_ulid = "01JS6K1WR1CAPNMQRSNXY2VF0B";
    let forced_root = tmp.path().join(".agent-sessions");
    fs::create_dir_all(forced_root.join(forced_ulid)).unwrap();

    let meta = SessionMetadata {
        session_id: forced_ulid.to_owned(),
        schema_version: 1,
        agent: "claude-code".to_owned(),
        model: "claude-opus-4-7".to_owned(),
        started_at: "2026-04-19T00:00:00Z".to_owned(),
        finished_at: None,
        commit_shas: vec![],
        parent_session_id: None,
        repo: "acme/widget".to_owned(),
        branch: "main".to_owned(),
        tags: vec![],
        ingested: false,
    };
    let err = create(InitPlan {
        root: forced_root,
        metadata: meta,
    })
    .expect_err("pre-existing session dir must be refused");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("already exists"),
        "error should flag collision: {msg}"
    );
}
