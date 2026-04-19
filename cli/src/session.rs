//! Session-directory helpers.
//!
//! `commands/init.rs` and `commands/log.rs` are the only places that read the
//! environment + git state; this module takes explicit inputs and performs the
//! filesystem work. Split this way, the IO-heavy path is easy to drive from
//! integration tests, and the subcommand modules stay small.

use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use recall_schema::{parse_ulid, validate_session_metadata_bytes, SessionMetadata};
use time::format_description::well_known::iso8601;
use time::OffsetDateTime;

/// Regex-equivalent check for the schema's `commit_sha` `$def`:
/// `^[0-9a-f]{7,40}$`. Kept as a tiny hand-rolled check to avoid pulling in a
/// regex dep for a three-line constraint.
pub(crate) fn is_valid_commit_sha(s: &str) -> bool {
    let len = s.len();
    if !(7..=40).contains(&len) {
        return false;
    }
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Stub contents for the prompt.md file created at session init.
const PROMPT_STUB: &str = "# Initial prompt\n";
/// Stub contents for the log.md file.
const LOG_STUB: &str = "# Log\n";
/// Stub contents for the summary.md file.
const SUMMARY_STUB: &str = "# Summary\n";
/// The trimmed form of the summary stub — any `summary.md` whose content
/// trims to this is considered "still the default" and therefore safe to
/// overwrite without `--overwrite`.
const SUMMARY_STUB_TRIMMED: &str = "# Summary";

/// ISO-8601 config producing `2026-04-19T16:30:00Z` (seconds precision, UTC).
/// Kept in sync with `commands::init`'s formatter — log timestamps and
/// `started_at` share the same canonical shape.
const ISO8601_SECS: u128 = iso8601::Config::DEFAULT
    .set_time_precision(iso8601::TimePrecision::Second {
        decimal_digits: None,
    })
    .encode();

/// Everything `create` needs to lay out a session directory.
///
/// `root` is the parent directory (e.g., `<repo>/.agent-sessions`); the
/// session directory itself will be `root.join(&metadata.session_id)`.
#[derive(Debug)]
pub struct InitPlan {
    pub root: PathBuf,
    pub metadata: SessionMetadata,
}

/// Serialize + schema-validate `plan.metadata`, then create
/// `<root>/<session_id>/{metadata.json,prompt.md,log.md,summary.md}`.
///
/// Fails loudly if the target directory already exists — we never overwrite
/// a session directory; the ULID collision rate is effectively zero, so any
/// such collision is almost certainly a bug in the caller.
pub fn create(plan: InitPlan) -> anyhow::Result<PathBuf> {
    // Destructure so ownership is visibly consumed (silences
    // clippy::needless_pass_by_value — this is a terminal builder).
    let InitPlan { root, metadata } = plan;

    let json =
        serde_json::to_string_pretty(&metadata).context("serialize session metadata to JSON")?;

    // Belt-and-braces: re-validate the just-serialized JSON against the
    // frozen schema before touching the filesystem. If the Rust struct and
    // the JSON schema ever drift, this fires before we leak a bad artifact.
    validate_session_metadata_bytes(json.as_bytes())
        .context("session metadata failed schema validation before write")?;

    let session_dir = root.join(&metadata.session_id);
    if session_dir.exists() {
        return Err(anyhow!(
            "session directory already exists: {}",
            session_dir.display()
        ));
    }

    fs::create_dir_all(&session_dir)
        .with_context(|| format!("create session dir {}", session_dir.display()))?;

    write_file(&session_dir, "metadata.json", &json)?;
    write_file(&session_dir, "prompt.md", PROMPT_STUB)?;
    write_file(&session_dir, "log.md", LOG_STUB)?;
    write_file(&session_dir, "summary.md", SUMMARY_STUB)?;

    Ok(session_dir)
}

fn write_file(dir: &Path, name: &str, contents: &str) -> anyhow::Result<()> {
    let path = dir.join(name);
    fs::write(&path, contents).with_context(|| format!("write {}", path.display()))
}

/// Append a timestamped message to `<session_dir>/log.md`.
///
/// Uses the current UTC time truncated to seconds. The written block is
/// exactly `\n## <timestamp>\n\n<message>\n`:
///
/// - leading blank line separates it from prior content (including the
///   `# Log\n` header stub)
/// - the heading is its own line for easy visual scanning
/// - a trailing newline keeps the file POSIX-well-formed so a subsequent
///   append slots in cleanly
///
/// `log.md` is created if it doesn't exist (robust against hand-built session
/// dirs from before `recall init`).
pub fn append_to_log(session_dir: &Path, message: &str) -> anyhow::Result<()> {
    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .context("truncate nanoseconds")?;
    let timestamp = now
        .format(&iso8601::Iso8601::<ISO8601_SECS>)
        .context("format timestamp as ISO-8601")?;
    append_to_log_with_timestamp(session_dir, &timestamp, message)
}

/// Pure append helper with an explicit timestamp — exists so unit tests can
/// pin the written content without monkey-patching the clock.
fn append_to_log_with_timestamp(
    session_dir: &Path,
    timestamp: &str,
    message: &str,
) -> anyhow::Result<()> {
    let log_path = session_dir.join("log.md");
    let block = format!("\n## {timestamp}\n\n{message}\n");

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .with_context(|| format!("open {} for append", log_path.display()))?;
    file.write_all(block.as_bytes())
        .with_context(|| format!("append to {}", log_path.display()))?;
    Ok(())
}

/// Pick the most-recently-modified subdirectory of `root` whose name parses
/// as a valid ULID. ULIDs are time-sortable, but we sort by mtime anyway so
/// that a manually-touched session dir still wins (e.g., an agent resuming an
/// older session explicitly).
///
/// Returns an `Err` with a helpful message if `root` has no valid-ULID
/// subdirectories.
#[allow(clippy::module_name_repetitions)] // public name is fixed by the task spec
pub fn resolve_latest_session(root: &Path) -> anyhow::Result<PathBuf> {
    if !root.exists() {
        return Err(anyhow!(
            "no sessions found: {} does not exist (run `recall init` first?)",
            root.display()
        ));
    }

    let entries =
        fs::read_dir(root).with_context(|| format!("read sessions root {}", root.display()))?;

    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries {
        let entry = entry.with_context(|| format!("iterate {}", root.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("stat {}", path.display()))?;
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|os| os.to_str()) else {
            continue;
        };
        if parse_ulid(name).is_err() {
            continue;
        }
        let mtime = entry
            .metadata()
            .with_context(|| format!("metadata {}", path.display()))?
            .modified()
            .with_context(|| format!("mtime {}", path.display()))?;
        match &best {
            Some((best_mtime, _)) if mtime <= *best_mtime => {}
            _ => best = Some((mtime, path)),
        }
    }

    best.map(|(_, p)| p).ok_or_else(|| {
        anyhow!(
            "no valid-ULID session subdirectories under {} (run `recall init` first?)",
            root.display()
        )
    })
}

/// Read `<session_dir>/log.md`, derive a deterministic Markdown summary from
/// its timestamped sections, and write it to `<session_dir>/summary.md`.
///
/// If `summary.md` already contains content beyond the default stub
/// (`# Summary\n`, with up to one trailing newline of leniency), the write is
/// refused unless `overwrite` is `true`. Returns the session directory path on
/// success.
pub fn summarize_log(session_dir: &Path, overwrite: bool) -> anyhow::Result<PathBuf> {
    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .context("truncate nanoseconds")?;
    let now_iso = now
        .format(&iso8601::Iso8601::<ISO8601_SECS>)
        .context("format now as ISO-8601")?;
    summarize_log_with_now(session_dir, overwrite, &now_iso)
}

/// IO pipeline split out so tests can pin the "generated on" timestamp.
fn summarize_log_with_now(
    session_dir: &Path,
    overwrite: bool,
    now_iso: &str,
) -> anyhow::Result<PathBuf> {
    let log_path = session_dir.join("log.md");
    let summary_path = session_dir.join("summary.md");

    let log_text =
        fs::read_to_string(&log_path).with_context(|| format!("read {}", log_path.display()))?;

    // Refuse to clobber user-authored content unless explicitly told to. We
    // read the current summary (if any) and compare its trimmed form to the
    // default stub — this gives us the one-newline leniency the spec calls
    // for without hard-coding every possible whitespace permutation.
    if summary_path.exists() {
        let existing = fs::read_to_string(&summary_path)
            .with_context(|| format!("read {}", summary_path.display()))?;
        if !is_default_summary(&existing) && !overwrite {
            return Err(anyhow!(
                "refusing to overwrite {} (already has non-default content); pass --overwrite to replace it",
                summary_path.display()
            ));
        }
    }

    let rendered = render_summary(&log_text, now_iso);
    fs::write(&summary_path, rendered)
        .with_context(|| format!("write {}", summary_path.display()))?;

    Ok(session_dir.to_path_buf())
}

/// `true` iff `contents` is the default summary stub, modulo trailing whitespace.
fn is_default_summary(contents: &str) -> bool {
    contents.trim_end() == SUMMARY_STUB_TRIMMED
}

/// Pure transform: given the raw contents of a session's `log.md` and the
/// current ISO-8601 UTC instant (as a string), produce the Markdown body of
/// `summary.md`. Extracted as a pure function so unit tests can pin both
/// inputs without touching the filesystem or the clock.
///
/// Rules:
/// - A "section" starts at a line matching exactly `## YYYY-MM-DDTHH:MM:SSZ`
///   (the shape `append_to_log` writes). Non-timestamp `##` headings are
///   ignored — we don't want a stray `## Notes` in the log to crash or
///   inflate the bullet count.
/// - For each section, the first non-empty line of its body becomes a bullet
///   (prefixed with `- `). If a section's body is entirely blank, that
///   section contributes no bullet; the section is still counted in the
///   header tally so the number lines up with the log's timestamped entries.
/// - If there are zero timestamped sections, emit a one-paragraph note
///   pointing users at `recall log`.
fn render_summary(log_text: &str, now_iso: &str) -> String {
    let sections = extract_sections(log_text);

    let header = format!(
        "# Summary\n\n*Draft generated by `recall summarize --from-log` on {now_iso}. Review before committing.*\n\n"
    );

    if sections.is_empty() {
        return format!(
            "{header}No logged events yet; add entries with `recall log \"<message>\"`.\n"
        );
    }

    let mut out = header;
    writeln!(out, "Session covered {} logged events:\n", sections.len())
        .expect("write to String never fails");
    for bullet in sections.iter().flatten() {
        out.push_str("- ");
        out.push_str(bullet);
        out.push('\n');
    }
    out
}

/// Walk `log_text` line-by-line, returning one entry per timestamped section.
///
/// Each entry is `Some(first_non_empty_body_line)` or `None` if the section's
/// body is entirely blank. Order matches the log.
fn extract_sections(log_text: &str) -> Vec<Option<String>> {
    let mut sections: Vec<Option<String>> = Vec::new();
    let mut in_section = false;
    let mut current_has_body = false;

    for line in log_text.lines() {
        if is_timestamp_heading(line) {
            if in_section && !current_has_body {
                // previous section finished with no body content
                sections.push(None);
            }
            in_section = true;
            current_has_body = false;
            continue;
        }

        if in_section && !current_has_body {
            let trimmed = line.trim();
            if !trimmed.is_empty() {
                sections.push(Some(trimmed.to_owned()));
                current_has_body = true;
            }
        }
    }

    if in_section && !current_has_body {
        sections.push(None);
    }

    sections
}

/// `true` iff `line` is exactly `## YYYY-MM-DDTHH:MM:SSZ` — the shape written
/// by [`append_to_log`]. Non-timestamp `##` headings (e.g., a literal
/// `## Notes` a user might hand-edit into the log) return `false`.
fn is_timestamp_heading(line: &str) -> bool {
    let Some(rest) = line.strip_prefix("## ") else {
        return false;
    };
    // Expected shape: 10 (date) + 1 (T) + 8 (time) + 1 (Z) = 20 chars.
    if rest.len() != 20 {
        return false;
    }
    let bytes = rest.as_bytes();
    // Positional check: `YYYY-MM-DDTHH:MM:SSZ`.
    let digits_at = [0, 1, 2, 3, 5, 6, 8, 9, 11, 12, 14, 15, 17, 18];
    for &i in &digits_at {
        if !bytes[i].is_ascii_digit() {
            return false;
        }
    }
    bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes[10] == b'T'
        && bytes[13] == b':'
        && bytes[16] == b':'
        && bytes[19] == b'Z'
}

/// Replace or extend the target session's `metadata.commit_shas` with
/// `new_shas`, then atomically rewrite `metadata.json`.
///
/// - When `append` is `false`, the new list replaces the existing one wholesale
///   in the given order (caller's responsibility: the CLI uses argv order or
///   `git log` reverse-chronological order — git log is newest-first, so the
///   resulting list is newest-first too).
/// - When `append` is `true`, existing SHAs keep their positions and any
///   `new_shas` not already present are appended in order.
///
/// Re-validates the resulting `SessionMetadata` against the frozen schema
/// before writing; a malformed SHA bypassing the CLI's validator will be
/// caught here. Writes atomically: serialize to pretty JSON, write
/// `metadata.json.tmp`, `rename(2)` over `metadata.json`. Returns the session
/// directory path on success.
pub fn stamp_commit_shas(
    session_dir: &Path,
    new_shas: &[String],
    append: bool,
) -> anyhow::Result<PathBuf> {
    let metadata_path = session_dir.join("metadata.json");
    let bytes =
        fs::read(&metadata_path).with_context(|| format!("read {}", metadata_path.display()))?;
    let mut metadata = validate_session_metadata_bytes(&bytes).with_context(|| {
        format!(
            "metadata.json failed schema validation before stamp: {}",
            metadata_path.display()
        )
    })?;

    metadata.commit_shas = if append {
        let mut merged = metadata.commit_shas.clone();
        for sha in new_shas {
            if !merged.iter().any(|existing| existing == sha) {
                merged.push(sha.clone());
            }
        }
        merged
    } else {
        new_shas.to_vec()
    };

    let json = serde_json::to_string_pretty(&metadata)
        .context("serialize stamped session metadata to JSON")?;

    // Belt-and-braces: re-validate the post-stamp JSON before writing. A
    // malformed SHA slipping past the CLI-side validator (or schema drift)
    // fires here rather than leaking a bad artifact.
    validate_session_metadata_bytes(json.as_bytes())
        .context("stamped session metadata failed schema validation before write")?;

    atomic_write(&metadata_path, json.as_bytes())
        .with_context(|| format!("atomic write {}", metadata_path.display()))?;

    Ok(session_dir.to_path_buf())
}

/// Atomically replace `path` with `bytes`: write to `<path>.tmp`, fsync, then
/// `rename(2)`. POSIX rename guarantees readers see either the old or the new
/// file, never a half-written intermediate. Mirrors the pattern used by the
/// issue-poller watermark.
fn atomic_write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp: PathBuf = {
        let mut p = path.as_os_str().to_owned();
        p.push(".tmp");
        PathBuf::from(p)
    };

    {
        let mut f = fs::File::create(&tmp)
            .with_context(|| format!("create temp file {}", tmp.display()))?;
        f.write_all(bytes)
            .with_context(|| format!("write temp file {}", tmp.display()))?;
        f.sync_all()
            .with_context(|| format!("fsync temp file {}", tmp.display()))?;
    }

    fs::rename(&tmp, path)
        .with_context(|| format!("rename {} -> {}", tmp.display(), path.display()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_append_timestamp_header_and_message() {
        // given: a session dir with a freshly-created log.md containing only
        // the init stub
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        fs::write(session_dir.join("log.md"), LOG_STUB).expect("seed log.md");

        // when: we append a message with a fixed timestamp
        append_to_log_with_timestamp(&session_dir, "2026-04-19T17:00:00Z", "hello world")
            .expect("append");

        // then: the log contains the stub + a blank line + a level-2 heading
        // with the timestamp + a blank line + the message + trailing newline
        let got = fs::read_to_string(session_dir.join("log.md")).expect("read");
        assert_eq!(got, "# Log\n\n## 2026-04-19T17:00:00Z\n\nhello world\n");
    }

    #[test]
    fn should_preserve_existing_log_content_when_appending() {
        // given: a log.md that already has two entries
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        let initial = "# Log\n\n## 2026-04-19T16:00:00Z\n\nfirst\n";
        fs::write(session_dir.join("log.md"), initial).expect("seed log.md");

        // when: we append a second message
        append_to_log_with_timestamp(&session_dir, "2026-04-19T17:30:00Z", "second")
            .expect("append");

        // then: the original content is untouched and the new block follows
        let got = fs::read_to_string(session_dir.join("log.md")).expect("read");
        let expected = format!("{initial}\n## 2026-04-19T17:30:00Z\n\nsecond\n");
        assert_eq!(got, expected);
    }

    #[test]
    fn should_resolve_most_recent_session_by_mtime() {
        // given: two valid-ULID session dirs; we create the older one first,
        // sleep past the filesystem's mtime granularity, then create the
        // newer one
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();
        let older = root.join("01JS6K1WR1CAPNMQRSNXY2VF0B");
        let newer = root.join("01JS8V1WR1CGGRPNMQRSXY2VF0");
        fs::create_dir_all(&older).expect("mk older");

        // when: we wait past coarse-grained mtime resolution (1s covers
        // every filesystem we target) and then create + touch the newer dir
        std::thread::sleep(std::time::Duration::from_millis(1100));
        fs::create_dir_all(&newer).expect("mk newer");
        // Touching a file inside `newer` after its creation also bumps the
        // directory mtime on Linux, which is what `resolve_latest_session`
        // reads. Write a sentinel to make the mtime bump explicit.
        fs::write(newer.join("touch"), b"x").expect("touch newer");

        // then: resolution picks the newer dir
        let picked = resolve_latest_session(&root).expect("resolve");
        assert_eq!(picked, newer);
    }

    #[test]
    fn should_skip_non_ulid_subdirs_during_resolution() {
        // given: a root containing one valid-ULID dir and two non-ULID dirs
        let tmp = tempfile::tempdir().expect("tempdir");
        let root = tmp.path().to_path_buf();
        let valid = root.join("01JS8V1WR1CGGRPNMQRSXY2VF0");
        fs::create_dir_all(&valid).expect("mk valid");
        fs::create_dir_all(root.join("not-a-ulid")).expect("mk junk1");
        fs::create_dir_all(root.join("also-not-a-ulid")).expect("mk junk2");

        // when: we resolve the latest session
        let picked = resolve_latest_session(&root).expect("resolve");

        // then: only the ULID-named dir is considered and therefore wins
        assert_eq!(picked, valid);
    }

    // ─────────────────────── `summarize_log` + transform ───────────────────────

    /// Build a log body equivalent to what `append_to_log` would produce for
    /// two entries. Kept as a helper so tests stay readable.
    fn two_entry_log() -> String {
        "# Log\n\
         \n\
         ## 2026-04-19T17:00:00Z\n\
         \n\
         first entry body\n\
         second line of first entry\n\
         \n\
         ## 2026-04-19T17:30:00Z\n\
         \n\
         second entry body\n"
            .to_owned()
    }

    #[test]
    fn should_extract_bullets_from_timestamped_log_sections() {
        // given: a log with two timestamped sections
        let log = two_entry_log();

        // when: we render the summary with a pinned "generated on" timestamp
        let out = render_summary(&log, "2026-04-19T18:00:00Z");

        // then: the header names the tool + pinned time, the count line
        // reports two events, and each bullet is the first non-empty body
        // line of its section
        assert!(out.starts_with("# Summary\n\n"), "unexpected prefix: {out}");
        assert!(
            out.contains(
                "*Draft generated by `recall summarize --from-log` on 2026-04-19T18:00:00Z. Review before committing.*"
            ),
            "missing generated-on line: {out}"
        );
        assert!(
            out.contains("Session covered 2 logged events:"),
            "missing count line: {out}"
        );
        assert!(out.contains("\n- first entry body\n"), "bullet 1: {out}");
        assert!(out.contains("\n- second entry body\n"), "bullet 2: {out}");
        // Body lines past the first must NOT leak into bullets.
        assert!(
            !out.contains("second line of first entry"),
            "only first non-empty line per section should bullet: {out}"
        );
    }

    #[test]
    fn should_handle_empty_log_with_friendly_message() {
        // given: a bare init-stub log (no sections yet)
        let log = "# Log\n";

        // when: we render
        let out = render_summary(log, "2026-04-19T18:00:00Z");

        // then: the body is a one-paragraph pointer at `recall log`; no count
        // line, no bullets
        assert!(
            out.contains("No logged events yet; add entries with `recall log \"<message>\"`."),
            "missing friendly pointer: {out}"
        );
        assert!(
            !out.contains("Session covered"),
            "count line must not appear for empty logs: {out}"
        );
        assert!(!out.contains("\n- "), "no bullets for empty logs: {out}");
    }

    #[test]
    fn should_refuse_to_overwrite_without_flag() {
        // given: a session dir whose summary.md has user content
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        fs::write(session_dir.join("log.md"), two_entry_log()).expect("seed log.md");
        fs::write(
            session_dir.join("summary.md"),
            "# Summary\n\nhand-written notes the agent typed\n",
        )
        .expect("seed summary.md");

        // when: we call summarize_log without the overwrite flag
        let err = summarize_log_with_now(&session_dir, false, "2026-04-19T18:00:00Z")
            .expect_err("must refuse to clobber user content");

        // then: the error explains the refusal and points at --overwrite
        let msg = format!("{err:#}");
        assert!(
            msg.contains("--overwrite"),
            "error should mention the flag: {msg}"
        );

        // ...and the summary file is untouched on disk
        let got = fs::read_to_string(session_dir.join("summary.md")).expect("read");
        assert!(
            got.contains("hand-written notes the agent typed"),
            "summary must be preserved: {got}"
        );
    }

    #[test]
    fn should_overwrite_when_flag_is_set() {
        // given: a session dir whose summary.md has user content
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        fs::write(session_dir.join("log.md"), two_entry_log()).expect("seed log.md");
        fs::write(
            session_dir.join("summary.md"),
            "# Summary\n\nold draft to be replaced\n",
        )
        .expect("seed summary.md");

        // when: we call summarize_log with overwrite = true
        let returned = summarize_log_with_now(&session_dir, true, "2026-04-19T18:00:00Z")
            .expect("overwrite must succeed");

        // then: the returned path is the session dir, and the file now has
        // the rendered bullets (no trace of the old draft)
        assert_eq!(returned, session_dir);
        let got = fs::read_to_string(session_dir.join("summary.md")).expect("read");
        assert!(
            !got.contains("old draft"),
            "old content must be gone: {got}"
        );
        assert!(got.contains("\n- first entry body\n"), "bullet 1: {got}");
        assert!(got.contains("\n- second entry body\n"), "bullet 2: {got}");
    }

    // ─────────────────────── `stamp_commit_shas` ───────────────────────

    /// Write a minimal schema-valid `metadata.json` into `session_dir` with
    /// the given existing commit SHAs.
    fn seed_metadata(session_dir: &Path, commit_shas: Vec<String>) {
        fs::create_dir_all(session_dir).expect("mk session dir");
        let meta = SessionMetadata {
            session_id: "01JS6K1WR1CAPNMQRSNXY2VF0B".to_owned(),
            schema_version: 1,
            agent: "claude-code".to_owned(),
            model: "claude-opus-4-7".to_owned(),
            started_at: "2026-04-19T00:00:00Z".to_owned(),
            finished_at: None,
            commit_shas,
            parent_session_id: None,
            repo: "rodesai/pachyderm".to_owned(),
            branch: "recall/cli-link-commits".to_owned(),
            tags: vec!["worker-1".to_owned()],
            ingested: false,
        };
        let json = serde_json::to_string_pretty(&meta).expect("serialize");
        fs::write(session_dir.join("metadata.json"), json).expect("seed metadata");
    }

    #[test]
    fn should_replace_commit_shas_by_default() {
        // given: a session whose metadata already has one SHA
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        seed_metadata(
            &session_dir,
            vec!["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned()],
        );

        // when: we stamp two fresh SHAs with append = false
        let new_shas = vec![
            "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
            "cccccccccccccccccccccccccccccccccccccccc".to_owned(),
        ];
        let returned = stamp_commit_shas(&session_dir, &new_shas, false).expect("stamp");

        // then: the file now contains only the new SHAs, in order
        assert_eq!(returned, session_dir);
        let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
        let meta = validate_session_metadata_bytes(&bytes).expect("re-validate");
        assert_eq!(meta.commit_shas, new_shas);
    }

    #[test]
    fn should_append_and_dedupe_with_flag() {
        // given: a session whose metadata already has two SHAs
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        let existing_a = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned();
        let existing_b = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned();
        seed_metadata(&session_dir, vec![existing_a.clone(), existing_b.clone()]);

        // when: we stamp with append = true, including one SHA that already
        // exists and one that doesn't
        let new_shas = vec![
            existing_b.clone(),
            "cccccccccccccccccccccccccccccccccccccccc".to_owned(),
        ];
        stamp_commit_shas(&session_dir, &new_shas, true).expect("stamp");

        // then: the existing SHAs retain their positions, and only the
        // previously-absent SHA is appended
        let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
        let meta = validate_session_metadata_bytes(&bytes).expect("re-validate");
        assert_eq!(
            meta.commit_shas,
            vec![
                existing_a,
                existing_b,
                "cccccccccccccccccccccccccccccccccccccccc".to_owned(),
            ]
        );
    }

    #[test]
    fn should_preserve_existing_order_when_appending() {
        // given: a session with three SHAs in a specific order
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        let a = "1111111111111111111111111111111111111111".to_owned();
        let b = "2222222222222222222222222222222222222222".to_owned();
        let c = "3333333333333333333333333333333333333333".to_owned();
        seed_metadata(&session_dir, vec![a.clone(), b.clone(), c.clone()]);

        // when: we append a batch that reshuffles some of the existing entries
        // alongside a fresh one
        let batch = vec![
            c.clone(), // already present
            "4444444444444444444444444444444444444444".to_owned(),
            a.clone(), // already present
        ];
        stamp_commit_shas(&session_dir, &batch, true).expect("stamp");

        // then: original order a, b, c is preserved, and the one new SHA
        // lands at the tail in its batch-relative order
        let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
        let meta = validate_session_metadata_bytes(&bytes).expect("re-validate");
        assert_eq!(
            meta.commit_shas,
            vec![
                a,
                b,
                c,
                "4444444444444444444444444444444444444444".to_owned(),
            ]
        );
    }

    #[test]
    fn should_fail_when_result_would_violate_schema() {
        // given: a session with clean metadata...
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        seed_metadata(&session_dir, vec![]);

        // ...and a malformed SHA injected directly, bypassing any CLI-side
        // format validator (uppercase hex is not part of the schema's
        // `^[0-9a-f]{7,40}$` pattern)
        let bad = vec!["DEADBEEFDEADBEEFDEADBEEFDEADBEEFDEADBEEF".to_owned()];

        // when: we try to stamp
        let err = stamp_commit_shas(&session_dir, &bad, false)
            .expect_err("post-stamp re-validate must reject a malformed SHA");

        // then: the error comes from the schema re-validate before write
        let msg = format!("{err:#}");
        assert!(
            msg.contains("schema validation"),
            "error should name schema validation: {msg}"
        );
    }

    #[test]
    fn should_write_atomically() {
        // given: a session whose metadata.json already exists
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().to_path_buf();
        seed_metadata(&session_dir, vec![]);

        // when: we stamp a fresh SHA
        let new_shas = vec!["abcdef1234567890abcdef1234567890abcdef12".to_owned()];
        stamp_commit_shas(&session_dir, &new_shas, false).expect("stamp");

        // then: metadata.json is present, metadata.json.tmp is NOT left behind
        // (the rename is the commit point; a successful run leaves no tmp)
        assert!(session_dir.join("metadata.json").is_file());
        assert!(
            !session_dir.join("metadata.json.tmp").exists(),
            "atomic-write tmp file must be cleaned up on success"
        );

        // ...and a re-read yields the stamped SHA
        let bytes = fs::read(session_dir.join("metadata.json")).expect("read");
        let meta = validate_session_metadata_bytes(&bytes).expect("re-validate");
        assert_eq!(meta.commit_shas, new_shas);
    }

    #[test]
    fn should_accept_valid_commit_sha_shapes() {
        // given/when/then: a range of lengths 7..=40 of lowercase hex
        assert!(is_valid_commit_sha("abcdef0"));
        assert!(is_valid_commit_sha(
            "1234567890abcdef1234567890abcdef12345678"
        ));
        // bad: too short
        assert!(!is_valid_commit_sha("abc123"));
        // bad: too long
        assert!(!is_valid_commit_sha(
            "1234567890abcdef1234567890abcdef1234567890"
        ));
        // bad: uppercase
        assert!(!is_valid_commit_sha("ABCDEF0"));
        // bad: non-hex char
        assert!(!is_valid_commit_sha("abcdefg"));
    }

    #[test]
    fn should_ignore_non_timestamp_markdown_headers_in_log() {
        // given: a log with one real timestamped section plus a stray
        // hand-edited `## Notes` heading that must not be treated as a
        // section boundary
        let log = "# Log\n\
                   \n\
                   ## Notes\n\
                   \n\
                   some hand-edited prose that predates the real entry\n\
                   \n\
                   ## 2026-04-19T17:00:00Z\n\
                   \n\
                   real entry\n";

        // when: we render
        let out = render_summary(log, "2026-04-19T18:00:00Z");

        // then: the count is 1 (only the timestamped section counts) and the
        // bullet is the real entry's first line
        assert!(
            out.contains("Session covered 1 logged events:"),
            "count must match timestamped sections only: {out}"
        );
        assert!(out.contains("\n- real entry\n"), "bullet: {out}");
        assert!(
            !out.contains("hand-edited prose"),
            "non-timestamp heading prose must not bullet: {out}"
        );
        assert!(
            !out.contains("- Notes"),
            "the stray ## Notes heading must not become a bullet: {out}"
        );
    }
}
