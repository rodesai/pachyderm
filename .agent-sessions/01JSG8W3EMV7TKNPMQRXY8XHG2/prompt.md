# Prompt

## Initial — Worker-3, task M2-3

Extend the Consumer's Writer to add chunking + embedding + opendata-vector
upsert between the existing S3 put_object and DynamoDB put_item steps
(PLAN.md §3.5 steps 2 + 3, plus §3.8 option b for commit fan-out).

Branch: `recall/consumer-embed-vector` from `main@c47a93c`.

Key constraints:
- Do NOT touch `cli/`, `ingestion-service/`, `query-service/`,
  `issue-poller/`, `schemas/`, `compose/`, `.github/`, `state/`.
- Do NOT run `cargo update`.
- Do NOT push or open a PR.
- Tests are given/when/then + `should_*` naming.
- `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings &&
  cargo test --workspace` must stay green.

Deliverables recap:
1. Investigate upstream `opendata-vector` API shape; stop+blocker if
   surprising, otherwise roll a thin reqwest client.
2. Extend `Writer` with `embedder`, `vector_client`, `chunker` fields and
   the new pipeline order: S3 → embed → vector → DDB.
3. Create `consumer/src/vector_client.rs` with trait + real HTTP impl +
   mock.
4. Wire `MockEmbedder::default_1024()` + default chunker + real HTTP
   vector client in `consumer/src/main.rs`.
5. Seven new `should_*` tests plus keep all existing consumer tests green.
6. Dogfood via this session artifact.
