//! Token-aware chunking for Recall documents.
//!
//! Implements `PLAN.md` §3.5: summaries/prompts/issues collapse to a single
//! chunk, while `log.md` bodies split into overlapping ~1000-token windows
//! with 100-token overlap between adjacent chunks.
//!
//! # Example
//!
//! ```no_run
//! use recall_chunk::{chunk_document, defaults::for_source};
//! use recall_common::ChunkSource;
//!
//! let strategy = for_source(ChunkSource::SessionSummary);
//! let chunks = chunk_document("a short summary", ChunkSource::SessionSummary, &*strategy)
//!     .expect("non-empty content");
//! assert_eq!(chunks.len(), 1);
//! ```

pub mod chunker;
pub mod defaults;
pub mod strategy;

pub use chunker::{chunk_document, ChunkingError};
pub use defaults::for_source;
pub use strategy::{ChunkStrategy, SingleChunk, TokenWindow, Tokenizer};
