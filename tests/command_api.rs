//! Red-phase contract tests for the planned application-command API.
//!
//! These tests intentionally reference public APIs that do not exist yet.
//! The expected Red result is a Rust compilation failure, not a runtime
//! failure or a test that is silently ignored.

use std::sync::Arc;

use robo_pope::{
    app::{App, Ctx, store::MemoryStore},
    command::{
        ChatInputCommandType, CommandScope, MessageCommandType, UserCommandType,
        options::{StringOption, Subcommand, SubcommandGroup, UserOption},
    },
};
use serenity::all::{GuildId, Http, Permissions};

fn app() -> App<()> {
    App::new(
        Arc::new(Http::new("red-phase-test-token")),
        (),
        Arc::new(MemoryStore::default()),
    )
}

#[tokio::test]
async fn slash_user_and_message_commands_register_as_distinct_types() {
    let app = app();

    let slash = app
        .chat_input_command("ping")
        .description("Replies with pong.")
        .scope(CommandScope::Global)
        .on_execute(|ctx: Ctx<()>| async move {
            ctx.reply("pong").await?;
            Ok(())
        })
        .register(&app)
        .expect("slash command should register");

    let user = app
        .user_command("Inspect User")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>, _target| async move {
            Ok(())
        })
        .register(&app)
        .expect("user context-menu command should register");

    let message = app
        .message_command("Inspect Message")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>, _target| async move {
            Ok(())
        })
        .register(&app)
        .expect("message context-menu command should register");

    assert_eq!(slash.command_type(), ChatInputCommandType);
    assert_eq!(user.command_type(), UserCommandType);
    assert_eq!(message.command_type(), MessageCommandType);
}

#[tokio::test]
async fn same_name_can_be_used_by_different_command_types() {
    let app = app();

    app.user_command("Inspect")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>, _target| async move { Ok(()) })
        .register(&app)
        .expect("user command should register");

    app.message_command("Inspect")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>, _target| async move { Ok(()) })
        .register(&app)
        .expect("message command with the same name should register");
}

#[tokio::test]
async fn duplicate_name_type_and_scope_is_rejected() {
    let app = app();

    app.chat_input_command("ping")
        .description("First definition.")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app)
        .expect("first definition should register");

    let duplicate = app
        .chat_input_command("ping")
        .description("Duplicate definition.")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app);

    assert!(duplicate.is_err());
}

#[tokio::test]
async fn same_command_name_can_exist_in_different_guild_scopes() {
    let app = app();
    let first_guild = GuildId::new(111);
    let second_guild = GuildId::new(222);

    app.chat_input_command("debug")
        .description("Guild-local debug command.")
        .scope(CommandScope::Guild(first_guild))
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app)
        .expect("first guild definition should register");

    app.chat_input_command("debug")
        .description("Guild-local debug command.")
        .scope(CommandScope::Guild(second_guild))
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app)
        .expect("second guild definition should register");
}

#[tokio::test]
async fn slash_commands_support_nested_groups_subcommands_and_typed_options() {
    let app = app();

    let command = app
        .chat_input_command("moderation")
        .description("Moderation commands.")
        .scope(CommandScope::Global)
        .default_member_permissions(Permissions::BAN_MEMBERS)
        .subcommand_group(
            SubcommandGroup::new("member", "Member moderation.")
                .subcommand(
                    Subcommand::new("ban", "Ban a member.")
                        .option(UserOption::new("user", "Member to ban").required())
                        .option(
                            StringOption::new("reason", "Reason for the ban.")
                                .min_length(1)
                                .max_length(512),
                        ),
                ),
        )
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app);

    assert!(command.is_ok());
}

#[tokio::test]
async fn required_options_must_precede_optional_options() {
    let app = app();

    let result = app
        .chat_input_command("invalid-order")
        .description("Invalid option order.")
        .scope(CommandScope::Global)
        .option(StringOption::new("optional", "Optional first."))
        .option(UserOption::new("required", "Required second.").required())
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app);

    assert!(result.is_err());
}

#[tokio::test]
async fn command_registration_is_local_and_does_not_require_discord_http() {
    // The test uses a deliberately unusable token. Registering a definition
    // must only mutate the local App registry; network synchronization is a
    // separate explicit operation.
    let app = app();

    let registered = app
        .chat_input_command("local-only")
        .description("Local registration test.")
        .scope(CommandScope::Global)
        .on_execute(|_ctx: Ctx<()>| async move { Ok(()) })
        .register(&app)
        .expect("local registration must not contact Discord");

    assert_eq!(registered.name(), "local-only");
}

#[test]
fn registered_command_is_an_immutable_handle() {
    // Compile-time contract: RegisteredCommand exposes metadata and execution
    // but no builder mutators. The returned value cannot be changed back into
    // a mutable command builder.
    fn assert_registered<T: robo_pope::command::RegisteredCommandView>(_value: &T) {}
    let _ = assert_registered::<robo_pope::command::RegisteredChatInputCommand<()>>;
}
