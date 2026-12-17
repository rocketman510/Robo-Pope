use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serenity::all::{ChannelType, CommandType, CreateCommand, GuildId};

use crate::app::BoxFuture;
use crate::app::command::{
    AuditInvocation, AuditOutcome, CommandAuditStore, CommandExecutionStatus, CommandOption,
    CommandOptionKind, CommandScope, CommandSyncTransport, SqliteAuditStore,
};
use crate::app::context::Ctx;
use crate::app::message_indexer::{MessageDatabase, MessageInput};
use crate::tests::support;

#[test]
fn registers_each_native_command_type_locally() {
    let app = support::app();

    let slash = app
        .chat_input_command("ping")
        .description("Replies with pong.")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<Arc<()>>| async { Ok(()) })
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
            CommandOption::new(CommandOptionKind::String, "query", "A search query.")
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
    assert!(
        app.commands
            .managed_scopes()
            .unwrap()
            .contains(&empty_guild)
    );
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
        CommandOption::new(CommandOptionKind::SubCommand, "note", "Add a note.").add_sub_option(
            CommandOption::new(CommandOptionKind::String, "reason", "The note text.")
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

#[derive(Debug)]
struct SyncCall {
    guild_id: Option<GuildId>,
    commands: Vec<serde_json::Value>,
}

#[derive(Default)]
struct RecordingTransport {
    calls: Mutex<Vec<SyncCall>>,
    failing_guilds: HashSet<u64>,
}

impl CommandSyncTransport for RecordingTransport {
    fn bulk_overwrite_global<'a>(
        &'a self,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        let serialized = serde_json::to_value(commands).unwrap();
        let commands = serialized.as_array().unwrap().clone();
        self.calls.lock().unwrap().push(SyncCall {
            guild_id: None,
            commands,
        });
        Box::pin(async { Ok(()) })
    }

    fn bulk_overwrite_guild<'a>(
        &'a self,
        guild_id: GuildId,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        let serialized = serde_json::to_value(commands).unwrap();
        let commands = serialized.as_array().unwrap().clone();
        self.calls.lock().unwrap().push(SyncCall {
            guild_id: Some(guild_id),
            commands,
        });
        let fails = self.failing_guilds.contains(&guild_id.get());
        Box::pin(async move {
            if fails {
                Err(anyhow::anyhow!("simulated guild overwrite failure"))
            } else {
                Ok(())
            }
        })
    }
}

#[test]
fn slash_commands_support_both_context_only_and_typed_input_callbacks() {
    #[derive(Debug, serde::Deserialize, PartialEq)]
    struct Options {
        count: i64,
    }

    let app = support::app();
    app.chat_input_command("ping")
        .description("Replies with pong.")
        .on_execute(|_ctx: Ctx<Arc<()>>| async { Ok(()) })
        .register(&app)
        .unwrap();

    app.chat_input_command("count")
        .description("Reads a numeric count.")
        .add_option(
            CommandOption::new(CommandOptionKind::Integer, "count", "The count.").required(true),
        )
        .on_execute_with_input(|_ctx: Ctx<Arc<()>>, input| async move {
            let options: Options = input.deserialize()?;
            anyhow::ensure!(options.count > 0, "count must be positive");
            Ok(())
        })
        .register(&app)
        .unwrap();
}

#[tokio::test]
async fn synchronization_bulk_overwrites_every_type_by_its_own_scope_and_keeps_empty_scopes() {
    let app = support::app();
    let guild = GuildId::new(100);
    let empty_guild = GuildId::new(200);

    app.chat_input_command("ping")
        .description("A global slash command.")
        .register(&app)
        .unwrap();
    app.user_command("Inspect").register(&app).unwrap();
    app.message_command("Inspect").register(&app).unwrap();
    app.chat_input_command("guild-only")
        .description("A guild command.")
        .scope(CommandScope::Guild(guild))
        .register(&app)
        .unwrap();
    app.manage_command_scope(CommandScope::Guild(empty_guild))
        .unwrap();

    let transport = RecordingTransport {
        calls: Mutex::new(Vec::new()),
        failing_guilds: HashSet::from([empty_guild.get()]),
    };
    let report = app.sync_commands_with_transport(&transport).await.unwrap();
    assert_eq!(report.scopes.len(), 3);
    assert_eq!(
        report
            .scopes
            .iter()
            .filter(|scope| scope.error.is_some())
            .count(),
        1
    );
    assert!(!report.all_succeeded());

    let calls = transport.calls.lock().unwrap();
    let global = calls.iter().find(|call| call.guild_id.is_none()).unwrap();
    assert_eq!(global.commands.len(), 3);
    let kinds: HashSet<_> = global
        .commands
        .iter()
        .map(|command| {
            command
                .get("type")
                .and_then(serde_json::Value::as_u64)
                .unwrap()
        })
        .collect();
    assert_eq!(kinds, HashSet::from([1, 2, 3]));

    let guild_call = calls
        .iter()
        .find(|call| call.guild_id == Some(guild))
        .unwrap();
    assert_eq!(guild_call.commands.len(), 1);
    let empty_call = calls
        .iter()
        .find(|call| call.guild_id == Some(empty_guild))
        .unwrap();
    assert!(empty_call.commands.is_empty());
    assert_eq!(
        calls.len(),
        3,
        "a failed scope must not prevent later scopes from being attempted"
    );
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
    let stored = store
        .find_invocation(&record.interaction_id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(stored.interaction_id, record.interaction_id);
    assert_eq!(stored.application_command_id, record.application_command_id);
    assert_eq!(stored.target_message_id, record.target_message_id);
    assert_eq!(stored.status, CommandExecutionStatus::Pending);
}

#[tokio::test]
async fn audit_store_preserves_context_targets_roles_permissions_and_untrusted_text() {
    let store = SqliteAuditStore::open(":memory:").await.unwrap();
    let untrusted = "review'); DROP TABLE command_invocations; --\nquoted: O'Reilly\\unicode: λ";
    let mut record = AuditInvocation::new(
        "900000000000000011",
        Some("900000000000000012".into()),
        "x'); DROP --",
        CommandType::Message,
        Some("900000000000000013".into()),
        Some("900000000000000014".into()),
        "900000000000000015",
        "2026-12-08T12:00:00Z",
        &serde_json::json!({"text": untrusted, "newline": "first\nsecond"}).to_string(),
    )
    .with_targets(
        None,
        Some("900000000000000016".into()),
        Some("900000000000000017".into()),
        Some("900000000000000018".into()),
    )
    .with_actor_context(
        vec!["900000000000000019".to_owned()],
        Some("1099511627776".to_owned()),
    );

    store.begin_invocation(record.clone()).await.unwrap();
    let found = store
        .find_invocation(&record.interaction_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.command_name, "x'); DROP --");
    assert_eq!(
        found.target_message_id.as_deref(),
        Some("900000000000000016")
    );
    assert_eq!(
        found.target_message_channel_id.as_deref(),
        Some("900000000000000017")
    );
    assert_eq!(
        found.target_message_author_id.as_deref(),
        Some("900000000000000018")
    );
    assert_eq!(found.actor_role_ids_json, r#"["900000000000000019"]"#);
    assert_eq!(found.permissions_snapshot.as_deref(), Some("1099511627776"));
    let options: serde_json::Value = serde_json::from_str(&found.options_json).unwrap();
    assert_eq!(options["text"], untrusted);

    store
        .finish_invocation(
            &record.interaction_id,
            AuditOutcome::Failed(untrusted.to_owned()),
            "2026-12-08T12:01:00Z",
        )
        .await
        .unwrap();
    assert_eq!(
        store
            .find_invocation(&record.interaction_id)
            .await
            .unwrap()
            .unwrap()
            .error_code
            .as_deref(),
        Some(untrusted)
    );
}

#[tokio::test]
async fn audit_sql_treats_untrusted_values_as_data_and_rejects_rewrites() {
    let store = SqliteAuditStore::open(":memory:").await.unwrap();
    let injection = "review'); DROP TABLE command_invocations; --";
    let record = AuditInvocation::new(
        "900000000000000001",
        None,
        "x'); DROP --",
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

    let stored = store
        .find_invocation(&record.interaction_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.command_name, "x'); DROP --");
    assert_eq!(stored.error_code.as_deref(), Some(injection));
    assert_eq!(stored.status, CommandExecutionStatus::Failed);

    assert!(
        store
            .finish_invocation(
                &record.interaction_id,
                AuditOutcome::Succeeded,
                "2026-12-08T12:02:00Z",
            )
            .await
            .is_err()
    );

    assert!(
        store
            .find_invocation(&record.interaction_id)
            .await
            .unwrap()
            .is_some()
    );
}

fn command_interaction(
    interaction_id: &str,
    command_id: &str,
    name: &str,
    kind: u64,
    guild_id: Option<&str>,
    target_id: Option<&str>,
    options: serde_json::Value,
    resolved: serde_json::Value,
) -> serenity::all::Interaction {
    let mut payload = serde_json::json!({
        "type": 2,
        "id": interaction_id,
        "application_id": "200",
        "token": "command-test-token",
        "version": 1,
        "app_permissions": "0",
        "locale": "en-US",
        "guild_locale": "en-US",
        "entitlements": [],
        "attachment_size_limit": 10485760,
        "channel": {"id": "300", "type": 0, "name": "test-channel"},
        "channel_id": "300",
        "user": {
            "id": "400",
            "username": "command-tester",
            "discriminator": "0",
            "global_name": null,
            "avatar": null
        },
        "data": {
            "id": command_id,
            "name": name,
            "type": kind,
            "options": options,
            "resolved": resolved
        }
    });

    if let Some(guild_id) = guild_id {
        payload["guild_id"] = serde_json::Value::String(guild_id.to_owned());
    }
    if let Some(target_id) = target_id {
        payload["data"]["target_id"] = serde_json::Value::String(target_id.to_owned());
    }

    serde_json::from_str(&payload.to_string())
        .expect("application command fixture should deserialize")
}

fn test_message(id: &str, channel_id: &str, author_id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "channel_id": channel_id,
        "author": {
            "id": author_id,
            "username": "selected-author",
            "discriminator": "0",
            "global_name": null,
            "avatar": null
        },
        "content": "selected message content",
        "timestamp": "2024-01-01T00:00:00.000000+00:00",
        "edited_timestamp": null,
        "tts": false,
        "mention_everyone": false,
        "mentions": [],
        "mention_roles": [],
        "attachments": [],
        "embeds": [],
        "pinned": false,
        "type": 0,
        "flags": 0,
        "components": []
    })
}

#[tokio::test]
async fn slash_dispatch_uses_guild_override_then_global_fallback_and_audits_completion() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let selected = Arc::new(Mutex::new(Vec::<String>::new()));

    let global_seen = selected.clone();
    app.chat_input_command("route-test")
        .description("Global route.")
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let seen = global_seen.clone();
            async move {
                seen.lock().unwrap().push("global".to_owned());
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let guild_seen = selected.clone();
    app.chat_input_command("route-test")
        .description("Guild-specific route.")
        .scope(CommandScope::Guild(GuildId::new(900)))
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let seen = guild_seen.clone();
            async move {
                seen.lock().unwrap().push("guild-900".to_owned());
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let guild_override = command_interaction(
        "900000000000000101",
        "800000000000000101",
        "route-test",
        1,
        Some("900"),
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    app.dispatch_interaction(guild_override).await.unwrap();

    let global_fallback = command_interaction(
        "900000000000000102",
        "800000000000000102",
        "route-test",
        1,
        Some("901"),
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    app.dispatch_interaction(global_fallback).await.unwrap();

    assert_eq!(
        *selected.lock().unwrap(),
        vec!["guild-900".to_owned(), "global".to_owned()]
    );

    let override_audit = audit
        .find_invocation("900000000000000101")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(override_audit.status, CommandExecutionStatus::Succeeded);
    assert_eq!(override_audit.guild_id.as_deref(), Some("900"));
    assert!(override_audit.completed_at.is_some());

    let fallback_audit = audit
        .find_invocation("900000000000000102")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fallback_audit.status, CommandExecutionStatus::Succeeded);
    assert_eq!(fallback_audit.guild_id.as_deref(), Some("901"));
}

#[tokio::test]
async fn slash_dispatch_normalizes_options_and_records_pending_before_callback() {
    #[derive(Debug, serde::Deserialize, PartialEq, Eq)]
    struct CountOptions {
        count: i64,
    }

    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let observed_pending = Arc::new(Mutex::new(false));
    let callback_pending = observed_pending.clone();
    let callback_audit = audit.clone();

    app.chat_input_command("count")
        .description("Reads a count.")
        .add_option(
            CommandOption::new(CommandOptionKind::Integer, "count", "Count value.").required(true),
        )
        .on_execute_with_input(move |_ctx: Ctx<Arc<()>>, input| {
            let pending = callback_pending.clone();
            let audit = callback_audit.clone();
            async move {
                let stored = audit
                    .find_invocation("900000000000000103")
                    .await?
                    .expect("invocation must exist before handler execution");
                *pending.lock().unwrap() = stored.status == CommandExecutionStatus::Pending;
                let parsed: CountOptions = input.deserialize()?;
                anyhow::ensure!(
                    parsed == CountOptions { count: 42 },
                    "incorrect option conversion"
                );
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let interaction = command_interaction(
        "900000000000000103",
        "800000000000000103",
        "count",
        1,
        Some("900"),
        None,
        serde_json::json!([{"name":"count","type":4,"value":42}]),
        serde_json::json!({}),
    );
    app.dispatch_interaction(interaction).await.unwrap();

    assert!(*observed_pending.lock().unwrap());
    let stored = audit
        .find_invocation("900000000000000103")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&stored.options_json).unwrap(),
        serde_json::json!([{"name":"count","type":4,"value":42}])
    );
    assert_eq!(stored.status, CommandExecutionStatus::Succeeded);
}

#[tokio::test]
async fn user_and_message_context_commands_receive_resolved_targets_and_audit_immutable_ids() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let user_target_seen = Arc::new(Mutex::new(None::<String>));
    let message_target_seen = Arc::new(Mutex::new(None::<(String, String, String)>));

    let seen_user = user_target_seen.clone();
    app.user_command("Inspect")
        .on_execute(move |_ctx: Ctx<Arc<()>>, target| {
            let seen = seen_user.clone();
            async move {
                *seen.lock().unwrap() = Some(target.id.to_string());
                anyhow::ensure!(
                    target.user.name == "selected-user",
                    "incorrect resolved user"
                );
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let seen_message = message_target_seen.clone();
    app.message_command("Inspect")
        .on_execute(move |_ctx: Ctx<Arc<()>>, target| {
            let seen = seen_message.clone();
            async move {
                *seen.lock().unwrap() = Some((
                    target.id.to_string(),
                    target.channel_id.to_string(),
                    target.author_id.to_string(),
                ));
                anyhow::ensure!(
                    target.message.content == "selected message content",
                    "incorrect resolved message"
                );
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let user = serde_json::json!({
        "id": "700",
        "username": "selected-user",
        "discriminator": "0",
        "global_name": null,
        "avatar": null
    });
    let user_interaction = command_interaction(
        "900000000000000104",
        "800000000000000104",
        "Inspect",
        2,
        Some("900"),
        Some("700"),
        serde_json::json!([]),
        serde_json::json!({"users":{"700":user}}),
    );
    app.dispatch_interaction(user_interaction).await.unwrap();
    assert_eq!(*user_target_seen.lock().unwrap(), Some("700".to_owned()));

    let message_interaction = command_interaction(
        "900000000000000105",
        "800000000000000105",
        "Inspect",
        3,
        Some("900"),
        Some("710"),
        serde_json::json!([]),
        serde_json::json!({"messages":{"710":test_message("710","300","720")}}),
    );
    app.dispatch_interaction(message_interaction).await.unwrap();
    assert_eq!(
        *message_target_seen.lock().unwrap(),
        Some(("710".to_owned(), "300".to_owned(), "720".to_owned()))
    );

    let user_audit = audit
        .find_invocation("900000000000000104")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user_audit.target_user_id.as_deref(), Some("700"));
    assert_eq!(user_audit.status, CommandExecutionStatus::Succeeded);

    let message_audit = audit
        .find_invocation("900000000000000105")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message_audit.target_message_id.as_deref(), Some("710"));
    assert_eq!(
        message_audit.target_message_channel_id.as_deref(),
        Some("300")
    );
    assert_eq!(
        message_audit.target_message_author_id.as_deref(),
        Some("720")
    );
    assert_eq!(message_audit.status, CommandExecutionStatus::Succeeded);
}

#[tokio::test]
async fn callback_failure_is_recorded_and_duplicate_interaction_does_not_execute_twice() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("fails")
        .description("Always fails.")
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                anyhow::bail!("a private callback detail that should not enter the audit code");
            }
        })
        .register(&app)
        .unwrap();

    let first = command_interaction(
        "900000000000000106",
        "800000000000000106",
        "fails",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    assert!(app.dispatch_interaction(first).await.is_err());

    let duplicate = command_interaction(
        "900000000000000106",
        "800000000000000106",
        "fails",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    assert!(app.dispatch_interaction(duplicate).await.is_err());

    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    let stored = audit
        .find_invocation("900000000000000106")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.status, CommandExecutionStatus::Failed);
    assert_eq!(stored.error_code.as_deref(), Some("callback_error"));
    assert!(
        !stored
            .error_code
            .as_deref()
            .unwrap()
            .contains("private callback detail")
    );
}

struct FailingAuditStore;

impl CommandAuditStore for FailingAuditStore {
    fn begin_invocation<'a>(
        &'a self,
        _invocation: AuditInvocation,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("audit database unavailable") })
    }

    fn finish_invocation<'a>(
        &'a self,
        _interaction_id: &'a str,
        _outcome: AuditOutcome,
        _completed_at: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("audit database unavailable") })
    }

    fn find_invocation<'a>(
        &'a self,
        _interaction_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<AuditInvocation>>> {
        Box::pin(async { Ok(None) })
    }
}

#[tokio::test]
async fn audit_insert_failure_prevents_callback_execution() {
    let app = support::app().with_audit_store(Arc::new(FailingAuditStore));
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("protected")
        .description("Requires durable audit.")
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let interaction = command_interaction(
        "900000000000000107",
        "800000000000000107",
        "protected",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );

    let error = app.dispatch_interaction(interaction).await.unwrap_err();
    assert!(format!("{error:#}").contains("audit database unavailable"));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn guild_only_command_never_matches_another_guild() {
    let app = support::app()
        .with_audit_store(Arc::new(SqliteAuditStore::open(":memory:").await.unwrap()));
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("guild-only")
        .description("Only available in guild 900.")
        .scope(CommandScope::Guild(GuildId::new(900)))
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let foreign_guild = command_interaction(
        "900000000000000108",
        "800000000000000108",
        "guild-only",
        1,
        Some("901"),
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );

    assert!(app.dispatch_interaction(foreign_guild).await.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}

#[tokio::test]
async fn malformed_or_mismatched_option_types_are_rejected_before_audit_and_callback() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("typed")
        .description("Expects a string.")
        .add_option(
            CommandOption::new(CommandOptionKind::String, "text", "Text value.").required(true),
        )
        .on_execute_with_input(move |_ctx: Ctx<Arc<()>>, _input| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let wrong_type = command_interaction(
        "900000000000000109",
        "800000000000000109",
        "typed",
        1,
        None,
        None,
        serde_json::json!([{"name":"text","type":4,"value":42}]),
        serde_json::json!({}),
    );
    assert!(app.dispatch_interaction(wrong_type).await.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(
        audit
            .find_invocation("900000000000000109")
            .await
            .unwrap()
            .is_none()
    );

    let missing_required = command_interaction(
        "900000000000000110",
        "800000000000000110",
        "typed",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    assert!(app.dispatch_interaction(missing_required).await.is_err());
    assert!(
        audit
            .find_invocation("900000000000000110")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn forged_context_menu_target_id_cannot_resolve_an_unrelated_user() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.user_command("Inspect")
        .on_execute(move |_ctx: Ctx<Arc<()>>, _target| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let unrelated_user = serde_json::json!({
        "id": "702",
        "username": "unrelated-user",
        "discriminator": "0",
        "global_name": null,
        "avatar": null
    });
    let forged_target = command_interaction(
        "900000000000000111",
        "800000000000000111",
        "Inspect",
        2,
        Some("900"),
        Some("701"),
        serde_json::json!([]),
        serde_json::json!({"users":{"702":unrelated_user}}),
    );

    assert!(app.dispatch_interaction(forged_target).await.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(
        audit
            .find_invocation("900000000000000111")
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn concurrent_duplicate_interactions_execute_at_most_once() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("once")
        .description("Runs at most once per interaction.")
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::task::yield_now().await;
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let first = command_interaction(
        "900000000000000112",
        "800000000000000112",
        "once",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    let second = command_interaction(
        "900000000000000112",
        "800000000000000112",
        "once",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );

    let (first_result, second_result) = tokio::join!(
        app.dispatch_interaction(first),
        app.dispatch_interaction(second),
    );
    assert_ne!(first_result.is_ok(), second_result.is_ok());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    let stored = audit
        .find_invocation("900000000000000112")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.status, CommandExecutionStatus::Succeeded);
}

#[test]
fn localized_numeric_choices_and_choice_bounds_are_validated() {
    let app = support::app();

    let out_of_bounds = app
        .chat_input_command("bad-choice")
        .description("Rejects a choice outside the option bounds.")
        .add_option(
            CommandOption::new(CommandOptionKind::Integer, "count", "A bounded count.")
                .min_integer(1)
                .max_integer(10)
                .add_integer_choice("Too high", 11),
        )
        .register(&app);
    assert!(out_of_bounds.is_err());

    let localized_integer =
        CommandOption::new(CommandOptionKind::Integer, "count", "A localized count.")
            .min_integer(1)
            .max_integer(10)
            .add_integer_choice_localized(
                "One",
                1,
                HashMap::from([("fr".to_owned(), "Un".to_owned())]),
            );
    let localized_number =
        CommandOption::new(CommandOptionKind::Number, "ratio", "A localized ratio.")
            .min_number(0.0)
            .max_number(1.0)
            .add_number_choice_localized(
                "Half",
                0.5,
                HashMap::from([("fr".to_owned(), "Moitié".to_owned())]),
            );

    let registered = app
        .chat_input_command("valid-choices")
        .description("Uses localized choices.")
        .add_option(localized_integer)
        .add_option(localized_number)
        .register(&app)
        .unwrap();
    assert_eq!(registered.options().len(), 2);
}

static TEMP_DATABASE_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn temporary_database_path(label: &str) -> std::path::PathBuf {
    let id = TEMP_DATABASE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "robo-pope-command-api-{label}-{}-{id}.sqlite",
        std::process::id()
    ))
}

#[tokio::test]
async fn audit_history_survives_rebuilding_the_separate_message_database() {
    let message_path = temporary_database_path("messages");
    let audit_path = temporary_database_path("audit");

    let messages = MessageDatabase::open(&message_path).unwrap();
    messages
        .ingest_batch(vec![MessageInput {
            discord_message_id: "900000000000000201".to_owned(),
            guild_id: Some("900000000000000202".to_owned()),
            channel_id: "900000000000000203".to_owned(),
            timestamp: "2026-12-08T12:00:00Z".to_owned(),
            author_id: "900000000000000204".to_owned(),
            author_nickname_at_time_of_send: None,
            author_username_at_time_of_send: "author".to_owned(),
            reply_to_id: None,
            bot: false,
            content: "message content".to_owned(),
        }])
        .await
        .unwrap();

    let audit = SqliteAuditStore::open(&audit_path).await.unwrap();
    let record = AuditInvocation::new(
        "900000000000000205",
        Some("900000000000000206".to_owned()),
        "review-message",
        CommandType::Message,
        Some("900000000000000202".to_owned()),
        Some("900000000000000203".to_owned()),
        "900000000000000207",
        "2026-12-08T12:00:00Z",
        "[]",
    )
    .with_targets(
        None,
        Some("900000000000000201".to_owned()),
        Some("900000000000000203".to_owned()),
        Some("900000000000000204".to_owned()),
    );
    audit.begin_invocation(record.clone()).await.unwrap();

    drop(audit);
    drop(messages);
    std::fs::remove_file(&message_path).unwrap();

    let reopened_audit = SqliteAuditStore::open(&audit_path).await.unwrap();
    let stored = reopened_audit
        .find_invocation(&record.interaction_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        stored.target_message_id.as_deref(),
        Some("900000000000000201")
    );
    assert_eq!(stored.status, CommandExecutionStatus::Pending);

    drop(reopened_audit);
    let _ = std::fs::remove_file(&audit_path);
    let _ = std::fs::remove_file(format!("{}-wal", audit_path.display()));
    let _ = std::fs::remove_file(format!("{}-shm", audit_path.display()));
}

#[tokio::test]
async fn channel_option_enforces_the_registered_channel_type_restrictions() {
    let audit = Arc::new(SqliteAuditStore::open(":memory:").await.unwrap());
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("channel-check")
        .description("Accepts only text channels.")
        .add_option(
            CommandOption::new(CommandOptionKind::Channel, "destination", "A text channel.")
                .required(true)
                .channel_types([ChannelType::Text]),
        )
        .on_execute_with_input(move |_ctx: Ctx<Arc<()>>, _input| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let allowed = command_interaction(
        "900000000000000301",
        "800000000000000301",
        "channel-check",
        1,
        Some("900"),
        None,
        serde_json::json!([{"name":"destination","type":7,"value":"301"}]),
        serde_json::json!({
            "channels": {
                "301": {"id":"301","type":0,"guild_id":"900","name":"text"}
            }
        }),
    );
    app.dispatch_interaction(allowed).await.unwrap();

    let disallowed = command_interaction(
        "900000000000000302",
        "800000000000000302",
        "channel-check",
        1,
        Some("900"),
        None,
        serde_json::json!([{"name":"destination","type":7,"value":"302"}]),
        serde_json::json!({
            "channels": {
                "302": {"id":"302","type":2,"guild_id":"900","name":"voice"}
            }
        }),
    );
    assert!(app.dispatch_interaction(disallowed).await.is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(
        audit
            .find_invocation("900000000000000301")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        audit
            .find_invocation("900000000000000302")
            .await
            .unwrap()
            .is_none()
    );
}

struct FailingFinishAuditStore {
    invocation: Mutex<Option<AuditInvocation>>,
}

impl CommandAuditStore for FailingFinishAuditStore {
    fn begin_invocation<'a>(
        &'a self,
        invocation: AuditInvocation,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            *self
                .invocation
                .lock()
                .map_err(|_| anyhow::anyhow!("test audit lock was poisoned"))? = Some(invocation);
            Ok(())
        })
    }

    fn finish_invocation<'a>(
        &'a self,
        _interaction_id: &'a str,
        _outcome: AuditOutcome,
        _completed_at: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { anyhow::bail!("simulated audit finalization outage") })
    }

    fn find_invocation<'a>(
        &'a self,
        _interaction_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<AuditInvocation>>> {
        Box::pin(async move {
            Ok(self
                .invocation
                .lock()
                .map_err(|_| anyhow::anyhow!("test audit lock was poisoned"))?
                .clone())
        })
    }
}

#[tokio::test]
async fn audit_finalization_failure_is_reported_without_erasing_pending_invocation() {
    let audit = Arc::new(FailingFinishAuditStore {
        invocation: Mutex::new(None),
    });
    let app = support::app().with_audit_store(audit.clone());
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let callback_calls = calls.clone();

    app.chat_input_command("audit-finalize")
        .description("Tests a final audit write outage.")
        .on_execute(move |_ctx: Ctx<Arc<()>>| {
            let calls = callback_calls.clone();
            async move {
                calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(())
            }
        })
        .register(&app)
        .unwrap();

    let interaction = command_interaction(
        "900000000000000401",
        "800000000000000401",
        "audit-finalize",
        1,
        None,
        None,
        serde_json::json!([]),
        serde_json::json!({}),
    );
    let error = app.dispatch_interaction(interaction).await.unwrap_err();

    assert!(format!("{error:#}").contains("audit finalization failed"));
    assert!(format!("{error:#}").contains("simulated audit finalization outage"));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    let pending = audit
        .find_invocation("900000000000000401")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(pending.status, CommandExecutionStatus::Pending);
    assert!(pending.completed_at.is_none());
}
