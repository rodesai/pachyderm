//! Recall session-metadata schema types, JSON Schema validation, and ULID helpers.
//!
//! The on-disk schema at `schemas/session.v1.json` is the single source of truth;
//! this crate embeds it at compile time via `include_str!` so tests fail loudly if
//! the Rust struct and the JSON schema drift.

pub mod session;
pub mod ulid;

pub use session::{
    validate_session_metadata_bytes, validate_session_metadata_value, SessionMetadata,
    ValidationError,
};
pub use ulid::{new_ulid, parse_ulid, UlidError, ULID_REGEX};
