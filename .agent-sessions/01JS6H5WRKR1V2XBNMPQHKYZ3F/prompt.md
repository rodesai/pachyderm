# Worker-1 / M0-2 — JSON Schema validator + ULID helper crate

Assigned: Worker-1, branch `recall/schema-validator-crate`, Phase 1 RLM loop.

## Scope

Create a new library crate `crates/recall-schema` that future tasks (M0-3 `recall
init`, M1-3 ingestion-service, M3-6 `recall query`) will depend on for validating
and handling session metadata.

### Deliverables

1. `crates/recall-schema/Cargo.toml` — new library crate, edition 2021, inherit
   workspace `rust-version`/`license`. Deps: `serde`, `serde_json`, `thiserror`,
   `ulid` (workspace), plus `jsonschema = "0.18"` declared in this crate's manifest
   and also promoted to `[workspace.dependencies]`. `[lints] workspace = true`.
   Schema is embedded via `include_str!("../../schemas/session.v1.json")`.

2. Root `Cargo.toml` — add `crates/recall-schema` to `[workspace.members]`,
   promote `jsonschema` + `once_cell` to `[workspace.dependencies]`.

3. `src/lib.rs` with `pub mod session;` and `pub mod ulid;`, re-exporting
   `SessionMetadata`, `ValidationError`, `validate_session_metadata_bytes`,
   `new_ulid`, `parse_ulid`, `UlidError`.

4. `src/session.rs` — `SessionMetadata` struct matching the JSON Schema;
   `ValidationError` (Parse/Schema/Deserialize) as a `thiserror` enum; a lazily
   compiled `JSONSchema` in a `once_cell::sync::Lazy`; `validate_session_metadata_bytes`
   collecting all violations; `validate_session_metadata_value` for callers that
   already have a `serde_json::Value`.

5. `src/ulid.rs` — `new_ulid`, `parse_ulid`, `UlidError::Invalid`, plus the
   `ULID_REGEX` constant that mirrors the JSON Schema pattern. Unit tests:
   `should_generate_parseable_ulid`, `should_reject_invalid_ulid`.

6. `tests/validates_fixtures.rs` — integration tests over every fixture in
   `schemas/fixtures/*.json`, plus `should_validate_own_session_metadata`
   kept as an ongoing regression guard.

7. Session artifact at `.agent-sessions/01JS6H5WRKR1V2XBNMPQHKYZ3F/` with
   `metadata.json`, `prompt.md`, `log.md`, `summary.md`. Tags lowercase to
   match the schema's tag pattern (`^[a-z0-9][a-z0-9-_]{0,63}$`). Task prompt
   cited a 27-char ULID by typo; trimmed to 26 chars to satisfy the schema.

## Constraints

- No `schemars`, no `SchemaRegistry`, no `ValidatorPool`. One compiled schema,
  one validator function.
- The on-disk JSON at `schemas/session.v1.json` is authoritative. Do not
  re-derive the schema from Rust types.
- `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`, and
  `cargo test -p recall-schema` must all be green.
- Two commits: the implementation, then a metadata-only commit stamping the
  first SHA into `commit_shas`. Never `git commit --amend`.
