# Log

## 2026-04-19T19:45:12Z

M5-1a: branched from main at c9fa74b as recall/cli-init-session-flag.

## 2026-04-19T19:45:18Z

Added --session <ULID> to InitArgs with value_parser=parse_session_ulid wrapping recall_schema::parse_ulid. Bad Crockford input fails at argv parse before any FS touch; good input is normalized to canonical uppercase via Ulid::to_string so the dir name always satisfies the schema's ^[0-9A-HJKMNP-TV-Z]{26}$ pattern.

## 2026-04-19T19:45:24Z

Branched init.rs run() on args.session.unwrap_or_else(new_ulid); both paths feed the same session_id into build_metadata + session::create so there's no divergence downstream. Kept InitPlan and session::create untouched per the task fence.

## 2026-04-19T19:45:30Z

Added two unit tests (should_accept_valid_explicit_session_ulid, should_reject_invalid_session_ulid_at_parse_time) covering the happy path plus disallowed-char/length errors, and two integration tests (should_create_session_dir_at_explicit_ulid_when_session_flag_set, should_reject_init_when_session_flag_would_overwrite_existing_dir) exercising the full binary.

## 2026-04-19T19:45:37Z

Dogfooded the flag: cargo run -p recall-cli -- init --session 01JSBV2W2CXR5RKNPMQWXY3VF0 --tag worker-2 --tag phase-1 --tag m5-1a collapsed the previous 3-step dance (init + rename + hand-edit metadata.json) into one command. Subjective: noticeably smoother than the M5-1 run.

## 2026-04-19T19:45:43Z

cargo fmt, cargo clippy --workspace --all-targets -- -D warnings, and cargo test --workspace all green. 138 tests pass across the workspace.

## 2026-04-19T19:47:23Z

Path surprise: recall link-commits defaults to --since metadata.started_at, which is AFTER the impl commit's author time (impl at 19:45:01Z, started_at 19:45:07Z because init ran after the commit). The default git-log derivation missed the impl commit. Resolved by passing explicit SHAs. Worth flagging for M5-1b's CLAUDE.md revision or a future link-commits ergonomics follow-up.
