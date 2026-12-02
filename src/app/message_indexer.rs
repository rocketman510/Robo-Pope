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

/// Data needed to store a Discord message and its initial content revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageInput {
    pub discord_message_id: String,
    pub guild_id: Option<String>,
    pub channel_id: String,
    pub timestamp: String,
    pub author_id: String,
    pub author_nickname_at_time_of_send: Option<String>,
    pub author_username_at_time_of_send: String,
    pub reply_to_id: Option<String>,
    pub bot: bool,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageMetadata {
    pub discord_message_id: String,
    pub guild_id: Option<String>,
    pub channel_id: String,
    pub timestamp: String,
    pub author_id: String,
    pub author_nickname_at_time_of_send: Option<String>,
    pub author_username_at_time_of_send: String,
    pub reply_to_id: Option<String>,
    pub bot: bool,
    pub deleted_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageRevision {
    pub hash: String,
    pub discord_message_id: String,
    pub timestamp: String,
    pub content: String,
    pub original: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageInteractionInput {
    pub discord_message_id: String,
    pub react_emoji_id: String,
    pub timestamp: String,
    pub react_user_id: String,
    pub is_add: bool,
    pub is_super: bool,
}

/// SQLite-backed message history, separate from the framework routing Store.
#[derive(Clone, Default)]
pub struct MessageDatabase;

impl MessageDatabase {
    pub fn open(_path: impl AsRef<std::path::Path>) -> anyhow::Result<Self> { Ok(Self) }
    pub fn in_memory() -> anyhow::Result<Self> { Ok(Self) }

    /// Inserts missing messages and returns whether each message existed before
    /// this batch began. The operation is intended to be atomic for race safety.
    pub async fn ingest_batch(&self, _messages: Vec<MessageInput>) -> anyhow::Result<Vec<bool>> {
        todo!("RED: implement atomic SQLite batch ingestion")
    }

    pub async fn contains_message(&self, _message_id: String) -> anyhow::Result<bool> {
        todo!("RED: implement message existence query")
    }

    pub async fn metadata(&self, _message_id: String) -> anyhow::Result<Option<MessageMetadata>> {
        todo!("RED: implement metadata query")
    }

    pub async fn append_revision(
        &self,
        _message_id: String,
        _timestamp: String,
        _content: String,
    ) -> anyhow::Result<String> {
        todo!("RED: implement append-only revision insertion")
    }

    pub async fn latest_revision(&self, _message_id: String) -> anyhow::Result<Option<MessageRevision>> {
        todo!("RED: implement latest revision query")
    }

    pub async fn revision_count(&self, _message_id: String) -> anyhow::Result<u64> {
        todo!("RED: implement revision count query")
    }

    pub async fn record_interaction(&self, _interaction: MessageInteractionInput) -> anyhow::Result<String> {
        todo!("RED: implement interaction event insertion")
    }

    pub async fn interaction_count(&self, _message_id: String) -> anyhow::Result<u64> {
        todo!("RED: implement interaction count query")
    }

    pub async fn mark_deleted(&self, _message_id: String, _timestamp: String) -> anyhow::Result<()> {
        todo!("RED: implement deletion tombstone")
    }
}
