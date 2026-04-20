# Recall — Prototype Plan

A searchable, queryable index of agent coding sessions and GitHub issues,
correlated to git commits, usable as context for future agent runs.
Inspired by xhawk.ai.

**Repo**: `pachyderm` — a new, standalone repo, separate from opendata.
All file paths in this document are relative to the pachyderm repo root.

**Upstream dependencies**: `opendata-ingest` and `opendata-vector` from
[opendata-oss/opendata](https://github.com/opendata-oss/opendata),
consumed as Rust crate dependencies in pachyderm's `Cargo.toml`
(crates.io, or a git dependency during early iteration — not vendored).
Later: `opendata-graph` once opendata-oss/opendata#304 lands.

## 1. Goals

1. Every agent coding session leaves behind structured artifacts (summary, log, prompt)
   that get ingested, embedded, and made searchable.
2. Given `(initial_prompt, candidate_commits)`, an agent can fetch the most relevant
   prior sessions and issues before starting work.
3. The system dogfoods itself: we build Recall *using* Recall-style session
   artifacts from day one, so the first corpus is the build itself.

Non-goals (prototype):
- Cross-repo correlation beyond simple `repo` tagging.
- Redaction of secrets in session logs (flagged as a risk; basic filter only).
- Replacing the system-of-record with the graph DB — that's post-M6.

## 2. High-Level Architecture

```
 ┌──────────────────┐                           ┌──────────────────┐
 │  Coding agent    │                           │ GitHub issues    │
 │ (Claude Code,    │                           │ (webhook/poller) │
 │  Codex, etc.)    │                           └────────┬─────────┘
 └───────┬──────────┘                                    │
         │ writes .agent-sessions/<id>/*.md              │
         ▼                                               │
 ┌──────────────────┐                                    │
 │   git repo       │                                    │
 └───────┬──────────┘                                    │
         │ CI on merge: POST session files               │
         ▼                                               ▼
         ┌───────────────── Ingestion Service ──────────────────┐
         │  HTTP API. Validates, assigns document_id,           │
         │  calls Ingestor::ingest(entries, metadata).          │
         └────────────────────────┬─────────────────────────────┘
                                  │
                                  ▼
              ┌──────────── opendata-ingest ─────────────┐
              │  stateless ingestors → object store      │
              │  → queue manifest                        │
              └────────────────────┬─────────────────────┘
                                   │
                                   ▼
        ┌──────────────── Consumer / Writer ─────────────────┐
        │  Collector::next_batch() loop.                     │
        │  For each batch:                                   │
        │   1. Parse docs                                    │
        │   2. Put raw → S3 (immutable, content-addressed)   │
        │   3. Embed (summary, prompt, chunks of log)        │
        │   4. Upsert to opendata-vector                     │
        │   5. Upsert SoR row (DynamoDB)                     │
        │   6. ack(sequence)                                 │
        └───────┬─────────────┬───────────────────┬──────────┘
                ▼             ▼                   ▼
          ┌──────────┐  ┌──────────────┐   ┌──────────────┐
          │   S3     │  │ opendata-    │   │  DynamoDB    │
          │ raw docs │  │  vector      │   │  (SoR)       │
          └──────────┘  └──────────────┘   └──────────────┘
                             ▲                    ▲
                             │                    │
                     ┌───────┴─── Query Service ──┴───────┐
                     │  POST /v1/context                  │
                     │  (prompt, commit_shas[], repo, k)  │
                     └────────────────┬───────────────────┘
                                      │
                                      ▼
                          ┌──────────────────┐
                          │  Agent builds    │
                          │  richer context  │
                          └──────────────────┘
```

## 3. Components

### 3.1 Session-detail format (repo-side)

Each agent session writes to `.agent-sessions/<session-ulid>/` in the working repo:

| File | Contents |
|---|---|
| `prompt.md` | Initial user prompt + any handoff prompts, one per heading |
| `summary.md` | What was built, key decisions, reasoning. Short (≤300 words). The primary search target. |
| `log.md` | Detailed session log: tool calls, file edits, observations, blockers. Can be long. |
| `metadata.json` | Structured fields (see below) |

`metadata.json` schema (JSON Schema in `schemas/session.v1.json`):

```json
{
  "session_id": "01J5T4R3KXBMZ7QV9N2WG8YDHP",
  "schema_version": 1,
  "agent": "claude-code",
  "model": "claude-opus-4-7",
  "started_at": "2026-04-18T14:03:00Z",
  "finished_at": "2026-04-18T15:22:00Z",
  "commit_shas": ["de7dbd9...", "5224d5d..."],
  "parent_session_id": null,
  "repo": "opendata-oss/opendata",
  "branch": "main",
  "tags": ["timeseries", "promql"],
  "ingested": false
}
```

Rules:
- Written *during* the session (log is appended incrementally).
- `commit_shas` is populated by a `recall` CLI subcommand at commit/PR time (see 3.7).
- `ingested` is flipped to `true` by the CI ingestion step.
- A session may cover multiple commits; a commit may reference multiple sessions
  (e.g., re-rolling a PR). The SoR models this as many-to-many.

### 3.2 Build-time ingestion hook

GitHub Action on merge to `main`:

1. `git diff --name-only HEAD~1 HEAD` — find new/modified `.agent-sessions/**`.
2. For each session directory with `ingested: false`, POST the tarball to the
   Ingestion Service (auth via a repo-scoped token).
3. On 200 OK, rewrite `metadata.json` with `ingested: true` and open a small PR
   to commit the flag flip. (Or: update a side-channel file; TBD which is less noisy.)

Nightly cleanup job (separate GitHub Action):
- Finds `.agent-sessions/**` with `ingested: true` older than 14 days, opens a PR
  deleting them. The raw content already lives in S3; git only needs recent ones
  for discoverability while a branch is active.

### 3.3 GitHub issue ingestion

- GitHub App or simple cron poller calling `gh api /repos/{owner}/{repo}/issues`
  with `since` watermark. Normalizes each issue (+ comments) into a canonical
  JSON doc and POSTs to the Ingestion Service.
- Dedupe key: `(repo, issue_number, updated_at)`.

### 3.4 Ingestion Service (new, HTTP)

| Endpoint | Body | Notes |
|---|---|---|
| `POST /v1/sessions` | tarball of a session directory | returns `document_id` |
| `POST /v1/issues` | normalized issue JSON | returns `document_id` |
| `POST /v1/commits` | commit metadata (phase-2) | for graph correlation |

Behavior: validate → assign `document_id` (ULID) → call
`Ingestor::ingest(entries: Vec<Bytes>, metadata: Bytes)` from `opendata-ingest`.

- `entries`: one `Bytes` per logical document. For a session, we split into
  three entries (prompt, summary, log) so the consumer can index them
  separately. The log entry is marked chunk-eligible in its envelope.
- `metadata`: protobuf-encoded `{type, repo, source_id, document_id, ingestion_time_ms}`
  — applied to the whole `ingest()` call via the stateless-ingest Metadata item.

Auth: shared secret for prototype; JWT or GH-App-token later.

### 3.5 Consumer / Writer (new)

Long-running service using `opendata-ingest`'s `Collector`. Main loop:

```
loop {
    let batch = collector.next_batch().await?;   // Option<CollectedBatch>
    for (i, entry) in batch.entries.iter().enumerate() {
        let meta = resolve_metadata(&batch.metadata, i);
        let doc = decode_document(entry, &meta);

        // 1. Raw → S3
        let s3_key = format!("{}/{}/{}/{}.json",
            doc.type_, doc.repo, doc.source_id, doc.document_id);
        s3.put_object(s3_key, &doc.raw).await?;

        // 2. Embed
        let chunks = chunker.chunk(&doc);
        let embeddings = embedder.embed_batch(&chunks).await?;

        // 3. Upsert to opendata-vector
        vector_client.upsert(embeddings.into_iter().map(|(chunk, vec)| Vector {
            id: format!("{}:{}", doc.document_id, chunk.index),
            attributes: attrs_from(&doc, &chunk, vec),
        })).await?;

        // 4. Upsert SoR row
        ddb.put_item(row_from(&doc, &chunks)).await?;
    }
    collector.ack(batch.sequence).await?;
}
```

**Embedding abstraction**: trait `Embedder { async fn embed_batch(&self, chunks: &[Chunk]) -> Result<Vec<(Chunk, Vec<f32>)>>; }` with initial impls:
- `VoyageEmbedder` (voyage-3-large, 1024 dim; good for code/text)
- `ClaudeEmbedder` (when available)
- `MockEmbedder` for tests (deterministic hash-based)

**Chunking**:
- `summary.md`, `prompt.md`, issue body → single chunk each (these are already short).
- `log.md` → token-aware splitter, ~1000 tokens/chunk, overlap 100. Each chunk
  inherits session metadata + `chunk_index`.

**Vector-DB attributes** (for filtering at query time):
- `source_type`: `"session_summary" | "session_prompt" | "session_log_chunk" | "issue"`
- `repo`: string
- `source_id`: string (session_id or issue_number-as-string)
- `commit_shas`: (one vector per commit; see 3.8 for denormalization)
- `timestamp`: int64 ms

**System of Record (DynamoDB)**:

- Table `recall_sessions`: PK `session_id`.
  Attributes: `repo`, `commit_shas[]`, `s3_prefix`, `vector_ids[]`,
  `started_at`, `finished_at`, `tags[]`, `parent_session_id`.
- GSI `commit_to_sessions`: PK `commit_sha`, SK `started_at` — enables
  fast commit → sessions lookup.
- Table `recall_issues`: PK `repo#issue_number`. Attributes: `state`, `labels`,
  `updated_at`, `s3_key`, `vector_ids[]`.

Start with DynamoDB: cheap, trivially scalable, adequate for the commit-join we
need. Swap to opendata-graph for edge-heavy queries once #304 lands.

**Exactly-once**: SoR write + `ack` must be atomic to match the stateless-ingest
guarantee. Since DynamoDB doesn't support cross-table txns with the ingest manifest,
we write the last-processed sequence into the `recall_sessions` item's
`last_ingest_sequence` attribute within the same batch and use that on restart
to pass `initialize(Some(seq))` — aligning with the RFC's exactly-once recipe.

### 3.6 Query Service (new, HTTP)

Primary endpoint:

```
POST /v1/context
{
  "prompt": "...",
  "commit_shas": ["abc1234", "def5678"],
  "repo": "opendata-oss/opendata",
  "k": 10,
  "include_issues": true
}

→ 200 {
  "results": [
    {
      "source_type": "session_summary",
      "source_id": "01J5T...",
      "score": 0.83,
      "reason": "vector|commit|both",
      "commits": ["abc1234"],
      "summary_excerpt": "…",
      "s3_url": "s3://…",
      "started_at": "…"
    },
    …
  ]
}
```

Behavior (parallel fan-out, merge, rerank):

1. **Semantic branch**: embed `prompt` → `vector_client.search(emb, k=k*3,
   filter=repo==X AND source_type IN (session_summary, session_prompt, issue))`.
2. **Graph branch**: for each `commit_sha`, query `commit_to_sessions` GSI →
   gather session_ids. Pull session rows, score each by how many of the
   requested commits it covers.
3. **Merge**: union by `source_id`. Score = max(semantic_score,
   normalized_commit_score) + 0.1 bonus if both branches contributed.
4. **Truncate to k**. Decorate with excerpts from S3 (pre-fetched summaries
   are small enough to fetch synchronously).

Secondary endpoints:
- `GET /v1/sessions/{id}` → full detail (streams from S3).
- `GET /v1/issues/{repo}/{number}` → issue detail.

### 3.7 Agent integration

#### CLAUDE.md / AGENTS.md additions

A new section, roughly:

> **Session artifacts**. At session start run `recall init`. As you work, the
> `recall log` CLI appends to `.agent-sessions/<id>/log.md` for you (or just
> append directly). Before requesting review/commit, run `recall summarize` to
> populate `summary.md` and `recall link-commits` after committing to stamp
> `commit_shas` into `metadata.json`. Do NOT delete existing session files —
> the nightly cleanup job handles retention.

> **Context fetching**. At the start of a non-trivial task, run
> `recall query "<the prompt>" --commits $(git blame -l relevant-file | …)`
> and read the top results before proceeding. Prefer summaries over logs;
> only fetch a full log when a summary looks highly relevant.

#### `recall` CLI

Thin client, single static binary. Subcommands:
- `recall init` → creates `.agent-sessions/<ulid>/` with a stub `metadata.json`,
  captures env + repo state.
- `recall log -- "message"` or `recall log --file path.md` → appends to `log.md`.
- `recall summarize [--from-log]` → optionally AI-assisted (calls Claude) to
  draft `summary.md` from the log; human/agent must review it.
- `recall link-commits [sha...]` → updates `metadata.json.commit_shas`.
  Default: commits since `recall init`.
- `recall query "<prompt>" [--commits …] [--repo …] [--k 10]` → calls Query
  Service, prints ranked results.
- `recall push` → for local testing only: POSTs the current session directly
  to the Ingestion Service, bypassing CI.

### 3.8 Denormalization note

Sessions reference multiple commits. Two options for the Vector DB:
- (a) One vector per document, attribute `commit_shas: Vec<String>`.
  Problem: opendata-vector's metadata filter uses comparison/in-list predicates
  against scalar attributes; matching against a list requires multi-value index
  support.
- (b) One vector per (document, commit_sha) pair.
  Simpler filters, but N× the vectors for N-commit sessions. Acceptable for
  the prototype given small N (most sessions touch 1–3 commits).

Start with (b). Revisit once vector attribute semantics support list-contains.

## 4. End-to-End Example

1. Agent runs `recall init` → `.agent-sessions/01J…/metadata.json` created.
2. Agent implements a change, committing 2 commits, appending to `log.md`.
3. `recall summarize` drafts `summary.md`; agent edits.
4. `recall link-commits` stamps both SHAs into `metadata.json`.
5. Agent runs `recall push` → POSTs the session directory to the local
   Ingestion Service at `http://localhost:8080/v1/sessions`. (Phase 2
   replaces this with a CI-driven push on merge.)
6. Ingestion Service writes to `opendata-ingest` (MinIO-backed in Phase 1).
7. Consumer picks up the batch, stores raw in the `recall-raw` MinIO
   bucket, embeds with `MockEmbedder` (~14 vectors: 1 summary + 1 prompt +
   5 log chunks with 2-commit fan-out), upserts to the local
   opendata-vector container, writes DDB-Local rows.
8. Later in the same session (or after a `docker compose restart`): the
   agent runs `recall query "<new prompt>" --commits <sha>` → the Query
   Service returns the earlier session as top hit. Agent reads summary +
   log, avoids re-deriving context, proceeds faster.

## 5. Local Infrastructure

Phase 1 (see §6) runs entirely on a local Docker Compose stack. No cloud,
no Pulumi, no GH Actions deploys, no AWS account. The stack runs
identically on a developer's laptop and on CI. Cloud deployment is
deferred wholesale to Phase 2.

### 5.1 Runtime components (Phase 1)

| Component | Runs as | Local storage |
|---|---|---|
| Ingestion Service | Container (built from source) or `cargo run` | — |
| opendata-ingest ingestors | Library inside Ingestion Service | MinIO bucket `recall-ingest` |
| Consumer | Container (built from source) | reads `recall-ingest`, writes MinIO bucket `recall-raw` |
| opendata-vector | Upstream container | its local SlateDB instance |
| DynamoDB | DynamoDB Local container | in-memory (or mounted volume) |
| Query Service | Container (built from source) | — |
| Embedding provider | `MockEmbedder` — deterministic in-process impl (Phase 1 default) | — |

### 5.2 Compose stack

`compose/docker-compose.yml` brings up the full set. A
single `docker compose up -d` gives a Worker everything they need: the
three Recall services + their dependencies. The `recall` CLI targets
`localhost` by default.

### 5.3 CI

`ci.yml` on every PR: `cargo build / test / clippy`, then
`docker compose up -d`, run integration tests, `docker compose down`.
No cloud credentials. No deploy. Green CI is the sole merge bar during
Phase 1.

The Pulumi program and `deploy.yml` workflow do not exist during
Phase 1. See Phase 2 in §6 for the deferred cloud architecture.

## 6. Phased Roadmap

Two separate RLM loops with explicit handoff. Phase 1 produces a working
compose-local system; Phase 2 later lifts it into AWS. No cloud work at
all during Phase 1 — no Pulumi, no GH Actions deploy workflow, no
`infra/` directory, no real-AWS resource wiring. AWS SDK **client**
libraries (`aws-sdk-s3`, `aws-sdk-dynamodb`, `aws-config`) are in scope
when pointed at compose-local MinIO / DynamoDB-Local via endpoint-URL
overrides — the Consumer uses them for `s3.put_object` and
`ddb.put_item` per §3.5 and §5.1. See `CLAUDE.md` for the full fence.

### Phase 1 — Build on Compose (initial loop)

| Milestone | Scope | Rough size |
|---|---|---|
| **M0** | `recall` CLI (init/log/summarize/link-commits). Session schema frozen. All local files, no network. | 1 week |
| **M1** | Compose stack + Ingestion Service + Consumer. `recall push` → MinIO + DynamoDB Local works. No embeddings yet. | 1.5 weeks |
| **M2** | Embedding pipeline behind an `Embedder` trait with `MockEmbedder` as default. opendata-vector upserts. DDB GSI for commit joins. | 1.5 weeks |
| **M3** | Query Service (semantic + commit branches, merge/rerank). `recall query` CLI targeting local compose. | 1 week |
| **M4** | GitHub issue poller — hits real GH API, writes into local compose. | 0.5 week |
| **M5** | Dogfood: Workers start running `recall query` and `recall push` against their own local compose in subsequent sessions. CLAUDE.md picks up the local workflow. | 1 week |

**Phase 1 exit criteria**: an agent can `recall push` + `recall query`
against compose and get useful results back; CI integration tests run
green on every PR; all `.agent-sessions/` artifacts from the Phase 1
build itself are preserved in git (they seed the Phase 2 corpus once
the deployed ingestion path lights up).

### Phase 2 — Cloud Deployment (later, separate loop)

Starts only after Phase 1 ships. Has its own execution prompt
(`EXECUTION-PHASE-2.md`), written at that time. High-level scope and
target architecture below — consider it a sketch, not a spec; it
hardens when Phase 2 starts.

Target runtime mapping:

| Component | Runtime | Storage |
|---|---|---|
| Ingestion Service | Rust container on ECS Fargate | — |
| opendata-ingest ingestors | Library inside Ingestion Service | S3 `recall-ingest/` |
| Consumer | Rust container on ECS Fargate (single task) | S3 `recall-raw/` |
| opendata-vector | Existing container on ECS Fargate | its SlateDB bucket |
| DynamoDB | AWS-managed | `recall_sessions`, `recall_issues` |
| Query Service | Rust container on ECS Fargate | — |
| Embedding provider | Voyage HTTP (wired via Secrets Manager) | — |

One AWS account (`recall-dev`), one region (`us-east-1`), one env.

Milestones:

| Milestone | Scope | Rough size |
|---|---|---|
| **D0** | Pulumi TypeScript program for `recall-dev` (VPC, ALB, Fargate, S3, DDB, ECR, Secrets Manager, IAM, CloudWatch). Pulumi Cloud backend, single stack `dev`. | 1 week |
| **D1** | `ci.yml` gains `pulumi preview`. New `deploy.yml` on-merge workflow (OIDC auth, `pulumi up --yes`, Fargate roll, smoke tests). First `pulumi up` provisions the env. | 0.5 week |
| **D2** | Real embedding provider (Voyage) wired via Secrets Manager; deployed env flips from `MockEmbedder` to real. | 0.5 week |
| **D3** | CI-driven session ingestion on merge: GH Action POSTs session tarballs from the merge diff to the deployed Ingestion Service, replacing `recall push` for the shared corpus. Nightly cleanup action. | 0.5 week |
| **D4** | `CLAUDE.md` updated to point agents at the deployed Query Service URL. Done when agents build against the hosted env by default, with `recall push` to local compose as a fallback. | 0.5 week |

**Rollback authority (Phase 2 only)**: Orchestrator may trigger, without
human approval, a revert PR → `workflow_dispatch` on an older SHA →
`pulumi stack history` import. Each rollback logs a `state/decisions.md`
entry. Mechanics live in the Phase 2 execution prompt.

### Backlog (either phase)

- **M6** — swap DDB → opendata-graph for relationship queries once
  opendata-oss/opendata#304 is usable. Gated on upstream.

## 7. Risks & Open Questions

1. **Secret leakage in logs.** Agents routinely paste env vars / tokens into
   tool output. Prototype plan: strict allow-list regex redaction in the
   `recall log` CLI; server-side secondary scan before embedding. Long-term:
   separate sensitive content into a gated tier.
2. **Embedding cost.** Log chunks dominate. Mitigation: only embed
   summary/prompt/issue by default; log chunks behind a feature flag until we
   see whether query quality needs them.
3. **Commit-denormalization fan-out.** Addressed in §3.8 but revisit.
4. **Schema evolution.** `schema_version` on everything; consumer must handle
   mixed versions during rollouts.
5. **Multi-repo.** Prototype assumes one repo per deployment; table PKs
   support multi-repo but cross-repo semantic search is out of scope.
6. **Graph DB swap-in.** PR #304 may change the relationship model; Consumer's
   SoR writes are behind a trait to make this swappable.
7. **Offline agents.** Agents without network at query time can't build
   context. Long-term: a local snapshot of the SoR + recent vectors.

## 8. File layout (proposed)

```
pachyderm/                      (new repo; this is the repo root)
  PLAN.md                       ← this file
  EXECUTION.md                  ← Phase 1 multi-agent execution prompt
  CLAUDE.md                     ← pachyderm conventions (mirrors opendata's Rust style)
  Cargo.toml                    ← workspace manifest; pins opendata-ingest + opendata-vector
  schemas/
    session.v1.json
    issue.v1.json
  cli/                          ← `recall` CLI (Rust)
  ingestion-service/            ← axum HTTP service
  consumer/                     ← Collector-driven writer (Embedder trait + impls inside)
  query-service/                ← axum HTTP service
  compose/                      ← docker-compose.yml + fixtures for local + CI
  state/                        ← shared loop state (roadmap, review-queue, …)
  .github/workflows/
    ci.yml                      ← per-PR: cargo + compose integration tests

  # Phase 2 only — not created during the Phase 1 loop:
  infra/                        ← Pulumi TypeScript program for AWS dev env
  EXECUTION-PHASE-2.md          ← Phase 2 execution prompt
  .github/workflows/deploy.yml  ← on-merge: pulumi up + Fargate roll
```
