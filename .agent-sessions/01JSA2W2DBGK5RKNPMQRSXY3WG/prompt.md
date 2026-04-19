# Worker-2 — M4-1a — redact `token` from `GithubClient`'s `Debug` impl

Task **M4-1a** on branch **`recall/github-client-debug-redact`**.
Parent `main` tip `652392d`.

Reviewer tick-004 flagged this as a non-blocking post-merge follow-up: the
current `#[derive(Debug)]` on `GithubClient` in `issue-poller/src/client.rs`
means a future `tracing::debug!(?client, ...)` or panic-on-struct would
spill the GitHub token. Mirror the manual-`Debug` pattern
`query-service/src/auth.rs` already uses for `AuthState`.

## Deliverables

1. **`issue-poller/src/client.rs`**:
   - Remove `Debug` from `#[derive(...)]` on `GithubClient`.
   - Add `impl fmt::Debug for GithubClient` that prints `http` and `base`
     normally and `token: "<redacted>"` (literal string, not the real
     token). Use
     `f.debug_struct("GithubClient").field("http", &self.http).field("base", &self.base).field("token", &"<redacted>").finish()`.
   - Keep `Clone` on the derive.
2. **Unit test** inline in `client.rs`:
   - `should_redact_token_from_debug_output` — construct a client with a
     sentinel token like `"SECRET-TOKEN-THAT-MUST-NOT-APPEAR"`, format with
     `{:?}`, assert the output contains `"<redacted>"` AND does NOT contain
     the sentinel substring.
3. **Session artifact** at
   `.agent-sessions/01JSA2W2DBGK5RKNPMQRSXY3WG/` (26-char ULID, no
   I/L/O/U). Four files: prompt, summary, log, metadata. Tags
   `["worker-2", "phase-1", "m4-1a"]`. Branch
   `recall/github-client-debug-redact`. Today 2026-04-19. Validate via
   `recall_schema::validate_session_metadata_bytes`.

## Steps

1. `git checkout -b recall/github-client-debug-redact` from `main`
   (`652392d`).
2. Implement the `Debug` impl + the unit test.
3. `cargo fmt && cargo clippy --workspace --all-targets -- -D warnings &&
   cargo test -p issue-poller` green.
4. Commit `recall[M4-1a]: redact token from GithubClient Debug impl` +
   Co-Authored-By trailer. SHA-stamp second commit.

## Do NOT
- Touch anything outside `issue-poller/src/client.rs` and the session dir.
- Change `GithubClient`'s public API shape beyond the `Debug` change.
- Add new dependencies.
- Push or open a PR.
