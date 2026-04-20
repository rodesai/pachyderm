#!/usr/bin/env bash
# compose/smoke.sh — local one-command reproduction of the CI
# `compose-smoke` job. Brings up the compose stack, launches the
# Rust services as background processes, runs `compose-smoke` against
# them, then tears everything down (including via a trap on Ctrl-C).
#
# Intended to match the ci.yml `compose-smoke` job step-for-step so
# "it worked locally" and "it worked in CI" stay equivalent.
#
# Usage (from the workspace root):
#   bash compose/smoke.sh
#
# Env overrides (optional, defaults below):
#   RECALL_INGESTION_AUTH_SECRET   default: ci-test-secret
#   RECALL_INGESTION_REPO_DEFAULT  default: test/repo
#
# Exits 0 on success, non-zero on any step failure. Logs for the two
# background processes land in `.smoke-logs/`.

set -euo pipefail

# ---------- Config ----------
# Endpoints use `localhost` because the CI runner and a dev laptop both
# view the compose ports from the host side. Inside the compose network
# (e.g. when adding recall-consumer as a compose service later) these
# are the service-name URLs instead — see compose/.env.example.
export RECALL_INGESTION_URL="${RECALL_INGESTION_URL:-http://localhost:8080}"
export RECALL_INGESTION_AUTH_SECRET="${RECALL_INGESTION_AUTH_SECRET:-ci-test-secret}"
export RECALL_INGESTION_REPO_DEFAULT="${RECALL_INGESTION_REPO_DEFAULT:-test/repo}"
export RECALL_S3_ENDPOINT="${RECALL_S3_ENDPOINT:-http://localhost:9000}"
export RECALL_S3_BUCKET_INGEST="${RECALL_S3_BUCKET_INGEST:-recall-ingest}"
export RECALL_S3_BUCKET_RAW="${RECALL_S3_BUCKET_RAW:-recall-raw}"
export RECALL_DDB_ENDPOINT="${RECALL_DDB_ENDPOINT:-http://localhost:8000}"
export RECALL_DDB_SESSIONS_TABLE="${RECALL_DDB_SESSIONS_TABLE:-recall_sessions}"
export RECALL_VECTOR_ENDPOINT="${RECALL_VECTOR_ENDPOINT:-http://localhost:7700}"
export AWS_ACCESS_KEY_ID="${AWS_ACCESS_KEY_ID:-minioadmin}"
export AWS_SECRET_ACCESS_KEY="${AWS_SECRET_ACCESS_KEY:-minioadmin}"
export AWS_REGION="${AWS_REGION:-us-east-1}"
export AWS_ALLOW_HTTP="${AWS_ALLOW_HTTP:-true}"
export RUST_LOG="${RUST_LOG:-info,recall=debug,ingestion_service=debug,recall_consumer=debug}"

# Resolve the workspace root from this script's location so the script
# runs correctly no matter where the caller invokes it from.
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORKSPACE_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
COMPOSE_FILE="$SCRIPT_DIR/docker-compose.yml"
LOG_DIR="$WORKSPACE_ROOT/.smoke-logs"

cd "$WORKSPACE_ROOT"
mkdir -p "$LOG_DIR"

# ---------- Teardown trap ----------
# Kill background processes + compose stack on exit / interrupt. Wrap
# individual kills with `|| true` so one missing process doesn't abort
# the rest of the teardown.
INGESTION_PID=""
CONSUMER_PID=""
cleanup() {
  local rc=$?
  echo "[smoke] tearing down (rc=$rc)"
  set +e
  if [[ -n "$INGESTION_PID" ]] && kill -0 "$INGESTION_PID" 2>/dev/null; then
    echo "[smoke] stopping ingestion-service ($INGESTION_PID)"
    kill "$INGESTION_PID" 2>/dev/null
    sleep 1
    kill -9 "$INGESTION_PID" 2>/dev/null
  fi
  if [[ -n "$CONSUMER_PID" ]] && kill -0 "$CONSUMER_PID" 2>/dev/null; then
    echo "[smoke] stopping recall-consumer ($CONSUMER_PID)"
    kill "$CONSUMER_PID" 2>/dev/null
    sleep 1
    kill -9 "$CONSUMER_PID" 2>/dev/null
  fi
  docker compose -f "$COMPOSE_FILE" down -v
  exit "$rc"
}
trap cleanup EXIT INT TERM

# ---------- 1. Compose up ----------
echo "[smoke] bringing up compose stack"
docker compose -f "$COMPOSE_FILE" up -d

# ---------- 2. Wait for minio + dynamodb healthy ----------
echo "[smoke] waiting for minio + dynamodb to be healthy (up to 60s)"
deadline=$(( SECONDS + 60 ))
while (( SECONDS < deadline )); do
  all_healthy=true
  for svc in recall-minio recall-dynamodb; do
    status=$(docker inspect --format '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$svc" 2>/dev/null || echo "missing")
    if [[ "$status" != "healthy" ]]; then
      all_healthy=false
    fi
  done
  if $all_healthy; then
    echo "[smoke] required services healthy"
    break
  fi
  sleep 2
done
if ! $all_healthy; then
  echo "[smoke] required services did not become healthy in time" >&2
  docker compose -f "$COMPOSE_FILE" ps
  exit 1
fi

# ---------- 3. Build binaries ----------
# Build the binaries up front so background launches don't race with
# compilation (the smoke binary itself runs for 30–90s depending on
# DDB poll cadence; interleaving compilation + background services
# turns flaky).
echo "[smoke] cargo build --bin recall --bin ingestion-service --bin recall-consumer --bin compose-smoke"
cargo build \
  --bin recall \
  --bin ingestion-service \
  --bin recall-consumer \
  --bin compose-smoke

# ---------- 4. Launch background services ----------
echo "[smoke] launching ingestion-service"
cargo run --quiet --bin ingestion-service > "$LOG_DIR/ingestion-service.log" 2>&1 &
INGESTION_PID=$!

echo "[smoke] launching recall-consumer"
cargo run --quiet --bin recall-consumer > "$LOG_DIR/recall-consumer.log" 2>&1 &
CONSUMER_PID=$!

# ---------- 5. Run the smoke ----------
# The harness waits for /healthz internally, so we don't need to
# pre-sleep here — a misconfigured service still produces a helpful
# diagnostic.
echo "[smoke] running compose-smoke harness"
cargo run --quiet --bin compose-smoke

echo "[smoke] PASS"
# trap runs teardown on exit
