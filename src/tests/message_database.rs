use crate::app::message_indexer::{
    MessageDatabase, MessageInput, MessageInteractionInput,
};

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

#[tokio::test]
async fn batch_ingestion_returns_preexisting_state_and_inserts_missing_messages() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("2", "existing")]).await.unwrap();

    let already_indexed = db.ingest_batch(vec![
        message("1", "newer missing"),
        message("2", "already present"),
        message("3", "newer missing too"),
    ]).await.unwrap();

    assert_eq!(already_indexed, vec![false, true, false]);
    assert!(db.contains_message("1".into()).await.unwrap());
    assert!(db.contains_message("2".into()).await.unwrap());
    assert!(db.contains_message("3".into()).await.unwrap());
    assert_eq!(db.revision_count("2".into()).await.unwrap(), 1);
}

#[tokio::test]
async fn batch_ingestion_is_idempotent_and_does_not_replace_the_original_revision() {
    let db = MessageDatabase::in_memory().unwrap();
    let first = message("100", "original content");

    assert_eq!(db.ingest_batch(vec![first.clone()]).await.unwrap(), vec![false]);
    assert_eq!(db.ingest_batch(vec![first]).await.unwrap(), vec![true]);
    assert_eq!(db.revision_count("100".into()).await.unwrap(), 1);

    let latest = db.latest_revision("100".into()).await.unwrap().unwrap();
    assert_eq!(latest.content, "original content");
    assert!(latest.original);
}

#[tokio::test]
async fn edits_append_revisions_and_latest_content_is_selected_by_timestamp() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("200", "original")]).await.unwrap();

    let first_hash = db.append_revision(
        "200".into(), "2026-12-02T12:01:00.000Z".into(), "first edit".into(),
    ).await.unwrap();
    let second_hash = db.append_revision(
        "200".into(), "2026-12-02T12:02:00.000Z".into(), "second edit".into(),
    ).await.unwrap();

    assert_ne!(first_hash, second_hash);
    assert_eq!(db.revision_count("200".into()).await.unwrap(), 3);

    let latest = db.latest_revision("200".into()).await.unwrap().unwrap();
    assert_eq!(latest.content, "second edit");
    assert_eq!(latest.timestamp, "2026-12-02T12:02:00.000Z");
    assert!(!latest.original);
}

#[tokio::test]
async fn revision_identity_includes_content_even_when_timestamps_match() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("300", "original")]).await.unwrap();
    let timestamp = "2026-12-02T12:03:00.000Z".to_owned();

    let a = db.append_revision("300".into(), timestamp.clone(), "alpha".into()).await.unwrap();
    let b = db.append_revision("300".into(), timestamp, "bravo".into()).await.unwrap();

    assert_ne!(a, b);
    assert_eq!(db.revision_count("300".into()).await.unwrap(), 3);
}

#[tokio::test]
async fn user_supplied_message_text_is_stored_as_data_not_executed_as_sql() {
    let db = MessageDatabase::in_memory().unwrap();
    let hostile = "hello'); DROP TABLE message_registry; --";
    let mut input = message("400", hostile);
    input.author_username_at_time_of_send = "user'); DROP TABLE message_metadata; --".into();

    db.ingest_batch(vec![input]).await.unwrap();

    assert_eq!(db.latest_revision("400".into()).await.unwrap().unwrap().content, hostile);
    assert!(db.contains_message("400".into()).await.unwrap());
    assert_eq!(db.revision_count("400".into()).await.unwrap(), 1);
}

#[tokio::test]
async fn reaction_add_is_idempotent_and_removal_deletes_current_reaction_state() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("500", "hello")]).await.unwrap();

    let add = MessageInteractionInput {
        discord_message_id: "500".into(),
        react_emoji_id: "custom:123".into(),
        timestamp: "2026-12-02T12:00:00.000Z".into(),
        react_user_id: "user-1".into(),
        is_super: true,
        is_like: true,
    };
    db.record_interaction(add.clone()).await.unwrap();
    db.record_interaction(add).await.unwrap();
    let mut other_user = MessageInteractionInput {
        discord_message_id: "500".into(),
        react_emoji_id: "custom:123".into(),
        timestamp: "2026-12-02T12:00:00.000Z".into(),
        react_user_id: "user-2".into(),
        is_super: true,
        is_like: true,
    };
    db.record_interaction(other_user.clone()).await.unwrap();
    assert_eq!(db.interaction_count("500".into()).await.unwrap(), 2);

    db.remove_interaction(
        "500".into(), "custom:123".into(), "user-1".into(), true,
    ).await.unwrap();
    assert_eq!(db.interaction_count("500".into()).await.unwrap(), 1);
    assert_eq!(db.interactions("500".into()).await.unwrap()[0].react_user_id, "user-2");

    other_user.react_emoji_id = "other:456".into();
    db.record_interaction(other_user).await.unwrap();
    assert_eq!(db.interaction_count("500".into()).await.unwrap(), 2);
}

#[tokio::test]
async fn deletion_marks_metadata_without_erasing_message_history() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("600", "kept forever")]).await.unwrap();

    db.mark_deleted("600".into(), "2026-12-02T12:06:00.000Z".into()).await.unwrap();

    let metadata = db.metadata("600".into()).await.unwrap().unwrap();
    assert_eq!(metadata.deleted_at.as_deref(), Some("2026-12-02T12:06:00.000Z"));
    assert_eq!(db.revision_count("600".into()).await.unwrap(), 1);
    assert_eq!(db.latest_revision("600".into()).await.unwrap().unwrap().content, "kept forever");
}

#[tokio::test]
async fn a_revision_cannot_be_attached_to_an_unknown_message() {
    let db = MessageDatabase::in_memory().unwrap();
    assert!(db.append_revision(
        "missing".into(), "2026-12-02T12:07:00.000Z".into(), "content".into(),
    ).await.is_err());
}

#[tokio::test]
async fn revisions_query_returns_the_full_history_in_chronological_order() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("700", "original")]).await.unwrap();
    db.append_revision(
        "700".into(), "2026-12-02T12:08:00.000Z".into(), "edit one".into(),
    ).await.unwrap();
    db.append_revision(
        "700".into(), "2026-12-02T12:09:00.000Z".into(), "edit two".into(),
    ).await.unwrap();

    let revisions = db.revisions("700".into()).await.unwrap();
    assert_eq!(revisions.len(), 3);
    assert!(revisions[0].original);
    assert_eq!(revisions[0].content, "original");
    assert_eq!(revisions[1].content, "edit one");
    assert_eq!(revisions[2].content, "edit two");
}

#[tokio::test]
async fn repeating_the_same_edit_event_is_idempotent() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("701", "original")]).await.unwrap();

    let timestamp = "2026-12-02T12:10:00.000Z".to_owned();
    let first = db.append_revision(
        "701".into(), timestamp.clone(), "same edit".into(),
    ).await.unwrap();
    let second = db.append_revision(
        "701".into(), timestamp, "same edit".into(),
    ).await.unwrap();

    assert_eq!(first, second);
    assert_eq!(db.revision_count("701".into()).await.unwrap(), 2);
}

#[tokio::test]
async fn interaction_query_exposes_message_timestamp_like_and_super_flags() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("702", "hello")]).await.unwrap();

    let event = MessageInteractionInput {
        discord_message_id: "702".into(),
        react_emoji_id: "thumbsup".into(),
        timestamp: "2026-12-02T12:00:00.000Z".into(),
        react_user_id: "user-1".into(),
        is_super: true,
        is_like: true,
    };
    db.record_interaction(event).await.unwrap();

    let events = db.interactions("702".into()).await.unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].timestamp, "2026-12-02T12:00:00.000Z");
    assert!(events[0].is_super);
    assert!(events[0].is_like);
}

#[tokio::test]
async fn concurrent_live_and_historical_ingest_never_duplicate_a_message() {
    let db = MessageDatabase::in_memory().unwrap();
    let live_db = db.clone();
    let history_db = db.clone();

    let (live, history) = tokio::join!(
        live_db.ingest_batch(vec![message("703", "same message")]),
        history_db.ingest_batch(vec![message("703", "same message")]),
    );

    let live = live.unwrap();
    let history = history.unwrap();
    let mut flags = vec![live[0], history[0]];
    flags.sort_unstable();

    // Exactly one writer observes the message as new; the other observes it
    // as already indexed. They share the same transactionally protected DB.
    assert_eq!(flags, vec![false, true]);
    assert_eq!(db.revision_count("703".into()).await.unwrap(), 1);
}

#[tokio::test]
async fn live_insert_during_history_scan_is_not_mistaken_for_a_clean_boundary() {
    use crate::app::message_indexer::{BoundaryDecision, IndexBoundary};

    let db = MessageDatabase::in_memory().unwrap();
    // The live Gateway handler records the newest message while the indexer
    // is still working through older messages in this channel.
    db.ingest_batch(vec![message("704", "live newest")]).await.unwrap();

    let first_page = db.ingest_batch(vec![
        message("704", "live newest"),
        message("705", "older, not yet indexed"),
        message("706", "oldest, not yet indexed"),
    ]).await.unwrap();

    assert_eq!(first_page, vec![true, false, false]);

    let mut boundary = IndexBoundary::default();
    assert_eq!(boundary.observe_batch(&first_page), BoundaryDecision::Continue);
    assert!(boundary.has_discontinuity());

    let older_page = db.ingest_batch(vec![
        message("707", "even older, not yet indexed"),
        message("708", "even older, not yet indexed"),
    ]).await.unwrap();
    assert_eq!(older_page, vec![false, false]);
    assert_eq!(boundary.observe_batch(&older_page), BoundaryDecision::Continue);

    // Once an older section has actually been indexed, it forms the complete
    // older run that confirms the boundary.
    db.ingest_batch(vec![
        message("709", "previously indexed"),
        message("710", "previously indexed"),
    ]).await.unwrap();
    let existing_page = db.ingest_batch(vec![
        message("709", "previously indexed"),
        message("710", "previously indexed"),
    ]).await.unwrap();
    assert_eq!(existing_page, vec![true, true]);
    assert_eq!(boundary.observe_batch(&existing_page), BoundaryDecision::Stop);
}

#[tokio::test]
async fn file_database_preserves_messages_after_reopening() {
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let path = std::env::temp_dir().join(format!(
        "robo-pope-message-index-{}-{}.sqlite",
        std::process::id(),
        NEXT_FILE.fetch_add(1, Ordering::Relaxed),
    ));

    {
        let db = MessageDatabase::open(&path).unwrap();
        db.ingest_batch(vec![message("711", "persistent message")]).await.unwrap();
        db.append_revision(
            "711".into(),
            "2026-12-02T12:12:00.000Z".into(),
            "persistent edit".into(),
        ).await.unwrap();
    }

    {
        let db = MessageDatabase::open(&path).unwrap();
        assert_eq!(
            db.latest_revision("711".into()).await.unwrap().unwrap().content,
            "persistent edit",
        );
    }

    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
}

#[tokio::test]
async fn same_timestamp_different_edits_retain_insertion_order_as_latest() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("712", "original")]).await.unwrap();
    let timestamp = "2026-12-02T12:13:00.000Z".to_owned();

    db.append_revision("712".into(), timestamp.clone(), "first".into()).await.unwrap();
    db.append_revision("712".into(), timestamp, "second".into()).await.unwrap();

    let latest = db.latest_revision("712".into()).await.unwrap().unwrap();
    assert_eq!(latest.content, "second");
    assert_eq!(db.revisions("712".into()).await.unwrap().last().unwrap().content, "second");
}

#[tokio::test]
async fn identical_reaction_event_is_idempotent() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("713", "hello")]).await.unwrap();
    let event = MessageInteractionInput {
        discord_message_id: "713".into(),
        react_emoji_id: "thumbsup".into(),
        timestamp: "2026-12-02T12:14:00.000Z".into(),
        react_user_id: "user-1".into(),
        is_super: false,
        is_like: true,
    };

    let first = db.record_interaction(event.clone()).await.unwrap();
    let second = db.record_interaction(event).await.unwrap();
    assert_eq!(first, second);
    assert_eq!(db.interaction_count("713".into()).await.unwrap(), 1);
}

#[tokio::test]
async fn hostile_reaction_fields_are_stored_as_bound_data() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("714", "message")]).await.unwrap();

    let event = MessageInteractionInput {
        discord_message_id: "714".into(),
        react_emoji_id: "x'); DROP TABLE message_interactions; --".into(),
        timestamp: "2026-12-02T12:00:00.000Z".into(),
        react_user_id: "user'); DELETE FROM message_metadata; --".into(),
        is_super: false,
        is_like: false,
    };

    db.record_interaction(event.clone()).await.unwrap();
    assert_eq!(db.interaction_count("714".into()).await.unwrap(), 1);
    assert_eq!(db.interactions("714".into()).await.unwrap()[0].react_emoji_id, event.react_emoji_id);
    assert!(db.contains_message("714".into()).await.unwrap());
}
