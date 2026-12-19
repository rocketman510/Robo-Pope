//! # Robo-Pope
//!
//! Robo-Pope is a Rust library for defining, rendering, and routing Discord
//! Components V2 interfaces. It separates a reusable UI definition from the
//! data used to render one message and from the callbacks that handle later
//! interactions.
//!
//! ## Main concepts
//!
//! - [`app::App`] owns the host application's typed database value, Page and
//!   Modal registries, persistent routing Store, and interaction router.
//! - [`page::Page`] is a builder for a reusable Components V2 message.
//! - [`page::RegisteredPage`] is the immutable registered definition that can
//!   be rendered with serializable Page data.
//! - [`page::Modal`] and [`page::RegisteredModal`] define and render forms.
//! - [`app::RenderCtx`] is supplied to dynamic render-time values and Frames.
//! - [`app::Ctx`] is supplied to interactive execution callbacks.
//! - `app::command` defines Discord slash, user context-menu, and message context-menu commands.
//!   Commands are registered locally, synchronized by scope, and dispatched through typed callbacks.
//! - `app::command_audit` stores durable command invocation outcomes in a separate SQLite database.
//! - [`app::store::Store`] persists routing records. Callback closures remain
//!   in the running process and are not serialized into the Store.
//!
//! ## Basic workflow
//!
//! Create an App with a Serenity HTTP client, your application's database
//! aggregate, and a Store. Build a Page with one data type, register it, and
//! render it with a value of that type. Send the resulting
//! [`page::RenderedMessage`] using Serenity. Application commands can be
//! registered on the same App, synchronized with [`app::App::sync_commands`],
//! and dispatched through the same interaction router. Your Gateway event handler must
//! forward incoming interactions to [`app::App::dispatch_interaction`] or use
//! [`app::handler::AppHandler`].
//!
//! ## Example
//!
//! The following is a compile-checked example. It requires a valid Discord
//! token and channel ID to run.
//!
//! ~~~rust,no_run
//! use std::sync::Arc;
//!
//! use anyhow::Result;
//! use robo_pope::{
//!     app::{
//!         handler::AppHandler,
//!         store::{SqliteStore, Store},
//!         App, Ctx,
//!     },
//!     page::{Button, ButtonStyle},
//! };
//! use serde::{Deserialize, Serialize};
//! use serenity::{
//!     all::{CreateMessage, GatewayIntents, GenericChannelId, Http, MessageFlags, Token},
//!     Client,
//! };
//!
//! #[derive(Debug, Clone, Serialize, Deserialize)]
//! struct WelcomeData {
//!     username: String,
//! }
//!
//! #[tokio::main]
//! async fn main() -> Result<()> {
//!     let token = Token::from_env("DISCORD_TOKEN")?;
//!     let http = Arc::new(Http::new(token.clone()));
//!     std::fs::create_dir_all(".robo-pope")?;
//!     let store: Arc<dyn Store> =
//!         Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
//!     let app = App::new(http.clone(), (), store);
//!
//!     let page = app
//!         .page::<WelcomeData>("welcome")
//!         .add_text("# Welcome")
//!         .add_button(
//!             Button::new("say-hello")
//!                 .set_label("Say hello")
//!                 .set_style(ButtonStyle::Primary)
//!                 .set_emoji(None)
//!                 .set_disabled(false)
//!                 .set_execution(|ctx: Ctx<()>, data: WelcomeData| async move {
//!                     ctx.reply(format!("Hello, {}!", data.username)).await?;
//!                     Ok(())
//!                 }),
//!         )
//!         .register(&app)?;
//!
//!     let rendered = page
//!         .render(&app, WelcomeData { username: "Ada".into() })
//!         .await?;
//!     let message = CreateMessage::new()
//!         .components(rendered.into_components())
//!         .flags(MessageFlags::IS_COMPONENTS_V2);
//!     GenericChannelId::new(123456789012345678)
//!         .send_message(&http, message)
//!         .await?;
//!
//!     let mut client = Client::builder(token, GatewayIntents::GUILDS)
//!         .event_handler(Arc::new(AppHandler::new(app)))
//!         .await?;
//!     client.start().await?;
//!     Ok(())
//! }
//! ~~~
//!
//! ## Documentation
//!
//! The repository's mdBook guide covers installation, the Page lifecycle,
//! dynamic values, components, Frames, Modals, interaction contexts,
//! persistence, validation, and internals. The design contract is maintained
//! separately in `spec/Page API.md`.
//!
//! The two primary public modules are [`app`] and [`page`].
pub mod app;
pub mod database_manager;
pub mod page;

pub use app::command::{
    ChatInputCommand, CommandChoiceValue, CommandInput, CommandMessageTarget, CommandOption,
    CommandOptionKind, CommandRegistry, CommandScope, CommandScopeSyncResult, CommandSyncReport,
    CommandSyncTransport, CommandUserTarget, MessageCommand, RegisteredCommand,
    SerenityCommandSyncTransport, UserCommand,
};
pub use app::command_audit::{
    AuditInvocation, AuditOutcome, CommandAuditStore, CommandExecutionStatus, SqliteAuditStore,
};
pub use database_manager::{
    DatabaseManager, MigrateFrom, Previous, RevisionMetadata, RootVersion, SchemaVersion,
};

#[cfg(test)]
mod tests;
