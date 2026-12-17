// Application composition and Discord Gateway startup.

use std::sync::{Arc, atomic::AtomicU64};

use anyhow::Context as _;
use serenity::{
    Client,
    all::{Context, EventHandler, FullEvent, GatewayIntents, GuildId, Http, Token},
    async_trait,
};

use robo_pope::app::{
    App, SqliteAuditStore,
    message_indexer::MessageDatabase,
    store::{SqliteStore, Store},
};

mod commands;
mod indexing;

use commands::test::DemoDatabase;
use indexing::Indexing;

#[cfg(test)]
#[path = "tests/demo_command.rs"]
mod demo_command;

struct DemoHandler {
    app: App<DemoDatabase>,
    indexing: Indexing,
}

impl DemoHandler {
    fn new(app: App<DemoDatabase>) -> Self {
        let indexing = Indexing::new(app.db.messages.clone());
        Self { app, indexing }
    }
}

#[async_trait]
impl EventHandler for DemoHandler {
    async fn dispatch(&self, ctx: &Context, event: &FullEvent) {
        match event {
            FullEvent::Ready { data_about_bot, .. } => {
                println!("{} is connected.", data_about_bot.user.name);
                println!("Use /test in the configured demo guild to open the framework showcase.");
                self.indexing.on_ready(ctx, data_about_bot).await;
            }
            FullEvent::Message { new_message, .. } => {
                self.indexing.store_new_message(new_message).await;
            }
            FullEvent::MessageUpdate {
                old_if_available,
                event,
                ..
            } => {
                self.indexing
                    .store_message_update(old_if_available.as_ref(), &event.message)
                    .await;
            }
            FullEvent::MessageDelete {
                deleted_message_id, ..
            } => {
                self.indexing.on_message_delete(*deleted_message_id).await;
            }
            FullEvent::MessageDeleteBulk {
                multiple_deleted_messages_ids,
                ..
            } => {
                self.indexing
                    .on_messages_delete_bulk(multiple_deleted_messages_ids)
                    .await;
            }
            FullEvent::ReactionAdd {
                old_message_if_available,
                add_reaction,
                ..
            } => {
                self.indexing
                    .store_reaction(ctx, add_reaction, old_message_if_available.as_ref(), true)
                    .await;
            }
            FullEvent::ReactionRemove {
                old_message_if_available,
                removed_reaction,
                ..
            } => {
                self.indexing
                    .store_reaction(
                        ctx,
                        removed_reaction,
                        old_message_if_available.as_ref(),
                        false,
                    )
                    .await;
            }
            FullEvent::InteractionCreate { interaction, .. } => {
                if let Err(error) = self.app.dispatch_interaction(interaction.clone()).await {
                    eprintln!("Failed to dispatch demo interaction: {error:#}");
                }
            }
            _ => {}
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenv::dotenv().ok();

    let token = Token::from_env("DISCORD_TOKEN")
        .context("Could not load a valid DISCORD_TOKEN from .env")?;
    let error_channel_id =
        robo_pope::app::interaction_failure::error_channel_id_from_env()?;

    let http = Arc::new(Http::new(token.clone()));

    // The demo's host database remains a concrete App<D> type. The routing
    // Store is separate and persists the four-field interaction records.
    std::fs::create_dir_all(".robo-pope")
        .context("Failed to create the framework data directory")?;
    let database = DemoDatabase {
        button_clicks: Arc::new(AtomicU64::new(0)),
        selections: Arc::new(AtomicU64::new(0)),
        modal_submissions: Arc::new(AtomicU64::new(0)),
        messages: MessageDatabase::open(".robo-pope/messages.sqlite")
            .context("Failed to open the message index database")?,
    };
    let store: Arc<dyn Store> = Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
    let audit_store = Arc::new(SqliteAuditStore::open(".robo-pope/command-audit.sqlite").await?);
    let app = App::new(http, database, store)
        .with_audit_store(audit_store)
        .with_interaction_error_channel(error_channel_id)?;

    let guild_id = std::env::var("DISCORD_GUILD_ID")
        .context("Could not load DISCORD_GUILD_ID; set it to your dedicated demo guild ID")?
        .parse::<u64>()
        .context("DISCORD_GUILD_ID must be a numeric Discord guild ID")?;
    anyhow::ensure!(guild_id != 0, "DISCORD_GUILD_ID must be nonzero");
    let guild_id = GuildId::new(guild_id);

    commands::initialize(&app, guild_id)?;

    // Guild command synchronization is a bulk overwrite. Use a dedicated test
    // guild whose complete application-command collection belongs to this demo.
    let sync_report = app.sync_commands().await?;
    let sync_errors = sync_report
        .scopes
        .iter()
        .filter_map(|scope| scope.error.as_ref())
        .cloned()
        .collect::<Vec<_>>();
    anyhow::ensure!(
        sync_errors.is_empty(),
        "Failed to synchronize demo application commands: {}",
        sync_errors.join("; ")
    );
    println!("Synchronized /test in guild {guild_id}.");

    let intents = GatewayIntents::GUILDS
        | GatewayIntents::GUILD_MESSAGES
        | GatewayIntents::GUILD_MESSAGE_REACTIONS
        | GatewayIntents::MESSAGE_CONTENT;

    let mut client = Client::builder(token, intents)
        .event_handler(Arc::new(DemoHandler::new(app)))
        .await
        .context("Failed to create the Serenity client")?;

    println!("Connecting Robo-Pope to Discord...");
    println!("The Message Content privileged intent is required by the message indexer.");
    client
        .start()
        .await
        .context("Discord Gateway connection failed")?;

    Ok(())
}
