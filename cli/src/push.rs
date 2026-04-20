//! Deterministic session-tarball builder used by `recall push`.
//!
//! The subcommand in `commands::push` handles argv parsing, session
//! resolution, schema revalidation, the HTTP round-trip, and response
//! handling. This module is the pure / IO-bounded slice: given a session
//! directory on disk, build an in-memory gzipped-tar archive containing
//! the four session artifacts (`metadata.json`, `prompt.md`, `log.md`,
//! `summary.md`) at the archive root, with zeroed-out mtimes / uids so
//! two invocations over the same content produce byte-identical output.
//!
//! Determinism is load-bearing: we want "re-push a session I already
//! sent, nothing changed" to be a trivial no-op for the ingestion service
//! once content-addressing lands (Phase 2).

use std::fs;
use std::path::Path;

use anyhow::{anyhow, Context};
use bytes::Bytes;
use flate2::write::GzEncoder;
use flate2::Compression;

/// The four files that constitute a v1 session artifact. Any missing file
/// fails [`build_tarball`] before we spend CPU on compression.
pub const SESSION_FILES: &[&str] = &["metadata.json", "prompt.md", "log.md", "summary.md"];

/// Build a deterministic gzipped-tar archive of `session_dir`'s four
/// session files.
///
/// Entries live at the root of the archive (no top-level directory) and
/// are emitted in sorted order so two successful calls over the same on-
/// disk content produce byte-identical output. Mtime / uid / gid are
/// pinned to zero, and a pinned `Compression::default()` level keeps the
/// gzip stream reproducible too.
///
/// Fails if any of the four files is missing from `session_dir`; in that
/// state the session dir has drifted out of the v1 schema and `recall
/// push` refuses to pretend otherwise.
pub fn build_tarball(session_dir: &Path) -> anyhow::Result<Bytes> {
    // Pre-flight: all four files must exist. This keeps the error
    // surface on missing files sharp — if we let `tar::Builder` discover
    // the missing file mid-stream, the error message points at the tar
    // writer, not the session invariant we actually violated.
    let mut names: Vec<&str> = SESSION_FILES.to_vec();
    names.sort_unstable();

    for name in &names {
        let path = session_dir.join(name);
        if !path.is_file() {
            return Err(anyhow!(
                "session directory {} is missing required file {name}",
                session_dir.display()
            ));
        }
    }

    // `Compression::default()` in flate2 is level 6, pinned by the crate
    // — so the same input bytes produce the same output bytes given the
    // same flate2 version. That's enough for `should_build_deterministic_tarball`.
    let mut gz = GzEncoder::new(Vec::new(), Compression::default());
    {
        let mut builder = tar::Builder::new(&mut gz);
        // `follow_symlinks(false)` keeps a stray symlink in the session
        // dir from silently dereferencing.
        builder.follow_symlinks(false);

        for name in &names {
            let path = session_dir.join(name);
            let bytes =
                fs::read(&path).with_context(|| format!("read session file {}", path.display()))?;

            let mut header = tar::Header::new_gnu();
            header.set_path(name).with_context(|| {
                format!("set tar header path {name} (internal: should be ASCII)")
            })?;
            header.set_size(bytes.len() as u64);
            // Zero everything the filesystem would normally bleed in so
            // the archive is content-addressable across hosts.
            header.set_mode(0o644);
            header.set_mtime(0);
            header.set_uid(0);
            header.set_gid(0);
            header.set_entry_type(tar::EntryType::Regular);
            // Leave username/groupname unset — the default is empty,
            // which is what we want for determinism.
            header.set_cksum();

            builder
                .append(&header, bytes.as_slice())
                .with_context(|| format!("append {name} to tarball"))?;
        }

        builder
            .finish()
            .context("finalize tar archive (write terminating blocks)")?;
    }

    let gz_bytes = gz
        .finish()
        .context("finalize gzip stream (flush compressor)")?;
    Ok(Bytes::from(gz_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;
    use std::io::Read as _;

    use flate2::read::GzDecoder;

    /// Lay out a valid v1 session directory with distinctive content per
    /// file (so the round-trip test can assert content preservation).
    fn seed_session_dir(dir: &Path) {
        fs::create_dir_all(dir).expect("mk session dir");
        fs::write(dir.join("metadata.json"), b"{\"session_id\":\"x\"}\n").expect("seed metadata");
        fs::write(dir.join("prompt.md"), b"# Initial prompt\n\nhello\n").expect("seed prompt");
        fs::write(dir.join("log.md"), b"# Log\n\n## ts\n\ndid a thing\n").expect("seed log");
        fs::write(dir.join("summary.md"), b"# Summary\n\ntl;dr\n").expect("seed summary");
    }

    /// Decode a gzipped tarball into `{name -> bytes}` for assertions.
    fn decode_entries(gz_bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
        let decoder = GzDecoder::new(gz_bytes);
        let mut archive = tar::Archive::new(decoder);
        let mut out: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for entry in archive.entries().expect("list entries") {
            let mut entry = entry.expect("entry");
            let path = entry.path().expect("path").to_string_lossy().into_owned();
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).expect("read entry body");
            out.insert(path, buf);
        }
        out
    }

    #[test]
    fn should_build_deterministic_tarball_from_session_dir() {
        // given: a session directory with fixed content
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().join("01JS6K1WR1CAPNMQRSNXY2VF0B");
        seed_session_dir(&session_dir);

        // when: we build the tarball twice back-to-back
        let a = build_tarball(&session_dir).expect("build a");
        let b = build_tarball(&session_dir).expect("build b");

        // then: byte-for-byte identical. Deterministic builds let the
        // ingestion service content-address sessions later, and make
        // "same content → same document" an easy invariant to keep.
        assert_eq!(
            a.len(),
            b.len(),
            "lengths diverge: {} vs {}",
            a.len(),
            b.len()
        );
        assert_eq!(a, b, "tarball bytes are not deterministic");
    }

    #[test]
    fn should_include_all_four_session_files_in_tarball() {
        // given: a session directory with distinctive content per file
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().join("01JS6K1WR1CAPNMQRSNXY2VF0B");
        seed_session_dir(&session_dir);

        // when: we build + decode the tarball
        let bytes = build_tarball(&session_dir).expect("build");
        let entries = decode_entries(&bytes);

        // then: all four v1 files present at the root (no top-level
        // session-id directory) with their original content, and no
        // stray entries (so an accidental extra file in the session dir
        // doesn't sneak into the corpus).
        assert_eq!(
            entries.keys().cloned().collect::<Vec<_>>(),
            vec![
                "log.md".to_owned(),
                "metadata.json".to_owned(),
                "prompt.md".to_owned(),
                "summary.md".to_owned(),
            ],
            "unexpected entry set: {:?}",
            entries.keys().collect::<Vec<_>>()
        );
        assert_eq!(
            entries.get("metadata.json").unwrap().as_slice(),
            b"{\"session_id\":\"x\"}\n"
        );
        assert_eq!(
            entries.get("prompt.md").unwrap().as_slice(),
            b"# Initial prompt\n\nhello\n"
        );
        assert_eq!(
            entries.get("log.md").unwrap().as_slice(),
            b"# Log\n\n## ts\n\ndid a thing\n"
        );
        assert_eq!(
            entries.get("summary.md").unwrap().as_slice(),
            b"# Summary\n\ntl;dr\n"
        );
    }

    #[test]
    fn should_fail_tarball_when_session_dir_missing_metadata_json() {
        // given: a session directory with prompt/log/summary but NO
        // metadata.json
        let tmp = tempfile::tempdir().expect("tempdir");
        let session_dir = tmp.path().join("01JS6K1WR1CAPNMQRSNXY2VF0B");
        fs::create_dir_all(&session_dir).expect("mk dir");
        fs::write(session_dir.join("prompt.md"), b"x").expect("seed prompt");
        fs::write(session_dir.join("log.md"), b"x").expect("seed log");
        fs::write(session_dir.join("summary.md"), b"x").expect("seed summary");

        // when: we try to build the tarball
        let err = build_tarball(&session_dir).expect_err("missing metadata.json must fail");

        // then: the error names the missing file by name so a
        // hand-edited session dir is easy to fix
        let msg = format!("{err:#}");
        assert!(
            msg.contains("metadata.json"),
            "error should name metadata.json: {msg}"
        );
    }
}
