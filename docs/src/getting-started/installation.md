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

For the included demonstration binary, enable the **Message Content Intent** in the Developer Portal. The demo listens for the `!test` prefix in ordinary messages, so its Gateway intents include GUILDS, GUILD_MESSAGES, and MESSAGE_CONTENT.

A bot that only routes component and Modal interactions may not need message-content access. Request only the Gateway intents your application actually needs.

## Configure the demo token

The included binary loads environment variables with dotenv and expects DISCORD_TOKEN.

Create `.env` in the repository root:

~~~dotenv
DISCORD_TOKEN=your_bot_token
~~~

Do not commit `.env` or publish your bot token. The repository's .gitignore should be checked before adding any local secret files.

## Run the demonstration

~~~sh
cargo run
~~~

After the bot connects, send `!test` in a channel it can read. The demo sends a message with several component kinds and registers a Modal. It uses a SQLite Store at `.robo-pope/routing.sqlite`.

## Use a durable Store in your application

The demo creates its data directory before opening SQLite. The same approach can be used in an application:

~~~rust
std::fs::create_dir_all(".robo-pope")?;
let store: Arc<dyn Store> =
    Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
~~~

See [Persistence and routing](../persistence.md) for the differences between the in-memory, SQLite, and JSON-file Stores.
