//! Integration tests that run each `schemas/fixtures/session_*.json` through
//! `validate_session_metadata_bytes` and assert the expected outcome.

use std::fs;
use std::path::PathBuf;

use recall_schema::{validate_session_metadata_bytes, ValidationError};

fn fixture_path(name: &str) -> PathBuf {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    PathBuf::from(manifest_dir)
        .join("..")
        .join("..")
        .join("schemas")
        .join("fixtures")
        .join(name)
}

fn read_fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    fs::read(&path).unwrap_or_else(|e| panic!("failed to read fixture {}: {e}", path.display()))
}

#[test]
fn should_accept_minimal_fixture() {
    // given the minimal required-fields-only fixture
    let bytes = read_fixture("session_minimal.json");

    // when we validate it
    let meta = validate_session_metadata_bytes(&bytes).expect("minimal fixture must validate");

    // then required fields are populated and optional fields collapse to defaults
    assert_eq!(meta.session_id, "01J5T4R3KXBMZ7QV9N2WG8YDHP");
    assert_eq!(meta.schema_version, 1);
    assert!(meta.finished_at.is_none());
    assert!(meta.parent_session_id.is_none());
    assert!(meta.tags.is_empty());
    assert!(meta.commit_shas.is_empty());
}

#[test]
fn should_accept_full_fixture() {
    // given a fixture exercising every optional field
    let bytes = read_fixture("session_full.json");

    // when we validate it
    let meta = validate_session_metadata_bytes(&bytes).expect("full fixture must validate");

    // then optional fields round-trip and lists preserve order
    assert_eq!(meta.finished_at.as_deref(), Some("2026-04-18T15:22:00Z"));
    assert_eq!(
        meta.parent_session_id.as_deref(),
        Some("01J5T3QR8YAZX6KVNPE2HG7DWC"),
    );
    assert_eq!(meta.tags, vec!["timeseries", "promql", "worker-1"]);
    assert_eq!(meta.commit_shas.len(), 2);
}

#[test]
fn should_reject_bad_ulid_fixture() {
    // given a fixture whose session_id starts with `O` (disallowed in Crockford Base32)
    let bytes = read_fixture("session_invalid_bad_ulid.json");

    // when we validate
    let err = validate_session_metadata_bytes(&bytes).expect_err("bad ULID must be rejected");

    // then the error is a schema violation mentioning session_id and a pattern failure
    match err {
        ValidationError::Schema(messages) => {
            let joined = messages.join("\n").to_lowercase();
            assert!(
                joined.contains("session_id"),
                "expected session_id in errors, got: {joined}",
            );
            // jsonschema 0.18 renders pattern violations as `<x> does not match <pattern>`,
            // so check for the "does not match" phrase (or "pattern", depending on a
            // future renderer revision) plus the literal session_id pattern.
            assert!(
                joined.contains("does not match") || joined.contains("pattern"),
                "expected pattern failure in errors, got: {joined}",
            );
            assert!(
                joined.contains("[0-9a-hjkmnp-tv-z]"),
                "expected the ulid pattern to be cited in errors, got: {joined}",
            );
        }
        other => panic!("expected Schema error, got: {other:?}"),
    }
}

#[test]
fn should_reject_missing_required_commit_shas() {
    // given a fixture missing the required `commit_shas` field
    let bytes = read_fixture("session_invalid_missing_required.json");

    // when we validate
    let err =
        validate_session_metadata_bytes(&bytes).expect_err("missing required must be rejected");

    // then the error is a schema violation mentioning commit_shas
    match err {
        ValidationError::Schema(messages) => {
            let joined = messages.join("\n");
            assert!(
                joined.contains("commit_shas"),
                "expected commit_shas in errors, got: {joined}",
            );
        }
        other => panic!("expected Schema error, got: {other:?}"),
    }
}

#[test]
fn should_reject_extra_unknown_prop() {
    // given a fixture with an extra `unknown_field` property (schema sets additionalProperties: false)
    let bytes = read_fixture("session_invalid_extra_prop.json");

    // when we validate
    let err =
        validate_session_metadata_bytes(&bytes).expect_err("extra properties must be rejected");

    // then the error is a schema violation referencing the offending property
    match err {
        ValidationError::Schema(messages) => {
            let joined = messages.join("\n");
            assert!(
                joined.contains("unknown_field") || joined.to_lowercase().contains("additional"),
                "expected unknown_field or additional-property mention, got: {joined}",
            );
        }
        other => panic!("expected Schema error, got: {other:?}"),
    }
}

#[test]
fn should_validate_own_session_metadata() {
    // given this worker's own session metadata committed under .agent-sessions/<ulid>/
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let path = PathBuf::from(manifest_dir)
        .join("..")
        .join("..")
        .join(".agent-sessions")
        .join("01JS6H5WRKR1V2XBNMPQHKYZ3F")
        .join("metadata.json");
    let bytes = fs::read(&path)
        .unwrap_or_else(|e| panic!("failed to read own metadata at {}: {e}", path.display()));

    // when we run it through our own validator
    let meta = validate_session_metadata_bytes(&bytes)
        .expect("worker-1 M0-2 metadata must validate against schemas/session.v1.json");

    // then the session_id matches the directory name — an ongoing regression guard
    assert_eq!(meta.session_id, "01JS6H5WRKR1V2XBNMPQHKYZ3F");
}
