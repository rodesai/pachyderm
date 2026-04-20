# Log

## 2026-04-19T14:00:00Z

M5-3a Worker-2: branched `recall/consumer-vector-repo-attr` from `main`
at `c23c994`. Baseline `cargo test --workspace` = 392 passing (confirmed
via `cargo test --workspace 2>&1 | grep '^test result:' | awk '{s+=$4}
END{print s}'`). Read the three load-bearing files:

- `consumer/src/vector_client.rs` — the `Vector` struct + `vector_to_wire`
  serializer. Attribute map already carries `source_type`, `document_id`,
  and optional `commit_sha`. The wire contract (`JsonWriteRequest`) accepts
  arbitrary attribute keys, so adding `repo` is purely a Rust-side wedge.
- `consumer/src/writer.rs` — `fan_out_vectors` takes `(embeddings,
  document_id, commit_shas)` and builds one `Vector` per (chunk, commit).
  Two callsites: `Writer::process_entry` (prod) and
  `MockWriter::process_entry` (test mock). Both have `session_metadata.repo`
  already in hand via `entry.session_metadata` / `sm`.
- `query-service/src/vector_search.rs::build_filter_json` — confirmed
  emits `eq(field=repo, value=<slug>)` inside an `and` filter. The
  existing test `should_build_filter_json_with_repo_leg` (around line 457)
  locks the contract. Consumer was the broken side.

## 2026-04-19T14:08:00Z

Edits made:

- `consumer/src/vector_client.rs`:
  - Added `pub repo: String` to `Vector` struct with a docstring pointing
    to `SessionMetadata.repo` as the source and `vector_search.rs` as the
    consumer of the attribute.
  - `vector_to_wire`: inserts `"repo": v.repo` into the attributes map
    between `document_id` and the optional `commit_sha` (placement is
    cosmetic; `serde_json::Map` preserves insertion order).
  - Updated the module docstring's wire-format example to include the
    new `repo` line with an M5-3a breadcrumb.
  - Extended existing tests:
    - `v()` test helper stamps `repo: "owner/repo"`.
    - `should_serialize_vector_to_wire_with_required_attributes` now
      asserts `attrs["repo"] == "rodesai/pachyderm"`.
    - `should_omit_commit_sha_attribute_when_none` now asserts `repo`
      is still present (the filter doesn't depend on commit presence).

- `consumer/src/writer.rs`:
  - `fan_out_vectors` signature grew a `repo: &str` param between
    `document_id` and `commit_shas`. Both emission branches (the empty-
    commits fallback and the N×M fan-out) now set `Vector.repo =
    repo.to_string()`.
  - Docstring updated with M5-3a breadcrumb explaining the threading
    contract and the silently-drop-results failure mode if it diverges
    from `SessionMetadata.repo`.
  - Two callsites updated: `Writer::process_entry` passes `&sm.repo`,
    `MockWriter::process_entry` passes `&entry.session_metadata.repo`.
  - Existing `should_fan_out_vectors_per_commit_sha` now asserts the
    recorded `MockVectorClient` batch carries `repo` on every row.
  - Existing `should_emit_single_vector_with_none_commit_when_shas_empty`
    now asserts `repo` is stamped on the commit_sha=None row.
  - Existing `should_fan_out_vectors_chunk_major_when_multiple_commits`
    now passes `"owner/repo"` as the new param and asserts every emitted
    vector carries it.
  - Added `should_stamp_repo_attribute_on_all_vectors_in_batch`: direct
    `fan_out_vectors` test that drives BOTH the commit-fanned branch
    (N chunks × M commits = N*M) and the fallback branch (no commits) in
    one test, asserting `repo` lands on every row in both shapes.
  - Added `should_propagate_repo_through_writer_process_entry`: drives
    `MockWriter::process_entry` with a non-default slug
    (`acme-corp/recall`) and asserts `vc.all_vectors()` shows it on every
    recorded row. Covers the full `Writer::process_entry` →
    `fan_out_vectors` → `Vector.repo` threading in one hop.

- `compose-smoke/src/main.rs`:
  - Added a one-line breadcrumb above the existing
    "deliberately do NOT pass a repo-equality filter" rationale noting
    that M5-3a landed and steps 8-9 (real query-service) are now
    unblocked. Step 7 itself still filters on `source_type` only by
    design — the comment preserves the existing rationale and clarifies
    the new state.

## 2026-04-19T14:14:00Z

`cargo fmt --all` reformatted one line in `writer.rs` (`Writer::process_entry`
call). `cargo clippy --workspace --all-targets -- -D warnings`: clean.
`cargo test --workspace`: 394 passing (392 baseline + 2 new). No ignored
regressions, no new flakes.

Diff stat: `consumer/src/vector_client.rs | 24 +`, `consumer/src/writer.rs
| 99 ++` (most of that is the 2 new tests + expanded assertions on
existing ones), `compose-smoke/src/main.rs | 3 +`. Tight wedge, in line
with the task-brief "small wedge" framing.

## 2026-04-19T14:18:00Z

Dogfood — writing this session artifact at
`.agent-sessions/01JSKAW2EFQVRKN6PMQRTB5WG7/` (26-char ULID verified via
`echo -n 01JSKAW2EFQVRKN6PMQRTB5WG7 | wc -c` = 26). Next: commit and run
`link-commits --all-on-branch --append` per the task brief.
