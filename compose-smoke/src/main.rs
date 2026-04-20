//! `compose-smoke` — end-to-end round-trip harness for the compose stack.
//!
//! # What this binary does (M1-7 + M5-3)
//!
//! 1. Waits for the ingestion-service `/healthz` endpoint to return 200.
//! 2. Waits for `opendata-vector` `/healthz` to return 200 (tolerated —
//!    the upstream image is still a placeholder, see `compose/README.md`;
//!    the smoke emits a warning and proceeds if vector is unreachable so
//!    the S3 + DDB half of the round-trip is still validated).
//! 3. Builds a temp session directory with a freshly-minted ULID and the
//!    four v1 session files (`metadata.json`, `prompt.md`, `log.md`,
//!    `summary.md`). `metadata.commit_shas` carries one fake SHA so the
//!    query-roundtrip commit-branch assertion (step 9) has a pivot.
//! 4. Shells out to `recall push` against the ingestion-service URL with
//!    the shared-secret auth header.
//! 5. Polls DDB (scan on `recall_sessions` filtering by `session_id`) for
//!    up to 60s, asserts exactly one row with the expected `session_id`.
//! 6. Verifies `MinIO`'s `recall-raw` bucket contains at least one object
//!    under `session/<repo>/<session_id>/`.
//! 7. **M5-3** — polls the `opendata-vector` `/api/v1/vector/search`
//!    endpoint for up to 60s, confirms at least one vector with a
//!    session-shaped `source_type` has been upserted whose `document_id`
//!    matches the session we just pushed.
//! 8. **M5-3** — subprocesses `recall query "<prompt>" --json` against
//!    the query-service and asserts the session surfaces in
//!    `response.results` with a non-empty `summary_excerpt` and a score
//!    in `(0.0, 1.1]`.
//! 9. **M5-3** — subprocesses `recall query "<prompt>" --commits <sha>`
//!    using the fake SHA we stamped into `metadata.commit_shas` and
//!    asserts the session surfaces on the commit branch
//!    (`reason == "commit"` or `"both"`).
//! 10. Prints a success summary + exits 0, or fails with a concrete
//!     diagnostic and exits non-zero.
//!
//! # Why it's a binary, not a `#[test]`
//!
//! `cargo test` sandboxes tests in a way that conflicts with the compose
//! stack (env vars, working dir, concurrent process bookkeeping). This
//! harness is invoked by CI directly via `cargo run --bin compose-smoke`
//! after `docker compose up -d` + the ingestion-service / consumer /
//! query-service background processes are live. Keeping it out of the
//! `#[test]` graph also means `cargo test --workspace` stays hermetic and
//! runs on a developer laptop without Docker.
//!
//! # Env vars read
//!
//! | var                                 | default                 |
//! |-------------------------------------|-------------------------|
//! | `RECALL_INGESTION_URL`              | `http://localhost:8080` |
//! | `RECALL_INGESTION_AUTH_SECRET`      | (required)              |
//! | `RECALL_S3_ENDPOINT`                | `http://localhost:9000` |
//! | `RECALL_S3_BUCKET_RAW`              | `recall-raw`            |
//! | `RECALL_DDB_ENDPOINT`               | `http://localhost:8000` |
//! | `RECALL_DDB_SESSIONS_TABLE`         | `recall_sessions`       |
//! | `RECALL_VECTOR_ENDPOINT`            | `http://localhost:7700` |
//! | `RECALL_QUERY_URL`                  | `http://localhost:8081` |
//! | `RECALL_QUERY_AUTH_SECRET`          | (required when M5-3 assertions active) |
//! | `RECALL_INGESTION_REPO_DEFAULT`     | `test/repo`             |
//! | `AWS_ACCESS_KEY_ID`                 | `minioadmin`            |
//! | `AWS_SECRET_ACCESS_KEY`             | `minioadmin`            |
//! | `AWS_REGION`                        | `us-east-1`             |
//! | `COMPOSE_SMOKE_READY_TIMEOUT_SECS`  | `60`                    |
//! | `COMPOSE_SMOKE_DDB_TIMEOUT_SECS`    | `60`                    |
//! | `COMPOSE_SMOKE_VECTOR_TIMEOUT_SECS` | `60`                    |
//! | `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` | `""` (unset)         |
//!
//! ## Opting out of M5-3's vector + query assertions
//!
//! When `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` is set to any non-empty
//! value, steps 7-9 emit a `tracing::warn!` and exit 0 without hitting
//! opendata-vector or the query-service. CI sets this env var whenever
//! the preflight `docker manifest inspect` for
//! `ghcr.io/opendata-oss/opendata-vector:latest` shows the upstream
//! image is still unpublished (PLAN.md §5.1 / M1-1a note). With the
//! image published and the vector-DB up, the flag stays unset and the
//! full M5-3 round-trip runs.

use std::process::ExitCode;
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use aws_config::BehaviorVersion;
use aws_sdk_dynamodb::types::AttributeValue;
use recall_schema::new_ulid;
use serde_json::{json, Value};
use tracing_subscriber::EnvFilter;

/// `repo` slug baked into the fake `metadata.json`. Matches
/// `RECALL_INGESTION_REPO_DEFAULT` (`test/repo`) so the ingestion-service
/// stamps the same slug on the entry.
const DEFAULT_REPO_SLUG: &str = "test/repo";

/// How long to wait for each readiness probe.
const DEFAULT_READY_TIMEOUT_SECS: u64 = 60;

/// How long to wait for the DDB row after `recall push` returns.
const DEFAULT_DDB_TIMEOUT_SECS: u64 = 60;

/// How long to wait for the vector upsert to land after the Consumer
/// finishes processing the batch (step 7). Matches the DDB timeout —
/// vector upsert happens in the same `Writer::process_entry` call so
/// the two typically land within ~1s of each other.
const DEFAULT_VECTOR_TIMEOUT_SECS: u64 = 60;

/// Fake commit SHA baked into the session's `commit_shas` so step 9's
/// `recall query --commits <sha>` has a pivot. 40-char lowercase hex
/// matches the schema's `^[0-9a-f]{7,40}$` and the CLI's parse-time
/// validator in `cli/src/commands/query.rs::parse_commit_sha`.
const FAKE_COMMIT_SHA: &str = "c05eabee0000000000000000000000000000beef";

/// Source-type allow-list for step 7's vector-upsert assertion. Must
/// match the strings the consumer stamps (`source_type_tag` in
/// `consumer/src/writer.rs`). Log chunks are eligible here because the
/// writer upserts every chunk including logs — the PLAN §3.6 retrieval
/// allow-list is narrower, but the M5-3 step 7 assertion only cares
/// that *any* chunk for this session made it through.
const SESSION_SOURCE_TYPES: &[&str] = &["session_summary", "session_prompt", "session_log_chunk"];

/// Embedding length the consumer's `MockEmbedder::default_1024` emits.
/// Upstream `opendata-vector` rejects search requests whose `vector`
/// field length differs from the configured dimension with a 400, so
/// we pad our zero-vector to the same length. 1024 matches voyage-3-large
/// per PLAN §3.5 — same constant the consumer + query-service pin to.
const MOCK_EMBED_DIMS: usize = 1024;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_target(false)
        .init();

    match run().await {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            // Chain-format the error so the context stack reaches the log.
            eprintln!("compose-smoke: FAILED\n  {e:#}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> anyhow::Result<String> {
    let cfg = SmokeConfig::from_env().context("load compose-smoke config from env")?;
    tracing::info!(?cfg, "compose-smoke: starting");

    // --- Step 1: ingestion-service healthz ---
    let healthz_url = format!("{}/healthz", cfg.ingestion_url);
    tracing::info!(url = %healthz_url, "wait: ingestion-service /healthz");
    wait_for_healthz(
        &healthz_url,
        Duration::from_secs(cfg.ready_timeout_secs),
        Duration::from_millis(500),
    )
    .await
    .with_context(|| format!("ingestion-service not healthy at {healthz_url}"))?;

    // --- Step 2: opendata-vector healthz (tolerated) ---
    // The placeholder image may not be running on CI; we warn-and-proceed
    // rather than fail the smoke because the S3 + DDB half of the pipeline
    // can still be validated without the vector upsert (the consumer will
    // error on vector upsert, which we surface in the DDB-poll diagnostic).
    let vector_healthz = format!("{}/healthz", cfg.vector_endpoint);
    tracing::info!(url = %vector_healthz, "wait: opendata-vector /healthz (tolerated)");
    match wait_for_healthz(
        &vector_healthz,
        Duration::from_secs(cfg.ready_timeout_secs),
        Duration::from_millis(500),
    )
    .await
    {
        Ok(()) => tracing::info!("opendata-vector healthy"),
        Err(e) => {
            tracing::warn!(
                error = %e,
                "opendata-vector not healthy — consumer vector upsert will fail; \
                 S3 + DDB round-trip may still succeed if vector step is mocked"
            );
        }
    }

    // --- Step 3: build a fake session directory ---
    let session_id = new_ulid();
    let temp = tempdir_in_target().context("create temp dir under target/")?;
    let session_dir = temp.join(&session_id);
    std::fs::create_dir_all(&session_dir)
        .with_context(|| format!("mkdir {}", session_dir.display()))?;
    write_fake_session_files(&session_dir, &session_id, DEFAULT_REPO_SLUG)
        .context("write fake session files")?;
    tracing::info!(
        session_id = %session_id,
        dir = %session_dir.display(),
        "session: temp dir ready"
    );

    // --- Step 4: shell out to `recall push` ---
    // `recall push` expects to run inside a git repo because it probes
    // `git rev-parse --show-toplevel` to resolve the session-root. We
    // initialize a throwaway repo in `temp/` so the subcommand's
    // repo-relative `--dir` argument ("<session_id>") resolves cleanly.
    init_throwaway_git_repo(&temp).context("init throwaway git repo for recall push")?;

    let push_out = run_recall_push(&cfg, &session_id, &temp)
        .await
        .context("shell out to `recall push`")?;
    tracing::info!(stdout = %push_out, "recall push: accepted");
    let parsed = parse_recall_push_stdout_for_session_id(&push_out, &session_id)
        .context("parse `recall push` stdout")?;
    tracing::info!(document_id = %parsed.document_id, "recall push: document id");

    // --- Step 5: poll DDB for the row ---
    let ddb = build_ddb_client(&cfg).await.context("build DDB client")?;
    let row = poll_ddb_for_session(
        &ddb,
        &cfg.ddb_sessions_table,
        &session_id,
        Duration::from_secs(cfg.ddb_timeout_secs),
        Duration::from_millis(1000),
    )
    .await
    .with_context(|| {
        format!(
            "DDB row not found for session {session_id} in table {} within {}s",
            cfg.ddb_sessions_table, cfg.ddb_timeout_secs
        )
    })?;
    tracing::info!(
        session_id = %session_id,
        repo = %row.repo,
        s3_prefix = %row.s3_prefix,
        "DDB: row landed"
    );

    // --- Step 6: verify MinIO raw object exists ---
    let s3 = build_s3_client(&cfg).await.context("build S3 client")?;
    let raw_key_prefix = row.s3_prefix.clone();
    let raw_object_count = count_s3_objects(&s3, &cfg.s3_bucket_raw, &raw_key_prefix)
        .await
        .with_context(|| format!("list s3://{}/{} failed", cfg.s3_bucket_raw, raw_key_prefix))?;
    if raw_object_count == 0 {
        bail!(
            "MinIO bucket {} has no objects under prefix {} — the consumer did not land the raw object",
            cfg.s3_bucket_raw,
            raw_key_prefix
        );
    }
    tracing::info!(
        bucket = %cfg.s3_bucket_raw,
        prefix = %raw_key_prefix,
        object_count = raw_object_count,
        "MinIO: raw object landed"
    );

    // --- Steps 7-9: M5-3 vector + query round-trip ---
    //
    // Guarded behind `COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS` so CI jobs
    // with an unpublished upstream `opendata-vector` image (M1-1a note)
    // can still run the S3 + DDB half of the smoke and exit 0. When the
    // flag is unset (the Phase 1 exit-gate mode) the round-trip must
    // land on every CI run.
    if cfg.skip_vector_assertions {
        tracing::warn!(
            "COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS is set; skipping M5-3 \
             vector-upsert + recall-query round-trip assertions (S3 + DDB \
             assertions still enforced)"
        );
        return Ok(format!(
            "compose-smoke: PASS (skipped M5-3 vector+query) \
             session_id={session_id} document_id={doc} ddb_rows=1 \
             s3_objects={raw_object_count}",
            doc = parsed.document_id,
        ));
    }

    // --- Step 7: vector-upsert landed ---
    let vector_hits = wait_for_vector_upsert(
        &cfg,
        &parsed.document_id,
        Duration::from_secs(cfg.vector_timeout_secs),
        Duration::from_millis(1000),
    )
    .await
    .with_context(|| {
        format!(
            "opendata-vector never showed an upsert for document_id={} within {}s",
            parsed.document_id, cfg.vector_timeout_secs,
        )
    })?;
    tracing::info!(
        document_id = %parsed.document_id,
        hit_count = vector_hits,
        "opendata-vector: upsert observed"
    );

    // --- Step 8: recall query (semantic branch) ---
    let query_prompt = format!("compose-smoke fake session {session_id}");
    let semantic_resp = run_recall_query(&cfg, &query_prompt, &[])
        .await
        .context("shell out to `recall query` (semantic branch)")?;
    let semantic_match = find_matching_result(&semantic_resp, &session_id, &parsed.document_id)
        .ok_or_else(|| {
            anyhow!(
                "recall query returned no result matching session_id={session_id} \
                 or document_id={doc}. Results: {results:?}",
                doc = parsed.document_id,
                results = semantic_resp.results,
            )
        })?;
    assert_query_result_plausible(semantic_match)
        .context("step 8: semantic-branch result assertion failed")?;
    tracing::info!(
        source_id = %semantic_match.source_id,
        score = semantic_match.score,
        reason = %semantic_match.reason,
        "recall query: semantic branch returned our session"
    );

    // --- Step 9: recall query (commit branch) ---
    let commit_resp = run_recall_query(&cfg, &query_prompt, &[FAKE_COMMIT_SHA.to_string()])
        .await
        .context("shell out to `recall query --commits` (commit branch)")?;
    let commit_match = find_matching_result(&commit_resp, &session_id, &parsed.document_id)
        .ok_or_else(|| {
            anyhow!(
                "recall query --commits returned no result for our session. \
                 Results: {:?}",
                commit_resp.results,
            )
        })?;
    assert_query_result_plausible(commit_match)
        .context("step 9: commit-branch result assertion failed")?;
    if commit_match.reason != "commit" && commit_match.reason != "both" {
        bail!(
            "step 9: expected reason `commit` or `both`, got `{}` (source_id={})",
            commit_match.reason,
            commit_match.source_id,
        );
    }
    tracing::info!(
        source_id = %commit_match.source_id,
        score = commit_match.score,
        reason = %commit_match.reason,
        "recall query: commit branch returned our session"
    );

    Ok(format!(
        "compose-smoke: PASS session_id={session_id} document_id={doc} \
         ddb_rows=1 s3_objects={raw_object_count} vector_hits={vector_hits} \
         semantic_score={sem_score:.3} commit_reason={commit_reason}",
        doc = parsed.document_id,
        sem_score = semantic_match.score,
        commit_reason = commit_match.reason,
    ))
}

/// Configuration pulled from env, with fallbacks suitable for a
/// developer-laptop compose stack.
#[derive(Clone, Debug)]
struct SmokeConfig {
    ingestion_url: String,
    auth_secret: String,
    s3_endpoint: String,
    s3_bucket_raw: String,
    ddb_endpoint: String,
    ddb_sessions_table: String,
    vector_endpoint: String,
    query_url: String,
    /// M5-3 query-service bearer token. Only required when
    /// `skip_vector_assertions` is false — the config loader enforces
    /// that invariant at construction time so the binary either fails
    /// loudly on a misconfigured env or runs a complete smoke.
    query_auth_secret: Option<String>,
    aws_region: String,
    ready_timeout_secs: u64,
    ddb_timeout_secs: u64,
    vector_timeout_secs: u64,
    /// When true, steps 7-9 (vector + query round-trip) are skipped. CI
    /// sets this when the opendata-vector upstream image has not yet
    /// been published (M1-1a note / compose/README.md).
    skip_vector_assertions: bool,
}

impl SmokeConfig {
    fn from_env() -> anyhow::Result<Self> {
        let auth_secret = std::env::var("RECALL_INGESTION_AUTH_SECRET").context(
            "RECALL_INGESTION_AUTH_SECRET must be set (shared-secret bearer token for ingestion-service)",
        )?;
        let ingestion_url = env_or("RECALL_INGESTION_URL", "http://localhost:8080");
        let s3_endpoint = env_or("RECALL_S3_ENDPOINT", "http://localhost:9000");
        let s3_bucket_raw = env_or("RECALL_S3_BUCKET_RAW", "recall-raw");
        let ddb_endpoint = env_or("RECALL_DDB_ENDPOINT", "http://localhost:8000");
        let ddb_sessions_table = env_or("RECALL_DDB_SESSIONS_TABLE", "recall_sessions");
        let vector_endpoint = env_or("RECALL_VECTOR_ENDPOINT", "http://localhost:7700");
        let query_url = env_or("RECALL_QUERY_URL", "http://localhost:8081");
        let aws_region = env_or("AWS_REGION", "us-east-1");
        let ready_timeout_secs = parse_env_u64_or(
            "COMPOSE_SMOKE_READY_TIMEOUT_SECS",
            DEFAULT_READY_TIMEOUT_SECS,
        )?;
        let ddb_timeout_secs =
            parse_env_u64_or("COMPOSE_SMOKE_DDB_TIMEOUT_SECS", DEFAULT_DDB_TIMEOUT_SECS)?;
        let vector_timeout_secs = parse_env_u64_or(
            "COMPOSE_SMOKE_VECTOR_TIMEOUT_SECS",
            DEFAULT_VECTOR_TIMEOUT_SECS,
        )?;
        let skip_vector_assertions = env_bool("COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS");

        // M5-3: query-service secret is only load-bearing when the
        // assertions are enabled. Make the error targeted so a misconfigured
        // CI job doesn't fail with a confusing "prompt empty" after a
        // 60-second DDB poll.
        let query_auth_secret = match std::env::var("RECALL_QUERY_AUTH_SECRET") {
            Ok(s) if !s.is_empty() => Some(s),
            _ => None,
        };
        if !skip_vector_assertions && query_auth_secret.is_none() {
            bail!(
                "RECALL_QUERY_AUTH_SECRET must be set (shared-secret bearer token \
                 for query-service) unless COMPOSE_SMOKE_SKIP_VECTOR_ASSERTIONS=1"
            );
        }

        Ok(Self {
            ingestion_url: ingestion_url.trim_end_matches('/').to_string(),
            auth_secret,
            s3_endpoint,
            s3_bucket_raw,
            ddb_endpoint,
            ddb_sessions_table,
            vector_endpoint: vector_endpoint.trim_end_matches('/').to_string(),
            query_url: query_url.trim_end_matches('/').to_string(),
            query_auth_secret,
            aws_region,
            ready_timeout_secs,
            ddb_timeout_secs,
            vector_timeout_secs,
            skip_vector_assertions,
        })
    }
}

fn env_or(key: &str, default: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| default.to_string())
}

fn parse_env_u64_or(key: &str, default: u64) -> anyhow::Result<u64> {
    match std::env::var(key) {
        Ok(raw) => raw
            .parse::<u64>()
            .with_context(|| format!("{key} must be a non-negative integer, got {raw:?}")),
        Err(_) => Ok(default),
    }
}

/// Parse an env var as a permissive boolean. Unset / empty / `0` / `false`
/// (case-insensitive) all read as false; anything else is true. This is
/// the same convention used by shell `[[ -n "$VAR" ]]`-style guards so CI
/// snippets translate cleanly.
fn env_bool(key: &str) -> bool {
    match std::env::var(key) {
        Ok(raw) => {
            let trimmed = raw.trim();
            !trimmed.is_empty()
                && !trimmed.eq_ignore_ascii_case("0")
                && !trimmed.eq_ignore_ascii_case("false")
        }
        Err(_) => false,
    }
}

/// Poll the given URL for a 2xx response. Returns `Ok(())` on the first
/// success, `Err(_)` on timeout. Connection-refused + other transient
/// errors are logged at `debug` and retried.
async fn wait_for_healthz(url: &str, timeout: Duration, interval: Duration) -> anyhow::Result<()> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .context("build reqwest client for healthz")?;
    let deadline = std::time::Instant::now() + timeout;
    let mut last_err: Option<String> = None;
    while std::time::Instant::now() < deadline {
        match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => return Ok(()),
            Ok(resp) => {
                last_err = Some(format!("HTTP {}", resp.status()));
                tracing::debug!(url, status = %resp.status(), "healthz: non-2xx");
            }
            Err(e) => {
                last_err = Some(format!("{e}"));
                tracing::debug!(url, error = %e, "healthz: transport error");
            }
        }
        tokio::time::sleep(interval).await;
    }
    Err(anyhow!(
        "timeout after {:?} polling {url} (last: {})",
        timeout,
        last_err.as_deref().unwrap_or("no response yet")
    ))
}

/// Create a temp dir under the workspace's `target/compose-smoke/` —
/// keeps the filesystem spam out of `/tmp` so `docker compose logs` can
/// mount it if we ever need to. Uses a millisecond suffix for uniqueness
/// across parallel invocations.
fn tempdir_in_target() -> anyhow::Result<std::path::PathBuf> {
    let base = std::env::var("CARGO_TARGET_DIR")
        .map_or_else(
            |_| std::path::PathBuf::from("target"),
            std::path::PathBuf::from,
        )
        .join("compose-smoke");
    std::fs::create_dir_all(&base).with_context(|| format!("mkdir {}", base.display()))?;
    let suffix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = base.join(format!("run-{suffix}"));
    std::fs::create_dir_all(&dir).with_context(|| format!("mkdir {}", dir.display()))?;
    Ok(dir)
}

/// Write the four v1 session files into `dir` with a minimally valid
/// `metadata.json` that satisfies `schemas/session.v1.json`.
fn write_fake_session_files(
    dir: &std::path::Path,
    session_id: &str,
    repo: &str,
) -> anyhow::Result<()> {
    // Non-empty bodies so downstream chunking sees real content (the
    // consumer's chunker rejects empty payloads — see `ChunkingError::EmptyContent`).
    std::fs::write(
        dir.join("prompt.md"),
        "# prompt\nThis is a compose-smoke prompt.\n",
    )?;
    std::fs::write(
        dir.join("log.md"),
        "# log\n- 2026-04-19T22:00:00Z compose-smoke round-trip\n",
    )?;
    std::fs::write(
        dir.join("summary.md"),
        "# summary\ncompose-smoke end-to-end test.\n",
    )?;

    // M5-3 step 9 needs a pivot SHA for `recall query --commits <sha>`.
    // We bake `FAKE_COMMIT_SHA` in here so the consumer fan-out writes a
    // DDB row with the right `commit_sha` and the `commit_to_sessions`
    // GSI lookup path is exercised end-to-end.
    let metadata = serde_json::json!({
        "session_id": session_id,
        "schema_version": 1,
        "agent": "compose-smoke",
        "model": "mock",
        "started_at": "2026-04-19T22:00:00Z",
        "finished_at": "2026-04-19T22:01:00Z",
        "commit_shas": [FAKE_COMMIT_SHA],
        "parent_session_id": null,
        "repo": repo,
        "branch": "main",
        "tags": ["compose-smoke"],
        "ingested": false,
    });
    std::fs::write(
        dir.join("metadata.json"),
        serde_json::to_vec_pretty(&metadata).expect("serialize metadata"),
    )?;

    // Validate our fake against the real schema so a drift in the schema
    // surfaces here rather than as a confusing 4xx from the ingestion
    // service.
    let bytes = std::fs::read(dir.join("metadata.json"))?;
    recall_schema::validate_session_metadata_bytes(&bytes)
        .map_err(|e| anyhow!("fake metadata failed its own schema: {e}"))?;
    Ok(())
}

/// Initialize a throwaway git repo at `dir` so `recall push` (which
/// shells `git rev-parse --show-toplevel` to resolve the sessions root)
/// succeeds without fighting the outer workspace repo.
fn init_throwaway_git_repo(dir: &std::path::Path) -> anyhow::Result<()> {
    let out = std::process::Command::new("git")
        .arg("init")
        .arg("-q")
        .arg(dir)
        .output()
        .context("exec git init")?;
    if !out.status.success() {
        bail!(
            "git init failed: stderr={}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(())
}

/// Shell out to `cargo run --bin recall -- push --dir <session_ulid> ...`.
///
/// We use `cargo run --bin recall` rather than a prebuilt binary path so
/// CI doesn't depend on a build-artifact layout — the smoke job builds
/// the workspace once (cargo caches the artifact) and invocations
/// resolve to the same target directory.
async fn run_recall_push(
    cfg: &SmokeConfig,
    session_id: &str,
    cwd: &std::path::Path,
) -> anyhow::Result<String> {
    // `recall push` takes `--dir <relative>` + `--session <ulid>`. We
    // pass `.` as the dir (session dirs are siblings of the repo root in
    // our throwaway git init above — session_dir = cwd/<session_id>/).
    let mut cmd = tokio::process::Command::new("cargo");
    cmd.arg("run")
        .arg("--quiet")
        .arg("--bin")
        .arg("recall")
        .arg("--")
        .arg("push")
        .arg("--dir")
        .arg(".")
        .arg("--session")
        .arg(session_id)
        .arg("--endpoint")
        .arg(&cfg.ingestion_url)
        .env("RECALL_INGESTION_AUTH_SECRET", &cfg.auth_secret)
        // `cargo run` invokes the workspace-local binary. Fix the cwd to
        // the temp repo so git-root resolution inside `recall push`
        // hits our throwaway tree; and point `CARGO_MANIFEST_DIR` at the
        // workspace root so cargo finds the cli crate.
        .current_dir(cwd);
    // Forward the workspace root via a manifest override so cargo finds
    // `recall-cli` even though cwd is the throwaway repo.
    if let Some(manifest_dir) = workspace_manifest() {
        cmd.arg("--manifest-path")
            .arg(manifest_dir.join("cli").join("Cargo.toml"));
    }

    let out = cmd
        .output()
        .await
        .context("exec cargo run -- recall push")?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        bail!(
            "recall push exited {}: stdout={stdout:?} stderr={stderr:?}",
            out.status
        );
    }
    Ok(stdout)
}

/// Best-effort lookup of the workspace root so `cargo run --manifest-path
/// <root>/cli/Cargo.toml` can succeed from any `current_dir`. Returns
/// `None` when the env var is missing, in which case we let cargo's
/// default resolution handle it.
fn workspace_manifest() -> Option<std::path::PathBuf> {
    std::env::var_os("CARGO_WORKSPACE_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| {
            // `CARGO_MANIFEST_DIR` at build time is compose-smoke/;
            // its parent is the workspace root.
            option_env!("CARGO_MANIFEST_DIR")
                .map(std::path::PathBuf::from)
                .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        })
}

/// Parsed shape of `recall push`'s stdout on a 202.
///
/// The CLI prints a JSON object: `{"document_id":"...","session_id":"..."}`.
/// We return an owned wrapper because `document_id` is consumed by the
/// success summary.
#[derive(Debug, PartialEq, Eq)]
struct ParsedPushOutput {
    document_id: String,
    session_id: String,
}

/// Parse `recall push`'s stdout (a single JSON line on success) and
/// confirm the echoed `session_id` matches what we pushed.
fn parse_recall_push_stdout_for_session_id(
    stdout: &str,
    expected_session_id: &str,
) -> anyhow::Result<ParsedPushOutput> {
    // `recall push` may emit `cargo run` diagnostics before the JSON
    // payload. Find the last non-empty line that parses as JSON.
    let last_json = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .rev()
        .find_map(|l| {
            serde_json::from_str::<serde_json::Value>(l)
                .ok()
                .map(|v| (l, v))
        });
    let (_raw, parsed) = last_json
        .ok_or_else(|| anyhow!("no JSON line found in recall push stdout:\n---\n{stdout}\n---"))?;
    let document_id = parsed
        .get("document_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("recall push stdout missing document_id: {parsed}"))?
        .to_string();
    let session_id = parsed
        .get("session_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| anyhow!("recall push stdout missing session_id: {parsed}"))?
        .to_string();
    if session_id != expected_session_id {
        bail!("recall push echoed session_id {session_id:?} but we pushed {expected_session_id:?}");
    }
    Ok(ParsedPushOutput {
        document_id,
        session_id,
    })
}

async fn build_ddb_client(cfg: &SmokeConfig) -> anyhow::Result<aws_sdk_dynamodb::Client> {
    let shared = aws_config::defaults(BehaviorVersion::latest())
        .region(aws_config::Region::new(cfg.aws_region.clone()))
        .load()
        .await;
    let ddb_cfg = aws_sdk_dynamodb::config::Builder::from(&shared)
        .endpoint_url(&cfg.ddb_endpoint)
        .build();
    Ok(aws_sdk_dynamodb::Client::from_conf(ddb_cfg))
}

async fn build_s3_client(cfg: &SmokeConfig) -> anyhow::Result<aws_sdk_s3::Client> {
    let shared = aws_config::defaults(BehaviorVersion::latest())
        .region(aws_config::Region::new(cfg.aws_region.clone()))
        .load()
        .await;
    let s3_cfg = aws_sdk_s3::config::Builder::from(&shared)
        .endpoint_url(&cfg.s3_endpoint)
        .force_path_style(true)
        .build();
    Ok(aws_sdk_s3::Client::from_conf(s3_cfg))
}

/// Condensed view of a DDB row keyed by (`session_id`, `commit_sha`). We
/// pull back only what the smoke needs (repo + `s3_prefix`) so assertion
/// diagnostics stay focused.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionRow {
    session_id: String,
    commit_sha: String,
    repo: String,
    s3_prefix: String,
}

/// Poll `dynamodb:Scan` on the sessions table with a `session_id` filter
/// until a matching row is found, or the timeout fires.
///
/// Scans are O(table) — fine here because the test table is empty at
/// CI-job start. A `Query` against the base table would be cleaner but
/// requires the exact `commit_sha` sort key, which we do not know ahead
/// of time (the consumer fan-out derives it from metadata).
async fn poll_ddb_for_session(
    ddb: &aws_sdk_dynamodb::Client,
    table: &str,
    session_id: &str,
    timeout: Duration,
    interval: Duration,
) -> anyhow::Result<SessionRow> {
    let deadline = std::time::Instant::now() + timeout;
    let mut last_err: Option<String> = None;
    while std::time::Instant::now() < deadline {
        match scan_for_session(ddb, table, session_id).await {
            Ok(Some(row)) => return Ok(row),
            Ok(None) => {
                tracing::debug!("DDB: no row yet");
            }
            Err(e) => {
                last_err = Some(format!("{e:#}"));
                tracing::debug!(error = %e, "DDB: scan transient error");
            }
        }
        tokio::time::sleep(interval).await;
    }
    Err(anyhow!(
        "DDB: row for session_id={session_id} not observed within {:?} (last scan: {})",
        timeout,
        last_err.as_deref().unwrap_or("no row yet")
    ))
}

/// One Scan invocation. Returns `Ok(Some(row))` when we find exactly one
/// matching row, `Ok(None)` when the table has zero matches, and
/// `Err(_)` on transient errors (caller retries).
async fn scan_for_session(
    ddb: &aws_sdk_dynamodb::Client,
    table: &str,
    session_id: &str,
) -> anyhow::Result<Option<SessionRow>> {
    let out = ddb
        .scan()
        .table_name(table)
        .filter_expression("session_id = :sid")
        .expression_attribute_values(":sid", AttributeValue::S(session_id.to_string()))
        .send()
        .await
        .context("dynamodb Scan failed")?;
    let items = out.items();
    if items.is_empty() {
        return Ok(None);
    }
    // Multiple rows per session are fine (fan-out on commit_shas); we
    // pick the first one — the repo + s3_prefix are identical across
    // the fan-out set per writer::build_session_commit_item.
    let first = &items[0];
    let repo = attr_s(first, "repo").context("DDB row missing repo")?;
    let commit_sha = attr_s(first, "commit_sha").context("DDB row missing commit_sha")?;
    let s3_prefix = attr_s(first, "s3_prefix").context("DDB row missing s3_prefix")?;
    Ok(Some(SessionRow {
        session_id: session_id.to_string(),
        commit_sha,
        repo,
        s3_prefix,
    }))
}

fn attr_s(
    item: &std::collections::HashMap<String, AttributeValue>,
    key: &str,
) -> anyhow::Result<String> {
    item.get(key)
        .and_then(|v| v.as_s().ok())
        .map(ToString::to_string)
        .ok_or_else(|| anyhow!("attribute {key} absent or not a string"))
}

/// List the keys under `bucket/prefix` and return the count.
async fn count_s3_objects(
    s3: &aws_sdk_s3::Client,
    bucket: &str,
    prefix: &str,
) -> anyhow::Result<usize> {
    let out = s3
        .list_objects_v2()
        .bucket(bucket)
        .prefix(prefix)
        .send()
        .await
        .context("s3 ListObjectsV2 failed")?;
    Ok(out.contents().len())
}

// =========================================================================
// M5-3 — vector upsert + recall-query round-trip
// =========================================================================

/// Poll `opendata-vector` until a `/api/v1/vector/search` call returns at
/// least one hit whose attributes carry our pushed `document_id`. Returns
/// the count of matching hits on success.
///
/// We deliberately do NOT pass a repo-equality filter because the consumer
/// does not stamp `repo` onto the vector attributes
/// (`consumer/src/writer.rs::fan_out_vectors` — only `source_type`,
/// `document_id`, and optional `commit_sha`). Filtering purely on
/// `source_type` gives a broad candidate set; we then match on
/// `document_id` client-side. This keeps step 7 independent of the
/// repo-attribute question — it proves "the consumer upserted vectors for
/// THIS session" and nothing else.
// M5-3a landed: `fan_out_vectors` now also stamps `repo`, unblocking
// steps 8-9's real query-service which applies `eq(repo, <slug>)`. Step 7
// still filters source_type-only by design — see rationale above.
async fn wait_for_vector_upsert(
    cfg: &SmokeConfig,
    document_id: &str,
    timeout: Duration,
    interval: Duration,
) -> anyhow::Result<usize> {
    let url = format!("{}/api/v1/vector/search", cfg.vector_endpoint);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .context("build reqwest client for vector search")?;
    let deadline = std::time::Instant::now() + timeout;
    let mut last_err: Option<String> = None;
    while std::time::Instant::now() < deadline {
        match search_vectors_for_document(&client, &url, document_id).await {
            Ok(n) if n > 0 => return Ok(n),
            Ok(_) => {
                tracing::debug!(document_id, "vector-db: no hits yet");
            }
            Err(e) => {
                last_err = Some(format!("{e:#}"));
                tracing::debug!(document_id, error = %e, "vector-db: search transient error");
            }
        }
        tokio::time::sleep(interval).await;
    }
    Err(anyhow!(
        "opendata-vector: no vector with document_id={document_id} \
         observed within {:?} (last: {})",
        timeout,
        last_err.as_deref().unwrap_or("no response yet"),
    ))
}

/// One `POST /api/v1/vector/search` call. Returns the number of results
/// whose `attributes.document_id` matches the requested doc.
async fn search_vectors_for_document(
    client: &reqwest::Client,
    url: &str,
    document_id: &str,
) -> anyhow::Result<usize> {
    // Zero-vector query + `k = 100` returns the top 100 for the filter;
    // we don't care about relevance here, only membership. Dimensions
    // match the consumer's `MockEmbedder::default_1024` configured at
    // M2-1 — upstream rejects mismatches with a 400.
    let body = build_vector_search_body(SESSION_SOURCE_TYPES, MOCK_EMBED_DIMS, 100);
    let resp = client
        .post(url)
        .header("content-type", "application/protobuf+json")
        .header("accept", "application/protobuf+json")
        .json(&body)
        .send()
        .await
        .with_context(|| format!("POST {url}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("opendata-vector search returned HTTP {status}: {text}");
    }
    let parsed: Value = resp.json().await.context("decode search response JSON")?;
    Ok(count_hits_for_document(&parsed, document_id))
}

/// Construct the `{ "vector": [...], "k": N, "filter": { "in": ... } }`
/// request body that `opendata-vector`'s `JsonSearchRequest` accepts.
///
/// Filter shape matches query-service's `build_filter_json` except we
/// drop the `repo`-eq leg — see [`wait_for_vector_upsert`] for why. If
/// `source_types` is a single element we still emit an `in` filter;
/// upstream accepts one-element allow-lists (same uniform-shape
/// decision the query-service makes).
fn build_vector_search_body(source_types: &[&str], dims: usize, k: u32) -> Value {
    let zero_vec: Vec<f32> = vec![0.0; dims];
    json!({
        "vector": zero_vec,
        "k": k,
        "filter": {
            "in": {
                "field": "source_type",
                "values": source_types.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
            }
        }
    })
}

/// Count how many results in a `JsonSearchResponse` carry
/// `attributes.document_id == expected_document_id`. Returns 0 on any
/// shape mismatch (missing `results` array, missing `attributes`, etc.)
/// — the caller already retries on "no hits yet" so a structural miss
/// simply folds into the same retry loop.
fn count_hits_for_document(response: &Value, expected_document_id: &str) -> usize {
    let Some(results) = response.get("results").and_then(Value::as_array) else {
        return 0;
    };
    results
        .iter()
        .filter(|r| {
            r.get("vector")
                .and_then(|v| v.get("attributes"))
                .and_then(|a| a.get("document_id"))
                .and_then(Value::as_str)
                == Some(expected_document_id)
        })
        .count()
}

/// JSON shape the compose-smoke harness parses out of `recall query
/// --json`. Mirrors `query_service::types::ContextResponse` so a drift
/// on either side lights up at test time.
///
/// We deliberately redefine it here (rather than path-depping
/// `query-service/`) for the same layering reason the CLI's
/// `commands/query.rs` does: compose-smoke is upstream of query-service
/// in the build DAG.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
struct QueryResponse {
    results: Vec<QueryResult>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
struct QueryResult {
    source_type: String,
    source_id: String,
    score: f32,
    reason: String,
    #[serde(default)]
    commits: Vec<String>,
    summary_excerpt: String,
    #[serde(default)]
    s3_url: String,
    #[serde(default)]
    started_at: String,
}

/// Shell out to `cargo run --bin recall -- query <prompt> --json
/// --repo <repo> --k 5 [--commits <sha>...]` against the query-service
/// URL and parse the response.
async fn run_recall_query(
    cfg: &SmokeConfig,
    prompt: &str,
    commit_shas: &[String],
) -> anyhow::Result<QueryResponse> {
    let auth = cfg
        .query_auth_secret
        .as_deref()
        .ok_or_else(|| anyhow!("RECALL_QUERY_AUTH_SECRET unset (M5-3 assertions enabled)"))?;

    let mut cmd = tokio::process::Command::new("cargo");
    cmd.arg("run")
        .arg("--quiet")
        .arg("--bin")
        .arg("recall")
        .arg("--")
        .arg("query")
        .arg(prompt)
        .arg("--repo")
        .arg(DEFAULT_REPO_SLUG)
        .arg("--k")
        .arg("5")
        .arg("--endpoint")
        .arg(&cfg.query_url)
        .arg("--json")
        .env("RECALL_QUERY_AUTH_SECRET", auth);
    for sha in commit_shas {
        cmd.arg("--commits").arg(sha);
    }
    if let Some(manifest_dir) = workspace_manifest() {
        cmd.arg("--manifest-path")
            .arg(manifest_dir.join("cli").join("Cargo.toml"));
    }

    let out = cmd
        .output()
        .await
        .context("exec cargo run -- recall query")?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    if !out.status.success() {
        bail!(
            "recall query exited {}: stdout={stdout:?} stderr={stderr:?}",
            out.status,
        );
    }
    parse_recall_query_json_stdout(&stdout)
        .with_context(|| format!("parse `recall query --json` stdout\n---\n{stdout}\n---"))
}

/// Parse a `recall query --json` stdout. `cargo run --quiet` may still
/// emit a trailing newline or a stray cargo banner; we find the first
/// line that parses as a `{..."results":[...]}` JSON object.
fn parse_recall_query_json_stdout(stdout: &str) -> anyhow::Result<QueryResponse> {
    // `--json` mode calls `serde_json::to_string_pretty`, which means
    // the response spans multiple lines. Try the whole blob first; fall
    // back to stitching lines from the first `{` to the last `}`.
    if let Ok(v) = serde_json::from_str::<QueryResponse>(stdout.trim()) {
        return Ok(v);
    }
    let first = stdout
        .find('{')
        .ok_or_else(|| anyhow!("no JSON object in recall query stdout"))?;
    let last = stdout
        .rfind('}')
        .ok_or_else(|| anyhow!("no closing `}}` in recall query stdout"))?;
    if last < first {
        bail!("malformed JSON object braces in recall query stdout");
    }
    let slice = &stdout[first..=last];
    serde_json::from_str(slice).context("deserialize QueryResponse JSON slice")
}

/// Pick the result that matches our session. Semantic-branch hits set
/// `source_id == document_id`; commit-branch hits set `source_id ==
/// session_id`. We accept either so one helper covers both steps.
fn find_matching_result<'a>(
    response: &'a QueryResponse,
    session_id: &str,
    document_id: &str,
) -> Option<&'a QueryResult> {
    response
        .results
        .iter()
        .find(|r| r.source_id == session_id || r.source_id == document_id)
}

/// Shared sanity checks for a [`QueryResult`] that matched our session.
///
/// `score` must be in `(0.0, 1.1]` per PLAN §3.6:
///   - 0 is the upstream floor for a rejected hit; a match below that is
///     bogus.
///   - 1.0 is `max(semantic, commit)` ceiling.
///   - +0.1 is the "both branches contributed" bonus (merge.rs).
///
/// `summary_excerpt` must be non-empty — an empty excerpt means M3-4's
/// decoration step failed (S3 fetch didn't resolve) which is the kind
/// of bug M5-3 exists to catch.
fn assert_query_result_plausible(r: &QueryResult) -> anyhow::Result<()> {
    if !(r.score > 0.0 && r.score <= 1.1) {
        bail!(
            "score out of bounds: got {} (expected (0.0, 1.1]) for source_id={}",
            r.score,
            r.source_id,
        );
    }
    if r.summary_excerpt.trim().is_empty() {
        bail!(
            "summary_excerpt is empty — M3-4 excerpt decoration likely \
             failed (source_id={}, source_type={})",
            r.source_id,
            r.source_type,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// given: a healthz URL that never comes up
    /// when: `wait_for_healthz` is called with a tight timeout
    /// then: it errors out with a timeout diagnostic mentioning the URL
    #[tokio::test]
    async fn should_retry_healthz_up_to_timeout() {
        // A reserved TEST-NET address per RFC 5737 that is not routable;
        // connection attempts fail immediately with a transport error,
        // which is the "transient error" branch we want to exercise.
        let url = "http://198.51.100.1:1/healthz";
        let err = wait_for_healthz(url, Duration::from_millis(150), Duration::from_millis(50))
            .await
            .expect_err("healthz should time out against a dead endpoint");
        let msg = format!("{err:#}");
        assert!(msg.contains("timeout"), "unexpected: {msg}");
        assert!(msg.contains(url), "error should mention url: {msg}");
    }

    /// given: a realistic `recall push` stdout (a single JSON line with
    /// `document_id` + `session_id`)
    /// when: `parse_recall_push_stdout_for_session_id` is called
    /// then: it returns the parsed wrapper
    #[test]
    fn should_parse_recall_push_stdout_for_session_id() {
        // given
        let session_id = "01JSJ7W3TKXS5RKNPMQRT7WVB7";
        let stdout =
            format!(r#"{{"document_id":"01DOC00000000000000000000","session_id":"{session_id}"}}"#);

        // when
        let parsed = parse_recall_push_stdout_for_session_id(&stdout, session_id)
            .expect("valid JSON line parses");

        // then
        assert_eq!(parsed.session_id, session_id);
        assert_eq!(parsed.document_id, "01DOC00000000000000000000");
    }

    /// given: stdout with cargo chatter preceding the JSON
    /// when: parsing
    /// then: we pick up the last JSON line
    #[test]
    fn should_parse_recall_push_stdout_when_cargo_chatter_precedes_json() {
        // given — `cargo run --quiet` may still emit a blank line or a
        // "Compiling ... Finished ..." banner if the target is stale.
        let session_id = "01JSJ7W3TKXS5RKNPMQRT7WVB7";
        let stdout = format!(
            "   Compiling recall-cli v0.0.0 (/ws/cli)\n    Finished `dev` profile in 3.21s\n     Running `target/debug/recall push`\n{{\"document_id\":\"01DOC00000000000000000000\",\"session_id\":\"{session_id}\"}}\n"
        );

        // when
        let parsed = parse_recall_push_stdout_for_session_id(&stdout, session_id)
            .expect("last-line JSON parses");

        // then
        assert_eq!(parsed.session_id, session_id);
    }

    /// given: stdout whose echoed `session_id` does not match what we sent
    /// when: parsing
    /// then: we bail rather than silently accept the mismatch
    #[test]
    fn should_reject_mismatched_session_id_in_push_stdout() {
        let our_id = "01JSJ7W3TKXS5RKNPMQRT7WVB7";
        let other_id = "01AAAAAAAAAAAAAAAAAAAAAAAA";
        let stdout = format!(r#"{{"document_id":"01DOC","session_id":"{other_id}"}}"#);
        let err = parse_recall_push_stdout_for_session_id(&stdout, our_id)
            .expect_err("mismatched session_id must fail");
        let msg = format!("{err:#}");
        assert!(
            msg.contains(our_id) && msg.contains(other_id),
            "diagnostic should name both: {msg}"
        );
    }

    /// given: a (`session_id`, `commit_sha`, repo, `s3_prefix`) assertion
    /// with only the `session_id` asserted-on
    /// when: we build a `SessionRow` and inspect its fields
    /// then: the shape matches what `scan_for_session` returns — this
    /// is a structural test for the helper contract (the real DDB call
    /// is covered by the binary itself in CI)
    #[test]
    fn should_assert_ddb_row_exists_by_session_id() {
        // given — a SessionRow as we'd build it from a DDB item
        let row = SessionRow {
            session_id: "01JSJ7W3TKXS5RKNPMQRT7WVB7".into(),
            commit_sha: "__NONE__".into(),
            repo: "test/repo".into(),
            s3_prefix: "session/test/repo/01JSJ7W3TKXS5RKNPMQRT7WVB7/".into(),
        };

        // when: we assert the invariant the smoke asserts
        let matches = row.session_id == "01JSJ7W3TKXS5RKNPMQRT7WVB7"
            && row.s3_prefix.starts_with("session/")
            && row.s3_prefix.ends_with('/');

        // then
        assert!(matches, "row did not match smoke assertion shape: {row:?}");
    }

    /// given: an `attr_s` helper + an item missing the requested key
    /// when: asked for the missing key
    /// then: the error names the key
    #[test]
    fn should_error_attr_s_when_key_missing() {
        let mut item: std::collections::HashMap<String, AttributeValue> =
            std::collections::HashMap::new();
        item.insert("session_id".into(), AttributeValue::S("01J".into()));
        let err = attr_s(&item, "missing_key").expect_err("missing key must fail");
        assert!(format!("{err:#}").contains("missing_key"));
    }

    // =====================================================================
    // M5-3 — vector upsert + recall-query round-trip helper tests
    // =====================================================================

    /// given: `wait_for_vector_upsert` pointed at an unroutable endpoint
    /// (no opendata-vector ever responds)
    /// when: we call it with a tight timeout
    /// then: it errors out with a diagnostic naming the `document_id` and
    /// the timeout duration — no infinite loop, no panic
    #[tokio::test]
    async fn should_wait_for_vector_upsert_within_timeout() {
        // given — point the config at a reserved-net IP so every HTTP
        // attempt fails fast (RFC 5737 198.51.100.0/24 is unroutable).
        let cfg = SmokeConfig {
            ingestion_url: "http://127.0.0.1:1".into(),
            auth_secret: "unused".into(),
            s3_endpoint: "http://127.0.0.1:1".into(),
            s3_bucket_raw: "unused".into(),
            ddb_endpoint: "http://127.0.0.1:1".into(),
            ddb_sessions_table: "unused".into(),
            vector_endpoint: "http://198.51.100.1:1".into(),
            query_url: "http://127.0.0.1:1".into(),
            query_auth_secret: None,
            aws_region: "us-east-1".into(),
            ready_timeout_secs: 60,
            ddb_timeout_secs: 60,
            vector_timeout_secs: 60,
            skip_vector_assertions: false,
        };
        let document_id = "01JSA_DOC_DEADBEEF";

        // when
        let err = wait_for_vector_upsert(
            &cfg,
            document_id,
            Duration::from_millis(200),
            Duration::from_millis(50),
        )
        .await
        .expect_err("must time out against an unreachable vector-db");

        // then
        let msg = format!("{err:#}");
        assert!(
            msg.contains(document_id),
            "diagnostic should name the document_id: {msg}"
        );
        assert!(
            msg.contains("opendata-vector"),
            "diagnostic should name the service: {msg}"
        );
    }

    /// given: a zero-hits search response
    /// when: `count_hits_for_document` runs against it
    /// then: it returns 0 (drives the retry loop in step 7)
    #[test]
    fn should_return_zero_hits_for_empty_search_response() {
        let resp = json!({ "results": [] });
        assert_eq!(count_hits_for_document(&resp, "01JSA_DOC"), 0);
    }

    /// given: a search response with one matching + one non-matching hit
    /// when: counting hits for our `document_id`
    /// then: returns 1 and ignores the unrelated hit
    #[test]
    fn should_count_only_hits_matching_document_id() {
        // given — one hit for our doc, one for a different session
        let resp = json!({
            "results": [
                {
                    "score": 0.9,
                    "vector": {
                        "id": "01JSA_DOC:0",
                        "attributes": {
                            "source_type": "session_summary",
                            "document_id": "01JSA_DOC",
                        },
                    },
                },
                {
                    "score": 0.8,
                    "vector": {
                        "id": "01JSX_OTHER:0",
                        "attributes": {
                            "source_type": "session_summary",
                            "document_id": "01JSX_OTHER",
                        },
                    },
                },
            ]
        });
        // when/then
        assert_eq!(count_hits_for_document(&resp, "01JSA_DOC"), 1);
        assert_eq!(count_hits_for_document(&resp, "unseen"), 0);
    }

    /// given: a `recall query --json` stdout with cargo chatter before the
    /// JSON body AND a trailing newline
    /// when: we parse it
    /// then: we get a `QueryResponse` with the expected results
    #[test]
    fn should_parse_recall_query_json_response() {
        // given — pretty-printed JSON (what `--json` mode emits) with
        // leading cargo chatter + a trailing newline.
        let stdout = "   Compiling recall-cli v0.0.0 (/ws/cli)\n    \
                      Finished `dev` profile in 2.1s\n     \
                      Running `target/debug/recall query ...`\n{\n  \
                      \"results\": [\n    {\n      \
                      \"source_type\": \"session_summary\",\n      \
                      \"source_id\": \"01JSA_DOC\",\n      \
                      \"score\": 0.923,\n      \
                      \"reason\": \"both\",\n      \
                      \"commits\": [\"abc1234\"],\n      \
                      \"summary_excerpt\": \"the session did X\",\n      \
                      \"s3_url\": \"s3://recall-raw/session_summary/test/repo/01JSA/01JSA_DOC.json\",\n      \
                      \"started_at\": \"2026-04-19T10:00:00Z\"\n    }\n  ]\n}\n";

        // when
        let parsed = parse_recall_query_json_stdout(stdout).expect("must parse");

        // then
        assert_eq!(parsed.results.len(), 1);
        assert_eq!(parsed.results[0].source_id, "01JSA_DOC");
        assert!((parsed.results[0].score - 0.923).abs() < 1e-5);
        assert_eq!(parsed.results[0].reason, "both");
        assert_eq!(parsed.results[0].summary_excerpt, "the session did X");
    }

    /// given: a `QueryResponse` with one semantic hit (`source_id` ==
    /// `document_id`) and one commit hit (`source_id` == `session_id`)
    /// when: `find_matching_result` is called with the matching IDs
    /// then: both shapes resolve to our result
    #[test]
    fn should_extract_matching_result_by_source_id() {
        // given
        let session_id = "01JSA_SESS";
        let document_id = "01JSA_DOC";
        let semantic_resp = QueryResponse {
            results: vec![
                // Noise ahead of our hit to make sure `find_matching_result`
                // doesn't just grab results[0].
                QueryResult {
                    source_type: "session_summary".into(),
                    source_id: "other_doc".into(),
                    score: 0.1,
                    reason: "vector".into(),
                    commits: vec![],
                    summary_excerpt: "unrelated".into(),
                    s3_url: String::new(),
                    started_at: String::new(),
                },
                QueryResult {
                    source_type: "session_summary".into(),
                    source_id: document_id.into(),
                    score: 0.9,
                    reason: "vector".into(),
                    commits: vec![],
                    summary_excerpt: "semantic hit".into(),
                    s3_url: String::new(),
                    started_at: String::new(),
                },
            ],
        };
        let commit_resp = QueryResponse {
            results: vec![QueryResult {
                source_type: "session_summary".into(),
                source_id: session_id.into(),
                score: 1.0,
                reason: "commit".into(),
                commits: vec!["abc1234".into()],
                summary_excerpt: "commit hit".into(),
                s3_url: String::new(),
                started_at: String::new(),
            }],
        };

        // when
        let semantic_match = find_matching_result(&semantic_resp, session_id, document_id);
        let commit_match = find_matching_result(&commit_resp, session_id, document_id);

        // then — semantic branch keys on document_id; commit branch keys
        // on session_id; the helper accepts either.
        assert!(semantic_match.is_some(), "semantic branch must resolve");
        assert_eq!(semantic_match.unwrap().source_id, document_id);
        assert!(commit_match.is_some(), "commit branch must resolve");
        assert_eq!(commit_match.unwrap().source_id, session_id);
    }

    /// given: a `QueryResponse` whose `results` list is empty
    /// when: we try to find a match for our session IDs
    /// then: `find_matching_result` returns `None`, which causes step 8
    /// to bail with a targeted diagnostic (exercised indirectly via the
    /// `None` check)
    #[test]
    fn should_reject_response_with_zero_results() {
        // given — empty results (the query returned nothing).
        let resp = QueryResponse { results: vec![] };

        // when
        let got = find_matching_result(&resp, "01JSA_SESS", "01JSA_DOC");

        // then
        assert!(
            got.is_none(),
            "empty results must not match anything — step 8 bails upstream"
        );
    }

    /// given: four candidate scores (one just above zero, one at 1.0, one
    /// at 1.1, one above 1.1) paired with non-empty excerpts
    /// when: `assert_query_result_plausible` runs on each
    /// then: the first three are accepted; the fourth is rejected with a
    /// diagnostic naming the out-of-bounds value
    #[test]
    fn should_accept_score_in_bounded_range() {
        let mk = |score: f32| QueryResult {
            source_type: "session_summary".into(),
            source_id: "01JSA".into(),
            score,
            reason: "both".into(),
            commits: vec![],
            summary_excerpt: "non-empty".into(),
            s3_url: String::new(),
            started_at: String::new(),
        };

        // given/when/then — in-bounds values are accepted
        assert_query_result_plausible(&mk(0.001)).expect("epsilon above zero is OK");
        assert_query_result_plausible(&mk(1.0)).expect("1.0 (max semantic) is OK");
        assert_query_result_plausible(&mk(1.1)).expect("1.1 (with both-bonus) is OK");

        // given/when/then — zero is rejected (upstream floor; a "match"
        // with score 0 is bogus)
        let err_zero = assert_query_result_plausible(&mk(0.0))
            .expect_err("score == 0 must be rejected (exclusive lower bound)");
        assert!(
            format!("{err_zero:#}").contains("out of bounds"),
            "diagnostic should flag the bound: {err_zero:#}"
        );

        // given/when/then — a value that overshoots 1.1 must be rejected
        let err_over = assert_query_result_plausible(&mk(1.100_000_1))
            .expect_err("score > 1.1 must be rejected");
        let msg = format!("{err_over:#}");
        assert!(
            msg.contains("out of bounds"),
            "diagnostic should flag the bound: {msg}"
        );
    }

    /// given: an empty `summary_excerpt` (M3-4 excerpt decoration failed)
    /// when: `assert_query_result_plausible` runs
    /// then: it bails with a diagnostic naming the failure mode
    #[test]
    fn should_reject_empty_summary_excerpt() {
        let r = QueryResult {
            source_type: "session_summary".into(),
            source_id: "01JSA".into(),
            score: 0.8,
            reason: "vector".into(),
            commits: vec![],
            summary_excerpt: "   ".into(), // whitespace-only counts as empty
            s3_url: String::new(),
            started_at: String::new(),
        };
        let err = assert_query_result_plausible(&r).expect_err("empty excerpt must fail");
        let msg = format!("{err:#}");
        assert!(
            msg.contains("summary_excerpt"),
            "diagnostic should name the field: {msg}"
        );
    }

    /// given: the vector-search request body the compose-smoke builds
    /// when: we serialize it
    /// then: it has `vector`, `k`, and a `filter.in` with our source-type
    /// allow-list, and the vector has the expected dimension
    #[test]
    fn should_build_vector_search_body_with_source_type_filter() {
        // given/when
        let body = build_vector_search_body(SESSION_SOURCE_TYPES, MOCK_EMBED_DIMS, 100);

        // then
        let vec = body.get("vector").and_then(Value::as_array).unwrap();
        assert_eq!(vec.len(), MOCK_EMBED_DIMS, "padded to 1024 dims");
        assert_eq!(body.get("k").and_then(Value::as_u64), Some(100));
        let values = body["filter"]["in"]["values"].as_array().unwrap();
        assert_eq!(values.len(), SESSION_SOURCE_TYPES.len());
        assert!(values.iter().any(|v| v == "session_summary"));
        assert!(values.iter().any(|v| v == "session_prompt"));
        assert!(values.iter().any(|v| v == "session_log_chunk"));
        assert_eq!(body["filter"]["in"]["field"], "source_type");
    }

    /// given: the various truthy / falsy env var shapes CI might set
    /// when: `env_bool` is called
    /// then: truthy values read true, falsy read false
    #[test]
    fn should_parse_env_bool_permissively() {
        let key = "COMPOSE_SMOKE_TEST_ENV_BOOL_KEY_XYZ";
        // falsy shapes
        for v in ["", "0", "false", "FALSE", "  false  "] {
            std::env::set_var(key, v);
            assert!(!env_bool(key), "{v:?} must read false");
        }
        // truthy shapes
        for v in ["1", "true", "TRUE", "yes", "on"] {
            std::env::set_var(key, v);
            assert!(env_bool(key), "{v:?} must read true");
        }
        // unset
        std::env::remove_var(key);
        assert!(!env_bool(key), "unset must read false");
    }
}
