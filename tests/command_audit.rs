//! Red-phase contract tests for persistent command auditing.
//!
//! These tests intentionally reference the not-yet-implemented audit API.
//! They must fail to compile in the Red phase and become executable tests in
//! the Green phase.

use robo_pope::app::audit::{
    CommandAuditStore, CommandExecutionOutcome, CommandExecutionResult,
    CommandInvocation, SqliteCommandAuditStore,
};
use serde_json::json;

fn invocation(interaction_id: &str, option_value: &str) -> CommandInvocation {
    CommandInvocation {
        interaction_id: interaction_id.to_owned(),
        command_id: "9001".to_owned(),
        command_name: "ban".to_owned(),
        command_type: "CHAT_INPUT".to_owned(),
        guild_id: Some("1001".to_owned()),
        channel_id: Some("1002".to_owned()),
        actor_user_id: "1003".to_owned(),
        invoked_at: "2026-12-08T12:00:00Z".to_owned(),
        options: json!({ "reason": option_value }),
        actor_role_ids: vec!["1004".to_owned()],
        actor_permissions: Some("BAN_MEMBERS".to_owned()),
        target_user_id: Some("1005".to_owned()),
        target_message_id: None,
    }
}

#[tokio::test]
async fn invocation_facts_are_persisted_using_immutable_discord_ids() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    let record = invocation("interaction-1", "Repeated spam");

    store.record_invocation(&record).await?;
    let recalled = store.invocation("interaction-1").await?
        .expect("recorded invocation should be present");

    assert_eq!(recalled.interaction_id, "interaction-1");
    assert_eq!(recalled.actor_user_id, "1003");
    assert_eq!(recalled.target_user_id.as_deref(), Some("1005"));
    assert_eq!(recalled.guild_id.as_deref(), Some("1001"));
    assert_eq!(recalled.channel_id.as_deref(), Some("1002"));
    assert_eq!(recalled.invoked_at, "2026-12-08T12:00:00Z");
    assert_eq!(recalled.options["reason"], "Repeated spam");
    Ok(())
}

#[tokio::test]
async fn execution_outcomes_are_recorded_separately_from_invocation_facts() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    let record = invocation("interaction-2", "Repeated spam");
    store.record_invocation(&record).await?;

    store.record_execution_result(&CommandExecutionResult {
        interaction_id: "interaction-2".to_owned(),
        outcome: CommandExecutionOutcome::Failed,
        completed_at: "2026-12-08T12:00:03Z".to_owned(),
        error_code: Some("MISSING_BOT_PERMISSION".to_owned()),
    }).await?;

    let recalled_invocation = store.invocation("interaction-2").await?.unwrap();
    let result = store.execution_result("interaction-2").await?.unwrap();

    assert_eq!(recalled_invocation.actor_user_id, "1003");
    assert_eq!(result.outcome, CommandExecutionOutcome::Failed);
    assert_eq!(result.error_code.as_deref(), Some("MISSING_BOT_PERMISSION"));
    Ok(())
}

#[tokio::test]
async fn duplicate_invocation_ids_are_not_silently_overwritten() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    store.record_invocation(&invocation("interaction-3", "first")).await?;

    let duplicate = store.record_invocation(
        &invocation("interaction-3", "different payload")
    ).await;

    assert!(duplicate.is_err());
    let recalled = store.invocation("interaction-3").await?.unwrap();
    assert_eq!(recalled.options["reason"], "first");
    Ok(())
}

#[tokio::test]
async fn sql_injection_shaped_option_text_is_stored_as_data() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    let hostile_text = "review'); DROP TABLE command_invocations; --";

    store.record_invocation(&invocation("interaction-4", hostile_text)).await?;

    let recalled = store.invocation("interaction-4").await?
        .expect("hostile-looking text must be stored as ordinary data");
    assert_eq!(recalled.options["reason"], hostile_text);

    // The table must still exist and remain queryable after storing the value.
    assert_eq!(store.invocation_count().await?, 1);
    Ok(())
}

#[tokio::test]
async fn message_context_invocation_retains_the_selected_message_identity() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    let mut record = invocation("interaction-5", "Policy violation");
    record.command_name = "Ban Message Author".to_owned();
    record.command_type = "MESSAGE".to_owned();
    record.target_message_id = Some("2001".to_owned());

    store.record_invocation(&record).await?;
    let recalled = store.invocation("interaction-5").await?.unwrap();

    assert_eq!(recalled.command_type, "MESSAGE");
    assert_eq!(recalled.target_message_id.as_deref(), Some("2001"));
    assert_eq!(recalled.actor_user_id, "1003");
    Ok(())
}

#[tokio::test]
async fn repeated_result_insertion_does_not_rewrite_an_existing_audit_result() -> anyhow::Result<()> {
    let store = SqliteCommandAuditStore::in_memory()?;
    store.record_invocation(&invocation("interaction-6", "reason")).await?;

    let first = CommandExecutionResult {
        interaction_id: "interaction-6".to_owned(),
        outcome: CommandExecutionOutcome::Succeeded,
        completed_at: "2026-12-08T12:00:03Z".to_owned(),
        error_code: None,
    };
    store.record_execution_result(&first).await?;

    let conflicting = CommandExecutionResult {
        interaction_id: "interaction-6".to_owned(),
        outcome: CommandExecutionOutcome::Failed,
        completed_at: "2026-12-08T12:00:04Z".to_owned(),
        error_code: Some("LATE_REWRITE".to_owned()),
    };
    assert!(store.record_execution_result(&conflicting).await.is_err());

    let recalled = store.execution_result("interaction-6").await?.unwrap();
    assert_eq!(recalled.outcome, CommandExecutionOutcome::Succeeded);
    assert_eq!(recalled.completed_at, "2026-12-08T12:00:03Z");
    Ok(())
}
