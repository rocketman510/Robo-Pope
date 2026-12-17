# Robo-Pope

Robo-Pope is a Rust library for defining, rendering, and routing Discord Components V2 interfaces. It provides a declarative Page builder, dynamic render-time values, interaction callbacks, Frames, Modals, and persistent routing through a pluggable Store.

The library is exposed as the Rust crate `robo_pope`; the repository also contains a runnable demonstration bot.

## What it provides

- **Pages:** reusable message definitions built from Components V2 components.
- **Typed Page data:** one serializable data value is shared by a Page's dynamic properties and executions.
- **Dynamic values:** component properties can be static values or asynchronous callbacks.
- **Executions:** explicit callbacks for Buttons and selection menus.
- **Frames:** asynchronous regions that generate heterogeneous components during rendering.
- **Modals:** reusable forms with raw or Serde-deserialized submissions.
- **Routing:** deterministic custom IDs and a Store abstraction for interaction records.
- **Application commands:** typed slash, user context-menu, and message context-menu commands with scoped synchronization.
- **Command auditing:** durable SQLite records for invocation identity and execution outcomes.
- **Serenity integration:** rendered output is converted to Serenity component builders.

Robo-Pope handles UI construction and interaction routing. Your application remains responsible for its domain logic, authorization decisions, database design, and normal Discord Gateway lifecycle.

## Run the included demonstration bot

The binary in `src/main.rs` is a working showcase of the library.

1. Install a stable Rust toolchain with support for the Rust 2024 edition.
2. Create a Discord application and bot, then invite it to a test server with permission to send messages and use components.
3. Enable the Message Content privileged intent in the Discord Developer Portal. The demo's message indexer needs it to store message content; the `/test` command itself does not.
4. Choose a dedicated test guild. Copy its ID with Discord Developer Mode enabled. The demo registers `/test` in that guild and synchronizes it at startup.
5. Create a `.env` file in the repository root containing:

~~~dotenv
DISCORD_TOKEN=your_bot_token
DISCORD_GUILD_ID=123456789012345678
ROBO_POPE_ERROR_CHANNEL_ID=234567890123456789
~~~

6. Set ROBO_POPE_ERROR_CHANNEL_ID to the ID of a private Discord channel where the bot can send messages. Startup fails when this setting is missing, malformed, or zero. Interaction callback failures are reported there through a registered Components V2 Page; the complete anyhow error chain is attached as a text file. The report contains interaction identifiers and execution metadata, not interaction tokens or message content.
7. Run the project:

~~~sh
cargo run
~~~

Run `/test` in the configured guild using Discord's slash-command picker. This is a real guild-scoped application command, not a message-prefix command: sending `!test` as a chat message will not invoke it. Ordinary message events are handled separately by the message indexer. The bot defers the slash-command response, then edits that response into the Components V2 showcase containing text, a Section, a Container, Buttons, a String Select, a Media Gallery, and a dynamic Frame. It also registers a Modal.

**Important:** command synchronization is a guild-scoped bulk overwrite. The demo owns the complete application-command collection in `DISCORD_GUILD_ID` and replaces that guild's existing commands with its registered set. Use a dedicated test guild; do not point it at a guild whose commands are managed by another system.

The demo stores routing records, message history, and command audit history separately in `.robo-pope/routing.sqlite`, `.robo-pope/messages.sqlite`, and `.robo-pope/command-audit.sqlite`. Keep these files between restarts to retain their respective records.

## Use the library from another Rust project

During development, add the repository as a path dependency. Adjust the path to where you cloned Robo-Pope:

~~~toml
[dependencies]
robo_pope = { package = "Robo-Pope", path = "../Robo-Pope" }
serenity = { git = "https://github.com/serenity-rs/serenity", branch = "next" }
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
anyhow = "1"
~~~

Use a compatible Serenity revision. Robo-Pope's public API exposes Serenity types, so the application should not accidentally compile against a second, incompatible Serenity version.

## Read the guide

The complete user guide is in [docs](docs/src/index.md). Build the book locally with mdBook:

~~~sh
mdbook build docs
~~~

Generate the Rust API reference with:

~~~sh
cargo doc --no-deps --open
~~~

## Project status

The package version in this repository is `0.0.1`. Treat the public API and the current source as authoritative when integrating against this development version. The guide describes implemented behavior and calls out limitations where the implementation is intentionally narrower than Discord's full component model.

## Contributing

Before changing public API behavior, review the design contract in `spec/Page API.md` and the tests under `src/tests` and `tests`. Update the guide and Rustdoc whenever a public behavior or constraint changes. See [Development and testing](docs/src/development.md).
