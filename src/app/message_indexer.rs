//! Message indexing and the concurrent live-ingest boundary.

/// Whether history pagination should fetch another older batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryDecision {
    /// The indexer has not established a safe contiguous boundary yet.
    Continue,
    /// A contiguous indexed boundary has been established.
    Stop,
}

/// Tracks whether the already-indexed portion of channel history is contiguous.
///
/// Batches are supplied in Discord's newest-to-oldest order. In chronological
/// order, a valid boundary is an indexed prefix followed by an unindexed suffix.
/// Reversing that order means the API sequence must contain zero or more
/// unindexed messages followed by zero or more indexed messages.
///
/// If an indexed message is encountered and an older message is not indexed,
/// history is discontinuous. After that happens, the indexer requires a full
/// older batch of indexed messages before it can stop. State is retained across
/// calls so a discontinuity between two API batches is detected as well.
#[derive(Debug, Default)]
pub struct IndexBoundary {
    seen_indexed: bool,
    discontinuity: bool,
}

impl IndexBoundary {
    /// Observes one batch's pre-ingestion database state, newest message first.
    ///
    /// Each Boolean must describe whether the message was already in the
    /// database before this batch was inserted. Empty batches never establish a
    /// boundary; the caller should treat an empty API response as end-of-history.
    pub fn observe_batch(&mut self, newest_first: &[bool]) -> BoundaryDecision {
        if newest_first.is_empty() {
            return BoundaryDecision::Continue;
        }

        // Once a gap has been observed, a subsequent *entire* older batch
        // already present in the database is the confirmation boundary.
        if self.discontinuity {
            return if newest_first.iter().all(|indexed| *indexed) {
                BoundaryDecision::Stop
            } else {
                BoundaryDecision::Continue
            };
        }

        for &indexed in newest_first {
            if indexed {
                self.seen_indexed = true;
            } else if self.seen_indexed {
                // We have already seen an indexed newer message, but this
                // older message is missing. Live ingestion may have jumped
                // ahead of the historical scan.
                self.discontinuity = true;
            }
        }

        if self.discontinuity {
            BoundaryDecision::Continue
        } else if self.seen_indexed {
            // The sequence so far is unindexed-newer followed by
            // indexed-older, which is the valid boundary in API order.
            BoundaryDecision::Stop
        } else {
            BoundaryDecision::Continue
        }
    }

    /// Returns whether a discontinuity has been encountered.
    pub fn has_discontinuity(&self) -> bool {
        self.discontinuity
    }
}
