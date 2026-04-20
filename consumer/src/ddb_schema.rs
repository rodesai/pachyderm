//! `DynamoDB` schema setup for the Recall consumer.
//!
//! M2-4 responsibility: idempotently materialize the `recall_sessions`
//! table + `commit_to_sessions` GSI at consumer startup so no separate init
//! container or human-run migration step is needed (see
//! `compose/docker-compose.yml`).
//!
//! ## Table shape — Option C (single-table fan-out)
//!
//! PLAN.md §3.5 prescribes a commit→sessions GSI. We picked the idiomatic
//! DDB single-table pattern rather than adding a second table or relying
//! on `List` attributes (GSIs only index scalar attributes):
//!
//! - **PK** `session_id` (S) — the ULID.
//! - **SK** `commit_sha` (S) — one row per `(session, commit)` pair. For
//!   sessions with N `commit_shas` we write N rows; for sessions with zero
//!   commits we write one row with `commit_sha = "__NONE__"` (see
//!   [`COMMIT_SHA_NONE`]) so the row still exists and the M3-3 commit-branch
//!   query path has a single well-defined row shape.
//! - **GSI `commit_to_sessions`** — PK `commit_sha` (S), SK `started_at`
//!   (S). Projection: `INCLUDE` with `session_id, repo` — the query-service
//!   (M3-2 / M3-3) reads `session_id` + `repo` off the GSI and follows back
//!   to the main table if it needs more.
//!
//! Fan-out happens at write time in [`crate::writer::Writer::process_entry`]
//! via `TransactWriteItems` so every item lands atomically per session.
//!
//! ## Exactly-once attributes (M2-5)
//!
//! Every fan-out row carries `last_ingest_sequence` (DDB Number) —
//! the batch sequence that wrote the row. The canonical checkpoint
//! target, however, is a dedicated **sentinel row** at
//! `(session_id=__CHECKPOINT__, commit_sha=__CHECKPOINT__)` carrying
//! the same attribute. The consumer reads the sentinel on startup via
//! [`crate::sequence::read_last_acked_sequence`] and passes the value
//! to `Collector::initialize(Some(seq))`; see
//! [`crate::sequence::CHECKPOINT_SENTINEL`] for details.
//!
//! No schema change is required — DDB items are schemaless, and both
//! `last_ingest_sequence` and the sentinel row fit inside the existing
//! PK/SK shape. The sentinel PK + SK share the
//! `__DOUBLE_UNDERSCORED__` convention with [`COMMIT_SHA_NONE`] so a
//! DDB dump can `grep ^__` to find all out-of-band rows in one shot.
//!
//! ## Idempotence
//!
//! [`ensure_tables`] `CreateTable` on each call. `ResourceInUseException`
//! means the table already exists — we verify the existing schema matches
//! the expected shape, log, and succeed. Any other failure bubbles up as
//! [`SchemaError`].

#![allow(clippy::module_name_repetitions)]

use aws_sdk_dynamodb::operation::create_table::CreateTableError;
use aws_sdk_dynamodb::types::{
    AttributeDefinition, BillingMode, GlobalSecondaryIndex, KeySchemaElement, KeyType, Projection,
    ProjectionType, ScalarAttributeType,
};
use thiserror::Error;

/// Sentinel `commit_sha` value for sessions that have no linked commits.
///
/// PLAN.md §3.5 models many-to-many between sessions and commits. A
/// session with zero `commit_shas` still gets one DDB row so the
/// M3-3 commit-branch query path is well-defined: we write a single row
/// with `commit_sha = COMMIT_SHA_NONE` and skip the GSI entry lookup when
/// the caller queries for this sentinel.
///
/// Double-underscored to keep it out-of-band from real SHA-1 commit hashes
/// (which are all lowercase hex) — a query for this value can only come
/// from the consumer.
pub const COMMIT_SHA_NONE: &str = "__NONE__";

/// Name of the commit→sessions GSI, per PLAN.md §3.5.
pub const COMMIT_TO_SESSIONS_INDEX: &str = "commit_to_sessions";

/// Errors bubbled up from [`ensure_tables`].
#[derive(Debug, Error)]
pub enum SchemaError {
    /// Wrapping a `CreateTableError` we could not classify as
    /// `ResourceInUseException` — i.e. the table does not already exist
    /// and the create call failed for some other reason.
    #[error("create_table failed for {table}: {source}")]
    CreateTable {
        table: String,
        #[source]
        source: anyhow::Error,
    },
    /// Wrapping a `DescribeTableError` triggered by the fallback path when
    /// the table already exists and we need to verify its shape.
    #[error("describe_table failed for {table}: {source}")]
    DescribeTable {
        table: String,
        #[source]
        source: anyhow::Error,
    },
    /// The table exists but its schema does not match what we would have
    /// created. Operators hit this when the compose stack is started with
    /// a stale volume — the consumer refuses to fall back silently.
    #[error("existing table {table} has unexpected schema: {detail}")]
    SchemaMismatch { table: String, detail: String },
}

/// Declarative description of the table layout the consumer requires.
///
/// Returning this from a builder function gives tests a stable fixture to
/// assert on WITHOUT running against `DynamoDB` Local — see
/// `should_create_table_with_expected_schema_and_gsi` in this module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionsTableSchema {
    pub table_name: String,
    pub primary_key: KeyPair,
    pub gsi_name: String,
    pub gsi_key: KeyPair,
    pub gsi_projection: Vec<String>,
}

/// PK + SK pair — both are String attributes per the table shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyPair {
    pub partition_key: String,
    pub sort_key: String,
}

impl SessionsTableSchema {
    /// Build the canonical schema description for `table_name`. Pure —
    /// no SDK calls, safe to use as a test fixture.
    #[must_use]
    pub fn for_table(table_name: impl Into<String>) -> Self {
        Self {
            table_name: table_name.into(),
            primary_key: KeyPair {
                partition_key: "session_id".to_string(),
                sort_key: "commit_sha".to_string(),
            },
            gsi_name: COMMIT_TO_SESSIONS_INDEX.to_string(),
            gsi_key: KeyPair {
                partition_key: "commit_sha".to_string(),
                sort_key: "started_at".to_string(),
            },
            gsi_projection: vec!["session_id".to_string(), "repo".to_string()],
        }
    }
}

/// Idempotently create the `recall_sessions` table (with the
/// `commit_to_sessions` GSI) in `DynamoDB`.
///
/// On `ResourceInUseException` the table is assumed to exist — we
/// `DescribeTable` to verify the shape matches and return `Ok(())`. Any
/// structural drift surfaces as [`SchemaError::SchemaMismatch`] so operators
/// get a clear failure instead of silent divergence.
///
/// # Errors
/// Propagates any `CreateTable` failure other than `ResourceInUseException`,
/// plus any `DescribeTable` / schema-mismatch failures from the existing-table
/// verification branch.
pub async fn ensure_tables(
    client: &aws_sdk_dynamodb::Client,
    sessions_table: &str,
) -> Result<(), SchemaError> {
    let schema = SessionsTableSchema::for_table(sessions_table);
    match create_sessions_table(client, &schema).await {
        Ok(()) => {
            tracing::info!(table = %schema.table_name, "ddb: created sessions table");
            Ok(())
        }
        Err(SchemaError::CreateTable { source, .. }) if is_already_exists(&source) => {
            tracing::info!(table = %schema.table_name, "ddb: sessions table already exists; verifying schema");
            verify_existing_schema(client, &schema).await
        }
        Err(e) => Err(e),
    }
}

/// Helper: true if the underlying `CreateTable` error was a
/// `ResourceInUseException` (table already exists). We classify at the
/// `anyhow::Error` boundary because `ensure_tables` wraps the AWS SDK
/// error into `SchemaError::CreateTable` before pattern-matching.
fn is_already_exists(err: &anyhow::Error) -> bool {
    err.chain().any(|cause| {
        cause
            .downcast_ref::<aws_sdk_dynamodb::error::SdkError<CreateTableError>>()
            .is_some_and(|sdk_err| {
                matches!(
                    sdk_err,
                    aws_sdk_dynamodb::error::SdkError::ServiceError(e)
                        if e.err().is_resource_in_use_exception()
                )
            })
    })
}

async fn create_sessions_table(
    client: &aws_sdk_dynamodb::Client,
    schema: &SessionsTableSchema,
) -> Result<(), SchemaError> {
    // Attribute definitions cover BOTH the base table keys (session_id,
    // commit_sha) AND the GSI's additional key (started_at). commit_sha
    // is the base-table SK and the GSI PK, so it appears once.
    let attr_defs = vec![
        build_attr_def("session_id"),
        build_attr_def("commit_sha"),
        build_attr_def("started_at"),
    ];
    let key_schema = vec![
        build_key_element("session_id", KeyType::Hash),
        build_key_element("commit_sha", KeyType::Range),
    ];
    let gsi = build_gsi(schema);

    client
        .create_table()
        .table_name(&schema.table_name)
        .set_attribute_definitions(Some(attr_defs))
        .set_key_schema(Some(key_schema))
        .billing_mode(BillingMode::PayPerRequest)
        .global_secondary_indexes(gsi)
        .send()
        .await
        .map(|_| ())
        .map_err(|e| SchemaError::CreateTable {
            table: schema.table_name.clone(),
            source: anyhow::Error::new(e),
        })
}

fn build_attr_def(name: &str) -> AttributeDefinition {
    // `.build()` on AttributeDefinitionBuilder returns Result because the
    // type enforces `attribute_name` + `attribute_type` as required fields;
    // both are set here so `.expect` is structural, not recoverable.
    AttributeDefinition::builder()
        .attribute_name(name)
        .attribute_type(ScalarAttributeType::S)
        .build()
        .expect("attribute_name and attribute_type set above")
}

fn build_key_element(name: &str, kind: KeyType) -> KeySchemaElement {
    KeySchemaElement::builder()
        .attribute_name(name)
        .key_type(kind)
        .build()
        .expect("attribute_name and key_type set above")
}

fn build_gsi(schema: &SessionsTableSchema) -> GlobalSecondaryIndex {
    // Projection: INCLUDE (session_id, repo) — the query-service reads
    // session_id off the GSI (for the fan-back lookup) plus repo (for the
    // PLAN.md §3.6 `filter repo=X` step). Everything else falls back to the
    // base-table read.
    let projection = Projection::builder()
        .projection_type(ProjectionType::Include)
        .set_non_key_attributes(Some(schema.gsi_projection.clone()))
        .build();
    GlobalSecondaryIndex::builder()
        .index_name(&schema.gsi_name)
        .key_schema(build_key_element(
            &schema.gsi_key.partition_key,
            KeyType::Hash,
        ))
        .key_schema(build_key_element(&schema.gsi_key.sort_key, KeyType::Range))
        .projection(projection)
        .build()
        .expect("index_name / key_schema / projection all set above")
}

async fn verify_existing_schema(
    client: &aws_sdk_dynamodb::Client,
    schema: &SessionsTableSchema,
) -> Result<(), SchemaError> {
    let desc = client
        .describe_table()
        .table_name(&schema.table_name)
        .send()
        .await
        .map_err(|e| SchemaError::DescribeTable {
            table: schema.table_name.clone(),
            source: anyhow::Error::new(e),
        })?;
    let table = desc.table().ok_or_else(|| SchemaError::SchemaMismatch {
        table: schema.table_name.clone(),
        detail: "describe_table returned no Table payload".to_string(),
    })?;

    // Base-table key schema.
    let pk_ok = table.key_schema().iter().any(|k| {
        k.attribute_name() == schema.primary_key.partition_key && k.key_type() == &KeyType::Hash
    });
    let sk_ok = table.key_schema().iter().any(|k| {
        k.attribute_name() == schema.primary_key.sort_key && k.key_type() == &KeyType::Range
    });
    if !pk_ok || !sk_ok {
        return Err(SchemaError::SchemaMismatch {
            table: schema.table_name.clone(),
            detail: format!(
                "base key schema mismatch (expected PK={} / SK={})",
                schema.primary_key.partition_key, schema.primary_key.sort_key,
            ),
        });
    }

    // GSI exists with the right key schema.
    let gsi_ok = table.global_secondary_indexes().iter().any(|g| {
        g.index_name() == Some(schema.gsi_name.as_str())
            && g.key_schema().iter().any(|k| {
                k.attribute_name() == schema.gsi_key.partition_key && k.key_type() == &KeyType::Hash
            })
            && g.key_schema().iter().any(|k| {
                k.attribute_name() == schema.gsi_key.sort_key && k.key_type() == &KeyType::Range
            })
    });
    if !gsi_ok {
        return Err(SchemaError::SchemaMismatch {
            table: schema.table_name.clone(),
            detail: format!("GSI {} missing or wrong key schema", schema.gsi_name),
        });
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_expose_commit_sha_none_sentinel_with_double_underscores() {
        // given/when/then — guards the sentinel value against accidental
        // rename. The M2-5 exactly-once restart and the M3-3 commit-branch
        // query both depend on this literal staying stable.
        assert_eq!(COMMIT_SHA_NONE, "__NONE__");
    }

    #[test]
    fn should_build_sessions_table_schema_with_expected_keys_and_gsi() {
        // given
        let schema = SessionsTableSchema::for_table("recall_sessions");

        // when / then
        assert_eq!(schema.table_name, "recall_sessions");
        assert_eq!(schema.primary_key.partition_key, "session_id");
        assert_eq!(schema.primary_key.sort_key, "commit_sha");
        assert_eq!(schema.gsi_name, "commit_to_sessions");
        assert_eq!(schema.gsi_key.partition_key, "commit_sha");
        assert_eq!(schema.gsi_key.sort_key, "started_at");
        assert_eq!(
            schema.gsi_projection,
            vec!["session_id".to_string(), "repo".to_string()]
        );
    }

    #[test]
    fn should_create_table_with_expected_schema_and_gsi() {
        // given — assert on the *shape* that would be sent to DynamoDB:
        // attribute defs, primary-key schema, GSI key schema, GSI
        // projection. This exercises the same builder helpers that
        // `ensure_tables` uses without hitting a real endpoint (the
        // DDB-Local integration lives in the compose smoke suite).
        let schema = SessionsTableSchema::for_table("recall_sessions");

        // when
        let gsi = build_gsi(&schema);
        let pk = build_key_element("session_id", KeyType::Hash);
        let sk = build_key_element("commit_sha", KeyType::Range);
        let ad_session = build_attr_def("session_id");
        let ad_commit = build_attr_def("commit_sha");
        let ad_started = build_attr_def("started_at");

        // then — primary key shape
        assert_eq!(pk.attribute_name(), "session_id");
        assert_eq!(pk.key_type(), &KeyType::Hash);
        assert_eq!(sk.attribute_name(), "commit_sha");
        assert_eq!(sk.key_type(), &KeyType::Range);

        // attribute defs are all String-typed
        for ad in [&ad_session, &ad_commit, &ad_started] {
            assert_eq!(ad.attribute_type(), &ScalarAttributeType::S);
        }

        // GSI shape: name, keys, projection
        assert_eq!(gsi.index_name(), "commit_to_sessions");
        let gsi_keys: Vec<(&str, &KeyType)> = gsi
            .key_schema()
            .iter()
            .map(|k| (k.attribute_name(), k.key_type()))
            .collect();
        assert_eq!(
            gsi_keys,
            vec![
                ("commit_sha", &KeyType::Hash),
                ("started_at", &KeyType::Range),
            ]
        );
        let proj = gsi.projection().expect("projection set");
        assert_eq!(proj.projection_type(), Some(&ProjectionType::Include));
        assert_eq!(
            proj.non_key_attributes(),
            &["session_id".to_string(), "repo".to_string()]
        );
    }
}
