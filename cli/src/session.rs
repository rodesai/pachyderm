//! Pure session-directory construction.
//!
//! `commands/init.rs` is the only place that reads the environment + git state;
//! this module takes a fully-formed [`InitPlan`] and materializes it on disk.
//! Split this way, the IO-heavy path is easy to drive from integration tests.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use recall_schema::{validate_session_metadata_bytes, SessionMetadata};

/// Stub contents for the prompt.md file created at session init.
const PROMPT_STUB: &str = "# Initial prompt\n";
/// Stub contents for the log.md file.
const LOG_STUB: &str = "# Log\n";
/// Stub contents for the summary.md file.
const SUMMARY_STUB: &str = "# Summary\n";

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
