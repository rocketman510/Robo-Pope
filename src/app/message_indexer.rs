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
    needs_confirmation: bool,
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

        // A clean-looking transition is only a candidate until one more
        // older page confirms that the indexed run continues across the page
        // boundary. Without this look-ahead, a gap beginning on the next page
        // would be invisible.
        if self.needs_confirmation {
            if newest_first.iter().all(|indexed| *indexed) {
                return BoundaryDecision::Stop;
            }

            self.discontinuity = true;
            self.needs_confirmation = false;
            return BoundaryDecision::Continue;
        }

        // After a discontinuity, only a complete older page of indexed
        // messages can re-establish a safe boundary.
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
            // indexed-older. Hold this candidate until another older page
            // verifies continuity.
            self.needs_confirmation = true;
            BoundaryDecision::Continue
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
    /// Parent message creation time, retained independently from reaction time.
    pub message_timestamp: String,
    pub react_user_id: String,
    /// Time the bot observed the addition. Historical REST snapshots use None.
    pub added_at: Option<String>,
    pub is_super: bool,
    pub is_like: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageInteractionRecord {
    /// XXH3-128 identity of this individual reaction addition.
    pub hash: String,
    pub discord_message_id: String,
    pub react_emoji_id: String,
    /// Parent message creation time; not the reaction-add time.
    pub message_timestamp: String,
    pub react_user_id: String,
    /// Time the bot observed the addition, if known.
    pub added_at: Option<String>,
    pub is_super: bool,
    pub is_like: bool,
    pub removed: bool,
    pub removed_at: Option<String>,
}

/// SQLite-backed message history, separate from the framework routing Store.
#[derive(Clone)]
pub struct MessageDatabase {
    connection: std::sync::Arc<std::sync::Mutex<rusqlite::Connection>>,
}

impl MessageDatabase {
    /// Opens or creates the message database and applies its schema.
    pub fn open(path: impl AsRef<std::path::Path>) -> anyhow::Result<Self> {
        let connection = rusqlite::Connection::open(path)?;
        Self::from_connection(connection)
    }

    /// Creates an isolated in-memory database, primarily for tests.
    pub fn in_memory() -> anyhow::Result<Self> {
        Self::from_connection(rusqlite::Connection::open_in_memory()?)
    }

    fn from_connection(mut connection: rusqlite::Connection) -> anyhow::Result<Self> {
        connection.execute_batch(
            "PRAGMA foreign_keys = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             CREATE TABLE IF NOT EXISTS message_metadata (
                 discord_message_id TEXT PRIMARY KEY NOT NULL,
                 guild_id TEXT,
                 channel_id TEXT NOT NULL,
                 timestamp TEXT NOT NULL,
                 author_id TEXT NOT NULL,
                 author_nickname_at_time_of_send TEXT,
                 author_username_at_time_of_send TEXT NOT NULL,
                 reply_to_id TEXT,
                 bot INTEGER NOT NULL CHECK (bot IN (0, 1)),
                 deleted_at TEXT
             );
             CREATE INDEX IF NOT EXISTS message_metadata_channel_timestamp
                 ON message_metadata (channel_id, timestamp);
             CREATE INDEX IF NOT EXISTS message_metadata_guild
                 ON message_metadata (guild_id);
             CREATE TABLE IF NOT EXISTS message_registry (
                 hash TEXT PRIMARY KEY NOT NULL,
                 discord_message_id TEXT NOT NULL
                     REFERENCES message_metadata(discord_message_id) ON DELETE RESTRICT,
                 timestamp TEXT NOT NULL,
                 content TEXT NOT NULL,
                 original INTEGER NOT NULL CHECK (original IN (0, 1))
             );
             CREATE INDEX IF NOT EXISTS message_registry_message_timestamp
                 ON message_registry (discord_message_id, timestamp DESC);",
        )?;
        initialize_message_interactions(&mut connection)?;

        Ok(Self {
            connection: std::sync::Arc::new(std::sync::Mutex::new(connection)),
        })
    }

    async fn with_connection<T, F>(&self, operation: F) -> anyhow::Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut rusqlite::Connection) -> anyhow::Result<T> + Send + 'static,
    {
        let connection = self.connection.clone();
        tokio::task::spawn_blocking(move || {
            let mut connection = connection
                .lock()
                .map_err(|_| anyhow::anyhow!("Message database lock was poisoned"))?;
            operation(&mut connection)
        })
        .await?
    }

    /// Inserts missing messages in one SQLite transaction.
    ///
    /// The returned flags describe whether each ID existed before the
    /// transaction began. This makes the batch's boundary observation atomic
    /// with the inserts and serializes it against live Gateway ingestion.
    pub async fn ingest_batch(&self, messages: Vec<MessageInput>) -> anyhow::Result<Vec<bool>> {
        self.with_connection(move |connection| {
            use rusqlite::TransactionBehavior;

            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut already_indexed = Vec::with_capacity(messages.len());

            // Read every pre-ingestion state before inserting any row. This
            // also gives duplicate IDs in one malformed batch consistent flags.
            for message in &messages {
                let exists: bool = transaction.query_row(
                    "SELECT EXISTS(
                        SELECT 1 FROM message_metadata WHERE discord_message_id = ?1
                    )",
                    [&message.discord_message_id],
                    |row| row.get(0),
                )?;
                already_indexed.push(exists);
            }

            let mut inserted = std::collections::HashSet::new();
            for (index, message) in messages.iter().enumerate() {
                if already_indexed[index] || !inserted.insert(message.discord_message_id.as_str()) {
                    continue;
                }

                transaction.execute(
                    "INSERT INTO message_metadata (
                        discord_message_id, guild_id, channel_id, timestamp, author_id,
                        author_nickname_at_time_of_send, author_username_at_time_of_send,
                        reply_to_id, bot
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    rusqlite::params![
                        message.discord_message_id,
                        message.guild_id,
                        message.channel_id,
                        message.timestamp,
                        message.author_id,
                        message.author_nickname_at_time_of_send,
                        message.author_username_at_time_of_send,
                        message.reply_to_id,
                        message.bot,
                    ],
                )?;

                let revision_hash = revision_hash(
                    &message.discord_message_id,
                    &message.timestamp,
                    &message.content,
                    true,
                );
                insert_revision(
                    &transaction,
                    &revision_hash,
                    &message.discord_message_id,
                    &message.timestamp,
                    &message.content,
                    true,
                )?;
            }

            transaction.commit()?;
            Ok(already_indexed)
        })
        .await
    }

    pub async fn contains_message(&self, message_id: String) -> anyhow::Result<bool> {
        self.with_connection(move |connection| {
            let exists = connection.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM message_metadata WHERE discord_message_id = ?1
                )",
                [&message_id],
                |row| row.get(0),
            )?;
            Ok(exists)
        })
        .await
    }

    pub async fn metadata(&self, message_id: String) -> anyhow::Result<Option<MessageMetadata>> {
        self.with_connection(move |connection| {
            use rusqlite::OptionalExtension;
            connection
                .query_row(
                    "SELECT discord_message_id, guild_id, channel_id, timestamp, author_id,
                        author_nickname_at_time_of_send, author_username_at_time_of_send,
                        reply_to_id, bot, deleted_at
                 FROM message_metadata WHERE discord_message_id = ?1",
                    [&message_id],
                    |row| {
                        Ok(MessageMetadata {
                            discord_message_id: row.get(0)?,
                            guild_id: row.get(1)?,
                            channel_id: row.get(2)?,
                            timestamp: row.get(3)?,
                            author_id: row.get(4)?,
                            author_nickname_at_time_of_send: row.get(5)?,
                            author_username_at_time_of_send: row.get(6)?,
                            reply_to_id: row.get(7)?,
                            bot: row.get(8)?,
                            deleted_at: row.get(9)?,
                        })
                    },
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    /// Appends an edit revision. Existing revisions are never overwritten.
    pub async fn append_revision(
        &self,
        message_id: String,
        timestamp: String,
        content: String,
    ) -> anyhow::Result<String> {
        self.with_connection(move |connection| {
            use rusqlite::OptionalExtension;

            let transaction = connection.transaction()?;
            let exists: bool = transaction.query_row(
                "SELECT EXISTS(
                    SELECT 1 FROM message_metadata WHERE discord_message_id = ?1
                )",
                [&message_id],
                |row| row.get(0),
            )?;
            anyhow::ensure!(exists, "Cannot append a revision for an unknown message");

            let latest: Option<(String, String, String)> = transaction
                .query_row(
                    "SELECT hash, timestamp, content
                 FROM message_registry
                 WHERE discord_message_id = ?1
                 ORDER BY timestamp DESC, rowid DESC
                 LIMIT 1",
                    [&message_id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()?;

            if let Some((hash, current_timestamp, current_content)) = latest {
                if current_timestamp == timestamp && current_content == content {
                    transaction.commit()?;
                    return Ok(hash);
                }
            }

            let hash = revision_hash(&message_id, &timestamp, &content, false);
            insert_revision(
                &transaction,
                &hash,
                &message_id,
                &timestamp,
                &content,
                false,
            )?;
            transaction.commit()?;
            Ok(hash)
        })
        .await
    }

    pub async fn latest_revision(
        &self,
        message_id: String,
    ) -> anyhow::Result<Option<MessageRevision>> {
        self.with_connection(move |connection| {
            use rusqlite::OptionalExtension;
            connection
                .query_row(
                    "SELECT hash, discord_message_id, timestamp, content, original
                 FROM message_registry
                 WHERE discord_message_id = ?1
                 ORDER BY timestamp DESC, rowid DESC
                 LIMIT 1",
                    [&message_id],
                    |row| {
                        Ok(MessageRevision {
                            hash: row.get(0)?,
                            discord_message_id: row.get(1)?,
                            timestamp: row.get(2)?,
                            content: row.get(3)?,
                            original: row.get(4)?,
                        })
                    },
                )
                .optional()
                .map_err(Into::into)
        })
        .await
    }

    /// Returns every recorded revision for a message in chronological order.
    pub async fn revisions(&self, message_id: String) -> anyhow::Result<Vec<MessageRevision>> {
        self.with_connection(move |connection| {
            let mut statement = connection.prepare(
                "SELECT hash, discord_message_id, timestamp, content, original
                 FROM message_registry
                 WHERE discord_message_id = ?1
                 ORDER BY timestamp ASC, rowid ASC",
            )?;
            let rows = statement.query_map([&message_id], |row| {
                Ok(MessageRevision {
                    hash: row.get(0)?,
                    discord_message_id: row.get(1)?,
                    timestamp: row.get(2)?,
                    content: row.get(3)?,
                    original: row.get(4)?,
                })
            })?;

            let mut revisions = Vec::new();
            for revision in rows {
                revisions.push(revision?);
            }
            Ok(revisions)
        })
        .await
    }

    pub async fn revision_count(&self, message_id: String) -> anyhow::Result<u64> {
        self.with_connection(move |connection| {
            let count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM message_registry WHERE discord_message_id = ?1",
                [&message_id],
                |row| row.get(0),
            )?;
            u64::try_from(count).map_err(Into::into)
        })
        .await
    }

    /// Records one observed reaction addition.
    ///
    /// A duplicate add while the matching reaction is active returns its
    /// existing hash. After removal, a later addition receives a new hash.
    /// Historical REST snapshots have no individual add timestamp, so their
    /// `added_at` value is None.
    pub async fn record_interaction(
        &self,
        interaction: MessageInteractionInput,
    ) -> anyhow::Result<String> {
        self.with_connection(move |connection| {
            use rusqlite::OptionalExtension;
            use rusqlite::TransactionBehavior;

            let transaction =
                connection.transaction_with_behavior(TransactionBehavior::Immediate)?;

            let active_hash: Option<String> = transaction
                .query_row(
                    "SELECT hash
                 FROM message_interactions
                 WHERE discord_message_id = ?1
                   AND react_emoji_id = ?2
                   AND react_user_id = ?3
                   AND is_super = ?4
                   AND removed = 0
                 ORDER BY rowid DESC
                 LIMIT 1",
                    rusqlite::params![
                        interaction.discord_message_id,
                        interaction.react_emoji_id,
                        interaction.react_user_id,
                        interaction.is_super,
                    ],
                    |row| row.get(0),
                )
                .optional()?;

            if let Some(hash) = active_hash {
                transaction.commit()?;
                return Ok(hash);
            }

            // The random nonce distinguishes separate additions, including
            // historical observations for which added_at is unknown. The
            // stable identity fields still participate in the XXH3 digest.
            let nonce: String =
                transaction.query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))?;
            let hash = interaction_hash(&interaction, &nonce);

            transaction.execute(
                "INSERT INTO message_interactions (
                    hash, discord_message_id, react_emoji_id, message_timestamp,
                    react_user_id, added_at, is_super, is_like, removed, removed_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, NULL)",
                rusqlite::params![
                    hash,
                    interaction.discord_message_id,
                    interaction.react_emoji_id,
                    interaction.message_timestamp,
                    interaction.react_user_id,
                    interaction.added_at,
                    interaction.is_super,
                    interaction.is_like,
                ],
            )?;

            transaction.commit()?;
            Ok(hash)
        })
        .await
    }

    /// Marks the matching active reaction as removed without deleting it.
    ///
    /// Returns one when an active record was updated and zero when no matching
    /// active record exists. Repeated removals are therefore idempotent.
    pub async fn remove_interaction(
        &self,
        message_id: String,
        emoji_id: String,
        user_id: String,
        is_super: bool,
        removed_at: String,
    ) -> anyhow::Result<u64> {
        self.with_connection(move |connection| {
            let changed = connection.execute(
                "UPDATE message_interactions
                 SET removed = 1, removed_at = ?5
                 WHERE hash = (
                     SELECT hash
                     FROM message_interactions
                     WHERE discord_message_id = ?1
                       AND react_emoji_id = ?2
                       AND react_user_id = ?3
                       AND is_super = ?4
                       AND removed = 0
                     ORDER BY rowid DESC
                     LIMIT 1
                 )",
                rusqlite::params![message_id, emoji_id, user_id, is_super, removed_at],
            )?;
            Ok(changed as u64)
        })
        .await
    }

    /// Returns the complete reaction history for a message in insertion order.
    pub async fn interactions(
        &self,
        message_id: String,
    ) -> anyhow::Result<Vec<MessageInteractionRecord>> {
        self.with_connection(move |connection| {
            let mut statement = connection.prepare(
                "SELECT hash, discord_message_id, react_emoji_id, message_timestamp,
                        react_user_id, added_at, is_super, is_like, removed, removed_at
                 FROM message_interactions
                 WHERE discord_message_id = ?1
                 ORDER BY rowid ASC",
            )?;
            let rows = statement.query_map([&message_id], |row| {
                Ok(MessageInteractionRecord {
                    hash: row.get(0)?,
                    discord_message_id: row.get(1)?,
                    react_emoji_id: row.get(2)?,
                    message_timestamp: row.get(3)?,
                    react_user_id: row.get(4)?,
                    added_at: row.get(5)?,
                    is_super: row.get(6)?,
                    is_like: row.get(7)?,
                    removed: row.get(8)?,
                    removed_at: row.get(9)?,
                })
            })?;

            let mut interactions = Vec::new();
            for interaction in rows {
                interactions.push(interaction?);
            }
            Ok(interactions)
        })
        .await
    }

    /// Counts every reaction addition ever recorded for a message.
    pub async fn interaction_count(&self, message_id: String) -> anyhow::Result<u64> {
        self.with_connection(move |connection| {
            let count: i64 = connection.query_row(
                "SELECT COUNT(*) FROM message_interactions WHERE discord_message_id = ?1",
                [&message_id],
                |row| row.get(0),
            )?;
            u64::try_from(count).map_err(Into::into)
        })
        .await
    }

    /// Marks a message deleted while retaining its metadata and all revisions.
    pub async fn mark_deleted(&self, message_id: String, timestamp: String) -> anyhow::Result<()> {
        self.with_connection(move |connection| {
            let changed = connection.execute(
                "UPDATE message_metadata SET deleted_at = ?1
                 WHERE discord_message_id = ?2",
                rusqlite::params![timestamp, message_id],
            )?;
            anyhow::ensure!(changed == 1, "Cannot mark an unknown message as deleted");
            Ok(())
        })
        .await
    }
}

fn revision_hash(message_id: &str, timestamp: &str, content: &str, original: bool) -> String {
    let mut bytes = Vec::with_capacity(message_id.len() + timestamp.len() + content.len() + 25);
    for part in [
        message_id.as_bytes(),
        timestamp.as_bytes(),
        content.as_bytes(),
    ] {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part);
    }
    bytes.push(u8::from(original));
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&bytes))
}

fn interaction_hash(interaction: &MessageInteractionInput, nonce: &str) -> String {
    let mut bytes = Vec::new();
    for part in [
        interaction.discord_message_id.as_bytes(),
        interaction.react_emoji_id.as_bytes(),
        interaction.message_timestamp.as_bytes(),
        interaction.react_user_id.as_bytes(),
        interaction
            .added_at
            .as_deref()
            .unwrap_or("<unknown>")
            .as_bytes(),
        nonce.as_bytes(),
    ] {
        bytes.extend_from_slice(&(part.len() as u64).to_be_bytes());
        bytes.extend_from_slice(part);
    }
    bytes.push(u8::from(interaction.is_super));
    bytes.push(u8::from(interaction.is_like));
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&bytes))
}

fn initialize_message_interactions(connection: &mut rusqlite::Connection) -> anyhow::Result<()> {
    let table_exists: bool = connection.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM sqlite_master
            WHERE type = 'table' AND name = 'message_interactions'
        )",
        [],
        |row| row.get(0),
    )?;

    if !table_exists {
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        create_message_interactions_table(&transaction)?;
        create_message_interaction_indexes(&transaction)?;
        transaction.pragma_update(None, "user_version", 2)?;
        transaction.commit()?;
        return Ok(());
    }

    let columns = {
        let mut statement = connection.prepare("PRAGMA table_info(message_interactions)")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(1))?;
        let mut columns = std::collections::HashSet::new();
        for column in rows {
            columns.insert(column?);
        }
        columns
    };

    if !columns.contains("message_timestamp") {
        // Version 1 stored one current-state row per identity. Preserve its
        // deterministic hash and every existing field while translating the
        // old message timestamp into message_timestamp. Addition time is
        // unknown because Discord never supplied it in the old schema.
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        transaction
            .execute_batch("ALTER TABLE message_interactions RENAME TO message_interactions_v1;")?;
        create_message_interactions_table(&transaction)?;
        transaction.execute_batch(
            "INSERT INTO message_interactions (
                hash, discord_message_id, react_emoji_id, message_timestamp,
                react_user_id, added_at, is_super, is_like, removed, removed_at
             )
             SELECT hash, discord_message_id, react_emoji_id, timestamp,
                    react_user_id, NULL, is_super, is_like, 0, NULL
             FROM message_interactions_v1;
             DROP TABLE message_interactions_v1;",
        )?;
        create_message_interaction_indexes(&transaction)?;
        transaction.pragma_update(None, "user_version", 2)?;
        transaction.commit()?;
    } else {
        create_message_interaction_indexes(connection)?;
        connection.pragma_update(None, "user_version", 2)?;
    }

    Ok(())
}

fn create_message_interactions_table(connection: &rusqlite::Connection) -> anyhow::Result<()> {
    connection.execute_batch(
        "CREATE TABLE message_interactions (
            hash TEXT PRIMARY KEY NOT NULL,
            discord_message_id TEXT NOT NULL
                REFERENCES message_metadata(discord_message_id) ON DELETE RESTRICT,
            react_emoji_id TEXT NOT NULL,
            message_timestamp TEXT NOT NULL,
            react_user_id TEXT NOT NULL,
            added_at TEXT,
            is_super INTEGER NOT NULL CHECK (is_super IN (0, 1)),
            is_like INTEGER NOT NULL CHECK (is_like IN (0, 1)),
            removed INTEGER NOT NULL DEFAULT 0 CHECK (removed IN (0, 1)),
            removed_at TEXT,
            CHECK (
                (removed = 0 AND removed_at IS NULL)
                OR (removed = 1 AND removed_at IS NOT NULL)
            )
        );",
    )?;
    Ok(())
}

fn create_message_interaction_indexes(connection: &rusqlite::Connection) -> anyhow::Result<()> {
    connection.execute_batch(
        "CREATE INDEX IF NOT EXISTS message_interactions_message_timestamp
             ON message_interactions (discord_message_id, message_timestamp DESC);
         CREATE UNIQUE INDEX IF NOT EXISTS message_interactions_one_active
             ON message_interactions (
                 discord_message_id, react_emoji_id, react_user_id, is_super
             )
             WHERE removed = 0;",
    )?;
    Ok(())
}

fn insert_revision(
    transaction: &rusqlite::Transaction<'_>,
    hash: &str,
    message_id: &str,
    timestamp: &str,
    content: &str,
    original: bool,
) -> anyhow::Result<()> {
    use rusqlite::OptionalExtension;

    let existing: Option<(String, String, String, bool)> = transaction
        .query_row(
            "SELECT discord_message_id, timestamp, content, original
         FROM message_registry WHERE hash = ?1",
            [hash],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;

    match existing {
        Some(existing) => {
            let requested = (
                message_id.to_owned(),
                timestamp.to_owned(),
                content.to_owned(),
                original,
            );
            anyhow::ensure!(
                existing == requested,
                "XXH3-128 message revision hash collision"
            );
        }
        None => {
            transaction.execute(
                "INSERT INTO message_registry (
                    hash, discord_message_id, timestamp, content, original
                ) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![hash, message_id, timestamp, content, original],
            )?;
        }
    }
    Ok(())
}

/// Summary of a historical indexing pass.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct IndexReport {
    pub channels_scanned: u64,
    pub messages_inserted: u64,
    pub channel_errors: u64,
    pub guild_errors: u64,
}

/// Walks Discord channel history and stores the messages in the application database.
#[derive(Clone)]
pub struct MessageIndexer {
    database: MessageDatabase,
}

impl MessageIndexer {
    pub fn new(database: MessageDatabase) -> Self {
        Self { database }
    }

    /// Indexes each supplied guild sequentially. A failure to enumerate one
    /// guild or one channel is logged and does not prevent the remaining work.
    pub async fn index_guilds(
        &self,
        http: &serenity::http::Http,
        guild_ids: &[serenity::all::GuildId],
    ) -> IndexReport {
        use serenity::all::{ChannelType, GenericChannelId};

        let mut report = IndexReport::default();

        for &guild_id in guild_ids {
            let channels = match http.get_channels(guild_id).await {
                Ok(channels) => channels,
                Err(error) => {
                    eprintln!(
                        "Message indexer: failed to list channels for guild {guild_id}: {error}"
                    );
                    report.guild_errors += 1;
                    continue;
                }
            };

            let mut message_channels: std::collections::BTreeMap<
                u64,
                (GenericChannelId, serenity::all::GuildId),
            > = std::collections::BTreeMap::new();

            for channel in &channels {
                if channel.is_text_based() {
                    message_channels.insert(channel.id.get(), (channel.id.widen(), guild_id));
                }
            }

            match http.get_guild_active_threads(guild_id).await {
                Ok(threads) => {
                    for thread in threads.threads {
                        message_channels.insert(thread.id.get(), (thread.id.widen(), guild_id));
                    }
                }
                Err(error) => {
                    eprintln!(
                        "Message indexer: failed to list active threads for guild {guild_id}: {error}"
                    );
                    report.guild_errors += 1;
                }
            }

            // Forum posts are threads, not messages in the forum parent.
            // Include public and private archived threads wherever Discord
            // permits the bot to enumerate them.
            for parent in &channels {
                if !matches!(
                    parent.base.kind,
                    ChannelType::Text | ChannelType::News | ChannelType::Forum
                ) {
                    continue;
                }

                match archived_public_threads(http, parent.id).await {
                    Ok(threads) => {
                        for thread in threads {
                            message_channels.insert(thread.id.get(), (thread.id.widen(), guild_id));
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "Message indexer: failed to list archived public threads for channel {}: {error}",
                            parent.id
                        );
                        report.channel_errors += 1;
                    }
                }

                match archived_private_threads(http, parent.id).await {
                    Ok(threads) => {
                        for thread in threads {
                            message_channels.insert(thread.id.get(), (thread.id.widen(), guild_id));
                        }
                    }
                    Err(error) => {
                        // Discord requires Manage Threads to enumerate all private
                        // archives. Joined private archives are queried separately.
                        eprintln!(
                            "Message indexer: could not enumerate all private archives for channel {}: {error}",
                            parent.id
                        );
                        report.channel_errors += 1;
                    }
                }

                match joined_archived_private_threads(http, parent.id).await {
                    Ok(threads) => {
                        for thread in threads {
                            message_channels.insert(thread.id.get(), (thread.id.widen(), guild_id));
                        }
                    }
                    Err(error) => {
                        eprintln!(
                            "Message indexer: failed to list joined archived private threads for channel {}: {error}",
                            parent.id
                        );
                        report.channel_errors += 1;
                    }
                }
            }

            for (_, (channel_id, parent_guild_id)) in message_channels {
                report.channels_scanned += 1;
                match self.index_channel(http, channel_id, parent_guild_id).await {
                    Ok(inserted) => report.messages_inserted += inserted,
                    Err(error) => {
                        eprintln!(
                            "Message indexer: failed to index channel {channel_id}: {error:#}"
                        );
                        report.channel_errors += 1;
                    }
                }
            }
        }

        report
    }

    /// Fetches messages newest-first in batches of 100.
    ///
    /// The boundary observes database existence before this page is
    /// inserted. The database performs that read and insertion atomically,
    /// serializing this work against live Gateway ingestion.
    pub async fn index_channel(
        &self,
        http: &serenity::http::Http,
        channel_id: serenity::all::GenericChannelId,
        guild_id: serenity::all::GuildId,
    ) -> anyhow::Result<u64> {
        use serenity::all::GetMessages;

        let mut boundary = IndexBoundary::default();
        let mut before = None;
        let mut inserted_count = 0_u64;

        loop {
            let mut request = GetMessages::new().limit(100);
            if let Some(message_id) = before {
                request = request.before(message_id);
            }

            let messages = channel_id.messages(http, request).await?;
            if messages.is_empty() {
                break;
            }

            let mut inputs = Vec::with_capacity(messages.len());
            for message in &messages {
                inputs.push(message_to_input(message, Some(guild_id)));
            }

            let already_indexed = self.database.ingest_batch(inputs).await?;
            inserted_count += already_indexed.iter().filter(|indexed| !**indexed).count() as u64;

            // Reaction state is not included in the message content fields.
            // Enumerate each current reaction's users separately, including
            // normal and burst reactions, so the database records the actual
            // user-to-message associations rather than just aggregate counts.
            for message in &messages {
                index_message_reactions(&self.database, http, message).await?;
            }

            let decision = boundary.observe_batch(&already_indexed);
            if decision == BoundaryDecision::Stop {
                break;
            }

            // Discord returns newest-to-oldest. The final message in this
            // response is therefore the oldest one and the next before cursor.
            let oldest_id = messages.last().expect("non-empty page").id;
            if before == Some(oldest_id) {
                anyhow::bail!(
                    "Discord returned a repeated pagination cursor for channel {channel_id}"
                );
            }
            before = Some(oldest_id);

            if messages.len() < 100 {
                // We reached the end of this channel's accessible history.
                break;
            }
        }

        Ok(inserted_count)
    }
}

/// Records the active users in a historical reaction snapshot.
async fn index_message_reactions(
    database: &MessageDatabase,
    http: &serenity::http::Http,
    message: &serenity::all::Message,
) -> anyhow::Result<()> {
    use serenity::all::ReactionTypes;
    use serenity::nonmax::NonMaxU8;

    let page_limit = NonMaxU8::new(100).expect("100 is a valid Discord reaction-user page size");

    for reaction in &message.reactions {
        for (reaction_type, count) in [
            (ReactionTypes::Normal, reaction.count_details.normal),
            (ReactionTypes::Burst, reaction.count_details.burst),
        ] {
            if count == 0 {
                continue;
            }

            let mut after = None;

            loop {
                let users = message
                    .reaction_users(
                        http,
                        reaction.reaction_type.clone(),
                        Some(reaction_type),
                        Some(page_limit),
                        after,
                    )
                    .await?;

                if users.is_empty() {
                    break;
                }

                for user in &users {
                    // `as_data()` is percent-encoded for REST requests; persist the canonical emoji.
                    let emoji = reaction.reaction_type.to_string();
                    let is_like = matches!(emoji.as_str(), "👍" | "👍🏻" | "👍🏼" | "👍🏽" | "👍🏾" | "👍🏿");

                    database
                        .record_interaction(MessageInteractionInput {
                            discord_message_id: message.id.to_string(),
                            react_emoji_id: emoji.clone(),
                            message_timestamp: message.timestamp.to_string(),
                            react_user_id: user.id.to_string(),
                            added_at: None,
                            is_super: reaction_type == ReactionTypes::Burst,
                            is_like,
                        })
                        .await?;
                }

                let next_after = users
                    .last()
                    .expect("a non-empty user page has a final user")
                    .id;

                if after == Some(next_after) {
                    anyhow::bail!(
                        "Discord returned a repeated reaction-user pagination cursor for message {}",
                        message.id
                    );
                }

                if users.len() < 100 {
                    break;
                }

                after = Some(next_after);
            }
        }
    }

    Ok(())
}

pub fn message_to_input(
    message: &serenity::all::Message,
    guild_id: Option<serenity::all::GuildId>,
) -> MessageInput {
    let nickname = message
        .member
        .as_ref()
        .and_then(|member| member.nick.as_ref())
        .map(ToString::to_string);

    MessageInput {
        discord_message_id: message.id.to_string(),
        guild_id: message.guild_id.or(guild_id).map(|id| id.to_string()),
        channel_id: message.channel_id.to_string(),
        timestamp: message.timestamp.to_string(),
        author_id: message.author.id.to_string(),
        author_nickname_at_time_of_send: nickname,
        author_username_at_time_of_send: message.author.name.to_string(),
        reply_to_id: message
            .message_reference
            .as_ref()
            .and_then(|reference| reference.message_id)
            .map(|id| id.to_string()),
        bot: message.author.bot(),
        content: message.content.to_string(),
    }
}

async fn archived_public_threads(
    http: &serenity::http::Http,
    parent_id: serenity::all::ChannelId,
) -> anyhow::Result<Vec<serenity::all::GuildThread>> {
    let mut result = Vec::new();
    let mut before = None;

    loop {
        let page = http
            .get_channel_archived_public_threads(parent_id, before, Some(100))
            .await?;
        if page.threads.is_empty() {
            break;
        }

        let next_before = page
            .threads
            .last()
            .and_then(|thread| thread.thread_metadata.archive_timestamp);
        if before.is_some() && next_before == before {
            anyhow::bail!(
                "Discord repeated archived-thread pagination cursor for channel {parent_id}"
            );
        }
        before = next_before;
        let has_more = page.has_more;
        result.extend(page.threads);

        if !has_more || before.is_none() {
            break;
        }
    }

    Ok(result)
}

async fn archived_private_threads(
    http: &serenity::http::Http,
    parent_id: serenity::all::ChannelId,
) -> anyhow::Result<Vec<serenity::all::GuildThread>> {
    let mut result = Vec::new();
    let mut before = None;

    loop {
        let page = http
            .get_channel_archived_private_threads(parent_id, before, Some(100))
            .await?;
        if page.threads.is_empty() {
            break;
        }

        let next_before = page
            .threads
            .last()
            .and_then(|thread| thread.thread_metadata.archive_timestamp);
        if before.is_some() && next_before == before {
            anyhow::bail!(
                "Discord repeated archived-thread pagination cursor for channel {parent_id}"
            );
        }
        before = next_before;
        let has_more = page.has_more;
        result.extend(page.threads);

        if !has_more || before.is_none() {
            break;
        }
    }

    Ok(result)
}

async fn joined_archived_private_threads(
    http: &serenity::http::Http,
    parent_id: serenity::all::ChannelId,
) -> anyhow::Result<Vec<serenity::all::GuildThread>> {
    let mut result = Vec::new();
    let mut before = None;

    loop {
        let page = http
            .get_channel_joined_archived_private_threads(parent_id, before, Some(100))
            .await?;
        if page.threads.is_empty() {
            break;
        }

        let next_before = page
            .threads
            .last()
            .map(|thread| serenity::all::ChannelId::new(thread.id.get()));
        if before.is_some() && next_before == before {
            anyhow::bail!(
                "Discord repeated joined-private-thread pagination cursor for channel {parent_id}"
            );
        }
        before = next_before;
        let has_more = page.has_more;
        result.extend(page.threads);

        if !has_more || before.is_none() {
            break;
        }
    }

    Ok(result)
}
