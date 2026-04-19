# Reviewer tick-005 prompt

Reviewer for Phase 1 RLM loop. Wave-5 queue:

1. `recall/cli-summarize` @ `692b347` — M0-5 `recall summarize --from-log` stub (worker-1)
2. `recall/github-client-debug-redact` @ `4f78d92` — M4-1a GithubClient Debug redact (worker-2)
3. `recall/ingestion-issues-stub` @ `304a268` — M4-2a POST /v1/issues stub (worker-3)

Checklist: task fit, conventions (given/when/then + should_* + thiserror/anyhow
+ no println in libs + no speculative abstractions + doc-markdown lint clean),
security, scope fence (no infra/ deploy.yml Pulumi AWS SDK), artifacts
validate via `recall_schema::validate_session_metadata_bytes`, ULIDs 26 chars
Crockford Base32.

Per-branch specifics:
- M0-5: sanity-check `extract_sections` heading regex
- M4-1a: assert sentinel NOT in `{:?}` AND `<redacted>` DOES appear
- M4-2a: `validate()` catches all documented failure modes; dedupe_key
  boundary (issue_number=0, URL-unsafe chars in updated_at)
- Cross-wave: three disjoint crates; only shared file `Cargo.lock`.
