//! End-to-end invariants for `chunk_document` against a realistic
//! multi-kb `log.md`-shaped body.

use std::fmt::Write as _;

use recall_chunk::{chunk_document, for_source, Tokenizer};
use recall_common::ChunkSource;

fn synthetic_log(lines: usize) -> String {
    let mut s = String::new();
    for i in 0..lines {
        // Shape ~ the mixture of timestamps, tool names, and prose a real log has.
        writeln!(
            &mut s,
            "[2026-04-19T15:{:02}:{:02}Z] tool_call=edit path=src/foo_{i}.rs result=ok \
             notes=\"ran cargo test, 2 failures converted to passes; chunking logic stable\" ",
            (i / 60) % 60,
            i % 60,
        )
        .expect("write to String never fails");
    }
    s
}

#[test]
fn should_produce_multiple_overlapping_log_chunks_for_multi_kb_input() {
    // given: ~2500+ tokens of realistic log content
    let content = synthetic_log(400);
    let tok = Tokenizer::cl100k();
    let total_tokens = tok.encode(&content).len();
    assert!(
        total_tokens > 2000,
        "fixture too small: {total_tokens} tokens"
    );

    let strategy = for_source(ChunkSource::SessionLogChunk);

    // when
    let chunks = chunk_document(&content, ChunkSource::SessionLogChunk, &*strategy)
        .expect("non-empty content");

    // then: multiple chunks, monotonic indices, all tagged as log chunks
    assert!(
        chunks.len() >= 2,
        "expected multiple chunks for {total_tokens}-token log, got {}",
        chunks.len()
    );
    for (i, c) in chunks.iter().enumerate() {
        assert_eq!(c.index, i);
        assert_eq!(c.source, ChunkSource::SessionLogChunk);
        assert!(!c.content.is_empty());
    }

    // And: consecutive chunks share 100 tokens (the configured overlap).
    for pair in chunks.windows(2) {
        let a = tok.encode(&pair[0].content);
        let b = tok.encode(&pair[1].content);
        let overlap_len = 100usize.min(a.len()).min(b.len());
        assert_eq!(
            &a[a.len() - overlap_len..],
            &b[..overlap_len],
            "overlap invariant violated between chunk {} and {}",
            pair[0].index,
            pair[1].index,
        );
    }
}

#[test]
fn should_round_trip_single_chunk_sources_unchanged() {
    for (source, body) in [
        (ChunkSource::SessionSummary, "a short summary body"),
        (ChunkSource::SessionPrompt, "prompt text\nwith a newline"),
        (ChunkSource::Issue, "issue title\n\nissue body text"),
    ] {
        let strat = for_source(source);
        let chunks = chunk_document(body, source, &*strat).unwrap();
        assert_eq!(chunks.len(), 1, "source {source:?} must emit one chunk");
        assert_eq!(chunks[0].content, body, "source {source:?} content changed");
        assert_eq!(chunks[0].index, 0);
        assert_eq!(chunks[0].source, source);
    }
}
