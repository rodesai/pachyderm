//! File-backed `since` watermark for the GitHub issue poller.
//!
//! The watermark is a single ISO-8601 / RFC-3339 timestamp stored as a text
//! file at a caller-chosen path. The poller reads it at start, passes it as
//! the `since=` parameter to the GitHub API, and writes the highest observed
//! `updated_at` back on success.
//!
//! Writes are atomic (write to `*.tmp`, then rename) so a crash mid-write
//! can't leave a truncated file that causes the next run to re-ingest from
//! the beginning of time.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// Read the watermark timestamp from `path`, if present.
///
/// Returns `Ok(None)` if the file doesn't exist — that's the "first run"
/// case, not an error. A present-but-unparseable file *is* an error; we'd
/// rather fail loudly than silently re-ingest everything.
pub fn read(path: &Path) -> anyhow::Result<Option<OffsetDateTime>> {
    match fs::read_to_string(path) {
        Ok(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Ok(None);
            }
            let ts = OffsetDateTime::parse(trimmed, &Rfc3339)
                .map_err(|e| anyhow::anyhow!("parse watermark at {}: {e}", path.display()))?;
            Ok(Some(ts))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(anyhow::anyhow!("read watermark at {}: {e}", path.display())),
    }
}

/// Atomically write `ts` to `path`, creating parent directories as needed.
///
/// The write is atomic w.r.t. POSIX rename: we write to `<path>.tmp` and then
/// `rename(2)` on top of the destination. A reader sees either the old file
/// or the new one, never a half-written intermediate.
pub fn write(path: &Path, ts: OffsetDateTime) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| {
                anyhow::anyhow!("create parent directory {}: {e}", parent.display())
            })?;
        }
    }

    let tmp: PathBuf = {
        let mut p = path.as_os_str().to_owned();
        p.push(".tmp");
        PathBuf::from(p)
    };

    let formatted = ts
        .format(&Rfc3339)
        .map_err(|e| anyhow::anyhow!("format watermark timestamp: {e}"))?;

    {
        let mut f = fs::File::create(&tmp)
            .map_err(|e| anyhow::anyhow!("create temp file {}: {e}", tmp.display()))?;
        f.write_all(formatted.as_bytes())
            .map_err(|e| anyhow::anyhow!("write temp file {}: {e}", tmp.display()))?;
        f.sync_all()
            .map_err(|e| anyhow::anyhow!("fsync temp file {}: {e}", tmp.display()))?;
    }

    fs::rename(&tmp, path)
        .map_err(|e| anyhow::anyhow!("rename {} -> {}: {e}", tmp.display(), path.display()))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use time::macros::datetime;

    #[test]
    fn should_return_none_when_watermark_missing() {
        // given
        let dir = tempdir().unwrap();
        let path = dir.path().join("does-not-exist.watermark");

        // when
        let got = read(&path).unwrap();

        // then
        assert!(got.is_none());
    }

    #[test]
    fn should_roundtrip_timestamp_through_file() {
        // given
        let dir = tempdir().unwrap();
        let path = dir.path().join("wm.watermark");
        let ts = datetime!(2026-04-19 10:30:00 UTC);

        // when
        write(&path, ts).unwrap();
        let got = read(&path).unwrap();

        // then
        assert_eq!(got, Some(ts));
    }

    #[test]
    fn should_create_parent_directories_on_write() {
        // given: a path under directories that don't yet exist
        let dir = tempdir().unwrap();
        let path = dir.path().join("a/b/c/wm.watermark");
        let ts = datetime!(2026-04-19 10:30:00 UTC);

        // when
        write(&path, ts).unwrap();

        // then
        assert!(path.exists());
        assert_eq!(read(&path).unwrap(), Some(ts));
    }
}
