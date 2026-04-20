# Log

## 2026-04-20T07:25:00Z

Tick open. Read `EXECUTION.md` §5, `state/decisions.md`,
`state/blocked.md` (empty open), `state/review-queue.md` (three
entries). Main tip `d51b4c1`. Inspect per branch via
`git log --oneline main..<branch>` + `git show --stat <tip>`; diff
reviewed end-to-end.

## 2026-04-20T07:27:00Z

Set up detached worktrees `/tmp/review-m16 → b178ec1`,
`/tmp/review-m42b → 06c6f12`, `/tmp/review-m23 → ba7247c`. Ran
`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets
-- -D warnings`, `cargo test --workspace` in each. All three branches
green on fmt + clippy + tests. Counts match worker claims: M1-6 209,
M4-2b 200, M2-3 215.

## 2026-04-20T07:32:00Z

M1-6 — auth-secret redaction: `--auth-secret` uses clap `env =
RECALL_INGESTION_AUTH_SECRET` + `hide_env_values = true` + `hide =
true`. `--help` does not list the flag at all; even if a malformed
env value causes clap to emit the var name, no value is echoed.
`PushArgs` derives `Debug` but no call site prints it via `{:?}` —
latent footgun, not an exploit vector today. Verdict: safe.

## 2026-04-20T07:35:00Z

M4-2b — unknown-field drop: `IssueIngestRequest` derives `Serialize`,
handler re-serializes via `serde_json::to_vec(&req)` before passing
bytes to the ingestor. Test
`should_store_normalized_issue_json_in_ingestor_call` injects
`unknown_extra_field` into the payload and asserts
`stored.get("unknown_extra_field").is_none()` after round-trip.
`issues_stub` removed; only doc-comment references remain in
`routes.rs` (explaining what was deleted). M4-2a 501 tests renamed to
202 and assertions updated. `IssueIngestMetadata` prost message
parallel to `SessionIngestMetadata` (tags 1..5 match by convention);
the `type` discriminant is struct-level-fixed to `"issue"`,
un-setable by callers — confused-deputy-safe. Verdict: clean.

## 2026-04-20T07:38:00Z

M2-3 — upstream HTTP contract confidence: worker grounded the
ProtoJSON contract on upstream's `vector/src/server/{request,
response}.rs`. `JsonWriteRequest` is documented as serde
`rename_all = "camelCase"` (test
`should_wrap_upsert_vectors_under_camel_case_key` locks this in).
`application/protobuf+json` picked because upstream's body sniffer
(`is_binary_protobuf` in `response.rs`) defaults to binary protobuf
for `application/json`. Attribute keys are map-typed (free-form),
so `source_type`/`document_id`/`commit_sha` per PLAN §3.5 should
pass through. Reasonable — not hand-wave. One risk: no live server
smoke in this PR (covered by M2-5/M2-6 or M1-7 compose roundtrip),
so an upstream API drift wouldn't be caught until then. Acceptable
as M2-3 scope; tests are the authoritative contract until smoke.

M2-3 — chunk_source default: runner defaults to
`ChunkSource::SessionLogChunk` (TokenWindow strategy) for every
entry. Short bodies collapse to one chunk so SingleChunk shape is
preserved functionally; but the emitted `source_type` attribute
would be `"session_log_chunk"` for all entries rather than
discriminated summary/prompt/issue. Worker flagged the follow-up
explicitly ("Once M1-3b lands per-entry IngestMetadata, the runner
will derive this from the wire payload"). Acceptable as temporary
default — the vector is still addressable by `document_id`, and the
per-entry metadata plumb is a named follow-up on the same crate.

## 2026-04-20T07:42:00Z

Fan-out: `fan_out_vectors` implements PLAN §3.8 option (b) — N chunks
× M commits, chunk-major ordering; empty `commit_shas` path emits
`{doc_id}:{chunk_idx}` with `commit_sha: None`. Test
`should_emit_vector_per_commit_when_multiple_commits` + others cover
the matrix. Pipeline order S3 → embed → vector → DDB, any failure
withholds the ack — leaky-orphan tradeoff carries from M1-5 and is
the same one M2-5 addresses.

## 2026-04-20T07:45:00Z

Cross-branch: root `Cargo.toml` — M1-6 adds `tar`, `flate2`,
`wiremock` to `[workspace.dependencies]`. M4-2b and M2-3 do NOT
touch root `Cargo.toml`. No field overlap, no merge conflict on
`Cargo.toml` across the three. M2-3 only extends `consumer/Cargo.toml`
with `reqwest`, `recall-chunk`, `recall-embed`, `recall-common`
(all via path / workspace). Safe merge order already noted by
Orchestrator: M1-6 → M4-2b → M2-3. `Cargo.lock` will churn from the
workspace-dep promotion only.

## 2026-04-20T07:48:00Z

Session artifacts sanity: all three dirs name a 26-char ULID with
no I/L/O/U. `.agent-sessions/01JSG6W1CMP5RKNPMQRXY6VF0B/`
(M1-6), `.agent-sessions/01JSG7W2DMB6SKNPMQRXY7WGF1/` (M4-2b),
`.agent-sessions/01JSG8W3EMV7TKNPMQRXY8XHG2/` (M2-3). All four files
present in each (metadata, prompt, log, summary). `metadata.ingested`
stays false in all three (expected — that's M2-5's flip).

## 2026-04-20T07:50:00Z

Verdicts: approve all three. Record a decisions.md entry for the
"roll a thin HTTP client when upstream's Rust lib pulls too much"
pattern — it's a reusable rule as more upstreams land. Write review-
queue.md with per-branch Approved entries + a cross-branch merge
order note. Clean up `/tmp/review-*` worktrees; main left clean.
