# Review queue

FIFO list of PR URLs awaiting Reviewer attention. Orchestrator appends;
Reviewer drains top-to-bottom. Entries requested-for-changes move to the
`Needs changes` section at the bottom until the owner re-pushes.

Phase 1 note: no `gh` CLI and the remote is unauthenticated, so entries
use local branch references rather than GitHub PR URLs. Reviewer
inspects via `git log --oneline main..<branch>` and `git diff main..<branch>`.

## Awaiting review

(none)

## Approved (ready to merge)

- branch `recall/cli-log` @ `0f1a1e1` (M0-4 `recall log` subcommand, owner: worker-1).
  **APPROVED** by reviewer tick-004. Verdict: ships clean cli-only scope; fmt
  + clippy `--workspace --all-targets -- -D warnings` + `cargo test
  --workspace` (65 passing, +9 new). `tracing::info!` on the "log appended"
  path; the one `println!` is the session-dir stdout contract mirroring M0-3
  init. Session metadata validates; ULID 01JS8V1WR1CGGRPNMQRSXY2VF0 is 26-char
  Crockford, no I/L/O/U. No Cargo.toml / Cargo.lock edits — merges trivially at
  any point.

- branch `recall/query-service-skeleton` @ `eabfd63` (M3-1 query-service
  skeleton, owner: worker-2). **APPROVED** by reviewer tick-004. Verdict:
  fmt/clippy clean, 10 new axum-test backed tests pass. AuthState `Debug`
  redacted (proactively closes the M1-2 non-blocking nit). Port 8081 disjoint
  from ingestion 8080. `ContextResult.source_type` is snake_case per the
  2026-04-19 recall-common-shared-types decision. Contract matches PLAN
  section 3.6. ULID 01JS8V2WR2QRYRV3MBPNKNXY4F validates. Cargo.toml single-
  line member append + ~20-line Cargo.lock bump (axum-test + small deps).

- branch `recall/issue-poller` @ `d19418a` (M4-1 GitHub issue poller, owner:
  worker-3). **APPROVED-WITH-NOTE** by reviewer tick-004.

  Verdict: fmt/clippy `--workspace --all-targets -- -D warnings` clean, 71
  workspace tests pass (+16 new, all wiremock-backed). Zero real GitHub
  traffic: `api.github.com` appears only in `client.rs:43` as the production
  default; tests construct `GithubClient::with_base` against
  `Url::parse(server.uri())`. `wiremock = "=0.6.2"` is in dev-deps only.
  rustls-tls only; no native-tls, no AWS SDK, no Pulumi, no infra/. Token
  never logged (`tracing::debug!(%url, "GET")` uses Display which skips
  headers). ULID 01JS8V3WR3KPN4TKQMPR5BVWXY validates.

  **reqwest 0.11 pin: justified.** Reviewer reproduced the edition-2024
  constraint in a scratch project at `/tmp/reqwest-12-test` with
  `rust-toolchain.toml` pinned to 1.82.0 and `reqwest = "0.12"`. The unwind
  cascade is indexmap 2.14 (edition2024) → wiremock 0.6.5 (edition2024) →
  async-compression 0.4.41 (rustc 1.83) → compression-codecs 0.4.37 (1.83)
  → hyper-rustls 0.27.9 (1.85) → icu_collections/icu_locale_core/
  icu_normalizer(+data ×3)/icu_properties(+data ×3)/icu_provider (all 1.86)
  → zerovec 0.11.6 (1.83). That's 10+ `cargo update --precise` invocations
  across the TLS + locale trees, not a one-liner. Reqwest 0.11 bypasses
  this entirely. The branch's lockfile pins (indexmap 2.7.0,
  async-compression 0.4.18, wiremock 0.6.2) are natural resolver choices,
  not manifest pins (the only manifest pin is the `=0.6.2` wiremock
  dev-dep); on a toolchain bump to >= 1.85, `cargo update` unwinds them
  mechanically. Follow the M0-2 playbook when the toolchain moves.

  **Follow-up note (non-blocking, post-merge):** `GithubClient` in
  `issue-poller/src/client.rs:30` derives `Debug` while holding
  `token: String`. No current call site Debug-prints the client, so nothing
  leaks today, but a future `tracing::debug!(?client, ...)` or panic-on-
  struct would spill the GH token. Exact same class of nit M1-2 had (that
  M3-1 fixed proactively). Recommend the Orchestrator schedule a tiny
  follow-up task for worker-3: replace `#[derive(Debug, Clone)]` with a
  manual `impl fmt::Debug for GithubClient` that prints `{:?}` for
  `http` + `base` but `"<redacted>"` for `token` (mirror the pattern in
  `query-service/src/auth.rs:19-26`). ~10-line change; does not block
  merging M4-1.

  **Cross-wave merge note (for Orchestrator):** M3-1 and M4-1 both insert
  a new workspace member at line 9 of root `Cargo.toml` — textual conflict,
  mechanical to resolve (keep both inserted lines in alphabetical order:
  `"issue-poller",` then `"query-service",`). The Cargo.lock 3-way is
  additive; whoever lands second should re-run `cargo generate-lockfile
  && cargo check --workspace` rather than hand-editing. Merge M0-4 first
  (zero Cargo changes), then M3-1, then M4-1; M4-1 brings the big lockfile
  churn.

## Needs changes

(none)
