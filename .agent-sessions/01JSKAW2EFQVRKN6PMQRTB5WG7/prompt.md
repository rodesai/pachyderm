# Initial prompt

Worker-2 / task M5-3a — "stamp `repo` on vector upserts".

Consumer's `Vector` struct currently carries `{id, source_type, document_id,
commit_sha, embedding}` but not `repo`. query-service's semantic search
applies `eq(repo == <slug>)` against vector attributes, so semantic queries
match nothing today. Mechanical fix: thread `repo` through.

## Deliverables

1. `consumer/src/vector_client.rs`:
   - Extend `Vector` struct with `pub repo: String`.
   - Update `MockVectorClient`'s stored shape / observability accordingly.
   - Update `vector_to_wire` to include `"repo": self.repo` in the
     attributes map.

2. `consumer/src/writer.rs::fan_out_vectors` (and callsites):
   - Thread `repo` from `SessionMetadata.repo` into each `Vector` emitted.
   - Update `Writer::process_entry` + `MockWriter::process_entry`
     callsites to pass the session's repo.

3. Existing tests: extend assertions on recorded upserts to check `repo`.
   Add 2 new tests:
   - `should_stamp_repo_attribute_on_all_vectors_in_batch` (direct
     `fan_out_vectors` test covering both the commit-fanned and
     no-commits-fallback branches)
   - `should_propagate_repo_through_writer_process_entry` (drives
     `MockWriter::process_entry` end-to-end with a non-default repo slug
     and asserts the `MockVectorClient` recorded it on every row)

4. M5-3 compose-smoke: one-line note that M5-3a landed, cross-referencing
   the source-type-only step 7 design.

5. Do NOT touch query-service/, cli/, ingestion-service/, issue-poller/,
   crates/, schemas/, compose/, .github/, or state/. Do not push or open a
   PR.

Branch: `recall/consumer-vector-repo-attr` off `main` @ `c23c994`.
Baseline: `cargo test --workspace` = 392 passing.
