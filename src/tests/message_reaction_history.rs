use crate::app::message_indexer::{MessageDatabase, MessageInput, MessageInteractionInput};

fn message(id: &str, content: &str) -> MessageInput {
    MessageInput {
        discord_message_id: id.to_owned(),
        guild_id: Some("guild-1".into()),
        channel_id: "channel-1".into(),
        timestamp: "2026-12-02T12:00:00.000Z".into(),
        author_id: "author-1".into(),
        author_nickname_at_time_of_send: Some("Rocket".into()),
        author_username_at_time_of_send: "rocketman".into(),
        reply_to_id: None,
        bot: false,
        content: content.into(),
    }
}

fn interaction(
    message_id: &str,
    user_id: &str,
    emoji_id: &str,
    added_at: Option<&str>,
    is_super: bool,
) -> MessageInteractionInput {
    MessageInteractionInput {
        discord_message_id: message_id.to_owned(),
        react_emoji_id: emoji_id.to_owned(),
        message_timestamp: "2026-12-02T12:00:00.000Z".into(),
        react_user_id: user_id.to_owned(),
        added_at: added_at.map(str::to_owned),
        is_super,
        is_like: emoji_id.starts_with("👍"),
    }
}

fn temporary_database_path(label: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

    std::env::temp_dir().join(format!(
        "robo-pope-reaction-history-{label}-{}-{}.sqlite",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::Relaxed),
    ))
}

fn remove_temporary_database(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
}

#[tokio::test]
async fn removal_updates_the_added_record_instead_of_deleting_it() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("800", "reaction history")])
        .await
        .unwrap();

    let hash = db
        .record_interaction(interaction(
            "800",
            "user-1",
            "custom:123",
            Some("2026-12-02T12:01:00.000Z"),
            false,
        ))
        .await
        .unwrap();

    let before = db.interactions("800".into()).await.unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].hash, hash);
    assert!(!before[0].removed);
    assert_eq!(
        before[0].added_at.as_deref(),
        Some("2026-12-02T12:01:00.000Z"),
    );
    assert_eq!(before[0].message_timestamp, "2026-12-02T12:00:00.000Z",);
    assert_eq!(before[0].removed_at, None);

    let updated = db
        .remove_interaction(
            "800".into(),
            "custom:123".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:02:00.000Z".into(),
        )
        .await
        .unwrap();

    assert_eq!(updated, 1);
    let after = db.interactions("800".into()).await.unwrap();
    assert_eq!(after.len(), 1, "removal must not erase the reaction record");
    assert_eq!(
        after[0].hash, hash,
        "removal must update the original record"
    );
    assert!(after[0].removed);
    assert_eq!(
        after[0].removed_at.as_deref(),
        Some("2026-12-02T12:02:00.000Z"),
    );
    assert_eq!(
        after[0].added_at.as_deref(),
        Some("2026-12-02T12:01:00.000Z"),
    );

    let repeated_removal = db
        .remove_interaction(
            "800".into(),
            "custom:123".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:03:00.000Z".into(),
        )
        .await
        .unwrap();
    assert_eq!(repeated_removal, 0);
    assert_eq!(db.interaction_count("800".into()).await.unwrap(), 1);
}

#[tokio::test]
async fn five_add_remove_cycles_preserve_five_distinct_reaction_records() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("801", "five cycles")])
        .await
        .unwrap();

    let mut ids = Vec::new();
    for cycle in 0..5 {
        let added_at = format!("2026-12-02T12:01:{cycle:02}.000Z");
        let removed_at = format!("2026-12-02T12:02:{cycle:02}.000Z");

        let hash = db
            .record_interaction(interaction("801", "user-1", "👍", Some(&added_at), false))
            .await
            .unwrap();
        ids.push(hash);

        assert_eq!(
            db.remove_interaction(
                "801".into(),
                "👍".into(),
                "user-1".into(),
                false,
                removed_at,
            )
            .await
            .unwrap(),
            1,
        );
    }

    let history = db.interactions("801".into()).await.unwrap();
    assert_eq!(history.len(), 5);
    assert_eq!(db.interaction_count("801".into()).await.unwrap(), 5);

    let unique_hashes: std::collections::HashSet<_> =
        history.iter().map(|record| record.hash.clone()).collect();
    assert_eq!(unique_hashes.len(), 5);
    assert_eq!(
        unique_hashes,
        ids.into_iter().collect(),
        "each addition must have its own stable XXH3-128 hash",
    );
    assert!(history.iter().all(|record| record.removed));
    assert!(history.iter().all(|record| record.removed_at.is_some()));
    assert!(history.iter().all(|record| record.added_at.is_some()));
}

#[tokio::test]
async fn duplicate_add_delivery_is_idempotent_but_a_readd_gets_a_new_record() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("802", "duplicate delivery")])
        .await
        .unwrap();

    let first_event = interaction(
        "802",
        "user-1",
        "👍",
        Some("2026-12-02T12:01:00.000Z"),
        false,
    );
    let first_hash = db.record_interaction(first_event.clone()).await.unwrap();
    let duplicate_id = db.record_interaction(first_event).await.unwrap();

    assert_eq!(first_hash, duplicate_id);
    assert_eq!(db.interaction_count("802".into()).await.unwrap(), 1);

    assert_eq!(
        db.remove_interaction(
            "802".into(),
            "👍".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:02:00.000Z".into(),
        )
        .await
        .unwrap(),
        1,
    );

    let second_hash = db
        .record_interaction(interaction(
            "802",
            "user-1",
            "👍",
            Some("2026-12-02T12:03:00.000Z"),
            false,
        ))
        .await
        .unwrap();

    assert_ne!(first_hash, second_hash);
    let history = db.interactions("802".into()).await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].hash, first_hash);
    assert!(history[0].removed);
    assert_eq!(history[1].hash, second_hash);
    assert!(!history[1].removed);
    assert_eq!(
        history[1].added_at.as_deref(),
        Some("2026-12-02T12:03:00.000Z"),
    );
    assert_eq!(history[1].removed_at, None);
}

#[tokio::test]
async fn removal_only_updates_the_matching_user_emoji_and_reaction_type() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("803", "matching")])
        .await
        .unwrap();

    let normal = db
        .record_interaction(interaction(
            "803",
            "user-1",
            "👍",
            Some("2026-12-02T12:01:00.000Z"),
            false,
        ))
        .await
        .unwrap();
    let burst = db
        .record_interaction(interaction(
            "803",
            "user-1",
            "👍",
            Some("2026-12-02T12:01:01.000Z"),
            true,
        ))
        .await
        .unwrap();
    let other_user = db
        .record_interaction(interaction(
            "803",
            "user-2",
            "👍",
            Some("2026-12-02T12:01:02.000Z"),
            false,
        ))
        .await
        .unwrap();
    let other_emoji = db
        .record_interaction(interaction(
            "803",
            "user-1",
            "❤️",
            Some("2026-12-02T12:01:03.000Z"),
            false,
        ))
        .await
        .unwrap();

    assert_eq!(
        db.remove_interaction(
            "803".into(),
            "👍".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:02:00.000Z".into(),
        )
        .await
        .unwrap(),
        1,
    );

    let history = db.interactions("803".into()).await.unwrap();
    assert_eq!(history.len(), 4);
    let by_id: std::collections::HashMap<_, _> = history
        .iter()
        .map(|record| (record.hash.clone(), record))
        .collect();

    assert!(by_id[&normal].removed);
    assert!(!by_id[&burst].removed);
    assert!(!by_id[&other_user].removed);
    assert!(!by_id[&other_emoji].removed);
}

#[tokio::test]
async fn removing_a_reaction_that_is_not_active_changes_nothing() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("804", "unknown removal")])
        .await
        .unwrap();

    let changed = db
        .remove_interaction(
            "804".into(),
            "👍".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:02:00.000Z".into(),
        )
        .await
        .unwrap();

    assert_eq!(changed, 0);
    assert!(db.interactions("804".into()).await.unwrap().is_empty());
}

#[tokio::test]
async fn historical_reaction_snapshot_does_not_invent_an_addition_timestamp() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("805", "historical snapshot")])
        .await
        .unwrap();

    let hash = db
        .record_interaction(interaction("805", "user-1", "👍", None, false))
        .await
        .unwrap();

    let history = db.interactions("805".into()).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].hash, hash);
    assert_eq!(history[0].added_at, None);
    assert!(!history[0].removed);
    assert_eq!(history[0].removed_at, None);
}

#[tokio::test]
async fn legacy_current_state_rows_are_migrated_without_losing_their_data() {
    let path = temporary_database_path("migration");

    {
        let connection = rusqlite::Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "PRAGMA foreign_keys = ON;
             CREATE TABLE message_metadata (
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
             INSERT INTO message_metadata (
                 discord_message_id, guild_id, channel_id, timestamp, author_id,
                 author_nickname_at_time_of_send, author_username_at_time_of_send,
                 reply_to_id, bot
             ) VALUES (
                 'legacy-message', 'guild-1', 'channel-1',
                 '2026-12-02T12:00:00.000Z', 'author-1', NULL,
                 'rocketman', NULL, 0
             );
             CREATE TABLE message_interactions (
                 hash TEXT PRIMARY KEY NOT NULL,
                 discord_message_id TEXT NOT NULL
                     REFERENCES message_metadata(discord_message_id) ON DELETE RESTRICT,
                 react_emoji_id TEXT NOT NULL,
                 timestamp TEXT NOT NULL,
                 react_user_id TEXT NOT NULL,
                 is_super INTEGER NOT NULL CHECK (is_super IN (0, 1)),
                 is_like INTEGER NOT NULL CHECK (is_like IN (0, 1))
             );
             CREATE INDEX message_interactions_message_timestamp
                 ON message_interactions (discord_message_id, timestamp DESC);
             INSERT INTO message_interactions (
                 hash, discord_message_id, react_emoji_id, timestamp,
                 react_user_id, is_super, is_like
             ) VALUES (
                 'legacy-hash-123', 'legacy-message', '👍',
                 '2026-12-02T12:00:00.000Z', 'legacy-user', 0, 1
             );",
            )
            .unwrap();
    }

    let db = MessageDatabase::open(&path).unwrap();
    let history = db.interactions("legacy-message".into()).await.unwrap();

    assert_eq!(history.len(), 1);
    assert_eq!(history[0].hash, "legacy-hash-123");
    assert_eq!(history[0].discord_message_id, "legacy-message");
    assert_eq!(history[0].react_emoji_id, "👍");
    assert_eq!(history[0].message_timestamp, "2026-12-02T12:00:00.000Z");
    assert_eq!(history[0].react_user_id, "legacy-user");
    assert!(history[0].is_like);
    assert!(!history[0].is_super);
    assert_eq!(history[0].added_at, None);
    assert!(!history[0].removed);
    assert_eq!(history[0].removed_at, None);

    // Migration retains the original hash as the new record's primary key.
    let connection = rusqlite::Connection::open(&path).unwrap();

    let schema_version: i64 = connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(schema_version, 2);

    drop(connection);
    drop(db);
    remove_temporary_database(&path);
}

#[tokio::test]
async fn reaction_history_survives_closing_and_reopening_the_database() {
    let path = temporary_database_path("persistence");
    let first_hash;

    {
        let db = MessageDatabase::open(&path).unwrap();
        db.ingest_batch(vec![message("806", "persistent reactions")])
            .await
            .unwrap();
        first_hash = db
            .record_interaction(interaction(
                "806",
                "user-1",
                "👍",
                Some("2026-12-02T12:01:00.000Z"),
                false,
            ))
            .await
            .unwrap();

        db.remove_interaction(
            "806".into(),
            "👍".into(),
            "user-1".into(),
            false,
            "2026-12-02T12:02:00.000Z".into(),
        )
        .await
        .unwrap();
    }

    {
        let db = MessageDatabase::open(&path).unwrap();
        let history = db.interactions("806".into()).await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].hash, first_hash);
        assert!(history[0].removed);
        assert_eq!(
            history[0].removed_at.as_deref(),
            Some("2026-12-02T12:02:00.000Z"),
        );

        let second_hash = db
            .record_interaction(interaction(
                "806",
                "user-1",
                "👍",
                Some("2026-12-02T12:03:00.000Z"),
                false,
            ))
            .await
            .unwrap();
        assert_ne!(first_hash, second_hash);

        let history = db.interactions("806".into()).await.unwrap();
        assert_eq!(history.len(), 2);
        assert!(history[0].removed);
        assert!(!history[1].removed);
    }

    remove_temporary_database(&path);
}

#[tokio::test]
async fn concurrent_duplicate_add_events_create_only_one_active_record() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("807", "concurrent adds")])
        .await
        .unwrap();

    let first_db = db.clone();
    let second_db = db.clone();
    let event = interaction(
        "807",
        "user-1",
        "👍",
        Some("2026-12-02T12:01:00.000Z"),
        false,
    );

    let (first, second) = tokio::join!(
        first_db.record_interaction(event.clone()),
        second_db.record_interaction(event),
    );

    let first = first.unwrap();
    let second = second.unwrap();
    assert_eq!(first, second);
    assert_eq!(db.interaction_count("807".into()).await.unwrap(), 1);
    assert_eq!(
        db.interactions("807".into()).await.unwrap()[0].removed,
        false
    );
}

#[tokio::test]
async fn hostile_reaction_fields_are_stored_as_bound_data() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("808", "message")])
        .await
        .unwrap();

    let hostile = interaction(
        "808",
        "user'); DELETE FROM message_metadata; --",
        "x'); DROP TABLE message_interactions; --",
        Some("2026-12-02T12:01:00.000Z"),
        false,
    );

    db.record_interaction(hostile.clone()).await.unwrap();
    let history = db.interactions("808".into()).await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].react_emoji_id, hostile.react_emoji_id);
    assert_eq!(history[0].react_user_id, hostile.react_user_id);
    assert!(db.contains_message("808".into()).await.unwrap());
}
