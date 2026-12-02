//! Message indexing and the concurrent live-ingest boundary.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryDecision {
    Continue,
    Stop,
}

/// Tracks whether the already-indexed portion of channel history is contiguous.
///
/// Batches are supplied in Discord's newest-to-oldest order. In chronological
/// order, the valid boundary is an indexed prefix followed by an unindexed
/// suffix. Once a discontinuity is observed, an entire older batch must be
/// indexed before indexing can stop.
#[derive(Debug, Default)]
pub struct IndexBoundary {
    seen_indexed: bool,
    discontinuity: bool,
}

impl IndexBoundary {
    pub fn observe_batch(&mut self, _newest_first: &[bool]) -> BoundaryDecision {
        // RED phase: intentionally incomplete implementation. The contract
        // tests in crate::tests::message_indexer define the required behavior.
        BoundaryDecision::Continue
    }
}
