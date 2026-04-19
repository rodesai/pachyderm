//! Recall embedding abstraction.
//!
//! Defines the [`Embedder`] trait (async, batch-oriented) used by the consumer
//! pipeline to turn [`Chunk`]s into dense vectors, plus a deterministic
//! [`MockEmbedder`] suitable for tests and Phase-1 compose smoke runs.
//!
//! Real implementations (`VoyageEmbedder`, `ClaudeEmbedder`) land in later
//! tasks gated on Phase-2 secrets — see `PLAN.md` §3.5 for the roadmap.
//!
//! Downstream code should depend on `dyn Embedder` (or a generic bound) and
//! swap [`MockEmbedder`] out for a real impl by changing a single
//! construction site.

pub mod embedder;
pub mod mock;

pub use embedder::{EmbedError, Embedder};
pub use mock::MockEmbedder;
pub use recall_common::{Chunk, ChunkSource};
