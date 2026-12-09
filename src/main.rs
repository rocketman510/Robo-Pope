// Runnable framework showcase and Discord Gateway startup.

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serenity::{
    all::{
        Context, EventHandler, FullEvent, GatewayIntents, GuildId, Http, Interaction,
        Message, Reaction, Timestamp, Token,
    },
    async_trait,
    Client,
};

use robo_pope::{
    app::{
        message_indexer::{message_to_input, MessageDatabase, MessageIndexer, MessageInteractionInput},
        store::{SqliteStore, Store},
        App, CommandScope, Ctx, RenderCtx, SqliteAuditStore,
    },
    page::{
        Button, ButtonStyle, Container, Element, LinkButton, MediaGallery, Modal,
        Page, Section, SelectOption, Separator, StringSelect, TextInputStyle,
        Thumbnail,
    },
};

#[derive(Clone)]
struct DemoDatabase {
    button_clicks: Arc<AtomicU64>,
    selections: Arc<AtomicU64>,
    modal_submissions: Arc<AtomicU64>,
    messages: MessageDatabase,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DemoData {
    username: String,
    visits: u64,
}

#[derive(Debug, Deserialize)]
struct DemoForm {
    message: String,
}

fn register_demo_page(app: &App<DemoDatabase>) -> anyhow::Result<()> {
    let page = Page::<DemoData, DemoDatabase>::new("framework-demo")
        .add_text("# Robo-Pope framework showcase")
        .add_text(|ctx: RenderCtx<DemoDatabase>, data: Arc<DemoData>| async move {
            let clicks = ctx.app.db.button_clicks.load(Ordering::Relaxed);
            let selections = ctx.app.db.selections.load(Ordering::Relaxed);
            let submissions = ctx.app.db.modal_submissions.load(Ordering::Relaxed);

            Ok(format!(
                "Welcome, {}. Visits: {}.\n\nButton clicks: {} · Selections: {} · Form submissions: {}",
                data.username, data.visits, clicks, selections, submissions
            ))
        })
        .add_section(
            Section::new()
                .set_text(
                    "Section component",
                    "Three independently configurable text slots.",
                    None,
                )
                .set_accessory(
                    Thumbnail::new("https://cdn.discordapp.com/embed/avatars/0.png")
                        .set_description("Discord default avatar"),
                ),
        )
        .add_container(
            Container::new()
                .set_accent_color(0x5865F2)
                .add_text("## Container component")
                .add_separator(Separator::new())
                .add_text("Container children retain their declared order."),
        )
        .add_button_row((
            Button::new(
                "Refresh stats",
                "demo-refresh",
                ButtonStyle::Primary,
                None,
                false,
                |ctx: Ctx<DemoDatabase>, data: DemoData| async move {
                    ctx.app.db.button_clicks.fetch_add(1, Ordering::Relaxed);

                    let updated = ctx
                        .app
                        .pages
                        .query::<DemoData>("framework-demo")?
                        .render(&ctx.app, data)
                        .await?;

                    ctx.edit_message(updated).await?;
                    Ok(())
                },
            ),
            Button::new(
                "Open demo form",
                "demo-open-form",
                ButtonStyle::Secondary,
                None,
                false,
                |ctx, data: DemoData| async move {
                    let modal = ctx
                        .app
                        .modals
                        .query::<DemoData>("framework-demo-modal")?
                        .render(&ctx.app, data)
                        .await?;

                    ctx.open_modal(modal).await?;
                    Ok(())
                },
            ),
            None,
            None,
            None,
        ))
        .add_link_button(LinkButton::new(
            "Robo-Pope repository",
            "https://github.com/rocketman510/Robo-Pope",
            None,
            false,
        ))
        .add_selection_menu(StringSelect::new(
            "Choose an option",
            "demo-select",
            [
                SelectOption::new("First option", "first"),
                SelectOption::new("Second option", "second"),
                SelectOption::new("Third option", "third"),
            ],
            |ctx: Ctx<DemoDatabase>, _data: DemoData, selected: Vec<String>| async move {
                ctx.app.db.selections.fetch_add(1, Ordering::Relaxed);
                ctx.reply(format!("Selected: {}", selected.join(", ")))
                    .await?;
                Ok(())
            },
        ))
        .add_gallery(
            MediaGallery::new()
                .add_media("https://cdn.discordapp.com/embed/avatars/0.png")
                .add_media("https://cdn.discordapp.com/embed/avatars/1.png"),
        )
        .add_frame(|ctx: RenderCtx<DemoDatabase>, _data: Arc<DemoData>| async move {
            let clicks = ctx.app.db.button_clicks.load(Ordering::Relaxed);
            let selections = ctx.app.db.selections.load(Ordering::Relaxed);
            let submissions = ctx.app.db.modal_submissions.load(Ordering::Relaxed);

            Ok(vec![Element::text(format!(
                "**Live application state**\nButton clicks: {clicks}\nSelection events: {selections}\nModal submissions: {submissions}"
            ))])
        });

    page.register(app)?;
    println!("Registered demo Page: framework-demo");

    Ok(())
}

fn register_demo_modal(app: &App<DemoDatabase>) -> anyhow::Result<()> {
    let modal = Modal::<DemoData, DemoDatabase>::new("framework-demo-modal")
        .set_title("Framework Demo Form")
        .add_text_input("message", "Your message", TextInputStyle::Short)
        .on_submit_typed(|ctx: Ctx<DemoDatabase>, _data: DemoData, form: DemoForm| async move {
            ctx.app
                .db
                .modal_submissions
                .fetch_add(1, Ordering::Relaxed);

            ctx.reply(format!("Modal submitted: {}", form.message))
                .await?;
            Ok(())
        });

    modal.register(app)?;
    println!("Registered demo Modal: framework-demo-modal");

    Ok(())
}

fn register_demo_command(app: &App<DemoDatabase>, guild_id: GuildId) -> anyhow::Result<()> {
    app.chat_input_command("test")
        .description("Displays the Robo-Pope framework showcase.")
        .scope(CommandScope::Guild(guild_id))
        .on_execute(|ctx: Ctx<DemoDatabase>| async move {
            let username = match ctx.interaction.as_ref() {
                Interaction::Command(command) => command.user.name.to_string(),
                _ => anyhow::bail!("The framework showcase requires a chat-input command"),
            };

            // Acknowledge promptly, then replace the deferred response with the Page.
            ctx.defer().await?;

            let page = ctx.app.pages.query::<DemoData>("framework-demo")?;
            let rendered = page
                .render(
                    &ctx.app,
                    DemoData {
                        username,
                        visits: 1,
                    },
                )
                .await?;

            ctx.edit_original_response(rendered).await?;
            Ok(())
        })
        .register(app)?;

    println!("Registered demo slash command /test for guild {guild_id}.");
    Ok(())
}

struct DemoHandler {
    app: App<DemoDatabase>,
    indexing_started: Arc<AtomicBool>,
}

impl DemoHandler {
    fn new(app: App<DemoDatabase>) -> Self {
        Self {
            app,
            indexing_started: Arc::new(AtomicBool::new(false)),
        }
    }

    async fn store_new_message(&self, message: &Message) {
        let input = message_to_input(message, message.guild_id);
        if let Err(error) = self.app.db.messages.ingest_batch(vec![input]).await {
            eprintln!("Message indexer: failed to store live message {}: {error:#}", message.id);
        }
    }

    async fn store_message_update(
        &self,
        old_message: Option<&Message>,
        new_message: &Message,
    ) {
        let message_id = new_message.id.to_string();

        match self.app.db.messages.contains_message(message_id.clone()).await {
            Ok(false) => {
                if let Some(old_message) = old_message {
                    let original = message_to_input(old_message, old_message.guild_id);
                    if let Err(error) = self.app.db.messages.ingest_batch(vec![original]).await {
                        eprintln!("Message indexer: failed to store pre-edit message {message_id}: {error:#}");
                        return;
                    }
                } else {
                    // No cached old copy exists, so Discord has not given us
                    // enough information to reconstruct the original content.
                    // Preserve the current state rather than dropping the message.
                    let current = message_to_input(new_message, new_message.guild_id);
                    if let Err(error) = self.app.db.messages.ingest_batch(vec![current]).await {
                        eprintln!("Message indexer: failed to store updated message {message_id}: {error:#}");
                    }
                    return;
                }
            }
            Ok(true) => {}
            Err(error) => {
                eprintln!("Message indexer: failed to check edited message {message_id}: {error:#}");
                return;
            }
        }

        let timestamp = new_message.edited_timestamp
            .map(|timestamp| timestamp.to_string())
            .unwrap_or_else(|| Timestamp::now().to_string());

        if let Err(error) = self.app.db.messages
            .append_revision(message_id.clone(), timestamp, new_message.content.to_string())
            .await
        {
            eprintln!("Message indexer: failed to preserve edit for message {message_id}: {error:#}");
        }
    }

    async fn store_reaction(
        &self,
        ctx: &Context,
        reaction: &Reaction,
        old_message: Option<&Message>,
        is_add: bool,
    ) {
        let Some(user_id) = reaction.user_id else {
            return;
        };

        // Interactions reference message metadata. Hydrate the parent when a
        // reaction arrives before the message has been indexed.
        let message_id = reaction.message_id.to_string();
        match self.app.db.messages.contains_message(message_id.clone()).await {
            Ok(true) => {}
            Ok(false) => {
                let fetched;
                let message = if let Some(message) = old_message {
                    message
                } else {
                    fetched = match reaction.channel_id.message(&ctx.http, reaction.message_id).await {
                        Ok(message) => message,
                        Err(error) => {
                            eprintln!("Message indexer: could not fetch message {} for reaction: {error}", reaction.message_id);
                            return;
                        }
                    };
                    &fetched
                };

                let input = message_to_input(message, message.guild_id);
                if let Err(error) = self.app.db.messages.ingest_batch(vec![input]).await {
                    eprintln!("Message indexer: could not store parent message {} for reaction: {error:#}", reaction.message_id);
                    return;
                }
            }
            Err(error) => {
                eprintln!("Message indexer: failed checking parent message {} for reaction: {error:#}", reaction.message_id);
                return;
            }
        }

        let metadata = match self.app.db.messages.metadata(message_id.clone()).await {
            Ok(Some(metadata)) => metadata,
            Ok(None) => {
                eprintln!("Message indexer: parent metadata disappeared for reaction to {}", reaction.message_id);
                return;
            }
            Err(error) => {
                eprintln!("Message indexer: failed reading parent metadata for reaction {}: {error:#}", reaction.message_id);
                return;
            }
        };

        // Store the canonical emoji string, not Serenity's percent-encoded REST form.
        let emoji = reaction.emoji.to_string();
        let is_like = reaction.emoji.unicode_eq("👍")
            || reaction.emoji.unicode_eq("👍🏻")
            || reaction.emoji.unicode_eq("👍🏼")
            || reaction.emoji.unicode_eq("👍🏽")
            || reaction.emoji.unicode_eq("👍🏾")
            || reaction.emoji.unicode_eq("👍🏿");

        let result = if is_add {
            self.app.db.messages.record_interaction(MessageInteractionInput {
                discord_message_id: message_id,
                react_emoji_id: emoji,
                message_timestamp: metadata.timestamp,
                react_user_id: user_id.to_string(),
                added_at: Some(Timestamp::now().to_string()),
                is_super: reaction.burst,
                is_like,
            }).await.map(|_| ())
        } else {
            self.app.db.messages.remove_interaction(
                message_id,
                emoji,
                user_id.to_string(),
                reaction.burst,
                Timestamp::now().to_string(),
            ).await.map(|_| ())
        };

        if let Err(error) = result {
            eprintln!("Message indexer: failed to update reaction for message {}: {error:#}", reaction.message_id);
        }
    }
}

#[async_trait]
impl EventHandler for DemoHandler {
    async fn dispatch(&self, ctx: &Context, event: &FullEvent) {
        match event {
            FullEvent::Ready { data_about_bot, .. } => {
                println!("{} is connected.", data_about_bot.user.name);
                println!("Use /test in the configured demo guild to open the framework showcase.");

                if self.indexing_started.compare_exchange(
                    false, true, Ordering::AcqRel, Ordering::Acquire,
                ).is_ok() {
                    let database = self.app.db.messages.clone();
                    let http = ctx.http.clone();
                    let guild_ids: Vec<_> = data_about_bot.guilds.iter()
                        .map(|guild| guild.id)
                        .collect();

                    tokio::spawn(async move {
                        println!("Message indexer: starting historical indexing.");
                        let report = MessageIndexer::new(database)
                            .index_guilds(http.as_ref(), &guild_ids)
                            .await;
                        println!(
                            "Message indexer: finished. {} channels scanned, {} messages inserted, {} channel errors, {} guild errors.",
                            report.channels_scanned,
                            report.messages_inserted,
                            report.channel_errors,
                            report.guild_errors,
                        );
                    });
                }
            }

            FullEvent::Message { new_message, .. } => {
                // The message indexer continues to consume Gateway messages.
                // The framework showcase is served exclusively by /test.
                self.store_new_message(new_message).await;
            }

            FullEvent::MessageUpdate { old_if_available, event, .. } => {
                self.store_message_update(old_if_available.as_ref(), &event.message).await;
            }

            FullEvent::MessageDelete { deleted_message_id, .. } => {
                let timestamp = Timestamp::now().to_string();
                if let Err(error) = self.app.db.messages
                    .mark_deleted(deleted_message_id.to_string(), timestamp)
                    .await
                {
                    // Deletions of messages not yet discovered by the indexer
                    // are expected and do not stop indexing.
                    eprintln!("Message indexer: could not mark deleted message {deleted_message_id}: {error:#}");
                }
            }

            FullEvent::MessageDeleteBulk { multiple_deleted_messages_ids, .. } => {
                for message_id in multiple_deleted_messages_ids {
                    if let Err(error) = self.app.db.messages
                        .mark_deleted(message_id.to_string(), Timestamp::now().to_string())
                        .await
                    {
                        eprintln!("Message indexer: could not mark deleted message {message_id}: {error:#}");
                    }
                }
            }

            FullEvent::ReactionAdd { old_message_if_available, add_reaction, .. } => {
                self.store_reaction(ctx, add_reaction, old_message_if_available.as_ref(), true).await;
            }

            FullEvent::ReactionRemove { old_message_if_available, removed_reaction, .. } => {
                self.store_reaction(ctx, removed_reaction, old_message_if_available.as_ref(), false).await;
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
    let store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
    let audit_store = Arc::new(SqliteAuditStore::open(".robo-pope/command-audit.sqlite").await?);
    let app = App::new(http, database, store).with_audit_store(audit_store);

    let guild_id = std::env::var("DISCORD_GUILD_ID")
        .context("Could not load DISCORD_GUILD_ID; set it to your dedicated demo guild ID")?
        .parse::<u64>()
        .context("DISCORD_GUILD_ID must be a numeric Discord guild ID")?;
    anyhow::ensure!(guild_id != 0, "DISCORD_GUILD_ID must be nonzero");
    let guild_id = GuildId::new(guild_id);

    register_demo_page(&app)?;
    register_demo_modal(&app)?;
    register_demo_command(&app, guild_id)?;

    // Guild command synchronization is a bulk overwrite. Use a dedicated test
    // guild whose complete application-command collection belongs to this demo.
    let sync_report = app.sync_commands().await?;
    let sync_errors = sync_report.scopes.iter()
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

#[cfg(test)]
mod tests {
    use super::*;
    use robo_pope::app::store::MemoryStore;
    use serenity::{all::CommandType, http::HttpBuilder};

    #[test]
    fn demo_registers_test_as_a_guild_scoped_slash_command() {
        let guild_id = GuildId::new(123456789012345678);
        let database = DemoDatabase {
            button_clicks: Arc::new(AtomicU64::new(0)),
            selections: Arc::new(AtomicU64::new(0)),
            modal_submissions: Arc::new(AtomicU64::new(0)),
            messages: MessageDatabase::open(":memory:").unwrap(),
        };
        let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
        let app = App::new(
            Arc::new(HttpBuilder::without_token().build()),
            database,
            store,
        );

        register_demo_command(&app, guild_id).unwrap();

        let commands = app.commands.snapshot().unwrap();
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].kind(), CommandType::ChatInput);
        assert_eq!(commands[0].name(), "test");
        assert_eq!(commands[0].scope(), CommandScope::Guild(guild_id));
        assert_eq!(
            commands[0].description(),
            Some("Displays the Robo-Pope framework showcase.")
        );
    }
}
