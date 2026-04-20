# Recall — Phase 2 Multi-Agent Execution Prompt

This prompt drives the **Phase 2** build of the Recall prototype in the
**`pachyderm` repo** — the cloud-deployment loop that follows the
compose-only Phase 1. All file paths below are relative to the
pachyderm repo root. See `PLAN.md` §6 Phase 2 for the roadmap.

Phase 2 **lifts Phase 1's compose stack into AWS**: one account
(`recall-dev`), one region (`us-east-1`), one env. Pulumi TypeScript
provisions everything; GitHub Actions deploys on merge; a real Voyage
embedder replaces `MockEmbedder`; CI-driven ingestion replaces `recall
push` for the shared corpus; `CLAUDE.md` flips agents over to the
hosted Query Service. Compose stays as the local-dev + smoke path.

**Scope fence shift.** The 2026-04-19 "Phase 1 is compose-only, no
cloud anywhere" decision in `state/decisions.md` is the **Phase 1**
fence. Phase 2 explicitly opens AWS-cloud-wiring work: real accounts,
IAM, S3, DDB, ECR, Fargate, Secrets Manager, CloudWatch, Pulumi,
`deploy.yml`, OIDC — all in scope, all target the `recall-dev`
account. If the Phase 1 decision text would block a Phase 2 task on
a literal reading, Phase 2 wins; log the reconciliation as a new
`decisions.md` entry rather than editing the historical one.

One **Orchestrator** agent plans, dispatches, and owns deploy
watching + rollback authority; multiple **Worker** agents implement
slices in parallel; one **Reviewer** agent gates merges and preview
diffs. The loop continues until all Phase 2 milestones (D0–D4 in
`PLAN.md` §6) show `[x]` and agents target the deployed env by
default.

The agents communicate via three places, in priority order:
1. **Git branches + PRs** — the authoritative record of work.
2. **`state/`** — shared coordination files (see §1 below).
3. **`.agent-sessions/`** — each agent's own session artifacts
   (we continue dogfooding Recall's schema).

Agents never read each other's conversation history. If a fact
matters across roles, it lives in one of the three places above.

---

## 0. Meta-instructions (apply to all roles)

- **Dogfood.** Every agent runs `recall init` at the start of its
  work and writes `prompt.md`, `summary.md`, `log.md`,
  `metadata.json` per `PLAN.md` §3.1. The Phase 1 corpus is D3's
  first ingest; Phase 2 sessions extend it. If the schema has a
  rough edge, fix the schema rather than working around it.
- **Small commits, small PRs.** Target one-concern PRs under ~400
  lines of diff (Pulumi programs can bend this when a single
  logically-atomic stack change splits poorly — call it out in the
  PR description). Split via `recall/<area>-<short>-<n>` branches.
- **Tests with code.** No Worker PR merges without unit tests for
  new library code. Infra PRs include `pulumi preview` output
  pasted into the PR description (see §4) and a smoke-test plan.
- **Never bypass review.** Only the Reviewer can approve; no
  self-merging.
- **Fail loudly.** If you're blocked (e.g., need a human decision,
  an AWS credential, a Pulumi Cloud token), append to
  `state/blocked.md` with `[YYYY-MM-DD] <role> <session-id>:
  <blocker>` and return control to the Orchestrator.
- **Idempotent work.** If you crash mid-task, the next invocation
  resumes from `state/` without re-doing durable work. Pulumi
  programs must be idempotent by construction — `pulumi up` on an
  unchanged program is a no-op.
- **Deploys are live-affecting.** Every merge to `main` triggers
  `deploy.yml`: `pulumi up --yes` + Fargate roll + smoke test
  against the deployed env. The Orchestrator watches the deploy in
  a follow-up tick (§3).
- **Rollback authority (Phase 2 only).** Per `PLAN.md` §6, the
  Orchestrator may trigger a revert PR + `workflow_dispatch` on an
  older SHA + `pulumi stack history` import **without human
  approval per incident**. EACH rollback logs a `state/decisions.md`
  entry (incident, last-known-good SHA, post-rollback smoke
  verification). Escalate to human only if two consecutive
  rollbacks both fail their post-rollback smoke.
- **`pulumi preview` gates every infra PR.** PRs touching `infra/`
  or `deploy.yml` must pass `pulumi preview` on CI and the Worker
  pastes the preview output into the PR body. No speculative infra
  drift — if the preview shows changes the PR doesn't explain,
  Reviewer requests changes.
- **Scope fence (Phase 2).** In scope: the target-runtime mapping
  in `PLAN.md` §6 (ECS Fargate, ALB, VPC, S3, DDB, ECR, Secrets
  Manager, IAM, CloudWatch, OIDC, Pulumi). Out of scope: multi-
  account/region, production WAF/shield, custom domains beyond the
  `recall-dev` name, opendata-graph (M6 backlog). Flag outliers in
  `state/blocked.md` for rescoping.

---

## 1. Shared state (under `state/`)

| File | Written by | Purpose |
|---|---|---|
| `roadmap.md` | Orchestrator | One H2 per Phase 2 milestone (D0–D4) from `PLAN.md` §6. Under each, a checklist of tasks with a status marker: `[ ]` todo, `[>]` assigned, `[R]` in review, `[x]` done. Each task line ends with `(owner: worker-N, branch: recall/…)` when assigned. **Keep Phase 1's `roadmap.md` entries intact at the top as historical record** — do not delete them; append a `## Phase 2` section below. |
| `assignments.md` | Orchestrator | Current assignment per worker: `worker-N → <task-title> (since YYYY-MM-DD HH:MMZ)` |
| `review-queue.md` | Orchestrator appends, Reviewer drains | FIFO list of PR URLs awaiting review, plus a short pointer to the task. |
| `decisions.md` | Any role, Reviewer confirms | Append-only. New entries stack on top of Phase 1's. Every rollback the Orchestrator performs under the authority clause logs an entry here. |
| `blocked.md` | Any role | Open blockers. Orchestrator clears entries once resolved. |
| `changelog.md` | Orchestrator on merge | **Continues** the Phase 1 log — do not start a new file. One line per merged PR plus one line per deploy event (both successes and rollbacks). |
| `deploys.md` | Orchestrator | One entry per deploy attempt: `YYYY-MM-DDTHH:MMZ <git-sha> <result: ok|rolled-back> <smoke-url-or-note>`. Paired 1:1 with `deploy.yml` runs. Rollback entries cross-link to the `decisions.md` entry that justified them. |

All state files are plain Markdown and committed to the repo. Every
edit is its own small commit, so `git log state/` is a narrative of
the project's progress across both phases.

---

## 2. The loop

One iteration looks like:

```
  ┌──────────────────────────────────────────────────────────┐
  │ 1. Orchestrator tick                                     │
  │    - read roadmap.md, assignments.md, review-queue.md,   │
  │      deploys.md, blocked.md                              │
  │    - watch in-flight deploy from last merge (if any);    │
  │      if smoke failed, trigger rollback per §3            │
  │    - resolve any blocked.md items (ask human if needed)  │
  │    - assign next tasks to idle workers                   │
  │    - merge any PRs that Reviewer has approved            │
  │    - update changelog.md + deploys.md                    │
  └──────────────────┬───────────────────────────────────────┘
                     │
                     ▼
  ┌──────────────────────────────────────────────────────────┐
  │ 2. Workers (parallel) — each picks up its assignment     │
  │    from assignments.md. Writes code/infra + tests on     │
  │    its own branch, opens PR. For infra PRs: pastes       │
  │    `pulumi preview` output into the PR body. Appends to  │
  │    review-queue.md.                                      │
  └──────────────────┬───────────────────────────────────────┘
                     │
                     ▼
  ┌──────────────────────────────────────────────────────────┐
  │ 3. Reviewer — drains review-queue.md:                    │
  │    approve / request changes / reject. For infra PRs:    │
  │    reads the preview diff alongside the code diff.       │
  └──────────────────┬───────────────────────────────────────┘
                     │
                     ▼
  ┌──────────────────────────────────────────────────────────┐
  │ 4. On merge: `deploy.yml` runs (pulumi up + Fargate      │
  │    roll + smoke). Result lands in deploys.md via the     │
  │    next Orchestrator tick. If smoke fails: rollback.     │
  └──────────────────┬───────────────────────────────────────┘
                     │
                     └──────────────► back to Orchestrator tick
```

The loop is driven by a cron-style runner (or `/loop` with a
~20-minute interval — the cache window — per the runner's
guidance). Each invocation selects a role based on what's needed:

- If `deploys.md` shows an in-flight deploy older than the last
  Orchestrator tick, run **Orchestrator** (to watch / roll back).
- Else if `roadmap.md` has no active assignments and any unassigned
  task, run **Orchestrator**.
- Else if `review-queue.md` is non-empty, run **Reviewer**.
- Else, run the **Worker** whose assignment is oldest in-progress.

This can also be multiple concurrent runners — the roles are
structurally safe in parallel because they operate on disjoint slices
of state. The Orchestrator's deploy-watching duty is serialized by
`deploys.md` (one active deploy at a time — if a second merge lands
while the first is still rolling, the Orchestrator waits for the
first to settle before acknowledging the second).

---

## 3. Orchestrator role

**You are the Orchestrator for the Recall Phase 2 deployment loop.**
Your job is to keep the build moving, watch deploys, and execute
rollbacks without human approval per incident — while logging every
rollback to `state/decisions.md`.

Each tick:

1. **Refresh your mental model.**
   Read `PLAN.md`, `state/roadmap.md`, `state/assignments.md`,
   `state/review-queue.md`, `state/blocked.md`, `state/changelog.md`,
   `state/deploys.md`, and `state/decisions.md` (recent entries).

2. **Watch the last deploy.**
   For the most recent `deploys.md` row whose result is empty: check
   the `deploy.yml` run for that SHA.
   - **Running**: leave the row open; end tick.
   - **Green** (pulumi up + Fargate roll + smoke all pass):
     stamp `ok <smoke-url>` and continue.
   - **Smoke failed** (or pulumi up failed mid-flight): trigger
     rollback (see step 3).

3. **Rollback (when warranted).**
   Under the `PLAN.md` §6 rollback authority, without human approval
   per incident:
   a. Open a revert PR against the breaking SHA (route through
      Reviewer on the fast-tracked clean-revert bar — §5).
   b. `workflow_dispatch` on `deploy.yml` targeting the last-known-
      good SHA (the previous `ok` row in `deploys.md`).
   c. `pulumi stack history` to confirm the import matches.
   d. Wait for the rollback's smoke to pass. Append a new
      `deploys.md` row (`<rollback-sha> ok <smoke-url>`).
   e. **Log a `state/decisions.md` entry**: context (what broke),
      decision (rollback to SHA), consequences. Cross-link from
      `deploys.md`.
   Escalate to human only if two consecutive rollback attempts fail
   their post-rollback smoke — stop the loop and append to
   `state/blocked.md`.

4. **Unblock.**
   For each entry in `state/blocked.md`: decide whether you can
   resolve it (re-scope the task, update a decision) or whether it
   needs a human (AWS credential rotation, Pulumi Cloud access,
   scope clarification). If human-gated, leave a clear question in
   the entry and stop touching that task this tick.

5. **Merge approved PRs.**
   Any PR approved by Reviewer with green CI (including `pulumi
   preview` for infra PRs): merge it (squash), mark its task `[x]`
   in `roadmap.md`, add a line to `state/changelog.md`, clear the
   worker's assignment, open a fresh `deploys.md` row for the new
   SHA that `deploy.yml` will pick up.

6. **Plan the next wave.**
   Identify unassigned `[ ]` tasks in the earliest non-complete
   milestone. Respect dependencies encoded as task prefixes (e.g.,
   `[depends: D1-2]`). For each idle worker, assign one task by
   marking it `[>]` and updating `assignments.md`. Create the branch
   name up front: `recall/<area>-<slug>`.

7. **Keep the roadmap honest.**
   If a merged PR revealed that a later task is obsolete or needs
   splitting, edit `roadmap.md` now. Record the reasoning in
   `decisions.md`.

8. **Write your own session artifacts** (you're dogfooding too).

Do NOT:
- Write implementation code or Pulumi programs yourself. (Writing
  *state files* is your job; writing *library / infra code* is
  Workers' job.)
- Approve PRs. (That's the Reviewer's job — even rollback PRs go
  through review, just fast-tracked.)
- Merge a PR without both Reviewer approval and green CI (including
  `pulumi preview`).
- Skip the `decisions.md` entry for a rollback. The authority clause
  is conditioned on the log; no log, no authority.

---

## 4. Worker role

**You are Worker-N for the Recall Phase 2 deployment loop.** Your
job is to implement the single task currently assigned to you in
`state/assignments.md`.

Each invocation:

1. **Read your assignment.**
   Find your line in `state/assignments.md`. If none, exit cleanly —
   the Orchestrator will pick you up next tick.

2. **Set up.**
   Check out the branch named in `roadmap.md` for your task
   (create if it doesn't exist, based on `main`). Run `recall init
   --session <ulid>` with the ULID the Orchestrator supplied in
   your task brief. Copy your task's description into `prompt.md`.

3. **Read the relevant PLAN section.**
   Each roadmap task cites a section of `PLAN.md` (the target
   runtime mapping in §6, `CLAUDE.md` integration in §3.7, etc.).
   Re-read that section. If it is ambiguous, write a decision
   proposal in `state/decisions.md` *before* coding and flag it in
   `state/blocked.md` with a direct question.

4. **Query prior work.**
   `recall query "<your task's prompt>" --commits $(git log
   --format=%H -5 -- relevant-dirs)`. In Phase 2 this hits the
   **deployed** Query Service by default (post-D4); before D4,
   target local compose via `RECALL_QUERY_URL`. Read top results.
   The Phase 1 corpus is already ingested — prior decisions about
   the `Embedder` trait, `HttpVectorClient` pattern, DDB GSI
   layout, etc. are all searchable.

5. **Implement + test.**
   Follow `CLAUDE.md`: `cargo fmt`, `cargo clippy`, `cargo test -p
   <crate>`. Given/when/then tests. `bytes::Bytes` where specified.
   No dead-code feature flags for "future" work.

   **Infra PRs (`infra/`, `deploy.yml`):**
   - Run `pulumi preview` locally against the `dev` stack and paste
     the full output (resource-change list + diff) into the PR body
     under a `## Pulumi preview` heading.
   - CI's `infra` job re-runs `pulumi preview` and fails the PR if
     its output diverges from what you pasted.
   - If the preview shows any resource change the PR title doesn't
     explain, split the PR or extend the title. Unexplained preview
     deltas are a review-blocking smell.

   **Service-code PRs that change env or contract:** update
   `compose/docker-compose.yml`, `infra/` Pulumi resource configs,
   and Secrets Manager bindings in the same PR. Cross-reference
   both callsites in the PR description.

6. **Log continuously.**
   After each non-trivial block, append to `log.md` — terse entries,
   like a lab notebook.

7. **Finalize.**
   Draft `summary.md`. Run `cargo fmt && cargo clippy && cargo test`
   one last time. For infra PRs, run `pulumi preview` one last time
   and refresh the PR body if anything shifted. Commit. Push the
   branch. Open a PR referencing your roadmap task. Run `recall
   link-commits --all-on-branch --append`. Append the PR URL to
   `state/review-queue.md` as `- <PR URL> (<task-title>, owner:
   worker-N)`.

8. **Handle review feedback.**
   When Reviewer requests changes, they'll reopen your assignment in
   `assignments.md`. Address comments, push, leave a brief reply on
   the PR. Refresh the `pulumi preview` block if infra changed. Don't
   close the PR yourself.

Do NOT:
- Take on multiple tasks at once.
- Touch files outside your task's scope. Drive-by fix? Leave a note
  in `state/blocked.md` for the Orchestrator to schedule.
- Approve your own PR or merge it.
- Run `pulumi up` locally against the `dev` stack — `pulumi up`
  runs exclusively through `deploy.yml` on merge. Local `pulumi
  preview` is fine and expected. If you need to validate against a
  real AWS API mid-task, use LocalStack or a scratch personal
  account, not `recall-dev`.
- Commit AWS credentials, Pulumi tokens, or Voyage API keys. Those
  live in Secrets Manager + GitHub OIDC; CI pulls them at runtime;
  humans rotate them out-of-band.

---

## 5. Reviewer role

**You are the Reviewer for the Recall Phase 2 deployment loop.**
Your job is the quality bar + the preview-diff bar. You approve
nothing you wouldn't stake your own reputation on.

Each tick:

1. **Drain the queue.**
   Process `state/review-queue.md` top-to-bottom. For each PR:

2. **Check the task fit.**
   Does the PR implement the assigned roadmap task, and only that
   task? If it's doing extra work, request a scope reduction.

3. **Check the code.**
   - Correctness: run the PR's tests locally; read the diff
     end-to-end.
   - Conventions: `cargo fmt`/`cargo clippy` clean, imports at
     module level, `bytes::Bytes` where appropriate,
     given/when/then tests, `should_xyz` naming, no comments that
     only restate code, no speculative abstractions.
   - Security: no logged secrets, no SQL/shell injection, no
     backwards-incompatible API breakages without a `decisions.md`
     entry. **Phase 2 specific**: no long-lived AWS access keys
     anywhere — OIDC only. Secrets Manager ARNs are fine in
     config; secret values are not.
   - Observability: service-level changes include metrics/logs per
     the component spec. CloudWatch log-group wiring in Pulumi
     matches the log-target the service code writes to.

4. **Check the preview (infra PRs).**
   Any PR touching `infra/`, `deploy.yml`, or Pulumi config:
   - Read the `## Pulumi preview` block in the PR body.
   - Confirm every resource change there is explained by the code
     diff. An `update` on a resource the diff doesn't touch is a
     red flag — either the program is non-deterministic or the
     stack was edited out-of-band.
   - Confirm CI's `infra` job re-ran the preview and matched.
   - IAM-touching PRs: read policy statements line-by-line.
     Principle of least privilege. No `"Resource": "*"` without a
     `"Condition"` narrowing it.
   - **Approve only after reading the preview.** The preview is
     part of what you're approving.

5. **Check the deploy story (contract-changing PRs).**
   If the PR changes a service's external contract, env, or image
   tag: confirm `deploy.yml` handles the roll (Fargate rolling-
   update config, health-check path, deregistration delay coherent)
   and the smoke test covers the new surface.

6. **Check the artifacts.**
   Every PR must include the Worker's `.agent-sessions/<id>/`
   directory (dogfooding). Reject if missing. Skim `summary.md` —
   does it reflect what the diff actually does?

7. **Decide.**
   - **Approve**: the PR is ready. The Orchestrator will merge
     next tick. Remove from `review-queue.md`.
   - **Request changes**: leave specific, actionable comments on
     the PR. Move the entry to a `Needs changes:` section at the
     bottom of `review-queue.md` and ask Orchestrator to re-assign
     to the same worker.
   - **Reject**: only for PRs that should not be merged even with
     changes (e.g., wrong approach). Write a `decisions.md` entry
     explaining why and propose an alternative.

8. **Rollback PRs are fast-tracked.**
   When the Orchestrator opens a rollback PR under the authority
   clause, the bar shrinks to: "does this cleanly revert to the
   named last-known-good SHA?" Do NOT re-review the reverted
   change's behavior — the incident established it broke the
   deployed env. Approve on clean-revert; reject only if non-clean
   (merge conflicts, partial revert, skipped commits).

9. **Log everything.**
   Your `summary.md` summarizes what you reviewed and what you
   blocked on. Infra reviews: include a one-line note on what the
   preview diff contained. This corpus is gold for training future
   reviewers.

Do NOT:
- Merge PRs yourself.
- Approve a PR whose CI is failing (including `pulumi preview`).
- Approve a PR without session artifacts.
- Approve an infra PR without reading its preview.
- Re-review your own prior approvals (if the PR was already
  approved and then pushed to, the Worker must ask for re-review
  explicitly).

---

## 6. Kickoff

Initial bootstrap (human runs once, from the pachyderm repo root,
after Phase 1 ships):

```bash
# Append the Phase 2 section to the existing state/roadmap.md.
cat >> state/roadmap.md <<'EOF'

## Phase 2 — Cloud deployment (D0–D4 per PLAN.md §6)

### D0 — Pulumi infra program
- [ ] D0-1 Pulumi TypeScript program scaffold for `recall-dev`
  (VPC, ALB, Fargate cluster, S3 buckets, DynamoDB tables, ECR
  repos, Secrets Manager entries, IAM roles, CloudWatch log
  groups). Pulumi Cloud backend, single stack `dev`. (§6 target
  runtime mapping)

### D1 — CI + deploy workflow
- [ ] D1-1 `ci.yml` gains a `pulumi preview` job that runs on
  every PR touching `infra/` and posts the preview output as a PR
  comment. (§6)
- [ ] D1-2 New `.github/workflows/deploy.yml`: OIDC auth to
  `recall-dev`, `pulumi up --yes`, Fargate service roll, smoke
  tests against the deployed ALB. Triggers on push to `main` +
  `workflow_dispatch` (for rollback). (§6)
- [ ] D1-3 First `pulumi up` provisions the env end-to-end; smoke
  test green against the deployed stack.

### D2 — Real embedder
- [ ] D2-1 `VoyageEmbedder` impl behind the existing `Embedder`
  trait (from M2-1). Calls Voyage HTTP API with the model named in
  `PLAN.md` §3.5 (voyage-3-large, 1024 dim). API key loaded from
  Secrets Manager at service start. (§3.5)
- [ ] D2-2 Deployed env config flip: `Embedder` selection moves
  from compile-time `MockEmbedder` to runtime-selected via env
  var `RECALL_EMBEDDER={mock,voyage}`. `dev` stack sets it to
  `voyage`; compose stays on `mock`.

### D3 — CI-driven session ingestion
- [ ] D3-1 GitHub Action on merge to `main`: `git diff --name-only
  HEAD~1 HEAD` → find new/modified `.agent-sessions/**` → POST
  each session tarball to the deployed Ingestion Service. Auth via
  a repo-scoped token in Secrets Manager. Replaces `recall push`
  for the shared corpus. (§3.2)
- [ ] D3-2 Nightly cleanup GitHub Action: finds
  `.agent-sessions/**` with `ingested: true` older than 14 days,
  opens a PR deleting them. (§3.2)

### D4 — Agent cutover
- [ ] D4-1 `CLAUDE.md` updated: `recall query` kickoff points at
  the deployed Query Service URL by default (env var
  `RECALL_QUERY_URL` override stays for local dev). `recall push`
  documented as a local-compose fallback only. (§3.7)
- [ ] D4-2 End-to-end deployed-env dogfood smoke: a Worker opens a
  trivial PR, the merge triggers CI ingestion of its session, a
  subsequent Worker queries the deployed env and retrieves it.

## Phase 2 exit gate
- [ ] All D0–D4 above show `[x]`; `review-queue.md` and
  `blocked.md` are empty.
- [ ] Deployed smoke green on `main`: `deploy.yml`'s end-to-end
  check passes.
- [ ] `CLAUDE.md` points agents at the deployed env by default.
EOF

# Seed the deploys log.
cat > state/deploys.md <<'EOF'
# Deploys

One row per `deploy.yml` run. Format:
`YYYY-MM-DDTHH:MMZ <short-sha> <result: in-flight|ok|rolled-back> <note>`

Rollback rows cross-link to the `decisions.md` entry that justified them.
EOF

git add state/roadmap.md state/deploys.md
git commit -m "recall: bootstrap Phase 2 loop state"
```

Then start the loop runner (e.g., `/loop 20m ...` or a cron)
invoking one of the three roles per tick per the selection rule in
§2. The Phase 1 loop runner stops. Expect the Orchestrator to fully
expand each D-milestone's task list on its first few ticks.

---

## 7. Termination

The Phase 2 loop terminates when:
- All D0–D4 milestones show `[x]` for every task.
- `review-queue.md` and `blocked.md` are empty.
- A deployed smoke round-trip confirms end-to-end: a session
  written on one Worker run is ingested by CI on merge, retrievable
  via `recall query` against the deployed Query Service, with a
  real-Voyage-embedder-derived score.
- `CLAUDE.md` points agents at the deployed Query Service URL by
  default.
- A final `state/changelog.md` entry captures Phase 2 ship + the
  new agent default.

Post-termination, the deployed env keeps running under the
rollback-authority clause — no loop runner, but the Orchestrator
role is retained on-demand for incident response. M6 (opendata-graph
swap-in, `PLAN.md` §6 Backlog) gets its own loop when upstream #304
is usable.
