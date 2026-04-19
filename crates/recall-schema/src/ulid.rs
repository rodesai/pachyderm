//! Thin wrapper around the `ulid` crate so downstream crates do not need a direct
//! dependency, and so we can expose the same regex the JSON Schema uses.
//!
//! The public names (`new_ulid`, `parse_ulid`, `UlidError`) intentionally include
//! the module name — they are re-exported unprefixed from `lib.rs`, and the task
//! spec pins these exact symbol names.

#![allow(clippy::module_name_repetitions)]

use thiserror::Error;
use ulid::Ulid;

/// Crockford Base32 ULID pattern. Matches the `$defs.ulid.pattern` in
/// `schemas/session.v1.json` — kept in sync by hand; the fixture tests catch drift.
pub const ULID_REGEX: &str = "^[0-9A-HJKMNP-TV-Z]{26}$";

/// Error produced when a string cannot be parsed as a ULID.
#[derive(Debug, Error)]
pub enum UlidError {
    #[error("invalid ULID {input:?}: {source}")]
    Invalid {
        #[source]
        source: ulid::DecodeError,
        input: String,
    },
}

/// Generate a new ULID and return its 26-character Crockford Base32 encoding.
pub fn new_ulid() -> String {
    Ulid::new().to_string()
}

/// Parse a string as a ULID, returning a rich error with the offending input
/// attached so callers can include it in log context.
pub fn parse_ulid(s: &str) -> Result<Ulid, UlidError> {
    Ulid::from_string(s).map_err(|source| UlidError::Invalid {
        source,
        input: s.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_generate_parseable_ulid() {
        // given a freshly generated ULID string
        let generated = new_ulid();

        // when we parse it and re-emit
        let parsed = parse_ulid(&generated).expect("new_ulid output must parse");
        let roundtripped = parsed.to_string();

        // then the roundtrip preserves the exact 26-char encoding
        assert_eq!(generated.len(), 26);
        assert_eq!(generated, roundtripped);
    }

    #[test]
    fn should_reject_invalid_ulid() {
        // given a 26-char string containing a lowercase `i`, which is excluded from
        // Crockford Base32 (I/L/O/U are disallowed to avoid ambiguity with 1/0)
        let bad = "01J5T4R3KXBMZ7QV9N2WG8YDHi";
        assert_eq!(bad.len(), 26);

        // when we attempt to parse it
        let err = parse_ulid(bad).expect_err("lowercase i is not a valid Crockford char");

        // then we get an Invalid variant that preserves the original input
        match err {
            UlidError::Invalid { input, .. } => assert_eq!(input, bad),
        }
    }
}
