//! Session-directory helpers.
//!
//! `commands/init.rs` and `commands/log.rs` are the only places that read the
//! environment + git state; this module takes explicit inputs and performs the
//! filesystem work. Split this way, the IO-heavy path is easy to drive from
//! integration tests, and the subcommand modules stay small.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use recall_schema::{parse_ulid, validate_session_metadata_bytes, SessionMetadata};
use time::format_description::well_known::iso8601;
use time::OffsetDateTime;

/// Stub contents for the prompt.md file created at session init.
const PROMPT_STUB: &str = "# Initial prompt\n";
/// Stub contents for the log.md file.
const LOG_STUB: &str = "# Log\n";
/// Stub contents for the summary.md file.
const SUMMARY_STUB: &str = "# Summary\n";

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
}
