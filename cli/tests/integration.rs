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

/// Run `recall init` inside `cwd` and return the created session dir path.
fn recall_init(cwd: &Path) -> PathBuf {
    let out = run_recall(cwd, &["init"]);
    assert!(
        out.status.success(),
        "recall init failed: stderr={}",
        String::from_utf8_lossy(&out.stderr)
    );
    PathBuf::from(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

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
fn should_create_session_dir_at_explicit_ulid_when_session_flag_set() {
    // given: a temp git repo with a GitHub-style origin, and an
    // Orchestrator-shaped ULID the worker was handed in their brief
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let pinned = "01JSBV2W2CXR5RKNPMQWXY3VF0";
    assert_eq!(pinned.len(), 26);

    // when: we run `recall init --session <pinned>`
    let output = run_recall(tmp.path(), &["init", "--session", pinned]);

    // then: success, stdout is the session dir, the dir basename is the
    // pinned ULID (not some freshly-minted value), and
    // `metadata.session_id` matches — the whole point of the flag is that
    // these two stay in lock-step without a rename + hand-edit dance
    assert!(
        output.status.success(),
        "recall init --session failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    let session_dir = PathBuf::from(printed.trim());
    assert_eq!(
        session_dir.file_name().unwrap().to_string_lossy(),
        pinned,
        "directory must be named after the pinned ULID"
    );

    let bytes = fs::read(session_dir.join("metadata.json")).expect("read metadata");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema must accept");
    assert_eq!(meta.session_id, pinned);
}

#[test]
fn should_reject_init_when_session_flag_would_overwrite_existing_dir() {
    // given: a git repo where the target session dir already exists (the
    // same collision guard that fires for a freshly-generated ULID lands
    // here too — `--session` is only safe because `session::create`
    // refuses to overwrite)
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let pinned = "01JSBV2W2CXR5RKNPMQWXY3VF0";
    let clash = tmp.path().join(".agent-sessions").join(pinned);
    fs::create_dir_all(&clash).expect("pre-create clash dir");

    // when: we run `recall init --session <pinned>` at that exact ULID
    let output = run_recall(tmp.path(), &["init", "--session", pinned]);

    // then: non-zero exit and stderr names the collision. The pre-existing
    // dir remains untouched (no half-written metadata.json sneaking in).
    assert!(
        !output.status.success(),
        "recall init must refuse to overwrite an existing session dir"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("already exists"),
        "error should flag the collision: stderr={stderr}"
    );
    assert!(clash.is_dir(), "pre-existing dir must remain");
    assert!(
        !clash.join("metadata.json").exists(),
        "no metadata.json must leak into the pre-existing dir"
    );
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

// ────────────────────────────── `recall log` ──────────────────────────────

#[test]
fn should_append_via_recall_log_with_explicit_session() {
    // given: an initialized session
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();

    // when: we run `recall log --session <ulid> "hello world"`
    let output = run_recall(tmp.path(), &["log", "--session", &ulid, "hello world"]);

    // then: success, stdout is the session dir, log.md contains the message
    // and a `## YYYY-...Z` timestamp header
    assert!(
        output.status.success(),
        "recall log failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), session_dir.to_string_lossy());

    let log = fs::read_to_string(session_dir.join("log.md")).expect("read log.md");
    assert!(log.contains("hello world"), "log missing message: {log}");
    // A level-2 heading with an ISO-8601 UTC timestamp looks like
    // `## 2026-04-19T17:00:00Z`.
    let has_header = log.lines().any(|line| {
        line.starts_with("## ") && line.ends_with('Z') && line.contains('T') && line.contains('-')
    });
    assert!(has_header, "log missing ISO-8601 timestamp header: {log}");
}

#[test]
fn should_append_via_recall_log_with_most_recent_fallback() {
    // given: two initialized sessions, created back-to-back. The second one
    // is more recent by both ULID time and mtime.
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _first = recall_init(tmp.path());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let second = recall_init(tmp.path());

    // when: we run `recall log "fallback pick"` with no --session
    let output = run_recall(tmp.path(), &["log", "fallback pick"]);

    // then: success, the message lands in the newer session's log.md
    assert!(
        output.status.success(),
        "recall log failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), second.to_string_lossy());
    let log = fs::read_to_string(second.join("log.md")).expect("read");
    assert!(log.contains("fallback pick"));
}

#[test]
fn should_reject_when_no_sessions_exist() {
    // given: a git repo with no `.agent-sessions/` directory at all
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));

    // when: we run `recall log "orphan"`
    let output = run_recall(tmp.path(), &["log", "orphan"]);

    // then: non-zero exit, stderr mentions the missing sessions
    assert!(
        !output.status.success(),
        "recall log must fail when no sessions exist"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("session") || stderr.contains("no "),
        "error should mention sessions: stderr={stderr}"
    );
}

#[test]
fn should_reject_when_both_message_and_file_given() {
    // given: an initialized session + a file to read from
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _session = recall_init(tmp.path());
    let msg_file = tmp.path().join("msg.txt");
    fs::write(&msg_file, "from a file").expect("write msg file");

    // when: we pass both the positional arg and `--file`
    let output = run_recall(
        tmp.path(),
        &[
            "log",
            "inline",
            "--file",
            msg_file.to_str().expect("utf8 path"),
        ],
    );

    // then: clap's ArgGroup rejects the invocation before we even resolve
    // the session
    assert!(
        !output.status.success(),
        "recall log must reject mutually-exclusive args"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used")
            || stderr.contains("conflict")
            || stderr.contains("the argument"),
        "clap should flag the conflict: stderr={stderr}"
    );
}

#[test]
fn should_append_from_file_flag() {
    // given: an initialized session + a file on disk whose contents we want
    // to append verbatim
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let msg_path = tmp.path().join("note.md");
    let body = "multi-line\nlog entry\nfrom --file\n";
    fs::write(&msg_path, body).expect("write note");

    // when: we run `recall log --file note.md`
    let output = run_recall(
        tmp.path(),
        &["log", "--file", msg_path.to_str().expect("utf8")],
    );

    // then: success + file contents appear in log.md
    assert!(
        output.status.success(),
        "recall log --file failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let log = fs::read_to_string(session_dir.join("log.md")).expect("read");
    assert!(
        log.contains("multi-line\nlog entry\nfrom --file"),
        "file body must appear verbatim in log.md: {log}"
    );
}

// ────────────────────────── `recall summarize` ──────────────────────────

#[test]
fn should_summarize_via_recall_summarize_after_init_and_log() {
    // given: an initialized session with two log entries
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let out_a = run_recall(tmp.path(), &["log", "--session", &ulid, "first entry"]);
    assert!(out_a.status.success(), "log a failed");
    let out_b = run_recall(tmp.path(), &["log", "--session", &ulid, "second entry"]);
    assert!(out_b.status.success(), "log b failed");

    // when: we run `recall summarize --from-log --session <ulid>`
    let output = run_recall(tmp.path(), &["summarize", "--from-log", "--session", &ulid]);

    // then: success, stdout is the session dir, and summary.md carries the
    // generated-on line plus one bullet per log entry
    assert!(
        output.status.success(),
        "recall summarize failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), session_dir.to_string_lossy());

    let summary = fs::read_to_string(session_dir.join("summary.md")).expect("read summary.md");
    assert!(summary.starts_with("# Summary\n"), "prefix: {summary}");
    assert!(
        summary.contains("recall summarize --from-log"),
        "generated-on banner: {summary}"
    );
    assert!(
        summary.contains("Session covered 2 logged events:"),
        "count line: {summary}"
    );
    assert!(summary.contains("\n- first entry\n"), "bullet 1: {summary}");
    assert!(
        summary.contains("\n- second entry\n"),
        "bullet 2: {summary}"
    );
}

#[test]
fn should_require_from_log_flag() {
    // given: an initialized session
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _session = recall_init(tmp.path());

    // when: we run `recall summarize` with no `--from-log`
    let output = run_recall(tmp.path(), &["summarize"]);

    // then: clap refuses the invocation and names the missing flag
    assert!(
        !output.status.success(),
        "recall summarize must require --from-log"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--from-log") || stderr.contains("from-log"),
        "error should mention --from-log: stderr={stderr}"
    );
}

#[test]
fn should_resolve_latest_session_when_session_flag_omitted() {
    // given: two initialized sessions, separated by enough time for mtime
    // ordering to be stable; the second session gets a log entry
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _first = recall_init(tmp.path());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let second = recall_init(tmp.path());
    let second_ulid = second.file_name().unwrap().to_string_lossy().to_string();
    let log_out = run_recall(
        tmp.path(),
        &["log", "--session", &second_ulid, "latest-session entry"],
    );
    assert!(log_out.status.success(), "seed log on second failed");

    // when: we run `recall summarize --from-log` without `--session`
    let output = run_recall(tmp.path(), &["summarize", "--from-log"]);

    // then: success, stdout is the SECOND session dir, and only that
    // session's summary.md is populated
    assert!(
        output.status.success(),
        "recall summarize failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), second.to_string_lossy());
    let summary = fs::read_to_string(second.join("summary.md")).expect("read");
    assert!(
        summary.contains("\n- latest-session entry\n"),
        "bullet for the entry: {summary}"
    );
}

// ────────────────────────── `recall link-commits` ──────────────────────────

/// Write a tracked file in `dir` and return `git`'s resulting HEAD SHA.
fn commit_change(dir: &Path, filename: &str, body: &str, msg: &str) -> String {
    fs::write(dir.join(filename), body).expect("write file");
    run_git(dir, &["add", filename]);
    run_git(dir, &["commit", "-m", msg]);
    let out = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(dir)
        .output()
        .expect("spawn git rev-parse");
    assert!(out.status.success(), "git rev-parse HEAD failed");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn should_stamp_explicit_shas_via_cli() {
    // given: an initialized session
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();

    // when: we run `recall link-commits <sha1> <sha2> --session <ulid>`
    let sha_a = "abcdef1234567890abcdef1234567890abcdef12";
    let sha_b = "1234567890abcdef1234567890abcdef12345678";
    let output = run_recall(
        tmp.path(),
        &["link-commits", sha_a, sha_b, "--session", &ulid],
    );

    // then: success, stdout is the session dir, and metadata.commit_shas is
    // exactly [sha_a, sha_b] (argv order preserved, replace mode)
    assert!(
        output.status.success(),
        "recall link-commits failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), session_dir.to_string_lossy());

    let bytes = fs::read(session_dir.join("metadata.json")).expect("read metadata");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert_eq!(meta.commit_shas, vec![sha_a.to_owned(), sha_b.to_owned()]);
}

#[test]
fn should_stamp_commits_since_init_when_no_shas_given() {
    // given: an initialized session, then two real commits made AFTER the
    // session's `started_at` timestamp. We insert a one-second sleep to make
    // sure the commit times strictly exceed the truncated-to-seconds
    // `started_at` value `recall init` wrote.
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let sha_first = commit_change(tmp.path(), "one.txt", "1\n", "first change");
    let sha_second = commit_change(tmp.path(), "two.txt", "2\n", "second change");

    // when: we run `recall link-commits` with no positional SHAs
    let output = run_recall(tmp.path(), &["link-commits"]);

    // then: success, and metadata.commit_shas lists both SHAs (newest first
    // per `git log`'s default ordering — we assert presence without pinning
    // order)
    assert!(
        output.status.success(),
        "recall link-commits failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read metadata");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert!(
        meta.commit_shas.contains(&sha_first),
        "missing first sha {sha_first}: {:?}",
        meta.commit_shas
    );
    assert!(
        meta.commit_shas.contains(&sha_second),
        "missing second sha {sha_second}: {:?}",
        meta.commit_shas
    );
    // git log is newest-first by default; link-commits replaces wholesale.
    assert_eq!(
        meta.commit_shas.first().map(String::as_str),
        Some(sha_second.as_str()),
        "newest commit must come first: {:?}",
        meta.commit_shas
    );
}

#[test]
fn should_validate_sha_format_and_reject_bad_input() {
    // given: an initialized session
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _session = recall_init(tmp.path());

    // when: we run `recall link-commits abc12` (5 chars, below the 7-char min)
    let output = run_recall(tmp.path(), &["link-commits", "abc12"]);

    // then: non-zero exit + stderr cites the pattern
    assert!(
        !output.status.success(),
        "recall link-commits must reject too-short SHA"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("[0-9a-f]") || stderr.contains("7,40"),
        "error should cite the SHA pattern: stderr={stderr}"
    );
}

#[test]
fn should_link_commits_resolve_latest_session_when_session_flag_omitted() {
    // given: two initialized sessions with an mtime gap. The second is the
    // intended target because it has the later mtime.
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let first = recall_init(tmp.path());
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let second = recall_init(tmp.path());

    // when: we run `recall link-commits <sha>` with no --session
    let sha = "abcdef1234567890abcdef1234567890abcdef12";
    let output = run_recall(tmp.path(), &["link-commits", sha]);

    // then: success, stdout is the SECOND session dir, and only its metadata
    // got stamped
    assert!(
        output.status.success(),
        "recall link-commits failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let printed = String::from_utf8(output.stdout).expect("utf8 stdout");
    assert_eq!(printed.trim(), second.to_string_lossy());

    let bytes_second = fs::read(second.join("metadata.json")).expect("read second");
    let meta_second = validate_session_metadata_bytes(&bytes_second).expect("schema");
    assert_eq!(meta_second.commit_shas, vec![sha.to_owned()]);

    let bytes_first = fs::read(first.join("metadata.json")).expect("read first");
    let meta_first = validate_session_metadata_bytes(&bytes_first).expect("schema");
    assert!(
        meta_first.commit_shas.is_empty(),
        "older session must be untouched: {:?}",
        meta_first.commit_shas
    );
}

#[test]
fn should_round_trip_through_recall_schema_validator_after_stamp() {
    // given: an initialized session that we'll stamp with a mix of explicit
    // SHAs (replace-mode), then a second stamp with --append
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();

    // first pass: replace with two SHAs
    let sha_a = "abcdef1234567890abcdef1234567890abcdef12";
    let sha_b = "1234567890abcdef1234567890abcdef12345678";
    let out_replace = run_recall(
        tmp.path(),
        &["link-commits", sha_a, sha_b, "--session", &ulid],
    );
    assert!(
        out_replace.status.success(),
        "replace stamp failed: stderr={}",
        String::from_utf8_lossy(&out_replace.stderr)
    );

    // re-read + re-validate after first stamp
    let bytes_1 = fs::read(session_dir.join("metadata.json")).expect("read 1");
    let meta_1 = validate_session_metadata_bytes(&bytes_1).expect("schema 1");
    assert_eq!(meta_1.commit_shas, vec![sha_a.to_owned(), sha_b.to_owned()]);

    // second pass: append a fresh SHA + the already-present sha_a (dedup)
    let sha_c = "fedcba9876543210fedcba9876543210fedcba98";
    let out_append = run_recall(
        tmp.path(),
        &["link-commits", sha_c, sha_a, "--append", "--session", &ulid],
    );
    assert!(
        out_append.status.success(),
        "append stamp failed: stderr={}",
        String::from_utf8_lossy(&out_append.stderr)
    );

    // then: re-validate — existing order retained, sha_c appended, sha_a not
    // duplicated
    let bytes_2 = fs::read(session_dir.join("metadata.json")).expect("read 2");
    let meta_2 = validate_session_metadata_bytes(&bytes_2).expect("schema 2");
    assert_eq!(
        meta_2.commit_shas,
        vec![sha_a.to_owned(), sha_b.to_owned(), sha_c.to_owned()]
    );

    // ...and no leftover .tmp file from the atomic write pattern
    assert!(
        !session_dir.join("metadata.json.tmp").exists(),
        "atomic-write tmp file must be cleaned up on success"
    );
}

// ───────────────── `recall link-commits --all-on-branch` (M5-1b) ─────────────────

#[test]
fn should_stamp_all_branch_commits_with_all_on_branch_flag() {
    // given: a repo whose `main` holds just the init commit, plus a
    // `feature` branch with three real commits on top. A session is
    // initialized from the feature branch.
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    run_git(tmp.path(), &["checkout", "-b", "feature"]);
    let sha_a = commit_change(tmp.path(), "a.txt", "a\n", "feature-a");
    let sha_b = commit_change(tmp.path(), "b.txt", "b\n", "feature-b");
    let sha_c = commit_change(tmp.path(), "c.txt", "c\n", "feature-c");
    let session_dir = recall_init(tmp.path());

    // when: we run `recall link-commits --all-on-branch`
    let output = run_recall(tmp.path(), &["link-commits", "--all-on-branch"]);

    // then: success, and metadata.commit_shas lists [a, b, c] oldest-first
    // (per `git rev-list --reverse`). This is the mental model — "the SHAs
    // in the order I committed them."
    assert!(
        output.status.success(),
        "recall link-commits --all-on-branch failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read metadata");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert_eq!(meta.commit_shas, vec![sha_a, sha_b, sha_c]);
}

#[test]
fn should_use_custom_main_branch_name() {
    // given: a repo whose default branch is `trunk` (not `main`), with a
    // `feature` branch holding two commits beyond trunk's tip
    let tmp = tempfile::tempdir().expect("tempdir");
    // Build a repo with `trunk` as the initial branch so no `main` exists.
    run_git(tmp.path(), &["init", "-b", "trunk"]);
    run_git(tmp.path(), &["config", "user.email", "test@example.com"]);
    run_git(tmp.path(), &["config", "user.name", "Test"]);
    run_git(tmp.path(), &["commit", "--allow-empty", "-m", "init"]);
    run_git(
        tmp.path(),
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/rodesai/pachyderm.git",
        ],
    );
    run_git(tmp.path(), &["checkout", "-b", "feature"]);
    let sha_1 = commit_change(tmp.path(), "x.txt", "x\n", "x");
    let sha_2 = commit_change(tmp.path(), "y.txt", "y\n", "y");
    let session_dir = recall_init(tmp.path());

    // when: we pass `--main-branch trunk`
    let output = run_recall(
        tmp.path(),
        &["link-commits", "--all-on-branch", "--main-branch", "trunk"],
    );

    // then: success, both feature commits land in commit_shas (in author order)
    assert!(
        output.status.success(),
        "recall link-commits --main-branch trunk failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert_eq!(meta.commit_shas, vec![sha_1, sha_2]);

    // sanity check: the default (`main`) would have failed because `main`
    // doesn't exist in this repo
    let default_attempt = run_recall(tmp.path(), &["link-commits", "--all-on-branch"]);
    assert!(
        !default_attempt.status.success(),
        "default --main-branch=main must fail when repo uses trunk"
    );
    let stderr = String::from_utf8_lossy(&default_attempt.stderr);
    assert!(
        stderr.contains("main-branch") || stderr.contains("\"main\"") || stderr.contains("ref"),
        "error should explain the missing ref: stderr={stderr}"
    );
}

#[test]
fn should_reject_explicit_shas_and_all_on_branch_together() {
    // given: any repo + session (the ArgGroup fires at argv-parse, before
    // session resolution)
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _session = recall_init(tmp.path());

    // when: we pass both an explicit SHA and `--all-on-branch`
    let sha = "abcdef1234567890abcdef1234567890abcdef12";
    let output = run_recall(tmp.path(), &["link-commits", sha, "--all-on-branch"]);

    // then: clap's ArgGroup rejects the invocation — the two represent
    // different source-of-truth strategies and mixing them is ambiguous
    assert!(
        !output.status.success(),
        "clap must reject positional SHAs + --all-on-branch"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used")
            || stderr.contains("conflict")
            || stderr.contains("the argument"),
        "clap should flag the conflict: stderr={stderr}"
    );
}

#[test]
fn should_reject_since_and_all_on_branch_together() {
    // given: any repo + session
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let _session = recall_init(tmp.path());

    // when: we pass both --since and --all-on-branch
    let output = run_recall(
        tmp.path(),
        &[
            "link-commits",
            "--since",
            "2026-04-19T00:00:00Z",
            "--all-on-branch",
        ],
    );

    // then: clap refuses — `--since` is the cutoff strategy, `--all-on-branch`
    // is the range strategy; they're mutually exclusive
    assert!(
        !output.status.success(),
        "clap must reject --since + --all-on-branch"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("cannot be used")
            || stderr.contains("conflict")
            || stderr.contains("the argument"),
        "clap should flag the conflict: stderr={stderr}"
    );
}

#[test]
fn should_noop_when_head_is_at_merge_base() {
    // given: a session on `main`, where HEAD *is* the merge-base with itself
    // — no commits on the branch past main. Existing commit_shas contains
    // one sentinel SHA so we can assert `--append` preserves it while the
    // derivation returns an empty set.
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    let session_dir = recall_init(tmp.path());
    let ulid = session_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let sentinel = "abcdef1234567890abcdef1234567890abcdef12";
    let seed = run_recall(tmp.path(), &["link-commits", sentinel, "--session", &ulid]);
    assert!(seed.status.success(), "seed stamp failed");

    // when: we run `--all-on-branch --append` with HEAD still at the init
    // commit (i.e. HEAD == main == merge-base), so the derived list is empty
    let output = run_recall(
        tmp.path(),
        &[
            "link-commits",
            "--all-on-branch",
            "--append",
            "--session",
            &ulid,
        ],
    );

    // then: success (empty derivation is a no-op, not an error), and the
    // sentinel SHA is preserved thanks to `--append`'s union semantics
    assert!(
        output.status.success(),
        "recall link-commits must no-op cleanly at HEAD == merge-base: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
    let meta = validate_session_metadata_bytes(&bytes).expect("schema");
    assert_eq!(
        meta.commit_shas,
        vec![sentinel.to_owned()],
        "sentinel SHA must be preserved by --append over an empty derivation"
    );
}

#[test]
fn should_reject_all_on_branch_in_detached_head() {
    // given: a repo + a feature branch with one commit on top, then we
    // deliberately detach HEAD by checking out the SHA directly
    let tmp = tempfile::tempdir().expect("tempdir");
    init_git_repo(tmp.path(), Some("https://github.com/rodesai/pachyderm.git"));
    run_git(tmp.path(), &["checkout", "-b", "feature"]);
    let sha = commit_change(tmp.path(), "d.txt", "d\n", "detached");
    // Init the session *before* detaching so `recall init` can resolve a
    // branch name (it rejects detached HEAD too).
    let _session = recall_init(tmp.path());
    run_git(tmp.path(), &["checkout", &sha]);

    // when: we run `recall link-commits --all-on-branch` with detached HEAD
    let output = run_recall(tmp.path(), &["link-commits", "--all-on-branch"]);

    // then: non-zero exit, stderr explains the detached-HEAD constraint
    assert!(
        !output.status.success(),
        "recall link-commits --all-on-branch must refuse a detached HEAD"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("detached") || stderr.contains("attached HEAD"),
        "error should mention detached HEAD: stderr={stderr}"
    );
}
