# Application commands

Robo-Pope supports Discord's three ordinary application-command types:

- **CHAT_INPUT** slash commands, with a structured option tree.
- **USER** context-menu commands, which receive the selected user.
- **MESSAGE** context-menu commands, which receive the selected message.

Each command uses a distinct builder. Command definitions are local App state until the application explicitly synchronizes them with Discord.

## Configure durable audit storage

Command dispatch records an invocation before executing its callback. The demo opens a separate audit database, rather than putting audit records in rebuildable message history or in the component/modal routing Store:

~~~rust
use std::sync::Arc;
use robo_pope::app::{App, SqliteAuditStore};

std::fs::create_dir_all(".robo-pope")?;
let audit = Arc::new(
    SqliteAuditStore::open(".robo-pope/command-audit.sqlite").await?
);
let app = App::new(http, database, routing_store)
    .with_audit_store(audit);
~~~

Every command invocation requires a configured CommandAuditStore. If the initial audit insert fails, the handler is not run. If a process exits after the pending row is inserted and before the result is saved, the row remains pending for later investigation.

The invocation stores Discord snowflake IDs as text, the submitted option payload, the selected target identity when relevant, the actor's role IDs and available permission snapshot, and the final status. The SQLite implementation uses parameterized statements and rejects duplicate interaction IDs and attempts to rewrite completed outcomes.

## Define a slash command

A slash callback that does not need submitted option data receives only Ctx:

~~~rust
app.chat_input_command("ping")
    .description("Replies with pong.")
    .scope(CommandScope::Global)
    .on_execute(|ctx| async move {
        ctx.reply("pong").await?;
        Ok(())
    })
    .register(&app)?;
~~~

For commands with options, add option definitions and use on_execute_with_input:

~~~rust
use serde::Deserialize;
use robo_pope::app::{CommandOption, CommandOptionKind};

#[derive(Deserialize)]
struct EchoOptions {
    text: String,
}

app.chat_input_command("echo")
    .description("Repeats the supplied text.")
    .option(
        CommandOption::new(
            CommandOptionKind::String,
            "text",
            "Text to repeat.",
        )
        .required(true)
        .min_length(1)
        .max_length(1800),
    )
    .on_execute_with_input(|ctx, input| async move {
        let options: EchoOptions = input.deserialize()?;
        ctx.reply(options.text).await?;
        Ok(())
    })
    .register(&app)?;
~~~

CommandInput also exposes get(name) for inspecting a normalized JSON value and as_json() for obtaining the entire normalized option tree. Resolved entity accessors expose the Discord-resolved user, role, channel, and attachment corresponding to their IDs:

- resolved_user(UserId)
- resolved_role(RoleId)
- resolved_channel(ChannelId)
- resolved_attachment(AttachmentId)

Nested subcommands and groups remain nested when converted to the input object, so Serde structs can model the selected hierarchy.

## Respond with a rendered Page

A command callback can return ordinary text with `ctx.reply(...)`. To return a rendered Components V2 Page, acknowledge the command promptly with `defer`, render the Page, and edit the deferred original response:

~~~rust
app.chat_input_command("showcase")
    .description("Displays the component showcase.")
    .on_execute(|ctx: Ctx<DemoDatabase>| async move {
        ctx.defer().await?;

        let page = ctx.app.pages.query::<DemoData>("framework-demo")?;
        let rendered = page
            .render(&ctx.app, DemoData {
                username: "Discord user".to_owned(),
                visits: 1,
            })
            .await?;

        ctx.edit_original_response(rendered).await?;
        Ok(())
    })
    .register(&app)?;
~~~

The edit replaces the deferred response with the Components V2 payload, preserving the Page's registered component callbacks. Defer before asynchronous rendering or other potentially slow work so the interaction is acknowledged within Discord's response window.

## The included demo command

The runnable binary registers a guild-scoped `/test` chat-input command in `src/main.rs`. Its scope is read from `DISCORD_GUILD_ID`, and startup calls `app.sync_commands()` after registering the Page, Modal, and command definitions. Startup fails if any managed scope reports a synchronization error.

Use Discord's slash-command picker and invoke `/test` in that configured guild. Typing `!test` as a normal message does not invoke the demo. Gateway message events continue to feed the message indexer, while application-command interactions are forwarded to `App::dispatch_interaction`.

The command defers its response before rendering the registered `framework-demo` Page, then edits the deferred original response with the rendered Components V2 message. This exercises command registration, synchronization, interaction dispatch, command auditing, Page rendering, and the existing component callbacks through the same integration path.

## Define context-menu commands

A user command receives CommandUserTarget. It exposes the selected UserId, the resolved User, and an optional partial guild member:

~~~rust
app.user_command("Inspect user")
    .scope(CommandScope::Global)
    .on_execute(|ctx, target| async move {
        ctx.reply(format!("Selected user: {}", target.id)).await?;
        Ok(())
    })
    .register(&app)?;
~~~

A message command receives CommandMessageTarget. Its immutable identifiers remain available independently of message content retention:

~~~rust
app.message_command("Inspect message")
    .scope(CommandScope::Global)
    .on_execute(|ctx, target| async move {
        ctx.reply(format!(
            "Message {} in channel {} by user {}",
            target.id, target.channel_id, target.author_id
        )).await?;
        Ok(())
    })
    .register(&app)?;
~~~

Context-menu commands do not have slash descriptions or slash options. Their builders do not expose those methods.

## Option trees and validation

CommandOption::new takes a CommandOptionKind, a Discord option name, and a description. Primitive types include string, integer, number, boolean, user, channel, role, mentionable, and attachment. SubCommand nodes contain primitive options; SubCommandGroup nodes contain subcommands.

Definitions are validated locally before registration. Validation enforces Discord's option count and nesting constraints, required-before-optional ordering, matching choice types, choices/autocomplete exclusivity, and compatible length, numeric, and channel-type restrictions. Numeric choices must also fall within the option's configured minimum and maximum. At dispatch, Robo-Pope rechecks received option names and types, required values, numeric/string bounds, declared choices, resolved entities, and the actual type of resolved channel options.

An option can use static choices or autocomplete, but not both. String, integer, and number choice display names can be localized with the corresponding localized choice builder methods. Autocomplete callbacks are not part of ordinary command execution in this initial implementation. An incoming autocomplete interaction is explicitly rejected by the ordinary command router rather than being run as an execution callback.

## Scope and synchronization

Every command has its own CommandScope:

- CommandScope::Global
- CommandScope::Guild(guild_id)

Registration consumes the builder, validates the definition, and stores it in the App's local CommandRegistry. It does not make an HTTP request. The uniqueness identity is command type + name + scope, so a slash command and a context-menu command can share a name, as can definitions scoped to different guilds.

Call app.sync_commands().await? after all definitions have been registered. If the Serenity Http client does not already have an application ID, production synchronization first fetches the current application information with the bot credentials and caches its ID on the shared Http client. It then takes one stable registry snapshot, groups all command types by each command's own scope, and sends one bulk-overwrite payload per managed scope. The returned CommandSyncReport contains a result for every scope; inspect all_succeeded() and individual scope errors.

A scope remains managed after its final local command is unregistered. It can therefore be sent as an empty payload to clear old remote commands. Call app.manage_command_scope(scope) to declare ownership of a scope that currently has no commands.

**Bulk overwrite replaces the complete application-command collection for that scope.** Commands that are not in the payload are removed. Only manage and synchronize scopes for which the application owns the full command collection, including commands of other command types. Do not use this operation alongside commands maintained by another system in the same scope.

app.sync_commands_with_transport(&mock).await? runs the same grouping and reporting logic against a test transport. Production code normally uses sync_commands().

## Authorization and failure behavior

Registration and routing do not grant authorization. Check the invoking user's identity, effective permissions, guild membership, target, and application-specific policy inside the callback before performing a privileged action.

The audit store records pending before the callback. The callback result becomes succeeded or failed; callback errors are returned to the router and classified in the audit record. If writing the final outcome fails, Robo-Pope reports that separately and keeps the initial invocation. An audit store outage before execution prevents the callback from running.

The initial implementation does not create moderation action records, database-defined callbacks, incremental remote command mutations, or Discord Activity entry-point commands. For a future moderation system, retain the command invocation ID and selected message ID as the stable link to a separate action record.
