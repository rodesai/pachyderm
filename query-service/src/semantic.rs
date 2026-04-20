//! Semantic retrieval branch of `POST /v1/context`.
//!
//! Implements the semantic half of PLAN §3.6: embed the prompt, search the
//! vector DB with a repo + source-type filter, and return one
//! [`ContextResult`] per raw hit. The merge / rerank / excerpt decoration
//! steps land in M3-4 — this module deliberately does NOT deduplicate,
//! truncate, or post-process; it returns what the vector backend said, in
//! the order it said it.

use recall_common::{Chunk, ChunkSource};
use recall_embed::Embedder;

use crate::types::{ContextRequest, ContextResult};
use crate::vector_search::{SearchFilter, SearchHit, VectorSearchClient};

/// Over-fetch factor per PLAN §3.6: "`k=k*3`". The merge step in M3-4
/// reranks and truncates to `k` — this over-fetch gives it headroom.
const OVERFETCH_MULTIPLIER: usize = 3;

/// Source-type allow-list for the semantic branch, per PLAN §3.6:
/// `session_summary`, `session_prompt`, `issue`. `session_log_chunk` is
/// deliberately excluded — logs are index-only (we embed them for recall
/// breadth) but not retrieval-eligible at this endpoint.
const ALLOWED_SOURCE_TYPES: &[&str] = &["session_summary", "session_prompt", "issue"];

/// Run the semantic retrieval branch.
///
/// Pipeline:
/// 1. Wrap `request.prompt` as a single [`Chunk`] tagged `SessionPrompt` —
///    queries at this endpoint ARE prompt-shaped (the agent is asking a
///    question the same way a human would phrase a session prompt), so
///    picking `SessionPrompt` over the summary/log tags keeps the
///    embedder's conditioning consistent with the production corpus.
///    The tag ONLY affects the mock embedder's hash seed; real embedders
///    are tag-agnostic.
/// 2. `embedder.embed_batch(&[chunk])` — one vector out.
/// 3. Build the `repo + source_type` filter from the request.
/// 4. `vector_client.search(&embedding, k=request.k * OVERFETCH_MULTIPLIER, filter)`.
/// 5. Decode each [`SearchHit`] into a [`ContextResult`] with
///    `reason = "vector"`. Defensive: skip hits missing required attributes
///    rather than poisoning the response with a 500 — logs a `warn!` so
///    ingest-side bugs show up in ops without stranding the query path.
pub async fn run_semantic_branch(
    embedder: &dyn Embedder,
    vector_client: &dyn VectorSearchClient,
    request: &ContextRequest,
) -> Result<Vec<ContextResult>, anyhow::Error> {
    let query_chunk = Chunk::new_content(request.prompt.clone(), 0, ChunkSource::SessionPrompt);
    let output = embedder.embed_batch(&[query_chunk]).await?;
    // `embed_batch` returns one (Chunk, Vec<f32>) per input; we only sent one.
    let (_, embedding) = output
        .into_iter()
        .next()
        .ok_or_else(|| anyhow::anyhow!("embedder returned no vectors for prompt"))?;

    let filter = SearchFilter {
        repo: request.repo.clone(),
        source_types: ALLOWED_SOURCE_TYPES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    };

    let k = request.k.saturating_mul(OVERFETCH_MULTIPLIER);
    let hits = vector_client
        .search(&embedding, k, filter)
        .await
        .map_err(|e| anyhow::anyhow!("vector search failed: {e}"))?;

    let mut results = Vec::with_capacity(hits.len());
    for hit in hits {
        match hit_to_context_result(&hit) {
            Some(r) => results.push(r),
            None => {
                tracing::warn!(
                    hit_id = %hit.id,
                    "semantic hit missing required attribute; skipping"
                );
            }
        }
    }
    Ok(results)
}

/// Decode a [`SearchHit`] into a [`ContextResult`]. Missing fields return
/// `None` — caller logs and skips. M3-4 will replace the empty
/// `summary_excerpt` / `s3_url` with real S3 fetches.
fn hit_to_context_result(hit: &SearchHit) -> Option<ContextResult> {
    let attrs = hit.attributes.as_object()?;

    let source_type = attrs.get("source_type")?.as_str()?.to_string();
    let document_id = attrs.get("document_id")?.as_str()?.to_string();
    let started_at = attrs
        .get("started_at")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let commits: Vec<String> = attrs
        .get("commit_sha")
        .and_then(|v| v.as_str())
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();

    Some(ContextResult {
        source_type,
        source_id: document_id,
        score: hit.score,
        reason: "vector".to_string(),
        commits,
        // M3-4 populates these from S3 excerpt fetch.
        summary_excerpt: String::new(),
        s3_url: String::new(),
        started_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector_search::MockVectorSearchClient;
    use recall_embed::MockEmbedder;
    use serde_json::json;

    fn req(k: usize) -> ContextRequest {
        ContextRequest {
            prompt: "how do we chunk sessions?".into(),
            commit_shas: vec![],
            repo: "rodesai/pachyderm".into(),
            k,
            include_issues: true,
        }
    }

    #[tokio::test]
    async fn should_request_k_times_3_from_vector_backend() {
        // given
        let embedder = MockEmbedder::default_1024();
        let client = MockVectorSearchClient::new();

        // when
        run_semantic_branch(&embedder, &client, &req(5))
            .await
            .expect("ok");

        // then
        let calls = client.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].k, 15, "k=5 must over-fetch 15 (k*3)");
    }

    #[tokio::test]
    async fn should_pass_repo_and_source_types_on_filter() {
        // given
        let embedder = MockEmbedder::default_1024();
        let client = MockVectorSearchClient::new();

        // when
        run_semantic_branch(&embedder, &client, &req(10))
            .await
            .expect("ok");

        // then
        let calls = client.calls();
        assert_eq!(calls[0].filter.repo, "rodesai/pachyderm");
        assert_eq!(
            calls[0].filter.source_types,
            vec![
                "session_summary".to_string(),
                "session_prompt".to_string(),
                "issue".to_string()
            ]
        );
    }

    #[tokio::test]
    async fn should_return_empty_results_when_backend_returns_no_hits() {
        // given
        let embedder = MockEmbedder::default_1024();
        let client = MockVectorSearchClient::new();

        // when
        let out = run_semantic_branch(&embedder, &client, &req(10))
            .await
            .expect("ok");

        // then
        assert!(out.is_empty());
    }

    #[tokio::test]
    async fn should_map_hits_to_context_results_with_reason_vector() {
        // given
        let embedder = MockEmbedder::default_1024();
        let hit = SearchHit {
            id: "doc0:0:abc".into(),
            score: 0.87,
            attributes: json!({
                "source_type": "session_summary",
                "document_id": "01JS8R4RCHW4TKN5QMPR6BV1AX",
                "commit_sha": "abc1234",
                "started_at": "2026-04-19T00:00:00Z",
            }),
        };
        let client = MockVectorSearchClient::new().with_hits(vec![hit]);

        // when
        let out = run_semantic_branch(&embedder, &client, &req(3))
            .await
            .expect("ok");

        // then
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].source_type, "session_summary");
        assert_eq!(out[0].source_id, "01JS8R4RCHW4TKN5QMPR6BV1AX");
        assert_eq!(out[0].reason, "vector");
        assert!((out[0].score - 0.87).abs() < 1e-6);
        assert_eq!(out[0].commits, vec!["abc1234".to_string()]);
        assert_eq!(out[0].started_at, "2026-04-19T00:00:00Z");
    }

    #[tokio::test]
    async fn should_skip_hit_missing_document_id() {
        // given
        let embedder = MockEmbedder::default_1024();
        let hit = SearchHit {
            id: "doc0:0".into(),
            score: 0.5,
            attributes: json!({ "source_type": "session_summary" }),
        };
        let client = MockVectorSearchClient::new().with_hits(vec![hit]);

        // when
        let out = run_semantic_branch(&embedder, &client, &req(3))
            .await
            .expect("ok");

        // then — defensive guard: missing attribute means skip, not 500.
        assert!(out.is_empty());
    }
}
