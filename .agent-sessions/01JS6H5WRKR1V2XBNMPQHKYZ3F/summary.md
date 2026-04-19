# Worker-1 M0-2 — summary

Created `crates/recall-schema`, a small library crate that compiles the frozen
`schemas/session.v1.json` once at startup, validates session-metadata JSON
against it, and deserializes into a matching `SessionMetadata` struct. The
schema file is embedded via `include_str!` so tests fail loudly if the struct
and the on-disk schema drift.

Public surface is deliberately minimal: `validate_session_metadata_bytes`,
`validate_session_metadata_value`, a `ValidationError` (`Parse` / `Schema` /
`Deserialize`) that collects all schema violations rather than short-circuiting,
and a `ulid` submodule with `new_ulid`, `parse_ulid`, a `UlidError`, and the
`ULID_REGEX` constant mirroring the JSON Schema pattern. No `SchemaRegistry`,
no `ValidatorPool`, no `schemars` round-trip — all explicitly out of scope per
the task brief and M0-1.

Workspace manifest gained `jsonschema = "0.18"` and `once_cell = "1"` in
`[workspace.dependencies]`; downstream crates (M0-3 `recall init`, M1-3
ingestion-service, M3-6 `recall query`) should depend on `recall-schema`
rather than re-implementing validation. Several transitive deps were pinned
back via `cargo update --precise` (time, clap, idna_adapter, uuid) because
their latest releases require edition-2024 or rustc >= 1.85, beyond our
frozen rust-toolchain.toml @ 1.82.

Tests: five fixture-driven integration tests plus `should_validate_own_session_metadata`
as an ongoing regression guard, and two ULID unit tests. `cargo fmt`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test -p recall-schema`
all green.
