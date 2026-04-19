# Task prompt

## M0-1: Freeze `schemas/session.v1.json` + fixtures

Phase 1, Worker-2. Branch: `recall/schema-session-v1`.

JSON-only task — no Rust code. The Rust validator crate is M0-2 and depends
on this task.

Scope: produce the canonical JSON Schema (draft 2020-12) for
`.agent-sessions/<ulid>/metadata.json` as specified in `PLAN.md` §3.1, plus
valid and invalid fixtures that will serve as the golden test vectors for
the M0-2 validator crate, plus a short README, plus this session artifact.

Concrete deliverables:
1. `schemas/session.v1.json` — draft 2020-12 schema with `$id`,
   `additionalProperties: false`, and the required/optional field set
   from §3.1.
2. `schemas/fixtures/session_minimal.json` — minimal valid example.
3. `schemas/fixtures/session_full.json` — all fields populated.
4. `schemas/fixtures/session_invalid_bad_ulid.json` — ULID contains `O`.
5. `schemas/fixtures/session_invalid_missing_required.json` — missing
   `commit_shas`.
6. `schemas/fixtures/session_invalid_extra_prop.json` — has unknown
   top-level property.
7. `schemas/README.md` — short explainer + version policy.
8. `.agent-sessions/01JS5TM2WRKR2CPNQRJMYZ3WG1/` — this session's artifacts.

Constraints:
- `session_id`: ULID (Crockford Base32, 26 chars).
- `schema_version`: const 1.
- `agent` / `model`: free-form non-empty strings (not enums — agent
  ecosystem will grow, enum forces schema bumps).
- `commit_shas[]`: 7-40 lowercase hex, unique, can be empty.
- `repo`: `owner/name`.
- `tags[]`: lowercase `[a-z0-9][a-z0-9-_]{0,63}`, unique.
- Top-level `additionalProperties: false`.
- `$defs` with `ulid` and `commit_sha` reusable definitions.

Out of scope: Rust code, `state/`, `Cargo.toml`, compose, any root-level
files outside `schemas/` and `.agent-sessions/`.

Commit message: `recall[M0-1]: freeze schemas/session.v1.json + fixtures`.
Two commits: one initial, then a second that stamps the first commit's
SHA into `commit_shas`. No amending (EXECUTION.md §0 forbids it).
