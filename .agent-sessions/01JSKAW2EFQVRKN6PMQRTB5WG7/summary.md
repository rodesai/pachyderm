# Summary

**Task**: M5-3a — Stamp `repo` onto vector upserts so query-service's
semantic search (`eq(repo, <slug>)` in `build_filter_json`) actually
matches. Mechanical fix threading `SessionMetadata.repo` through
`Writer::process_entry` → `fan_out_vectors` → `Vector` →
`vector_to_wire`'s attribute map.

**Branch**: `recall/consumer-vector-repo-attr` off `main` @ `c23c994`.

## What changed

- `consumer/src/vector_client.rs`:
  - `Vector` struct grew `pub repo: String`.
  - `vector_to_wire` now inserts `"repo": v.repo` into the attributes map
    alongside `source_type`, `document_id`, and optional `commit_sha`.
  - Wire-format docstring updated with M5-3a breadcrumb.
  - Existing two wire-serialization tests extended to assert `repo` is
    stamped (both with and without `commit_sha`).

- `consumer/src/writer.rs`:
  - `fan_out_vectors` gained a `repo: &str` parameter; both emission
    branches stamp it onto every emitted `Vector`.
  - `Writer::process_entry` passes `&sm.repo`.
  - `MockWriter::process_entry` passes `&entry.session_metadata.repo`.
  - Existing `MockVectorClient`-assertion tests extended to verify
    `repo` lands on every recorded row.
  - New tests:
    - `should_stamp_repo_attribute_on_all_vectors_in_batch` — pure
      `fan_out_vectors` test covering the commit-fanned and
      no-commits-fallback branches in one shot.
    - `should_propagate_repo_through_writer_process_entry` — drives
      `MockWriter::process_entry` with a non-default slug
      (`acme-corp/recall`) and asserts the recorded `MockVectorClient`
      batch shows it on every row.

- `compose-smoke/src/main.rs`:
  - One-line comment above the existing "no repo filter in step 7"
    rationale noting M5-3a landed; steps 8-9 (real query-service) are
    now unblocked once `opendata-vector` is pullable. No behavior
    change; step 7's source-type-only design stays.

## Test count

- Baseline (pre-change): 392 passing across the workspace.
- After: 394 passing (baseline + the 2 new tests). No ignored
  regressions, no flakes.

## Untouched (per task brief)

- `query-service/` — the filter is correct; Consumer was the broken side.
- `cli/`, `ingestion-service/`, `issue-poller/`, `crates/`, `schemas/`,
  `compose/`, `.github/`, `state/` — no edits.

## Handoff

- No PR open, no push performed.
- Branch `recall/consumer-vector-repo-attr` ready for reviewer.
- Once `opendata-vector` image is pullable in CI, the full M5-3
  compose-smoke step 8-9 round-trip (semantic + commit branches)
  should pass without further code changes.
