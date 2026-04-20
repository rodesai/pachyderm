Worker-3 / M1-7 — Compose integration test: `recall push` round-trip to DDB row.

Scaffold the end-to-end smoke that CI uses to verify a `recall push` reaches
a DDB row. Scope:

1. New binary-only crate `compose-smoke/` — waits for /healthz, builds a
   temp session dir, shells out to `recall push`, polls DDB for the row,
   verifies MinIO raw object.
2. Extend `.github/workflows/ci.yml` `compose-smoke` job: background
   ingestion-service + consumer via `nohup cargo run`, run the smoke,
   upload logs on failure, tear everything down.
3. `compose/smoke.sh` — one-command local reproduction.
4. Helper unit tests: `should_retry_healthz_up_to_timeout`,
   `should_parse_recall_push_stdout_for_session_id`,
   `should_assert_ddb_row_exists_by_session_id`.

Caveat: the dev sandbox can't run docker reliably, so the first real
end-to-end run happens in GitHub Actions on the next PR. `cargo build -p
compose-smoke` + `python3 yaml.safe_load(ci.yml)` are the local gates.

Do NOT containerize Rust services (deferred to M1-8). Do NOT push or open
a PR.
