use std::sync::Arc;

use serenity::all::{CommandType, GuildId};

use crate::app::command::{
    AuditInvocation, AuditOutcome, CommandOption, CommandOptionKind, CommandScope,
    CommandExecutionStatus, SqliteAuditStore,
};
use crate::app::context::Ctx;
use crate::tests::support;

#[test]
fn registers_each_native_command_type_locally() {
    let app = support::app();

    let slash = app
        .chat_input_command("ping")
        .description("Replies with pong.")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<Arc<()>>, _input| async { Ok(()) })
        .register(&app)
        .unwrap();

    let user = app
        .user_command("Inspect")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<Arc<()>>, _target| async { Ok(()) })
        .register(&app)
        .unwrap();

    let message = app
        .message_command("Inspect")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<Arc<()>>, _target| async { Ok(()) })
        .register(&app)
        .unwrap();

    assert_eq!(slash.kind(), CommandType::ChatInput);
    assert_eq!(user.kind(), CommandType::User);
    assert_eq!(message.kind(), CommandType::Message);
    assert_eq!(app.commands.snapshot().unwrap().len(), 3);
}

#[test]
fn command_identity_includes_type_and_scope() {
    let app = support::app();

    app.chat_input_command("inspect")
        .description("Inspect something.")
        .scope(CommandScope::Global)
        .register(&app)
        .unwrap();

    app.user_command("inspect")
        .scope(CommandScope::Global)
        .register(&app)
        .unwrap();

    app.chat_input_command("inspect")
        .description("Guild-specific inspect.")
        .scope(CommandScope::Guild(GuildId::new(100)))
        .register(&app)
        .unwrap();

    let duplicate = app
        .chat_input_command("inspect")
        .description("Duplicate.")
        .scope(CommandScope::Global)
        .register(&app);
    assert!(duplicate.is_err());
    assert_eq!(app.commands.snapshot().unwrap().len(), 3);
}

#[test]
fn validates_option_tree_before_registration() {
    let app = support::app();

    let required_after_optional = app
        .chat_input_command("bad-order")
        .description("Invalid option ordering.")
        .add_option(CommandOption::new(
            CommandOptionKind::String,
            "optional",
            "An optional string.",
        ))
        .add_option(
            CommandOption::new(
                CommandOptionKind::Integer,
                "required",
                "A required integer.",
            )
            .required(true),
        )
        .register(&app);
    assert!(required_after_optional.is_err());

    let incompatible = app
        .chat_input_command("bad-autocomplete")
        .description("Invalid autocomplete configuration.")
        .add_option(
            CommandOption::new(
                CommandOptionKind::String,
                "query",
                "A search query.",
            )
            .autocomplete(true)
            .add_string_choice("Example", "example"),
        )
        .register(&app);
    assert!(incompatible.is_err());
}

#[test]
fn preserves_per_command_scope_and_managed_empty_scopes() {
    let app = support::app();
    let empty_guild = CommandScope::Guild(GuildId::new(200));

    app.manage_command_scope(empty_guild.clone()).unwrap();
    app.chat_input_command("global-only")
        .description("A global command.")
        .scope(CommandScope::Global)
        .register(&app)
        .unwrap();

    let snapshot = app.commands.snapshot().unwrap();
    assert_eq!(snapshot.len(), 1);
    assert!(app.commands.managed_scopes().unwrap().contains(&empty_guild));
}

#[test]
fn option_trees_support_nested_subcommands() {
    let app = support::app();
    let group = CommandOption::new(
        CommandOptionKind::SubCommandGroup,
        "moderation",
        "Moderation commands.",
    )
    .add_sub_option(
        CommandOption::new(
            CommandOptionKind::SubCommand,
            "note",
            "Add a note.",
        )
        .add_sub_option(
            CommandOption::new(
                CommandOptionKind::String,
                "reason",
                "The note text.",
            )
            .required(true)
            .min_length(1)
            .max_length(200),
        ),
    );

    let registered = app
        .chat_input_command("admin")
        .description("Administrative commands.")
        .option(group)
        .register(&app)
        .unwrap();

    assert_eq!(registered.options().len(), 1);
}

#[tokio::test]
async fn audit_store_round_trips_snowflakes_and_pending_invocations() {
    let store = SqliteAuditStore::open(":memory:").await.unwrap();
    let record = AuditInvocation::new(
        "18446744073709551610",
        Some("18446744073709551611".into()),
        "inspect",
        CommandType::Message,
        Some("18446744073709551612".into()),
        Some("18446744073709551613".into()),
        "18446744073709551614",
        "2026-12-08T12:00:00Z",
        r#"{"query":"quoted ' value"}"#,
    );

    store.begin_invocation(record.clone()).await.unwrap();
    let stored = store.find_invocation(&record.interaction_id).await.unwrap().unwrap();

    assert_eq!(stored.interaction_id, record.interaction_id);
    assert_eq!(stored.application_command_id, record.application_command_id);
    assert_eq!(stored.target_message_id, record.target_message_id);
    assert_eq!(stored.status, CommandExecutionStatus::Pending);
}

#[tokio::test]
async fn audit_sql_treats_untrusted_values_as_data_and_rejects_rewrites() {
    let store = SqliteAuditStore::open(":memory:").await.unwrap();
    let injection = "review'); DROP TABLE command_invocations; --";
    let record = AuditInvocation::new(
        "900000000000000001",
        None,
        injection,
        CommandType::ChatInput,
        None,
        Some("900000000000000002".into()),
        "900000000000000003",
        "2026-12-08T12:00:00Z",
        &serde_json::json!({"reason": injection, "quote": "O'Reilly"}).to_string(),
    );

    store.begin_invocation(record.clone()).await.unwrap();
    assert!(store.begin_invocation(record.clone()).await.is_err());
    store
        .finish_invocation(
            &record.interaction_id,
            AuditOutcome::Failed(injection.into()),
            "2026-12-08T12:01:00Z",
        )
        .await
        .unwrap();

    let stored = store.find_invocation(&record.interaction_id).await.unwrap().unwrap();
    assert_eq!(stored.command_name, injection);
    assert_eq!(stored.error_code.as_deref(), Some(injection));
    assert_eq!(stored.status, CommandExecutionStatus::Failed);

    assert!(store
        .finish_invocation(
            &record.interaction_id,
            AuditOutcome::Succeeded,
            "2026-12-08T12:02:00Z",
        )
        .await
        .is_err());

    assert!(store.find_invocation(&record.interaction_id).await.unwrap().is_some());
}
