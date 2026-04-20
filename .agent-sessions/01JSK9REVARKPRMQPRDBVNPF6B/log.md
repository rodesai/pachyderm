# Reviewer tick 019 — log

- Read EXECUTION.md §5-§7, state/decisions.md, state/review-queue.md.
- `main` tip: `1fe9d38 recall: mark wave-21 [R], queue M5-2 + M5-3, add M5-3a follow-up`.
- M5-2 (`recall/claude-md-query-kickoff` @ `61f776f`): 3 commits (1 code — CLAUDE.md
  doc-only — plus 2 metadata-stamp commits). Diff touches CLAUDE.md + the
  `01JSK8W1DCMXY5PMQRYZ2VF0BK` session dir. No `.rs`/`.toml`/`.lock` changes.
  ULID: 26 chars, no I/L/O/U, valid.
- M5-3 (`recall/compose-smoke-e2e` @ `1efa1ec`): 2 commits (1 code + 1 metadata).
  Diff touches `compose-smoke/src/main.rs` (+~800 LOC), `.github/workflows/ci.yml`
  (background query-service, vector_preflight, teardown), `compose/smoke.sh`,
  `compose-smoke/Cargo.toml` (+serde), `.agent-sessions/01JSK8W2ESMY6NPMQRT7VF1BCK/`.
  ULID: 26 chars, valid.

## Branch inspection

### M5-2
- CLAUDE.md diff: replaces `Context fetching — To land in M5-2…` placeholder
  with a 30-line dogfood subsection. Structure matches the rest of the file
  (bold-led paragraphs, terse bullet list, concrete invocation).
- All documented flags spot-checked against `cli/src/commands/query.rs`:
  - `--k 10` + `parse_k` clamp to `1..=100` — yes (line 62/92/339).
  - `--include-issues` default_value_t=false — yes (line 97).
  - `--repo owner/name` derives from `git remote get-url origin` when
    omitted — yes (`resolve_repo` at 308, `git::origin_repo_slug`).
  - `$RECALL_QUERY_REPO` env var — yes (`ENV_REPO` at line 57).
  - `--endpoint` > `$RECALL_QUERY_URL` > `http://localhost:8081` — yes
    (`resolve_endpoint` at 284, default at 42).
  - `$RECALL_QUERY_AUTH_SECRET` with `--auth-secret` hidden — yes
    (`hide=true` + `hide_env_values=true` at 111-115).
  - `--json` — yes (line 124).
  - `GET /v1/sessions/{id}` endpoint — real (sessions_endpoint.rs).
- Identifiers like `cli/src/commands/query.rs`, `--k 10`, `$RECALL_QUERY_*`,
  `/proc/<pid>/cmdline` all backticked — lint-friendly.
- No speculative flags or future-looking claims.
- Zero code/Cargo changes means fmt / clippy / test are trivially equivalent
  to main; ran them anyway for belt-and-braces.

### M5-3
- `compose-smoke/src/main.rs` extended with 3 new steps (7/8/9). Assertions:
  - Step 7: polls `POST /api/v1/vector/search` with `source_type` filter only
    (drops `repo` leg on purpose — decoupled from M5-3a). `count_hits_for_document`
    filters by `attributes.document_id` client-side.
  - Step 8: subprocess `recall query <prompt> --json`. Parses JSON (whole-blob
    first, then first-`{` to last-`}` fallback for cargo chatter). Asserts
    `find_matching_result` returns a hit (`source_id == session_id` OR
    `== document_id`), `assert_query_result_plausible` enforces
    `score ∈ (0, 1.1]` and non-empty `summary_excerpt`.
  - Step 9: same + `--commits <FAKE_COMMIT_SHA>`. Asserts `reason ∈ {commit, both}`.
  - Score range `(0, 1.1]` is correct per PLAN §3.6 / merge.rs (1.0 ceiling
    +0.1 both-bonus).
- `FAKE_COMMIT_SHA` = 40-char lowercase hex matches schema `^[0-9a-f]{7,40}$`.
- CI `vector_preflight` probes `docker manifest inspect` and exports
  `skip=true|false` via `GITHUB_OUTPUT`. Downstream run step consumes via env.
  Two mirror steps for the tolerated-vs-required dichotomy.
- Teardown loop extended with `.smoke-logs/query-service.pid`. SIGTERM → SIGKILL.
- `compose/smoke.sh` mirrors CI verbatim (new env exports, build list, launch,
  cleanup trap extended with `QUERY_PID`).
- 16 unit tests in `compose-smoke/src/main.rs`; +10 from M1-7's 6. The 5 task-
  required tests all present: `should_wait_for_vector_upsert_within_timeout`,
  `_parse_recall_query_json_response`, `_extract_matching_result_by_source_id`,
  `_reject_response_with_zero_results`, `_accept_score_in_bounded_range`. Given/
  when/then comments, `should_xyz` naming.
- M5-3a latent bug (Consumer doesn't stamp `repo`): confirmed at
  `consumer/src/vector_client.rs::vector_to_wire` (attrs = source_type +
  document_id + optional commit_sha — NO repo). `query-service/src/vector_search.rs::build_filter_json`
  emits `and[eq(repo, slug), in(source_type, [...])]`. Tight-scope M5-3 is
  defensible: fix requires `Vector` struct + fan_out_vectors signature +
  vector_to_wire + trait-boundary plumbing. That's a focused follow-up PR.

## Gates

- M5-2 `cargo fmt --all --check`: clean.
- M5-2 `cargo clippy --workspace --all-targets -- -D warnings`: clean (cold cache,
  2m 03s).
- M5-2 `cargo test --workspace`: running… (will fill in)
- M5-3 `cargo fmt --all --check`: clean.
- M5-3 `cargo clippy --workspace --all-targets -- -D warnings`: running… (will fill in)
- M5-3 `cargo test --workspace`: pending.

## PLAN §6 exit-criteria mapping

- "an agent can `recall push` + `recall query` against compose and get useful
  results back" — step 4 (push) + step 8 (query semantic branch) + step 9
  (query commit branch) together exactly implement the exit gate. Non-empty
  `summary_excerpt` + bounded score + matching `source_id` = "useful results
  back". Modulo opendata-vector availability (still unpublished upstream) and
  M5-3a (repo stamp), the harness is correct.
- "CI integration tests run green on every PR" — compose-smoke runs in CI with
  `vector_preflight` degrading gracefully when opendata-vector is missing.

## M5-3a scoping decision

Agree with worker-2's scope-keeping it out of M5-3. Three reasons:
1. The M5-3 brief is "wire the smoke"; fixing an unrelated consumer-path bug
   dragged in would violate the one-concern-per-PR rule.
2. The fix is mechanical (one field + three callsite threadings + one wire
   serializer line) — doesn't benefit from being bundled with smoke wiring.
3. Under today's state (opendata-vector image unpublished), M5-3 with
   `skip_vector_assertions=true` still enforces the S3+DDB half of the round-
   trip; M5-3a's fix is dormant until the image ships, so the merge order
   (M5-3 then M5-3a then image-ships) is the shortest critical path.

## Phase-2-handoff-author awareness

For the Orchestrator tick that opens the Phase 2 handoff PR: the Phase 1 exit
gate only activates end-to-end when **both** (a) M5-3a merges and (b) upstream
publishes `ghcr.io/opendata-oss/opendata-vector:latest`. (a) is a pure code fix
we own; (b) is an upstream-cadence concern. The handoff PR should not claim
"the full gate is green" on CI unless both have landed — if opendata-vector is
still missing, the changelog line should say so explicitly and flag that Phase
2 inherits the "unpublished-upstream" condition. Also: `decisions.md` entry
"2026-04-20: Roll a thin HTTP client when upstream's Rust lib is too heavy"
tells Phase 2 to re-use the same `VectorClient` trait seam if upstream ever
breaks wire contract mid-deploy.
