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
async fn reaction_add_remove_and_super_reaction_are_preserved_as_events() {
    let db = MessageDatabase::in_memory().unwrap();
    db.ingest_batch(vec![message("500", "hello")]).await.unwrap();

    let add = MessageInteractionInput {
        discord_message_id: "500".into(),
        react_emoji_id: "custom:123".into(),
        timestamp: "2026-12-02T12:04:00.000Z".into(),
        react_user_id: "user-1".into(),
        is_add: true,
        is_super: true,
        is_like: true,
    };
    let mut remove = add.clone();
    remove.timestamp = "2026-12-02T12:05:00.000Z".into();
    remove.is_add = false;

    db.record_interaction(add).await.unwrap();
    db.record_interaction(remove).await.unwrap();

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
