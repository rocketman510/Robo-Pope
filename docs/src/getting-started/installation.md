# Installation and setup

## Requirements

The repository currently targets:

- Stable Rust.
- Rust edition 2024.
- Tokio for asynchronous execution.
- Serenity's `next` branch for Discord API types and Gateway integration.
- Serde for serializing Page data and deserializing typed Modal forms.

The library target is named `robo_pope`, while the Cargo package is named `Robo-Pope`.

## Add the dependency

For local development, use a path dependency:

~~~toml
[dependencies]
robo_pope = { package = "Robo-Pope", path = "../Robo-Pope" }
serenity = { git = "https://github.com/serenity-rs/serenity", branch = "next" }
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
anyhow = "1"
~~~

Change the path to match your checkout. If you consume a published or Git-based release later, use the exact version or revision documented for that release.

Robo-Pope's public surface uses Serenity types such as Http, Interaction, and component builders. Avoid introducing a second Serenity version into the dependency graph: otherwise Rust may treat types from the two versions as unrelated.

## Discord application setup

Create an application and bot in the Discord Developer Portal. Invite the bot to a test server with permissions appropriate for the messages your application sends.

For the included demonstration binary, enable the **Message Content Intent** in the Developer Portal because its message indexer stores message content. The `/test` command is a real guild-scoped application command and does not depend on a message prefix. The Gateway intents still include GUILDS, GUILD_MESSAGES, and MESSAGE_CONTENT for indexing.

The demo also needs a dedicated test guild ID. Its startup synchronization bulk-overwrites the complete application-command collection in that guild, so do not use a guild whose commands are maintained by another system. A bot that only routes component and Modal interactions may not need message-content access. Request only the Gateway intents your application actually needs.

## Configure the demo token

The included binary loads environment variables with dotenv and expects both `DISCORD_TOKEN` and `DISCORD_GUILD_ID`.

Create `.env` in the repository root:

~~~dotenv
DISCORD_TOKEN=your_bot_token
DISCORD_GUILD_ID=123456789012345678
~~~

Do not commit `.env` or publish your bot token. The repository's .gitignore should be checked before adding any local secret files.

## Run the demonstration

~~~sh
cargo run
~~~

After startup, the bot registers and synchronizes `/test` for `DISCORD_GUILD_ID`; run that command in the configured test guild. The command defers its initial interaction response and edits that response into the rendered Components V2 showcase. The demo uses separate SQLite files for component routing, message history, and command auditing.

## Use a durable Store in your application

The demo creates its data directory before opening SQLite. The same approach can be used in an application:

~~~rust
std::fs::create_dir_all(".robo-pope")?;
let store: Arc<dyn Store> =
    Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
~~~

See [Persistence and routing](../persistence.md) for the differences between the in-memory, SQLite, and JSON-file Stores.
