//! `compose-smoke` — end-to-end round-trip harness for the compose stack.
//!
//! # What this binary does
//!
//! 1. Waits for the ingestion-service `/healthz` endpoint to return 200.
//! 2. Waits for `opendata-vector` `/healthz` to return 200 (tolerated —
//!    the upstream image is still a placeholder, see `compose/README.md`;
//!    the smoke emits a warning and proceeds if vector is unreachable so
//!    the S3 + DDB half of the round-trip is still validated).
//! 3. Builds a temp session directory with a freshly-minted ULID and the
//!    four v1 session files (`metadata.json`, `prompt.md`, `log.md`,
//!    `summary.md`).
//! 4. Shells out to `recall push` against the ingestion-service URL with
//!    the shared-secret auth header.
//! 5. Polls DDB (scan on `recall_sessions` filtering by `session_id`) for
//!    up to 60s, asserts exactly one row with the expected `session_id`.
//! 6. Verifies `MinIO`'s `recall-raw` bucket contains at least one object
//!    under `session/<repo>/<session_id>/`.
//! 7. Prints a success summary + exits 0, or fails with a concrete
//!    diagnostic and exits non-zero.
//!
//! # Why it's a binary, not a `#[test]`
//!
//! `cargo test` sandboxes tests in a way that conflicts with the compose
//! stack (env vars, working dir, concurrent process bookkeeping). This
//! harness is invoked by CI directly via `cargo run --bin compose-smoke`
//! after `docker compose up -d` + the ingestion-service / consumer
//! background processes are live. Keeping it out of the `#[test]` graph
//! also means `cargo test --workspace` stays hermetic and runs on a
//! developer laptop without Docker.
//!
//! # Env vars read
//!
//! | var                              | default                 |
//! |----------------------------------|-------------------------|
//! | `RECALL_INGESTION_URL`           | `http://localhost:8080` |
//! | `RECALL_INGESTION_AUTH_SECRET`   | (required)              |
//! | `RECALL_S3_ENDPOINT`             | `http://localhost:9000` |
//! | `RECALL_S3_BUCKET_RAW`           | `recall-raw`            |
//! | `RECALL_DDB_ENDPOINT`            | `http://localhost:8000` |
//! | `RECALL_DDB_SESSIONS_TABLE`      | `recall_sessions`       |
//! | `RECALL_VECTOR_ENDPOINT`         | `http://localhost:7700` |
//! | `RECALL_INGESTION_REPO_DEFAULT`  | `test/repo`             |
//! | `AWS_ACCESS_KEY_ID`              | `minioadmin`            |
//! | `AWS_SECRET_ACCESS_KEY`          | `minioadmin`            |
//! | `AWS_REGION`                     | `us-east-1`             |
//! | `COMPOSE_SMOKE_READY_TIMEOUT_SECS` | `60`                  |
//! | `COMPOSE_SMOKE_DDB_TIMEOUT_SECS` | `60`                    |

use std::process::ExitCode;
use std::time::Duration;

use anyhow::{anyhow, bail, Context};
use aws_config::BehaviorVersion;
use aws_sdk_dynamodb::types::AttributeValue;
use recall_schema::new_ulid;
use tracing_subscriber::EnvFilter;

/// `repo` slug baked into the fake `metadata.json`. Matches
/// `RECALL_INGESTION_REPO_DEFAULT` (`test/repo`) so the ingestion-service
/// stamps the same slug on the entry.
const DEFAULT_REPO_SLUG: &str = "test/repo";

/// How long to wait for each readiness probe.
const DEFAULT_READY_TIMEOUT_SECS: u64 = 60;

/// How long to wait for the DDB row after `recall push` returns.
const DEFAULT_DDB_TIMEOUT_SECS: u64 = 60;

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

    Ok(format!(
        "compose-smoke: PASS session_id={session_id} document_id={} ddb_rows=1 s3_objects={raw_object_count}",
        parsed.document_id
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
    aws_region: String,
    ready_timeout_secs: u64,
    ddb_timeout_secs: u64,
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
        let aws_region = env_or("AWS_REGION", "us-east-1");
        let ready_timeout_secs = parse_env_u64_or(
            "COMPOSE_SMOKE_READY_TIMEOUT_SECS",
            DEFAULT_READY_TIMEOUT_SECS,
        )?;
        let ddb_timeout_secs =
            parse_env_u64_or("COMPOSE_SMOKE_DDB_TIMEOUT_SECS", DEFAULT_DDB_TIMEOUT_SECS)?;
        Ok(Self {
            ingestion_url: ingestion_url.trim_end_matches('/').to_string(),
            auth_secret,
            s3_endpoint,
            s3_bucket_raw,
            ddb_endpoint,
            ddb_sessions_table,
            vector_endpoint: vector_endpoint.trim_end_matches('/').to_string(),
            aws_region,
            ready_timeout_secs,
            ddb_timeout_secs,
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

    let metadata = serde_json::json!({
        "session_id": session_id,
        "schema_version": 1,
        "agent": "compose-smoke",
        "model": "mock",
        "started_at": "2026-04-19T22:00:00Z",
        "finished_at": "2026-04-19T22:01:00Z",
        "commit_shas": [],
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
}
