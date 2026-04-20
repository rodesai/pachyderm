# Architectural decisions

Append-only log. Newest at the bottom. Each entry:

```
## YYYY-MM-DD: <title>
**Context:** …
**Decision:** …
**Consequences:** …
```

## 2026-04-19: Split M0 into workspace bootstrap + schema before CLI subcommands
**Context:** The EXECUTION.md §6 bootstrap roadmap lists five M0 tasks
(schema+validator, init, log, summarize, link-commits) but no explicit
"create the Cargo workspace and `CLAUDE.md`" task. All five downstream
tasks need both to exist, so without a dedicated prereq the first
worker to pick up any M0 task ends up doing the bootstrap work as a
side effect — which makes the PR sprawl and contradicts the
one-concern-per-PR rule (EXECUTION.md §0).
**Decision:** Insert **M0-0** (Cargo workspace manifest + `CLAUDE.md`
conventions mirroring opendata's Rust style, per `PLAN.md` §8 and §3.7)
as an explicit task; also split the original M0-1 into M0-1 (pure JSON
schema + fixtures, no Rust code — parallelizable) and M0-2 (validator
crate + ULID helper, depends on M0-0 + M0-1). Renumber the remaining
init/log/summarize/link-commits tasks as M0-3 … M0-6.
**Consequences:** Three first-wave tasks (M0-0, M0-1, M1-1) are all
Rust-independent or workspace-defining, so workers 1/2/3 can run
concurrently on PR #1 without stepping on each other. Slightly
diverges from the verbatim M0 list in EXECUTION.md §6 — the prompt
explicitly allows the Orchestrator to refine on first tick, so this is
within scope.

## 2026-04-19: Phase 1 is compose-only, no cloud anywhere
**Context:** EXECUTION.md §0 and §4.5, and `PLAN.md` §5 and §6 both
stress that Phase 1 produces a working local compose stack and
**nothing** AWS-shaped. Worker drift toward "while I'm here I'll add a
Pulumi file" is a predictable failure mode.
**Decision:** Workers are instructed (via their task prompts and via
this entry) that any PR adding `infra/`, `deploy.yml`, Pulumi code, or
AWS SDK deps must be rejected by the Reviewer and the task flagged in
`blocked.md` for Orchestrator rescoping. Phase 2 is a separate loop
with `EXECUTION-PHASE-2.md`; it is out of scope here.
**Consequences:** Enforced at review time, not just at plan time. If a
task description ever seems to require cloud work, that's a bug in
this roadmap and belongs in `blocked.md`.

## 2026-04-19: Session ULIDs are Orchestrator-supplied; Reviewer approves-with-note on typos, Orchestrator fixes pre-merge
**Context:** On tick-002, the Orchestrator's wave-2 briefs to workers 2
and 3 contained malformed 27-character session_ids
(`01JS6H6WRKR2D3PNQRJMYZ4F0G1`, `01JS6H7WRKR3E4QPRSKNZA5G1H2`). A valid
Crockford Base32 ULID is exactly 26 characters (see
`schemas/session.v1.json $defs.ulid.pattern`). Worker-1 independently
self-corrected its brief; workers 2 and 3 followed the literal brief
and landed directories + `metadata.json` files that fail
`validate_session_metadata_bytes`. The M0-2 validator flags both:
`"…27-char-id…" does not match "^[0-9A-HJKMNP-TV-Z]{26}$" at /session_id`.
**Decision:** Session ULIDs for worker sessions are the Orchestrator's
responsibility to supply **correctly** (i.e. exactly 26 Crockford chars,
I/L/O/U excluded). When the Orchestrator does supply a malformed ULID
and the worker honored it in good faith, the Reviewer's default is
**approve-with-note**, not request-changes: the round-trip latency of
returning the branch to the worker (full tick cost) outweighs the
cleanliness of a one-line diff the Orchestrator can apply during merge
(directory rename + `session_id` field edit). Rationale: the root cause
is upstream of the worker, the fix is mechanical, and keeping the loop
moving matters in a compose-only Phase 1. The Reviewer documents the
specific rename in the `review-queue.md` approval note so the
next-tick Orchestrator has a turnkey cleanup plan.
**Consequences:** (1) Orchestrators must sanity-check ULID length
(26) before embedding in task briefs; a `wc -c` on the generated value
suffices. (2) Reviewer approvals that depend on a pre-merge rename are
explicitly tagged "APPROVED-WITH-NOTE" and the note travels with the
entry. (3) If a future tick surfaces the same class of typo after this
decision lands, the Reviewer may escalate to request-changes for the
repeated failure (since the process cost of the typo is now borne by
the Orchestrator's process, not just one-off goodwill). (4) The
`should_validate_own_session_metadata` test pattern that worker-1
introduced in M0-2 is a useful regression guard and should be mirrored
by future workers once the CLI lands an ergonomic way to do so.

## 2026-04-19: Shared types straddling crate boundaries live in `recall-common` with snake_case serde
**Context:** Wave-3 surfaced a concrete instance of the "where does
this type go?" question: M2-1 defined `Chunk` / `ChunkSource` locally
inside `recall-embed::chunk` with kebab-case serde tags, while M2-2
placed the same types in `recall-common` with snake_case tags. Both
workers were acting in good faith — the brief for M2-2 explicitly
promoted the types into `recall-common`, and worker-2 had no
authoritative location to reach for when M2-1 was in flight. PLAN.md
§3.5 names the vector-DB `source_type` values as
`session_summary` / `session_prompt` / `session_log_chunk` / `issue`
(snake_case), which disambiguates the casing.
**Decision:** Any type whose logical owner would be more than one
crate (e.g., the chunker produces it, the embedder and vector writer
both consume it) defaults to `recall-common`. Serde casing is
snake_case unless a specific external contract says otherwise (the
`source_type` values in PLAN.md §3.5 being the current example). New
crates that need such types add `recall-common = { path = "../recall-common" }`
to their `[dependencies]` and re-export from their lib root rather
than redefining.
**Consequences:** (1) Future Orchestrator briefs route shared types to
`recall-common` by default, eliminating the ambiguity worker-2 hit.
(2) When two concurrent workers still land divergent local copies of a
shared type, Reviewer treats the crate without the `recall-common`
location as approve-with-note and specifies the mechanical
rebase-to-common in the approval note — round-tripping the worker is
not proportionate given this decision now exists as priors. (3)
`recall-common` may grow as more shared types land; that is expected
and does not itself warrant a new decision entry.

## 2026-04-19: opendata-ingest consumed as a git dep against main
**Context:** M1-3 (and by transitive dependency 15 downstream tasks
spanning M1-3..M1-7, M2-3..M2-5, M3-2..M3-5, M4-2b, M4-3, M5-2, M5-3)
blocked on whether the upstream `opendata-ingest` crate was published on
crates.io. Sandbox could not verify; blocker sat in `state/blocked.md`
for ~5 ticks. Human answered: use a git dep against the latest `main`
of `opendata-oss/opendata`.
**Decision:** Add `opendata-ingest = { git =
"https://github.com/opendata-oss/opendata.git", branch = "main" }` to
root `[workspace.dependencies]`. Downstream crates reference via
`opendata-ingest = { workspace = true }`. Do NOT vendor. Do NOT pin to
a specific commit SHA — `branch = "main"` tracks upstream so the loop
benefits from upstream fixes. Cargo.lock still pins the exact commit
until the next `cargo update`.
**Consequences:** (1) `cargo update` becomes a meaningful action —
workers must NOT run it unsolicited; Orchestrator decides when to
refresh. (2) `cargo build` needs network access to github.com on the
first build after `cargo clean`; CI's `rust` job must tolerate this.
(3) If upstream `opendata-oss/opendata` ever renames or moves the
`opendata-ingest` crate, workers flag in `blocked.md` rather than
guessing. (4) Phase 2 may switch to a pinned crates.io version once
upstream publishes; that migration is cheap (one line in `Cargo.toml`)
but belongs in Phase 2's loop.

## 2026-04-20: Scope fence distinguishes AWS cloud wiring from compose-local SDK clients
**Context:** M1-5 (`recall/consumer-s3-ddb`, worker-3) added `aws-sdk-s3`,
`aws-sdk-dynamodb`, and `aws-config` to `[workspace.dependencies]` to
talk to the compose stack's MinIO + DynamoDB-Local via endpoint-URL
overrides — the literal path PLAN.md §3.5 prescribes (`s3.put_object` +
`ddb.put_item`) and §5.1 names (MinIO bucket `recall-raw` +
DynamoDB-Local container). But CLAUDE.md §"Phase 1 scope fence" and
PLAN.md §6 both contain blanket wording that reads `Do NOT add … AWS
SDK / aws-sdk-* dependencies`. A straight literal read of the fence
would reject M1-5. A reading of the **intent** (no AWS cloud wiring —
real accounts, IAM, real S3, Fargate, RDS, etc.) does not. M1-5 passed
review on the intent reading.
**Decision:** The Phase-1 scope fence bans **AWS cloud wiring**, not
**AWS SDK client libraries**. Specifically, in scope for Phase 1:
`aws-sdk-s3`, `aws-sdk-dynamodb`, `aws-config` (and analogous Azure /
GCP SDK libs if we ever need them), constructed with endpoint-URL
overrides pointing at compose-local services (MinIO, DynamoDB-Local).
Out of scope for Phase 1: real AWS accounts, IAM policies, production
S3 buckets, production DynamoDB tables, ECR, Fargate, RDS, and any
Pulumi / CloudFormation / Terraform program that provisions those.
The CLAUDE.md fence and PLAN.md §6 both need a one-line rewrite to
reflect this (tracked as an Orchestrator follow-up in
`state/review-queue.md` under the M1-5 approval).
**Consequences:** (1) Future Reviewers use the intent reading when the
literal wording and PLAN.md §3.5 disagree, and update this entry if
the `aws-sdk-*` set ever needs to exclude a specific crate. (2) The
Orchestrator's first next-tick action after merging M1-5 is the
one-line CLAUDE.md + PLAN.md §6 rewrite; once that lands, future
workers read a consistent fence and this decision becomes the
confirmed-by-convention baseline. (3) Phase-2 scope stays untouched —
Phase 2's roadmap (D0–D4) is still the place that provisions real
AWS resources and is covered by `EXECUTION-PHASE-2.md` when written.

## 2026-04-20: Roll a thin HTTP client when upstream's Rust lib is too heavy
**Context:** M2-3 (`recall/consumer-embed-vector`, worker-3) needed a
vector-DB client. Upstream `opendata-vector` publishes an axum server
with a documented JSON wire contract (`JsonWriteRequest` in
`vector/src/server/request.rs`) and, separately, a lib-level
`VectorDb` type — but the lib pulls in SlateDB and the full storage
stack. Pulling `opendata-vector` as a path/git dep into Consumer would
drag SlateDB, a local KV engine, and every one of its transitive deps
into the consumer binary purely to make RPC calls. The worker chose
to roll a thin `reqwest`-based `HttpVectorClient` (≈250 LOC) behind a
`VectorClient` trait seam, matching the upstream HTTP contract exactly
(camelCase `upsertVectors`, `application/protobuf+json` content-type
to satisfy upstream's body sniffer). The same pattern will recur as
we wire the Query Service against `opendata-vector`'s read API, the
consumer against additional upstream services in Phase 2, and any
analogous future upstream.
**Decision:** When an upstream publishes a thick Rust lib AND a
stable HTTP contract, the default is to **roll a thin reqwest client
behind a local trait seam**, not to depend on the upstream lib. Three
preconditions make this right: (1) the upstream's HTTP contract is
documented in its source (typed request/response structs, explicit
content-type rules) rather than being a narrative spec; (2) the lib
is "thick" — pulls additional transitive deps we do not otherwise
need (storage engines, async frameworks other than tokio, full server
stacks); (3) the callsite consumes a narrow slice of the surface (one
or two verbs). When all three hold, a thin client is the right
tradeoff: smaller consumer binary, faster builds, decoupled upgrade
path. Cite upstream's request/response source files in the client
module docs so Reviewers can confirm the wire shape without
spelunking. Tests must lock in: (a) camelCase vs snake_case
serialization, (b) content-type header choices, (c) URL path
construction, (d) empty-batch short-circuit, (e) HTTP-error
propagation. Mock impls alongside real impls so the broader pipeline
stays unit-testable.
**Consequences:** (1) M2-3's `HttpVectorClient` pattern is the
template for future M3 query-vector wiring and any analogous
upstream. (2) If upstream ever breaks its HTTP contract in a patch
release, the blast radius is localized to the thin client + its
tests — caught via the compose-roundtrip smoke (M1-7 / M2-6) rather
than a live prod incident. (3) If upstream later publishes a
dedicated client crate (no SlateDB bleed), we can swap behind the
trait seam in a focused PR; the seam is the migration unit. (4)
Thin-client PRs should not be used to dodge an otherwise-legitimate
path dep — the "thick lib" precondition is load-bearing. If an
upstream publishes a lean lib (e.g. `opendata-ingest` at M1-3),
depend on it; don't roll parallel infrastructure for novelty's sake.

## 2026-04-19: S3 read paths get separate traits when contracts differ
**Context:** Wave-19 landed two query-service PRs in parallel, each with
its own S3-reading trait: M3-4 introduced `S3ExcerptClient`
(`fetch_excerpt` → `Option<String>`, lossy, capped to `EXCERPT_MAX_CHARS`
= 300, JSON-aware: pulls the `summary` field when present), and M3-5
introduced `S3RawClient` (`fetch_raw_document` / `fetch_raw_by_key` →
`Bytes`, verbatim). M3-5's module docs speculated that the Orchestrator
might merge the two into an `S3DocumentClient` at merge time. Reviewing
the contracts side-by-side made clear that collapsing them would force
one callsite to carry the other's concerns: excerpt callers would get
unbounded bytes they must still truncate + UTF-8-decode + JSON-peek, and
raw-doc callers would pay for JSON parsing they don't need.
**Decision:** When two S3 (or other SoR) read paths share only the
underlying store but differ in contract (lossy vs verbatim; bounded vs
streaming; decoded vs raw), keep them as separate traits. Don't collapse
to a single client trait "because it's the same bucket." The store is an
implementation detail; the contract is what callers bind against. In the
query-service today that's `S3ExcerptClient` + `S3RawClient` on
`AppState` as two distinct `Arc<dyn …>` fields. Both may wrap the same
`aws_sdk_s3::Client` instance internally — that's fine; the trait-level
separation is about the caller's contract, not about connection
economy.
**Consequences:** (1) Future Reviewers don't push back on "why two S3
traits" when the contracts genuinely differ — this entry is the prior.
(2) Two `Arc<dyn …>` fields on `AppState` is a small price; 6 fields
post-wave-19-merge is still easily within reason. (3) This decision does
NOT license proliferation: if a new S3 read path has the SAME contract
as an existing one (same return type, same error shape), fold it into
the existing trait. (4) Same principle generalizes to DDB / other SoR
reads where contracts differ; see also the `DdbSessionsClient` extension
choice in M3-5 (kept as one trait because all three methods are the
same `Result<Option<Detail>, DdbError>` read-shape against a single DDB
connection, only the lookup key varies — the opposite end of this
spectrum).

## 2026-04-20: Phase 1 ships; Phase 2 loop starts against EXECUTION-PHASE-2.md
**Context:** Phase 1's compose-only milestones (M0–M5 + follow-ups)
are all `[x]` on `main` @ `c88cb3e`. Workspace: 40 tasks shipped, 394
tests green, clippy + fmt clean end-to-end. `EXECUTION-PHASE-2.md`
drafted by worker-1 (H0) with the D0–D4 roadmap from PLAN.md §6.
Per EXECUTION.md §6–§7, the Phase 1 loop terminates here.
**Decision:** This repo's `/loop` automation switches authorities:
Phase 1's loop (driven by `EXECUTION.md`) stops firing
ScheduleWakeup. A human starts a fresh `/loop` runner with
`EXECUTION-PHASE-2.md` as the prompt target when ready. The Phase-1
`.agent-sessions/` corpus is left untouched on disk — it becomes
Phase 2's first ingest once the deployed ingestion path lights up
(per EXECUTION.md §7 bullet 3).
**Consequences:** (1) No new Phase-1 worker assignments. (2) Bug-fix
PRs against Phase-1 artifacts still land via the Phase 2 loop once
it's live. (3) Two ambiguities worker-1 flagged in H0 should become
`state/decisions.md` entries in Phase 2's first Orchestrator tick
before D1 is assigned: (a) deploy-watching mechanism (gh run list vs
webhook vs poll); (b) `workflow_dispatch`-on-older-SHA semantics
(re-run against historical tree, or current tree with older image).

## 2026-04-20: Orchestrator watches deploys via `gh run list` + `deploys.md`
**Context:** `EXECUTION-PHASE-2.md` §3 step 2 says the Orchestrator
"checks the `deploy.yml` run for that SHA" without pinning a mechanism.
Three candidates: (a) `gh run list`/`gh run view` polled once per
/loop tick, (b) a GitHub webhook writing into a local state file,
(c) a stateful long-running poll loop. H0 flagged this as worth
resolving before D1 (the task that lands `deploy.yml` itself).
**Decision:** **Option (a)**. Each Orchestrator tick runs
`gh run list --workflow=deploy.yml --branch=main --limit=5 --json
databaseId,headSha,status,conclusion,createdAt` and reconciles the
output against `state/deploys.md` (the canonical per-attempt log —
one row per deploy, paired 1:1 with `deploy.yml` runs). The tick is
short-lived; the poll is cheap; no webhook infrastructure to build.
For the specific SHA in the in-flight `deploys.md` row, the
Orchestrator runs `gh run view <databaseId> --log-failed` when
`conclusion != success` to capture the failure tail for the
rollback-justification `decisions.md` entry.
**Consequences:** (1) `gh` CLI must be available wherever the
Orchestrator tick runs — including any self-hosted/container
runners introduced later. (2) Deploy state lives in `deploys.md`
(repo-local, auditable); GitHub is the source of truth and `gh`
is how we reconcile. (3) A `deploy.yml` run that completes between
two Orchestrator ticks is reconciled on the next tick — no lost
deploys, but an up-to-20-minute window before the `deploys.md`
row closes on a successful run. Acceptable for Phase 2; if the
cadence becomes a bottleneck, shorten the /loop interval before
introducing webhooks.

## 2026-04-20: `workflow_dispatch` rollback = image-swap by default; `--full-rollback` for infra regressions
**Context:** The `PLAN.md` §6 rollback authority clause lets the
Orchestrator `workflow_dispatch` on `deploy.yml` targeting an older
SHA. Two plausible semantics: (a) re-run `deploy.yml` against the
historical tree at that SHA (checkout + rebuild + redeploy), or
(b) run `deploy.yml` from `main`'s current tree but with an input
pointing at a previously-built image in ECR so only the Fargate
task-definition image tag flips. H0 flagged this as worth pinning
before D1.
**Decision:** **Option (b) by default, (a) behind `--full-rollback`
input.** `deploy.yml` accepts `rollback_sha` (required) and
`rollback_mode` (optional, `image-swap` | `full`, default
`image-swap`).
- `image-swap` (default): infra stays at current `main`; only the
  Fargate task definitions flip to the ECR image tagged with
  `rollback_sha`. Fast (< 2 min) — appropriate for the common case
  (Rust code regression in the handler / query logic / consumer
  pipeline).
- `full`: git-checkout `rollback_sha`, run `pulumi up --yes` from
  the historical Pulumi program, then swap images. Slow (5–10 min)
  — appropriate when the regression is in the infra (IAM, security
  group, Pulumi resource changes). The Orchestrator escalates to
  `full` if a first-pass `image-swap` rollback's post-rollback
  smoke still fails.
**Consequences:** (1) `deploy.yml` must build + tag ECR images with
the commit SHA on every deploy so the `image-swap` lookup is
well-defined. (2) `rollback_mode=full` has a narrower blast radius
guarantee (the whole historical tree lands) but a longer MTTR.
Orchestrator tick budgets the first rollback attempt with
`image-swap`, the second (if the first's smoke fails) with `full`,
before escalating to human per the two-consecutive-failures clause.
(3) `state/deploys.md` rows for rollback runs include the mode
(`<rollback-sha> ok <smoke-url> (image-swap|full)`) so the
decisions.md cross-link captures which lever pulled. (4) This
decision is provisional for Phase 2 tick-001 — if the first
Orchestrator has context making `full` the better default (e.g.,
infra churn is high in early D-series), they may revise it with a
new `decisions.md` entry. The image-swap default is chosen for
MTTR, not correctness — both options recover state correctly.
