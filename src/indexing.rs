//! Serenity Gateway integration for the demo's reusable message indexer.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use robo_pope::app::message_indexer::{
    MessageDatabase, MessageIndexer, MessageInteractionInput, message_to_input,
};
use serenity::all::{Context, Message, Reaction, Ready, Timestamp};

pub(crate) struct Indexing {
    database: MessageDatabase,
    indexing_started: Arc<AtomicBool>,
}

impl Indexing {
    pub(crate) fn new(database: MessageDatabase) -> Self {
        Self {
            database,
            indexing_started: Arc::new(AtomicBool::new(false)),
        }
    }

    pub(crate) async fn on_ready(&self, ctx: &Context, ready: &Ready) {
        if self
            .indexing_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let database = self.database.clone();
            let http = ctx.http.clone();
            let guild_ids: Vec<_> = ready.guilds.iter().map(|guild| guild.id).collect();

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

    pub(crate) async fn on_message_delete(&self, message_id: serenity::all::MessageId) {
        if let Err(error) = self
            .database
            .mark_deleted(message_id.to_string(), Timestamp::now().to_string())
            .await
        {
            eprintln!("Message indexer: could not mark deleted message {message_id}: {error:#}");
        }
    }

    pub(crate) async fn on_messages_delete_bulk(&self, message_ids: &[serenity::all::MessageId]) {
        for message_id in message_ids {
            if let Err(error) = self
                .database
                .mark_deleted(message_id.to_string(), Timestamp::now().to_string())
                .await
            {
                eprintln!(
                    "Message indexer: could not mark deleted message {message_id}: {error:#}"
                );
            }
        }
    }

    pub(crate) async fn store_new_message(&self, message: &Message) {
        let input = message_to_input(message, message.guild_id);
        if let Err(error) = self.database.ingest_batch(vec![input]).await {
            eprintln!(
                "Message indexer: failed to store live message {}: {error:#}",
                message.id
            );
        }
    }

    pub(crate) async fn store_message_update(
        &self,
        old_message: Option<&Message>,
        new_message: &Message,
    ) {
        let message_id = new_message.id.to_string();

        match self.database.contains_message(message_id.clone()).await {
            Ok(false) => {
                if let Some(old_message) = old_message {
                    let original = message_to_input(old_message, old_message.guild_id);
                    if let Err(error) = self.database.ingest_batch(vec![original]).await {
                        eprintln!(
                            "Message indexer: failed to store pre-edit message {message_id}: {error:#}"
                        );
                        return;
                    }
                } else {
                    // No cached old copy exists, so Discord has not given us
                    // enough information to reconstruct the original content.
                    // Preserve the current state rather than dropping the message.
                    let current = message_to_input(new_message, new_message.guild_id);
                    if let Err(error) = self.database.ingest_batch(vec![current]).await {
                        eprintln!(
                            "Message indexer: failed to store updated message {message_id}: {error:#}"
                        );
                    }
                    return;
                }
            }
            Ok(true) => {}
            Err(error) => {
                eprintln!(
                    "Message indexer: failed to check edited message {message_id}: {error:#}"
                );
                return;
            }
        }

        let timestamp = new_message
            .edited_timestamp
            .map(|timestamp| timestamp.to_string())
            .unwrap_or_else(|| Timestamp::now().to_string());

        if let Err(error) = self
            .database
            .append_revision(
                message_id.clone(),
                timestamp,
                new_message.content.to_string(),
            )
            .await
        {
            eprintln!(
                "Message indexer: failed to preserve edit for message {message_id}: {error:#}"
            );
        }
    }

    pub(crate) async fn store_reaction(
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
        match self.database.contains_message(message_id.clone()).await {
            Ok(true) => {}
            Ok(false) => {
                let fetched;
                let message = if let Some(message) = old_message {
                    message
                } else {
                    fetched = match reaction
                        .channel_id
                        .message(&ctx.http, reaction.message_id)
                        .await
                    {
                        Ok(message) => message,
                        Err(error) => {
                            eprintln!(
                                "Message indexer: could not fetch message {} for reaction: {error}",
                                reaction.message_id
                            );
                            return;
                        }
                    };
                    &fetched
                };

                let input = message_to_input(message, message.guild_id);
                if let Err(error) = self.database.ingest_batch(vec![input]).await {
                    eprintln!(
                        "Message indexer: could not store parent message {} for reaction: {error:#}",
                        reaction.message_id
                    );
                    return;
                }
            }
            Err(error) => {
                eprintln!(
                    "Message indexer: failed checking parent message {} for reaction: {error:#}",
                    reaction.message_id
                );
                return;
            }
        }

        let metadata = match self.database.metadata(message_id.clone()).await {
            Ok(Some(metadata)) => metadata,
            Ok(None) => {
                eprintln!(
                    "Message indexer: parent metadata disappeared for reaction to {}",
                    reaction.message_id
                );
                return;
            }
            Err(error) => {
                eprintln!(
                    "Message indexer: failed reading parent metadata for reaction {}: {error:#}",
                    reaction.message_id
                );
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
            self.database
                .record_interaction(MessageInteractionInput {
                    discord_message_id: message_id,
                    react_emoji_id: emoji,
                    message_timestamp: metadata.timestamp,
                    react_user_id: user_id.to_string(),
                    added_at: Some(Timestamp::now().to_string()),
                    is_super: reaction.burst,
                    is_like,
                })
                .await
                .map(|_| ())
        } else {
            self.database
                .remove_interaction(
                    message_id,
                    emoji,
                    user_id.to_string(),
                    reaction.burst,
                    Timestamp::now().to_string(),
                )
                .await
                .map(|_| ())
        };

        if let Err(error) = result {
            eprintln!(
                "Message indexer: failed to update reaction for message {}: {error:#}",
                reaction.message_id
            );
        }
    }
}
