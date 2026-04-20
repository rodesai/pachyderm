//! Writer — S3 `put_object` + chunk+embed + vector upsert + DDB fan-out
//! for one processed [`Entry`].
//!
//! M2-5 scope: every fan-out row now carries `last_ingest_sequence`
//! (the batch's queue sequence), and the same `TransactWriteItems` call
//! additionally upserts the `__CHECKPOINT__` sentinel row so restart
//! reads the last-acked sequence in one `GetItem`. See
//! [`crate::sequence`] for the full rationale. The per-entry order is:
//!
//! - **S3 `put_object`** — raw document → `recall-raw` bucket (immutable,
//!   content-addressed). Unchanged from M1-5.
//! - **Chunk + embed** — split the document body (token-windowed for logs,
//!   single-chunk for everything else per `recall_chunk::for_source`)
//!   and embed each chunk via the injected [`Embedder`].
//! - **Vector upsert** — fan out one vector per `(chunk, commit_sha)` pair
//!   per `PLAN.md` §3.8 option (b); falls back to one per chunk (with
//!   `commit_sha = None`) when the session has no `commit_shas`. Posts to
//!   `opendata-vector` through the injected [`VectorClient`](crate::vector_client::VectorClient).
//! - **DDB `TransactWriteItems`** — one row per `(session_id, commit_sha)`
//!   pair in the `recall_sessions` table per `PLAN.md` §3.5 (Option C
//!   single-table pattern, picked in M2-4). The GSI `commit_to_sessions`
//!   (PK `commit_sha`, SK `started_at`, projection INCLUDE `session_id`,
//!   `repo`) is materialized at startup by
//!   [`crate::ddb_schema::ensure_tables`]. Sessions with zero commits get
//!   a single row with `commit_sha = "__NONE__"`
//!   ([`crate::ddb_schema::COMMIT_SHA_NONE`]) so the M3-3 commit-branch
//!   query path is well-defined. All fan-out rows for one session land in
//!   a single `TransactWriteItems` call so retries never observe a partial
//!   fan-out. DDB caps transactions at 100 items; sessions with more commits
//!   surface as [`WriteError::TooManyCommits`].
//!
//! Any failure in steps 1–4 aborts the entry without an ack, so a retry
//! re-reads the same entry. M2-5 couples the DDB write to the batch's
//! sequence via the checkpoint sentinel: when restart observes an
//! advanced `last_ingest_sequence`, it passes that into
//! `Collector::new(Some(seq))` and the collector skips already-acked
//! batches. S3 and vector writes may still leak an orphan when DDB
//! fails mid-entry (same tradeoff M1-5 called out), but the orphan is
//! now safely re-played instead of becoming a double-write.
//!
//! ## Trait seams
//!
//! [`EntryWriter`] is the top-level seam exercised by the runner.
//! [`VectorClient`](crate::vector_client::VectorClient) is the vector-DB
//! seam used by the production [`Writer`]. Both have real + mock impls so
//! `process_entry` can be driven end-to-end under `cargo test` without
//! `MinIO` / DDB-Local / `opendata-vector`.

#![allow(clippy::module_name_repetitions)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use aws_config::{BehaviorVersion, Region};
use aws_sdk_dynamodb::types::{AttributeValue, Put, TransactWriteItem};
use aws_sdk_s3::primitives::ByteStream;
use bytes::Bytes;
use thiserror::Error;

use recall_chunk::ChunkingError;
use recall_common::{Chunk, ChunkSource};
use recall_embed::{EmbedError, Embedder};
use recall_schema::SessionMetadata;

use crate::chunking::ChunkerBundle;
use crate::ddb_schema::{self, COMMIT_SHA_NONE};
use crate::sequence::{build_checkpoint_put, LAST_INGEST_SEQUENCE_ATTR};
use crate::vector_client::{Vector, VectorClient, VectorError};

/// `DynamoDB` hard cap on items per `TransactWriteItems` call is 100.
/// One slot is reserved for the M2-5 `__CHECKPOINT__` sentinel row
/// appended to every transaction (see [`crate::sequence`]), so the
/// per-entry fan-out caps at 99 `(session_id, commit_sha)` rows — still
/// an exotic count for a single session in practice. Sessions that
/// exceed this surface as [`WriteError::TooManyCommits`].
pub const MAX_FAN_OUT_PER_SESSION: usize = 99;

/// Errors the writer can surface.
#[derive(Debug, Error)]
pub enum WriteError {
    #[error("s3 put_object failed (key={key}): {source}")]
    S3 {
        key: String,
        #[source]
        source: anyhow::Error,
    },
    #[error("chunking failed (source={source_type}): {cause}")]
    Chunk {
        source_type: String,
        #[source]
        cause: ChunkingError,
    },
    #[error("embedding failed: {0}")]
    Embed(#[source] EmbedError),
    #[error("vector upsert failed: {0}")]
    Vector(#[source] VectorError),
    #[error("dynamodb put_item failed (table={table}, session_id={session_id}): {source}")]
    Ddb {
        table: String,
        session_id: String,
        #[source]
        source: anyhow::Error,
    },
    /// The session references more `commit_shas` than fit in a single
    /// `TransactWriteItems` call (DDB caps at 100 items). Bailing out
    /// instead of splitting keeps the atomicity guarantee — a partial
    /// fan-out would let a retry double-write the first batch.
    #[error(
        "session {session_id} has {commit_count} commit_shas; DynamoDB TransactWriteItems \
caps at {max} items per call"
    )]
    TooManyCommits {
        session_id: String,
        commit_count: usize,
        max: usize,
    },
}

/// A single per-entry processed payload.
///
/// Mirrors the task brief: `{session_metadata, raw_bytes, document_id,
/// source_type, chunk_source}`. `session_metadata` is the already-validated
/// recall-schema struct — validation happened at ingest time, we trust it
/// here.
#[derive(Clone, Debug)]
pub struct Entry {
    pub session_metadata: SessionMetadata,
    pub document_id: String,
    pub raw_bytes: Bytes,
    /// The discriminator from the per-batch prost metadata (PLAN §3.5:
    /// `session` vs `issue`). Used as the leading path segment in the
    /// S3 key. Defaulted to `"session"` by the runner for M1-5.
    pub source_type: String,
    /// Which chunking strategy the writer should select for this entry.
    /// Defaults to [`ChunkSource::SessionLogChunk`] in the runner — the
    /// token-windowed strategy is a safe superset (it collapses to a
    /// single chunk for short content), so that default works for
    /// undiscriminated M2-3 entries. Once M1-3b lands per-entry metadata,
    /// the runner will derive this from the `IngestMetadata` discriminator.
    pub chunk_source: ChunkSource,
}

impl Entry {
    /// Build the canonical S3 key per `PLAN.md` §3.5:
    /// `{type}/{repo}/{source_id}/{document_id}.json`.
    ///
    /// `source_id` is `session_metadata.session_id` for sessions. We use
    /// that field name rather than the more generic `source_id` so the
    /// type check matches the recall-schema struct the ingester hands us.
    #[must_use]
    pub fn s3_key(&self) -> String {
        format!(
            "{}/{}/{}/{}.json",
            self.source_type,
            self.session_metadata.repo,
            self.session_metadata.session_id,
            self.document_id,
        )
    }

    /// S3 prefix (`{type}/{repo}/{session_id}/`) stored in the DDB row so
    /// the Query Service can list all entries for a session.
    #[must_use]
    pub fn s3_prefix(&self) -> String {
        format!(
            "{}/{}/{}/",
            self.source_type, self.session_metadata.repo, self.session_metadata.session_id,
        )
    }
}

/// Writer trait — seam between the runner's `process_batch` and the AWS
/// SDK calls. Single production impl ([`Writer`]) + a test impl
/// ([`MockWriter`]).
///
/// `sequence` is the batch-level queue sequence from
/// [`crate::runner::Batch::sequence`] (mirrors upstream's
/// `CollectedBatch.sequence`). Every DDB fan-out row for this entry is
/// tagged with that value via `last_ingest_sequence`, and the same
/// `TransactWriteItems` call advances the `__CHECKPOINT__` sentinel row
/// ([`crate::sequence::CHECKPOINT_SENTINEL`]) so startup can read it
/// back in one `GetItem`. See PLAN.md §3.5 "Exactly-once".
#[async_trait]
pub trait EntryWriter: Send + Sync {
    async fn process_entry(&self, entry: &Entry, sequence: u64) -> Result<(), WriteError>;
}

/// Production writer — talks to `MinIO` (via the S3 SDK) + `DynamoDB` Local
/// + `opendata-vector` + an embedder.
///
/// Endpoint URLs and the embedder / vector-client / chunker dependencies
/// are injected via [`Writer::new`] (or [`Writer::from_env`] for the
/// binary entrypoint).
#[derive(Clone)]
pub struct Writer {
    s3: aws_sdk_s3::Client,
    s3_raw_bucket: String,
    ddb: aws_sdk_dynamodb::Client,
    ddb_sessions_table: String,
    embedder: Arc<dyn Embedder>,
    vector_client: Arc<dyn VectorClient>,
    chunker: Arc<ChunkerBundle>,
}

// The SDK clients have their own Debug impls but they print every config
// knob including SigV4 signer state — too noisy for traces. The manual impl
// intentionally elides `s3` and `ddb`; the trait objects have no useful
// Debug anyway.
#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for Writer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Writer")
            .field("s3_raw_bucket", &self.s3_raw_bucket)
            .field("ddb_sessions_table", &self.ddb_sessions_table)
            .field("embedder", &"<dyn Embedder>")
            .field("vector_client", &"<dyn VectorClient>")
            .field("chunker", &"ChunkerBundle")
            .finish()
    }
}

impl Writer {
    /// Construct a [`Writer`] from the process environment.
    ///
    /// Reads:
    /// - `RECALL_S3_ENDPOINT` — custom endpoint for `MinIO` (required).
    /// - `RECALL_S3_BUCKET_RAW` — raw-docs bucket (default `recall-raw`).
    /// - `RECALL_DDB_ENDPOINT` — custom endpoint for DynamoDB-Local (required).
    /// - `RECALL_DDB_SESSIONS_TABLE` — table name (default `recall_sessions`).
    /// - `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` — creds (must be set;
    ///   dummy values are fine for local MinIO/DDB-Local).
    /// - `AWS_REGION` — optional; defaults to `us-east-1` which `MinIO` and
    ///   DynamoDB-Local both accept as the region of last resort.
    ///
    /// The embedder, vector-client, and chunker are passed in by the
    /// caller — the binary entrypoint constructs them alongside the
    /// writer so the single `main` sees all dependencies at a glance.
    ///
    /// # Errors
    /// Returns an error if a required env var is missing or the SDK config
    /// fails to build. Does NOT attempt network I/O here — misconfigured
    /// endpoints surface on the first `process_entry` call.
    pub async fn from_env(
        embedder: Arc<dyn Embedder>,
        vector_client: Arc<dyn VectorClient>,
        chunker: Arc<ChunkerBundle>,
    ) -> anyhow::Result<Self> {
        let s3_endpoint = std::env::var("RECALL_S3_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_S3_ENDPOINT must be set (e.g. http://minio:9000)")
        })?;
        let s3_raw_bucket =
            std::env::var("RECALL_S3_BUCKET_RAW").unwrap_or_else(|_| "recall-raw".to_string());
        let ddb_endpoint = std::env::var("RECALL_DDB_ENDPOINT").map_err(|_| {
            anyhow::anyhow!("RECALL_DDB_ENDPOINT must be set (e.g. http://dynamodb:8000)")
        })?;
        let ddb_sessions_table = std::env::var("RECALL_DDB_SESSIONS_TABLE")
            .unwrap_or_else(|_| "recall_sessions".to_string());
        let region = std::env::var("AWS_REGION").unwrap_or_else(|_| "us-east-1".to_string());

        // Fail fast on missing creds — the SDK otherwise retries credentials
        // discovery (IMDS/SSO/etc.) for ~60s which is a painful diagnostic.
        for key in ["AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY"] {
            if std::env::var(key).is_err() {
                anyhow::bail!(
                    "{key} must be set (dummy values are fine for local MinIO/DDB-Local)"
                );
            }
        }

        let shared = aws_config::defaults(BehaviorVersion::latest())
            .region(Region::new(region))
            .load()
            .await;

        let s3_cfg = aws_sdk_s3::config::Builder::from(&shared)
            .endpoint_url(&s3_endpoint)
            .force_path_style(true) // MinIO only serves path-style
            .build();
        let s3 = aws_sdk_s3::Client::from_conf(s3_cfg);

        let ddb_cfg = aws_sdk_dynamodb::config::Builder::from(&shared)
            .endpoint_url(&ddb_endpoint)
            .build();
        let ddb = aws_sdk_dynamodb::Client::from_conf(ddb_cfg);

        // M2-4: idempotent table + GSI creation at startup. DDB-Local
        // has no separate init container and real DDB tolerates the same
        // pattern via ResourceInUseException handling in ensure_tables.
        ddb_schema::ensure_tables(&ddb, &ddb_sessions_table)
            .await
            .map_err(|e| anyhow::anyhow!("ensure_tables failed for {ddb_sessions_table}: {e}"))?;

        Ok(Self {
            s3,
            s3_raw_bucket,
            ddb,
            ddb_sessions_table,
            embedder,
            vector_client,
            chunker,
        })
    }

    /// Borrow the `DynamoDB` client the writer was constructed with.
    /// Exposed so the binary entrypoint can reuse the same client to
    /// read the `__CHECKPOINT__` sentinel on startup (M2-5) without
    /// building a second configured client.
    #[must_use]
    pub fn ddb_client(&self) -> &aws_sdk_dynamodb::Client {
        &self.ddb
    }

    /// Borrow the sessions-table name the writer was constructed with.
    /// Pairs with [`Writer::ddb_client`] so startup can call
    /// [`crate::sequence::read_last_acked_sequence`] against the same
    /// table the writer will later upsert into.
    #[must_use]
    pub fn ddb_sessions_table(&self) -> &str {
        &self.ddb_sessions_table
    }

    /// Construct a [`Writer`] from pre-built SDK clients plus the embedder /
    /// vector-client / chunker dependencies. Exposed for composition from
    /// callers that already have configured clients (not used by tests —
    /// those drive [`MockWriter`] instead).
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        s3: aws_sdk_s3::Client,
        s3_raw_bucket: impl Into<String>,
        ddb: aws_sdk_dynamodb::Client,
        ddb_sessions_table: impl Into<String>,
        embedder: Arc<dyn Embedder>,
        vector_client: Arc<dyn VectorClient>,
        chunker: Arc<ChunkerBundle>,
    ) -> Self {
        Self {
            s3,
            s3_raw_bucket: s3_raw_bucket.into(),
            ddb,
            ddb_sessions_table: ddb_sessions_table.into(),
            embedder,
            vector_client,
            chunker,
        }
    }
}

/// Build the fan-out list of [`Vector`]s for one document + `commit_shas`
/// combination.
///
/// Per `PLAN.md` §3.8 option (b): one vector per `(chunk, commit_sha)` pair.
/// If `commit_shas` is empty, falls back to one vector per chunk with
/// `commit_sha = None` and id `{doc_id}:{chunk_index}`. This keeps the
/// "every chunk is represented in the vector DB at least once" invariant
/// even for sessions that haven't been linked to commits yet.
///
/// `repo` (M5-3a) is stamped onto every emitted [`Vector`] so
/// `opendata-vector`'s index carries the attribute query-service filters on
/// (`eq(repo, <slug>)` in `query-service/src/vector_search.rs`). Callers
/// must thread `SessionMetadata.repo` straight through — it is NOT derived
/// from the S3 key or anywhere else, so diverging from the session's repo
/// would silently drop semantic-search results.
pub(crate) fn fan_out_vectors(
    embeddings: &[(Chunk, Vec<f32>)],
    document_id: &str,
    repo: &str,
    commit_shas: &[String],
) -> Vec<Vector> {
    if embeddings.is_empty() {
        return Vec::new();
    }
    if commit_shas.is_empty() {
        return embeddings
            .iter()
            .map(|(chunk, embedding)| Vector {
                id: format!("{}:{}", document_id, chunk.index),
                source_type: source_type_tag(chunk.source).to_string(),
                document_id: document_id.to_string(),
                repo: repo.to_string(),
                commit_sha: None,
                embedding: embedding.clone(),
            })
            .collect();
    }

    // N chunks × M commits = N*M vectors. The outer loop is chunk-major
    // so all vectors for a given chunk sit contiguously in the batch;
    // this keeps the MockVectorClient recording easy to assert on.
    let mut out = Vec::with_capacity(embeddings.len() * commit_shas.len());
    for (chunk, embedding) in embeddings {
        for sha in commit_shas {
            out.push(Vector {
                id: format!("{}:{}:{}", document_id, chunk.index, sha),
                source_type: source_type_tag(chunk.source).to_string(),
                document_id: document_id.to_string(),
                repo: repo.to_string(),
                commit_sha: Some(sha.clone()),
                embedding: embedding.clone(),
            });
        }
    }
    out
}

/// `snake_case` serialization tag for a [`ChunkSource`]. Matches `PLAN.md`
/// §3.5's `source_type` vector-attribute values.
fn source_type_tag(source: ChunkSource) -> &'static str {
    match source {
        ChunkSource::SessionSummary => "session_summary",
        ChunkSource::SessionPrompt => "session_prompt",
        ChunkSource::SessionLogChunk => "session_log_chunk",
        ChunkSource::Issue => "issue",
    }
}

#[async_trait]
impl EntryWriter for Writer {
    async fn process_entry(&self, entry: &Entry, sequence: u64) -> Result<(), WriteError> {
        let key = entry.s3_key();
        let sm = &entry.session_metadata;

        // Step 1 — S3 put_object. Must precede everything else so the
        // canonical pointer (DDB) never references a missing object.
        // PLAN §3.5 notes this ordering constraint.
        self.s3
            .put_object()
            .bucket(&self.s3_raw_bucket)
            .key(&key)
            .body(ByteStream::from(entry.raw_bytes.clone()))
            .send()
            .await
            .map_err(|e| WriteError::S3 {
                key: key.clone(),
                source: anyhow::Error::from(e),
            })?;

        // Step 2 — chunk + embed. The chunker's strategy is picked by
        // ChunkSource: log → TokenWindow, everything else → SingleChunk.
        // We tolerate empty bodies by short-circuiting chunking+vector
        // steps entirely (e.g. placeholder documents during dev) — but
        // PLAN is clear that non-session content is the norm here, so we
        // surface ChunkingError::EmptyContent rather than silently
        // dropping downstream work.
        let body_str = std::str::from_utf8(&entry.raw_bytes).map_err(|e| WriteError::Chunk {
            source_type: source_type_tag(entry.chunk_source).to_string(),
            cause: ChunkingError::TokenizerFailed(anyhow::anyhow!(
                "document body is not valid UTF-8: {e}"
            )),
        })?;

        let chunks = recall_chunk::chunk_document(
            body_str,
            entry.chunk_source,
            self.chunker.strategy_for(entry.chunk_source),
        )
        .map_err(|cause| WriteError::Chunk {
            source_type: source_type_tag(entry.chunk_source).to_string(),
            cause,
        })?;

        let embeddings = self
            .embedder
            .embed_batch(&chunks)
            .await
            .map_err(WriteError::Embed)?;

        // Step 3 — fan out per PLAN §3.8 option (b) and upsert. Empty
        // commit_shas → one vector per chunk with commit_sha=None;
        // non-empty → one vector per (chunk, commit_sha) pair.
        let vectors = fan_out_vectors(&embeddings, &entry.document_id, &sm.repo, &sm.commit_shas);
        if !vectors.is_empty() {
            self.vector_client
                .upsert(&vectors)
                .await
                .map_err(WriteError::Vector)?;
        }

        // Step 4 — DDB TransactWriteItems fan-out (M2-4, PLAN.md §3.5
        // Option C) + M2-5 checkpoint advance. One row per (session_id,
        // commit_sha) pair feeds the `commit_to_sessions` GSI; empty
        // commit_shas collapses to a single row with COMMIT_SHA_NONE.
        // Every row carries `last_ingest_sequence = sequence` so a
        // fallback reader can observe the checkpoint from any fan-out
        // row; the dedicated `__CHECKPOINT__` sentinel row (appended
        // here) is the canonical read target for startup.
        let vector_ids: Vec<String> = vectors.iter().map(|v| v.id.clone()).collect();
        let items = build_fan_out_items(entry, &vector_ids, sequence)?;
        let mut transact_items: Vec<TransactWriteItem> = items
            .into_iter()
            .map(|item| build_transact_put(&self.ddb_sessions_table, item))
            .collect::<Result<_, _>>()
            .map_err(|e| WriteError::Ddb {
                table: self.ddb_sessions_table.clone(),
                session_id: sm.session_id.clone(),
                source: e,
            })?;
        // Append the sentinel checkpoint row. Keeping it last makes the
        // transact_items list read "fan-out then checkpoint" top-to-
        // bottom, which mirrors the logical "write the rows then stamp
        // the progress marker" ordering; DDB applies every item in the
        // transaction atomically so the physical order doesn't matter
        // for correctness.
        transact_items.push(
            build_checkpoint_put(&self.ddb_sessions_table, sequence).map_err(|e| {
                WriteError::Ddb {
                    table: self.ddb_sessions_table.clone(),
                    session_id: sm.session_id.clone(),
                    source: e,
                }
            })?,
        );
        self.ddb
            .transact_write_items()
            .set_transact_items(Some(transact_items))
            .send()
            .await
            .map_err(|e| WriteError::Ddb {
                table: self.ddb_sessions_table.clone(),
                session_id: sm.session_id.clone(),
                source: anyhow::Error::from(e),
            })?;

        Ok(())
    }
}

/// Build the list of DDB items to put for one entry's fan-out.
///
/// One item per `(session_id, commit_sha)` pair; sessions with no
/// `commit_shas` collapse to a single item whose `commit_sha` attribute
/// is [`COMMIT_SHA_NONE`] so the M3-3 commit-branch query path always
/// has exactly one row per session to index against.
///
/// Every item carries `last_ingest_sequence = sequence` (M2-5) so any
/// fan-out row observes the batch's checkpoint.
///
/// Errors with [`WriteError::TooManyCommits`] if the session references
/// more commits than can fit in a single `TransactWriteItems` call (DDB
/// caps at 100 items and we reserve one slot for the checkpoint
/// sentinel — see [`MAX_FAN_OUT_PER_SESSION`]).
pub(crate) fn build_fan_out_items(
    entry: &Entry,
    vector_ids: &[String],
    sequence: u64,
) -> Result<Vec<std::collections::HashMap<String, AttributeValue>>, WriteError> {
    let sm = &entry.session_metadata;

    let commit_keys: Vec<String> = if sm.commit_shas.is_empty() {
        vec![COMMIT_SHA_NONE.to_string()]
    } else {
        sm.commit_shas.clone()
    };

    if commit_keys.len() > MAX_FAN_OUT_PER_SESSION {
        return Err(WriteError::TooManyCommits {
            session_id: sm.session_id.clone(),
            commit_count: commit_keys.len(),
            max: MAX_FAN_OUT_PER_SESSION,
        });
    }

    let items = commit_keys
        .into_iter()
        .map(|commit_sha| build_session_commit_item(entry, &commit_sha, vector_ids, sequence))
        .collect();
    Ok(items)
}

/// Build one DDB item for a single `(session_id, commit_sha)` pair.
fn build_session_commit_item(
    entry: &Entry,
    commit_sha: &str,
    vector_ids: &[String],
    sequence: u64,
) -> std::collections::HashMap<String, AttributeValue> {
    let sm = &entry.session_metadata;
    let mut item = std::collections::HashMap::new();
    item.insert(
        "session_id".to_string(),
        AttributeValue::S(sm.session_id.clone()),
    );
    item.insert(
        "commit_sha".to_string(),
        AttributeValue::S(commit_sha.to_string()),
    );
    item.insert("repo".to_string(), AttributeValue::S(sm.repo.clone()));
    item.insert(
        "s3_prefix".to_string(),
        AttributeValue::S(entry.s3_prefix()),
    );
    // started_at is the GSI sort key and must be present on every fan-out
    // row so the commit→sessions lookup can order by session start time.
    item.insert(
        "started_at".to_string(),
        AttributeValue::S(sm.started_at.clone()),
    );
    if let Some(ref finished) = sm.finished_at {
        item.insert(
            "finished_at".to_string(),
            AttributeValue::S(finished.clone()),
        );
    }
    item.insert(
        "tags".to_string(),
        AttributeValue::L(
            sm.tags
                .iter()
                .map(|t| AttributeValue::S(t.clone()))
                .collect(),
        ),
    );
    // Denormalized per PLAN.md §3.8 (b): each fan-out row carries the full
    // vector_ids list for this document. DDB rejects empty lists for some
    // operations, but `L` tolerates empty, so short-circuit the attribute
    // when there are no vectors (e.g. empty body).
    if !vector_ids.is_empty() {
        item.insert(
            "vector_ids".to_string(),
            AttributeValue::L(
                vector_ids
                    .iter()
                    .map(|v| AttributeValue::S(v.clone()))
                    .collect(),
            ),
        );
    }
    // M2-5: tag every fan-out row with the batch sequence. The
    // dedicated `__CHECKPOINT__` row is the canonical read target at
    // startup, but keeping the attribute on every row is cheap (one
    // small Number attribute) and lets a future DDB-dump reader
    // reconstruct the checkpoint from any session row as a sanity
    // check.
    item.insert(
        LAST_INGEST_SEQUENCE_ATTR.to_string(),
        AttributeValue::N(sequence.to_string()),
    );
    item
}

/// Wrap a per-item attribute map as a `Put` inside a `TransactWriteItem`.
fn build_transact_put(
    table: &str,
    item: std::collections::HashMap<String, AttributeValue>,
) -> Result<TransactWriteItem, anyhow::Error> {
    let put = Put::builder()
        .table_name(table)
        .set_item(Some(item))
        .build()
        .map_err(anyhow::Error::from)?;
    Ok(TransactWriteItem::builder().put(put).build())
}

/// In-memory writer for tests. Records every `process_entry` call it sees
/// and supports returning configured errors to exercise the runner's
/// failure paths.
///
/// Optionally routes through a real [`Embedder`] + [`VectorClient`] +
/// chunker so tests can assert on the fan-out + chunk shape produced for
/// a given entry — wire these via [`MockWriter::with_pipeline`] when the
/// test needs to inspect the vector-client output.
#[derive(Clone, Default)]
pub struct MockWriter {
    inner: Arc<Mutex<MockInner>>,
    pipeline: Option<Arc<MockPipeline>>,
}

// Debug skips `inner` (behind Mutex; locking in a fmt impl would deadlock
// on poisoning and isn't worth it for test output).
#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for MockWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockWriter")
            .field("has_pipeline", &self.pipeline.is_some())
            .finish()
    }
}

/// Optional chunker + embedder + vector-client triple the [`MockWriter`]
/// drives through in the exact order the real [`Writer`] does. Tests that
/// care about embedding / vector-upsert behaviour inject this bundle;
/// tests that only exercise ack/ordering invariants skip it.
pub struct MockPipeline {
    pub chunker: Arc<ChunkerBundle>,
    pub embedder: Arc<dyn Embedder>,
    pub vector_client: Arc<dyn VectorClient>,
}

impl std::fmt::Debug for MockPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockPipeline")
            .field("chunker", &"ChunkerBundle")
            .field("embedder", &"<dyn Embedder>")
            .field("vector_client", &"<dyn VectorClient>")
            .finish()
    }
}

#[derive(Debug, Default)]
struct MockInner {
    calls: Vec<MockCall>,
    /// When `Some`, every subsequent `process_entry` returns an S3
    /// error with this key.
    s3_fail: Option<String>,
    /// When `Some`, the DDB step returns an error with this `session_id`.
    ddb_fail: Option<String>,
    /// When `Some`, the embed step returns an error.
    embed_fail: Option<String>,
    /// When `Some`, the vector-upsert step returns an error.
    vector_fail: Option<String>,
}

/// Recorded invocation of `MockWriter::process_entry`. The `did_*` flags
/// record how far the entry progressed along the S3 → embed → vector → DDB
/// chain; tests use them to assert ordering and failure containment.
///
/// Four bools is the right shape here: each flag names a distinct pipeline
/// step and tests assert on them as a tuple. A state-machine enum would
/// obscure the per-step assertions (`assert!(call.did_embed)`).
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Debug, PartialEq)]
pub struct MockCall {
    pub s3_key: String,
    pub session_id: String,
    pub document_id: String,
    pub raw_bytes: Bytes,
    pub did_s3: bool,
    pub did_embed: bool,
    pub did_vector: bool,
    pub did_ddb: bool,
    /// The batch sequence the runner supplied for this `process_entry`
    /// call. Recorded so M2-5 tests can assert the runner threads the
    /// right sequence through to the writer and that every fan-out row
    /// in `ddb_transact_items` carries the matching
    /// `last_ingest_sequence`.
    pub sequence: u64,
    /// Chunks produced for this entry (populated only when a pipeline is
    /// wired; empty on bare mocks). Captured from the chunker's output
    /// so tests can assert on chunk count + source tagging.
    pub chunks: Vec<Chunk>,
    /// Vectors passed to `VectorClient::upsert` for this entry (populated
    /// only when a pipeline is wired).
    pub vectors: Vec<Vector>,
    /// DDB items that would be `transact_write_items`'d as one
    /// transaction. Populated from [`build_fan_out_items`] plus the
    /// appended `__CHECKPOINT__` sentinel row (M2-5) so tests can
    /// assert on both the fan-out shape and the checkpoint attribute.
    /// An empty list means the DDB step short-circuited (configured
    /// failure) or did not run.
    pub ddb_transact_items: Vec<std::collections::HashMap<String, AttributeValue>>,
}

impl MockWriter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Wire a real chunker + embedder + vector-client through the mock.
    /// When set, `process_entry` drives them in the same order the real
    /// [`Writer`] does so tests can inspect chunks + fan-out vectors.
    #[must_use]
    pub fn with_pipeline(mut self, pipeline: MockPipeline) -> Self {
        self.pipeline = Some(Arc::new(pipeline));
        self
    }

    /// Configure the mock so the S3 step fails with the given key on every
    /// `process_entry` call.
    #[must_use]
    pub fn fail_s3(self, key: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").s3_fail = Some(key.into());
        self
    }

    /// Configure the mock so the S3 step succeeds but the DDB step fails.
    #[must_use]
    pub fn fail_ddb(self, session_id: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").ddb_fail = Some(session_id.into());
        self
    }

    /// Configure the mock so the embed step fails.
    #[must_use]
    pub fn fail_embed(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").embed_fail = Some(msg.into());
        self
    }

    /// Configure the mock so the vector-upsert step fails.
    #[must_use]
    pub fn fail_vector(self, msg: impl Into<String>) -> Self {
        self.inner.lock().expect("mock lock").vector_fail = Some(msg.into());
        self
    }

    /// Snapshot of all recorded calls, in invocation order.
    #[must_use]
    pub fn calls(&self) -> Vec<MockCall> {
        self.inner.lock().expect("mock lock").calls.clone()
    }
}

#[async_trait]
impl EntryWriter for MockWriter {
    async fn process_entry(&self, entry: &Entry, sequence: u64) -> Result<(), WriteError> {
        let s3_key = entry.s3_key();
        let session_id = entry.session_metadata.session_id.clone();
        let document_id = entry.document_id.clone();

        // We build the call record as we go so tests can assert ordering
        // from the partial state recorded on failure.
        let mut call = MockCall {
            s3_key: s3_key.clone(),
            session_id: session_id.clone(),
            document_id,
            raw_bytes: entry.raw_bytes.clone(),
            did_s3: false,
            did_embed: false,
            did_vector: false,
            did_ddb: false,
            sequence,
            chunks: Vec::new(),
            vectors: Vec::new(),
            ddb_transact_items: Vec::new(),
        };

        // Step 1 — S3.
        {
            let inner = self.inner.lock().expect("mock lock");
            if inner.s3_fail.is_some() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::S3 {
                    key: s3_key,
                    source: anyhow::anyhow!("mock s3 failure"),
                });
            }
        }
        call.did_s3 = true;

        // Steps 2 + 3 — chunk + embed + vector upsert. Only exercised when
        // a pipeline is wired; otherwise the mock preserves the M1-5
        // behaviour (skip straight to DDB).
        if let Some(pipeline) = self.pipeline.clone() {
            // Check pre-failure flag BEFORE calling the real pipeline so
            // tests can exercise the "embed fails" branch without needing
            // to inject a custom Embedder.
            {
                let inner = self.inner.lock().expect("mock lock");
                if inner.embed_fail.is_some() {
                    drop(inner);
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Embed(EmbedError::Request(anyhow::anyhow!(
                        "mock embed failure"
                    ))));
                }
            }

            let body_str = match std::str::from_utf8(&entry.raw_bytes) {
                Ok(s) => s,
                Err(e) => {
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Chunk {
                        source_type: source_type_tag(entry.chunk_source).to_string(),
                        cause: ChunkingError::TokenizerFailed(anyhow::anyhow!(
                            "non-utf8 body: {e}"
                        )),
                    });
                }
            };
            let chunks = match recall_chunk::chunk_document(
                body_str,
                entry.chunk_source,
                pipeline.chunker.strategy_for(entry.chunk_source),
            ) {
                Ok(c) => c,
                Err(cause) => {
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Chunk {
                        source_type: source_type_tag(entry.chunk_source).to_string(),
                        cause,
                    });
                }
            };
            let embeddings = match pipeline.embedder.embed_batch(&chunks).await {
                Ok(v) => v,
                Err(e) => {
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Embed(e));
                }
            };
            call.chunks = chunks;
            call.did_embed = true;

            // Vector fan-out pre-failure check.
            {
                let inner = self.inner.lock().expect("mock lock");
                if inner.vector_fail.is_some() {
                    drop(inner);
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Vector(VectorError::Upsert {
                        endpoint: "mock".to_string(),
                        count: 0,
                        source: anyhow::anyhow!("mock vector failure"),
                    }));
                }
            }

            let vectors = fan_out_vectors(
                &embeddings,
                &entry.document_id,
                &entry.session_metadata.repo,
                &entry.session_metadata.commit_shas,
            );
            if !vectors.is_empty() {
                if let Err(e) = pipeline.vector_client.upsert(&vectors).await {
                    call.vectors = vectors;
                    self.inner
                        .lock()
                        .expect("mock lock")
                        .calls
                        .push(call.clone());
                    return Err(WriteError::Vector(e));
                }
            }
            call.vectors = vectors;
            call.did_vector = true;
        } else {
            // No pipeline: the mock still honours fail_embed/fail_vector
            // flags (tests without a real pipeline can still exercise
            // "ack withheld on embed/vector failure" invariants).
            let inner = self.inner.lock().expect("mock lock");
            if let Some(msg) = inner.embed_fail.clone() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::Embed(EmbedError::Request(anyhow::anyhow!(
                    "{msg}"
                ))));
            }
            if let Some(msg) = inner.vector_fail.clone() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::Vector(VectorError::Upsert {
                    endpoint: "mock".to_string(),
                    count: 0,
                    source: anyhow::anyhow!("{msg}"),
                }));
            }
        }

        // Step 4 — DDB TransactWriteItems fan-out (M2-4) + M2-5
        // checkpoint. Build the fan-out shape BEFORE the fail-ddb check
        // so a TooManyCommits error surfaces even when the test didn't
        // wire `fail_ddb`. The sentinel checkpoint row is appended last
        // so the recorded `ddb_transact_items` mirrors the exact order
        // the real writer sends to `transact_write_items`.
        let vector_ids_for_ddb: Vec<String> = call.vectors.iter().map(|v| v.id.clone()).collect();
        let mut fan_out = match build_fan_out_items(entry, &vector_ids_for_ddb, sequence) {
            Ok(items) => items,
            Err(e) => {
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(e);
            }
        };
        fan_out.push(crate::sequence::build_checkpoint_item(sequence));
        {
            let inner = self.inner.lock().expect("mock lock");
            if inner.ddb_fail.is_some() {
                drop(inner);
                self.inner
                    .lock()
                    .expect("mock lock")
                    .calls
                    .push(call.clone());
                return Err(WriteError::Ddb {
                    table: "mock".to_string(),
                    session_id,
                    source: anyhow::anyhow!("mock ddb failure"),
                });
            }
        }
        call.ddb_transact_items = fan_out;
        call.did_ddb = true;

        self.inner.lock().expect("mock lock").calls.push(call);
        Ok(())
    }
}

// Convenience re-export for downstream callers that import the writer
// module directly (binary entrypoint imports via `recall_consumer::` so
// this is strictly a nicety, not a necessity).
pub use crate::chunking::default_bundle;

#[cfg(test)]
mod tests {
    use super::*;
    use recall_embed::MockEmbedder;

    use crate::vector_client::MockVectorClient;

    fn meta(session_id: &str, commits: &[&str]) -> SessionMetadata {
        SessionMetadata {
            session_id: session_id.into(),
            schema_version: 1,
            agent: "claude-code".into(),
            model: "claude-opus-4-7".into(),
            started_at: "2026-04-19T22:00:00Z".into(),
            finished_at: Some("2026-04-19T23:00:00Z".into()),
            commit_shas: commits.iter().map(|s| (*s).to_string()).collect(),
            parent_session_id: None,
            repo: "rodesai/pachyderm".into(),
            branch: "main".into(),
            tags: vec!["worker-3".into()],
            ingested: false,
        }
    }

    fn entry(session_id: &str, document_id: &str, raw: &[u8]) -> Entry {
        Entry {
            session_metadata: meta(session_id, &["abc1234", "def5678"]),
            document_id: document_id.into(),
            raw_bytes: Bytes::copy_from_slice(raw),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionLogChunk,
        }
    }

    fn pipeline(commits: usize) -> (MockPipeline, Arc<MockVectorClient>) {
        let _ = commits; // pipeline shape is source-independent
        let vc = Arc::new(MockVectorClient::new());
        let pip = MockPipeline {
            chunker: Arc::new(default_bundle()),
            embedder: Arc::new(MockEmbedder::default_1024()),
            vector_client: vc.clone(),
        };
        (pip, vc)
    }

    #[test]
    fn should_build_s3_key_from_session_metadata() {
        // given
        let e = entry(
            "01JSCF3W3RCXMSRKNPMQR4T5VF",
            "01JSCF3W3RCXMSRKNPMQR4T5VG",
            b"x",
        );

        // when / then
        assert_eq!(
            e.s3_key(),
            "session/rodesai/pachyderm/01JSCF3W3RCXMSRKNPMQR4T5VF/01JSCF3W3RCXMSRKNPMQR4T5VG.json"
        );
        assert_eq!(
            e.s3_prefix(),
            "session/rodesai/pachyderm/01JSCF3W3RCXMSRKNPMQR4T5VF/"
        );
    }

    #[tokio::test]
    async fn should_record_call_on_mock_writer_success() {
        // given
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].did_s3 && calls[0].did_ddb);
        assert_eq!(calls[0].session_id, "01JSCF3W3RCXMSRKNPMQR4T5VF");
        assert_eq!(calls[0].document_id, "doc1");
    }

    #[tokio::test]
    async fn should_return_s3_error_when_configured() {
        // given
        let mock = MockWriter::new().fail_s3("any-key");
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        let err = mock.process_entry(&e, 0).await.expect_err("s3 fails");

        // then
        assert!(matches!(err, WriteError::S3 { .. }), "unexpected: {err:?}");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(!calls[0].did_s3, "did_s3 must be false after s3 failure");
        assert!(!calls[0].did_ddb);
    }

    #[tokio::test]
    async fn should_return_ddb_error_when_configured_s3_ran_first() {
        // given
        let mock = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc1", b"payload");

        // when
        let err = mock.process_entry(&e, 0).await.expect_err("ddb fails");

        // then
        assert!(matches!(err, WriteError::Ddb { .. }), "unexpected: {err:?}");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].did_s3,
            "s3 must run first even if ddb is set to fail"
        );
        assert!(!calls[0].did_ddb);
    }

    #[tokio::test]
    async fn should_chunk_and_embed_log_entries_with_token_window() {
        // given — a long-enough log body that TokenWindow emits multiple
        // chunks (>1000 tokens of unique synthetic words).
        use std::fmt::Write as _;
        let body: String = (0..1500u32).fold(String::new(), |mut acc, i| {
            write!(&mut acc, "w{i} ").expect("writing to String is infallible");
            acc
        });
        let (pip, _vc) = pipeline(2);
        let mock = MockWriter::new().with_pipeline(pip);
        let mut e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc_log", body.as_bytes());
        e.chunk_source = ChunkSource::SessionLogChunk;

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            calls[0].chunks.len() >= 2,
            "token-window on 1500 tokens must produce multiple chunks, got {}",
            calls[0].chunks.len()
        );
        for (i, c) in calls[0].chunks.iter().enumerate() {
            assert_eq!(c.index, i);
            assert_eq!(c.source, ChunkSource::SessionLogChunk);
        }
        assert!(calls[0].did_embed);
    }

    #[tokio::test]
    async fn should_single_chunk_session_summary_source() {
        // given
        let (pip, _vc) = pipeline(1);
        let mock = MockWriter::new().with_pipeline(pip);
        let mut e = entry(
            "01JSCF3W3RCXMSRKNPMQR4T5VF",
            "doc_summary",
            b"a short summary body that fits in one chunk",
        );
        e.chunk_source = ChunkSource::SessionSummary;

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls[0].chunks.len(), 1);
        assert_eq!(calls[0].chunks[0].source, ChunkSource::SessionSummary);
    }

    #[tokio::test]
    async fn should_fan_out_vectors_per_commit_sha() {
        // given — a summary (single chunk) with 2 commit_shas. Per PLAN
        // §3.8 option (b) this must produce 1 * 2 = 2 vectors. A log body
        // that produced N chunks with 2 commits would yield 2N.
        let (pip, vc) = pipeline(2);
        let mock = MockWriter::new().with_pipeline(pip);
        let mut e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"summary body");
        e.chunk_source = ChunkSource::SessionSummary;
        // entry() already sets commit_shas to 2 entries ["abc1234", "def5678"].

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let all = vc.all_vectors();
        assert_eq!(all.len(), 2, "1 chunk * 2 commits = 2 vectors");
        assert_eq!(all[0].id, "doc0:0:abc1234");
        assert_eq!(all[1].id, "doc0:0:def5678");
        assert_eq!(all[0].commit_sha.as_deref(), Some("abc1234"));
        assert_eq!(all[1].commit_sha.as_deref(), Some("def5678"));
        assert_eq!(all[0].source_type, "session_summary");
        // M5-3a: every upserted vector carries the session's repo slug so
        // query-service's semantic filter `eq(repo, <slug>)` matches.
        assert_eq!(all[0].repo, "rodesai/pachyderm");
        assert_eq!(all[1].repo, "rodesai/pachyderm");
    }

    #[tokio::test]
    async fn should_propagate_repo_through_writer_process_entry() {
        // given — a session whose SessionMetadata.repo is a non-default
        // slug. Drives the full MockWriter::process_entry pipeline (S3 →
        // chunk → embed → vector) so the recorded MockVectorClient batch
        // reflects exactly what the real writer would have upserted to
        // opendata-vector. Covers the Writer::process_entry → fan_out_vectors
        // → Vector.repo threading in one hop.
        let (pip, vc) = pipeline(2);
        let mock = MockWriter::new().with_pipeline(pip);
        let mut sm = meta("01JSCF3W3RCXMSRKNPMQR4T5VF", &["abc1234", "def5678"]);
        sm.repo = "acme-corp/recall".into();
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"summary body"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then — every vector the writer handed to the vector client
        // carries the session's repo. Two commits × one chunk = 2 rows.
        let all = vc.all_vectors();
        assert_eq!(all.len(), 2, "1 chunk * 2 commits = 2 vectors");
        for v in &all {
            assert_eq!(
                v.repo, "acme-corp/recall",
                "Writer::process_entry must thread SessionMetadata.repo into \
                 every emitted Vector (M5-3a)"
            );
        }
    }

    #[tokio::test]
    async fn should_emit_single_vector_with_none_commit_when_shas_empty() {
        // given — a session with NO commit_shas. PLAN §3.8 (b) fallback:
        // one vector per chunk, commit_sha=None, id `{doc_id}:{chunk_index}`.
        let (pip, vc) = pipeline(0);
        let mock = MockWriter::new().with_pipeline(pip);
        let sm = meta("01JSCF3W3RCXMSRKNPMQR4T5VF", &[]);
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"summary body"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let all = vc.all_vectors();
        assert_eq!(all.len(), 1, "1 chunk * 0 commits → 1 vector with None");
        assert_eq!(all[0].id, "doc0:0");
        assert!(all[0].commit_sha.is_none());
        // M5-3a: repo is stamped even when no commits are linked yet; a
        // session with an empty commit_shas list still belongs to a repo.
        assert_eq!(all[0].repo, "rodesai/pachyderm");
    }

    #[tokio::test]
    async fn should_not_ack_when_vector_upsert_fails() {
        // given — a pipeline where the vector client returns an error.
        // The MockWriter must surface WriteError::Vector so the runner
        // propagates it as RunError::Write and withholds the ack.
        let vc = Arc::new(MockVectorClient::new().fail("boom"));
        let pip = MockPipeline {
            chunker: Arc::new(default_bundle()),
            embedder: Arc::new(MockEmbedder::default_1024()),
            vector_client: vc.clone(),
        };
        let mock = MockWriter::new().with_pipeline(pip);
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"summary");

        // when
        let err = mock.process_entry(&e, 0).await.expect_err("vector fails");

        // then
        assert!(matches!(err, WriteError::Vector(_)), "got {err:?}");
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].did_s3);
        assert!(calls[0].did_embed);
        assert!(!calls[0].did_vector);
        assert!(!calls[0].did_ddb, "ddb must NOT run if vector upsert fails");
    }

    #[tokio::test]
    async fn should_write_in_order_s3_embed_vector_ddb() {
        // given — configure the vector step to fail. On failure the
        // recorded call's did_* flags snapshot progress: S3 + embed ran,
        // vector + DDB did NOT. That pins the ordering invariant.
        let vc = Arc::new(MockVectorClient::new().fail("ordering probe"));
        let pip = MockPipeline {
            chunker: Arc::new(default_bundle()),
            embedder: Arc::new(MockEmbedder::default_1024()),
            vector_client: vc,
        };
        let mock = MockWriter::new().with_pipeline(pip);
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"body");

        // when
        let _err = mock.process_entry(&e, 0).await.expect_err("vector fails");

        // then
        let call = &mock.calls()[0];
        assert!(call.did_s3);
        assert!(call.did_embed);
        assert!(!call.did_vector, "vector was configured to fail");
        assert!(!call.did_ddb, "ddb must be gated on vector success");
    }

    #[tokio::test]
    async fn should_preserve_existing_s3_then_ddb_ordering_without_regression() {
        // given — no pipeline wired; the mock drops straight to DDB. The
        // DDB-fails path proves S3 runs before DDB (the M1-5 invariant).
        let mock = MockWriter::new().fail_ddb("01JSCF3W3RCXMSRKNPMQR4T5VF");
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"payload");

        // when
        let err = mock.process_entry(&e, 0).await.expect_err("ddb fails");

        // then
        assert!(matches!(err, WriteError::Ddb { .. }));
        let call = &mock.calls()[0];
        assert!(call.did_s3, "S3 must run first");
        assert!(!call.did_embed, "no pipeline: embed step is skipped");
        assert!(!call.did_vector);
        assert!(!call.did_ddb);
    }

    #[test]
    fn should_stamp_repo_attribute_on_all_vectors_in_batch() {
        // given — a multi-chunk, multi-commit session. M5-3a's wedge:
        // every emitted Vector (both the commit-fanned branch and the
        // fallback none-commits branch below) must carry `repo`. A single
        // missing entry would silently drop that (chunk, commit) pair
        // from query-service's semantic-search results because
        // build_filter_json emits `eq(repo, <slug>)`.
        let c0 = Chunk::new_content("aaa", 0, ChunkSource::SessionLogChunk);
        let c1 = Chunk::new_content("bbb", 1, ChunkSource::SessionLogChunk);
        let embs: Vec<(Chunk, Vec<f32>)> = vec![(c0, vec![0.1]), (c1, vec![0.2])];
        let commits = vec!["sha-a".to_string(), "sha-b".to_string()];

        // when — N chunks × M commits = N*M vectors, plus a separate
        // no-commits call to exercise the fallback branch.
        let fanned = fan_out_vectors(&embs, "doc0", "rodesai/pachyderm", &commits);
        let fallback = fan_out_vectors(&embs, "doc0", "rodesai/pachyderm", &[]);

        // then — every vector in both batches carries the stamped repo,
        // including the commit_sha=None fallback rows.
        assert_eq!(fanned.len(), 4);
        for v in &fanned {
            assert_eq!(
                v.repo, "rodesai/pachyderm",
                "every commit-fanned vector must carry repo"
            );
        }
        assert_eq!(fallback.len(), 2);
        for v in &fallback {
            assert_eq!(
                v.repo, "rodesai/pachyderm",
                "every fallback (None-commit) vector must carry repo"
            );
            assert!(v.commit_sha.is_none());
        }
    }

    #[test]
    fn should_fan_out_vectors_chunk_major_when_multiple_commits() {
        // given — 2 chunks, 2 commit_shas. fan_out_vectors groups by chunk
        // so outputs are [c0/a, c0/b, c1/a, c1/b]. Keeps MockVectorClient
        // recording deterministic for assertion.
        let c0 = Chunk::new_content("aaa", 0, ChunkSource::SessionLogChunk);
        let c1 = Chunk::new_content("bbb", 1, ChunkSource::SessionLogChunk);
        let embs: Vec<(Chunk, Vec<f32>)> = vec![(c0, vec![0.1]), (c1, vec![0.2])];
        let commits = vec!["a".to_string(), "b".to_string()];

        // when
        let vecs = fan_out_vectors(&embs, "doc0", "owner/repo", &commits);

        // then
        assert_eq!(vecs.len(), 4);
        assert_eq!(vecs[0].id, "doc0:0:a");
        assert_eq!(vecs[1].id, "doc0:0:b");
        assert_eq!(vecs[2].id, "doc0:1:a");
        assert_eq!(vecs[3].id, "doc0:1:b");
        // M5-3a: every vector in the fan-out carries the session's repo.
        for v in &vecs {
            assert_eq!(v.repo, "owner/repo");
        }
    }

    #[test]
    fn should_map_chunk_source_to_vector_source_type() {
        // given/when/then
        assert_eq!(
            source_type_tag(ChunkSource::SessionSummary),
            "session_summary"
        );
        assert_eq!(
            source_type_tag(ChunkSource::SessionPrompt),
            "session_prompt"
        );
        assert_eq!(
            source_type_tag(ChunkSource::SessionLogChunk),
            "session_log_chunk"
        );
        assert_eq!(source_type_tag(ChunkSource::Issue), "issue");
    }

    // ---- M2-4: commit_to_sessions GSI fan-out ----

    fn item_str<'a>(
        item: &'a std::collections::HashMap<String, AttributeValue>,
        key: &str,
    ) -> &'a str {
        item.get(key).and_then(|v| v.as_s().ok()).map_or_else(
            || panic!("missing or non-string attribute {key}"),
            String::as_str,
        )
    }

    /// Partition the recorded `ddb_transact_items` into fan-out rows
    /// (keyed on real session/commit pairs) and the appended
    /// `__CHECKPOINT__` sentinel row. Tests that only care about the
    /// fan-out shape iterate over the first half; M2-5 tests assert
    /// directly on the checkpoint half.
    fn fan_out_rows(
        items: &[std::collections::HashMap<String, AttributeValue>],
    ) -> Vec<&std::collections::HashMap<String, AttributeValue>> {
        items
            .iter()
            .filter(|i| item_str(i, "session_id") != crate::sequence::CHECKPOINT_SENTINEL)
            .collect()
    }

    fn checkpoint_row(
        items: &[std::collections::HashMap<String, AttributeValue>],
    ) -> &std::collections::HashMap<String, AttributeValue> {
        items
            .iter()
            .find(|i| item_str(i, "session_id") == crate::sequence::CHECKPOINT_SENTINEL)
            .expect("checkpoint row must be appended post-M2-5")
    }

    #[tokio::test]
    async fn should_fan_out_one_ddb_item_per_commit_sha() {
        // given — a session linked to 3 commits must produce 3 DDB items,
        // one per (session_id, commit_sha) pair. The PK/SK shape matches
        // ddb_schema::SessionsTableSchema (PK=session_id, SK=commit_sha)
        // so the real TransactWriteItems call lands 3 rows.
        let mock = MockWriter::new();
        let sm = meta(
            "01JSCF3W3RCXMSRKNPMQR4T5VF",
            &["sha-aaa", "sha-bbb", "sha-ccc"],
        );
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"payload"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        let fan_out = fan_out_rows(&calls[0].ddb_transact_items);
        assert_eq!(
            fan_out.len(),
            3,
            "3 commits → 3 fan-out rows (checkpoint sentinel sits alongside)"
        );
        let commit_shas: Vec<&str> = fan_out.iter().map(|i| item_str(i, "commit_sha")).collect();
        assert_eq!(commit_shas, vec!["sha-aaa", "sha-bbb", "sha-ccc"]);
        for item in &fan_out {
            assert_eq!(item_str(item, "session_id"), "01JSCF3W3RCXMSRKNPMQR4T5VF");
            assert_eq!(item_str(item, "repo"), "rodesai/pachyderm");
        }
    }

    #[tokio::test]
    async fn should_write_sentinel_row_when_session_has_no_commits() {
        // given — a session with zero commit_shas must still produce one
        // DDB row so the M3-3 commit-branch query has a stable shape to
        // index against. The commit_sha attribute is the
        // ddb_schema::COMMIT_SHA_NONE sentinel.
        let mock = MockWriter::new();
        let sm = meta("01JSCF3W3RCXMSRKNPMQR4T5VF", &[]);
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"payload"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        let fan_out = fan_out_rows(&calls[0].ddb_transact_items);
        assert_eq!(fan_out.len(), 1);
        assert_eq!(item_str(fan_out[0], "commit_sha"), COMMIT_SHA_NONE);
        assert_eq!(
            item_str(fan_out[0], "session_id"),
            "01JSCF3W3RCXMSRKNPMQR4T5VF"
        );
    }

    #[tokio::test]
    async fn should_include_started_at_for_gsi_indexing() {
        // given — the commit_to_sessions GSI uses started_at as its sort
        // key, so every fan-out row must carry that attribute. A row
        // missing `started_at` would be silently dropped from the index.
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"body");

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then — the checkpoint sentinel row does NOT carry started_at
        // (it's not part of the GSI). Assert only over fan-out rows.
        let calls = mock.calls();
        let fan_out = fan_out_rows(&calls[0].ddb_transact_items);
        assert!(!fan_out.is_empty());
        for item in &fan_out {
            assert_eq!(item_str(item, "started_at"), "2026-04-19T22:00:00Z");
        }
    }

    #[tokio::test]
    async fn should_use_transactwriteitems_for_atomicity() {
        // given — a single MockWriter::process_entry invocation records
        // the fan-out items as one group on one MockCall. Multiple
        // process_entry calls would appear as separate MockCalls — the
        // per-call grouping is the "transacted as a group" invariant
        // (DDB executes each TransactWriteItems atomically per-call).
        let mock = MockWriter::new();
        let sm = meta("01JSCF3W3RCXMSRKNPMQR4T5VF", &["aa", "bb"]);
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"body"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        mock.process_entry(&e, 0).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1, "one process_entry call");
        let fan_out = fan_out_rows(&calls[0].ddb_transact_items);
        assert_eq!(
            fan_out.len(),
            2,
            "both (session, commit) pairs must be in the same transacted group"
        );
        // The checkpoint sentinel is also part of the same transaction,
        // so the total `ddb_transact_items` count is fan-out + 1.
        assert_eq!(
            calls[0].ddb_transact_items.len(),
            3,
            "transacted group = fan-out rows + checkpoint sentinel"
        );
    }

    #[tokio::test]
    async fn should_reject_session_with_over_100_commit_shas_cleanly() {
        // given — a session with 101 commit_shas exceeds DDB's
        // TransactWriteItems cap of 100 items (which the consumer
        // further reserves one slot of for the M2-5 checkpoint row, so
        // fan-out caps at MAX_FAN_OUT_PER_SESSION = 99). The writer
        // must fail with WriteError::TooManyCommits instead of
        // silently splitting the transaction.
        let commits: Vec<String> = (0..101).map(|i| format!("sha-{i:04}")).collect();
        let sm = SessionMetadata {
            session_id: "01JSCF3W3RCXMSRKNPMQR4T5VF".into(),
            schema_version: 1,
            agent: "claude-code".into(),
            model: "claude-opus-4-7".into(),
            started_at: "2026-04-19T22:00:00Z".into(),
            finished_at: None,
            commit_shas: commits,
            parent_session_id: None,
            repo: "rodesai/pachyderm".into(),
            branch: "main".into(),
            tags: vec![],
            ingested: false,
        };
        let mock = MockWriter::new();
        let e = Entry {
            session_metadata: sm,
            document_id: "doc0".into(),
            raw_bytes: Bytes::from_static(b"body"),
            source_type: "session".into(),
            chunk_source: ChunkSource::SessionSummary,
        };

        // when
        let err = mock
            .process_entry(&e, 0)
            .await
            .expect_err("too many commits");

        // then
        match err {
            WriteError::TooManyCommits {
                session_id,
                commit_count,
                max,
            } => {
                assert_eq!(session_id, "01JSCF3W3RCXMSRKNPMQR4T5VF");
                assert_eq!(commit_count, 101);
                assert_eq!(max, MAX_FAN_OUT_PER_SESSION);
            }
            other => panic!("expected TooManyCommits, got {other:?}"),
        }
        // S3 must have run (fail-fast landed at the DDB step) but DDB
        // itself must NOT have been attempted.
        let calls = mock.calls();
        assert!(calls[0].did_s3);
        assert!(!calls[0].did_ddb);
    }

    // ---- M2-5: last_ingest_sequence + __CHECKPOINT__ sentinel ----

    #[tokio::test]
    async fn should_write_last_ingest_sequence_in_transact_items() {
        // given — a single-entry, 2-commit session processed at
        // sequence 42. Every fan-out row plus the appended sentinel
        // must carry `last_ingest_sequence = 42` as a DDB Number.
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"body");

        // when
        mock.process_entry(&e, 42).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].sequence, 42);
        for item in &calls[0].ddb_transact_items {
            let seq = item
                .get(crate::sequence::LAST_INGEST_SEQUENCE_ATTR)
                .and_then(|v| v.as_n().ok())
                .unwrap_or_else(|| panic!("every row must carry last_ingest_sequence"));
            assert_eq!(seq, "42", "sequence must match the batch's");
        }
    }

    #[tokio::test]
    async fn should_append_checkpoint_sentinel_row_to_transaction() {
        // given — M2-5: the per-entry transaction ends with a sentinel
        // row at (session_id=__CHECKPOINT__, commit_sha=__CHECKPOINT__)
        // carrying the batch's sequence. That's the canonical read
        // target for startup's `GetItem`.
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"body");

        // when
        mock.process_entry(&e, 7).await.expect("ok");

        // then
        let calls = mock.calls();
        let row = checkpoint_row(&calls[0].ddb_transact_items);
        assert_eq!(item_str(row, "session_id"), "__CHECKPOINT__");
        assert_eq!(item_str(row, "commit_sha"), "__CHECKPOINT__");
        assert_eq!(
            row.get(crate::sequence::LAST_INGEST_SEQUENCE_ATTR)
                .and_then(|v| v.as_n().ok()),
            Some(&"7".to_string())
        );
    }

    #[tokio::test]
    async fn should_record_sequence_on_mock_call() {
        // given — the MockWriter records the sequence the runner
        // passed in so runner-level tests can assert the plumbing.
        let mock = MockWriter::new();
        let e = entry("01JSCF3W3RCXMSRKNPMQR4T5VF", "doc0", b"body");

        // when
        mock.process_entry(&e, 99).await.expect("ok");

        // then
        let calls = mock.calls();
        assert_eq!(calls[0].sequence, 99);
    }
}
