# Summary — Worker-3 M4-1

Role: Worker-3. Task: M4-1 — GitHub issue poller binary (since-watermarked).
Outcome: issue-poller crate shipped on recall/issue-poller. cargo fmt +
cargo clippy --workspace --all-targets -- -D warnings clean; cargo test
--workspace 71 passing (16 new in issue-poller). The poller fetches issues
via GitHub REST, normalizes them to the canonical shape in PLAN.md 3.3,
and emits JSONL to stdout or a file, advancing a local-file watermark on
success.

## What I did

1. Crate scaffold. issue-poller/{Cargo.toml, src/{lib, main, client,
   normalize, poll, watermark}.rs, tests/poll_integration.rs}. Bin + lib
   in one crate. Workspace lints inherited. Added to [workspace.members];
   promoted reqwest to [workspace.dependencies].
2. Client. GithubClient built on reqwest, rustls-tls only (no native-tls
   or OpenSSL), Bearer auth, Accept: application/vnd.github+json, custom
   User-Agent. Respects X-RateLimit-Remaining and sleeps until
   X-RateLimit-Reset when < 10 remaining. 404 / 401 / 403 / other-non-2xx
   each map to distinct error variants; 5xx bodies truncated to 2 KiB.
3. Normalize. PRs (entries with pull_request key) are skipped. body: null
   collapses to "". dedupe_key = repo#number@updated_at per PLAN.md 3.3.
4. Watermark. File-backed single-line RFC-3339 timestamp. Missing file
   returns Ok(None); write is atomic via .tmp + fsync + rename.
5. Poll loop. Reads watermark, pages until empty / short page /
   first-older-than-since / max_pages exceeded (the last returns Err).
   Emits normalized JSONL via a Sink trait (so M4-3 can swap in an HTTP
   sink without touching this crate). Advances watermark on success
   unless --dry-run.
6. CLI. clap-derive with env = "GITHUB_TOKEN" for --token, strict --repo
   parser, default watermark path
   ./.recall/issue-poller-<url-encoded-slug>.watermark, default
   --output - (stdout).
7. Tests. 4 normalize, 3 watermark, 5 client, 4 integration — all with
   wiremock. No test touches real GitHub.

## Key reasoning

- reqwest 0.11 (not 0.12). The 0.12 transitive graph pulls indexmap@2.14,
  which requires the edition2024 Cargo feature not stable in cargo 1.82.
  The task explicitly allows the fallback and asks for a session-log
  note — done. Also pinned indexmap@2.7.0 and async-compression@0.4.18
  in Cargo.lock because even 0.11 picked edition2024-requiring patches.
  wiremock = "=0.6.2" pinned for the same reason. Bumping the toolchain
  to >= 1.85 lifts all three pins.
- Sink trait, not a concrete File. M4-3 needs to swap the sink for an
  HTTP-POST-to-ingestion — hiding it behind a single-method trait makes
  that swap trivial without re-plumbing poll::run. Only one production
  impl (JsonlSink) ships today (plus a CaptureSink for tests).
- u32::try_from(page_len).unwrap_or(u32::MAX) for the short-page guard.
  Satisfies clippy::cast_possible_truncation without silently truncating
  a pathological single-page response.

## Not done / punted

- M4-2 (POST /v1/issues) and M4-3 (poller-to-ingestion wiring). Out of
  scope for M4-1.
- Bumping reqwest 0.11 -> 0.12. Gated on toolchain moving to >= 1.85.
- Real-GH smoke test. --dry-run exists for operators; CI must not use it.
