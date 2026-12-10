//! Opt-in live Discord integration test for message history indexing.
//!
//! Configure `DISCORD_TOKEN` and `ROBO_POPE_TEST_GUILD_ID` in the repository
//! root `.env` file. The bot needs Manage Channels, View Channel, Send Messages,
//! Read Message History, and Add Reactions in the selected guild.
//!
//! Run explicitly with:
//! `cargo test --test live_message_indexer -- --ignored --nocapture`
//!
//! This test creates one temporary text channel, sends 101 messages, reacts to
//! messages on both sides of the 100-message pagination boundary, indexes the
//! channel twice, verifies the stored records, and deletes the channel.

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, ensure};
use robo_pope::app::message_indexer::{MessageDatabase, MessageIndexer, MessageInteractionInput};
use serenity::all::{ChannelType, CreateChannel, CreateMessage, GuildId, Http, Timestamp, Token};

const GUILD_ID_ENV: &str = "ROBO_POPE_TEST_GUILD_ID";
const MESSAGE_COUNT: usize = 101;
const FIXTURE_PREFIX: &str = "robo-pope-live-indexer-fixture";

#[tokio::test]
#[ignore = "requires a Discord bot token and a test guild; creates and deletes a channel"]
async fn live_message_indexer_paginates_recalls_messages_and_indexes_reactions()
-> anyhow::Result<()> {
    dotenv::dotenv().ok();

    let token = Token::from_env("DISCORD_TOKEN")
        .context("Set DISCORD_TOKEN in the repository root .env file")?;
    let guild_id = GuildId::new(
        std::env::var(GUILD_ID_ENV)
            .with_context(|| format!("Set {GUILD_ID_ENV} in the repository root .env file"))?
            .parse::<u64>()
            .with_context(|| format!("{GUILD_ID_ENV} must be a numeric Discord guild ID"))?,
    );

    let http = Http::new(token);
    let bot_user = http
        .get_current_user()
        .await
        .context("Could not authenticate the bot token")?;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("System clock is before the Unix epoch")?
        .as_nanos();
    let channel_name = format!("robo-pope-indexer-{}-{unique:x}", std::process::id());

    let channel = guild_id
        .create_channel(
            &http,
            CreateChannel::new(channel_name.clone()).kind(ChannelType::Text),
        )
        .await
        .context("Could not create the temporary test channel; the bot needs Manage Channels")?;

    println!(
        "Created temporary channel {} ({}) in guild {}",
        channel.base.name, channel.id, guild_id
    );

    // Keep every assertion inside this Result-returning block. The channel
    // deletion below therefore still runs when an assertion or API call fails.
    let test_result: anyhow::Result<()> = async {
        let mut sent_messages: Vec<(serenity::all::Message, String)> =
            Vec::with_capacity(MESSAGE_COUNT);

        for index in 0..MESSAGE_COUNT {
            let content = format!("{FIXTURE_PREFIX}:{unique}:{index:03}");
            let mut builder = CreateMessage::new().content(content.clone());
            if index == MESSAGE_COUNT - 1 {
                builder = builder.reference_message(&sent_messages[0].0);
            }
            let message = channel
                .send_message(&http, builder)
                .await
                .with_context(|| format!("Could not send fixture message {index}"))?;
            sent_messages.push((message, content));
        }

        ensure!(
            sent_messages.len() > 100,
            "The fixture must contain more than one Discord history page"
        );

        // React to the oldest and newest fixture messages. The oldest lives
        // on the second history page, so this also checks reaction retrieval
        // after message pagination has crossed the 100-message boundary.
        let thumbs_up = '👍';
        sent_messages[0].0
            .react(&http, thumbs_up.clone())
            .await
            .context("Could not add a reaction to the oldest fixture message")?;
        sent_messages[MESSAGE_COUNT - 1].0
            .react(&http, thumbs_up)
            .await
            .context("Could not add a reaction to the newest fixture message")?;

        let database = MessageDatabase::in_memory()
            .context("Could not create the temporary message database")?;
        let indexer = MessageIndexer::new(database.clone());

        let inserted = indexer
            .index_channel(&http, channel.id.widen(), guild_id)
            .await
            .context("The message indexer failed while scanning the temporary channel")?;

        ensure!(
            inserted == MESSAGE_COUNT as u64,
            "Expected to insert {MESSAGE_COUNT} messages across two history pages, but inserted {inserted}"
        );

        let guild_id_text = guild_id.to_string();
        let bot_id_text = bot_user.id.to_string();

        for (index, (sent, expected_content)) in sent_messages.iter().enumerate() {
            let message_id = sent.id.to_string();

            ensure!(
                database.contains_message(message_id.clone()).await
                    .with_context(|| format!("Could not check message {message_id}"))?,
                "Message {index} ({message_id}) was not detected by the scanner"
            );

            let metadata = database
                .metadata(message_id.clone())
                .await
                .with_context(|| format!("Could not retrieve metadata for message {message_id}"))?
                .with_context(|| format!("Metadata for message {message_id} was not stored"))?;

            ensure!(
                metadata.guild_id.as_deref() == Some(guild_id_text.as_str()),
                "Message {index} has the wrong guild ID"
            );
            ensure!(
                metadata.channel_id == channel.id.to_string(),
                "Message {index} has the wrong channel ID"
            );
            ensure!(
                metadata.author_id == bot_id_text,
                "Message {index} has the wrong author ID"
            );
            let expected_reply_to = if index == MESSAGE_COUNT - 1 {
                Some(sent_messages[0].0.id.to_string())
            } else {
                None
            };
            ensure!(
                metadata.reply_to_id == expected_reply_to,
                "Message {index} has an incorrect reply reference"
            );
            ensure!(
                metadata.author_username_at_time_of_send == bot_user.name.to_string(),
                "Message {index} has the wrong author username"
            );
            ensure!(metadata.bot, "Message {index} was not marked as a bot message");
            ensure!(!metadata.timestamp.is_empty(), "Message {index} has no timestamp");

            let revision = database
                .latest_revision(message_id.clone())
                .await
                .with_context(|| format!("Could not retrieve content for message {message_id}"))?
                .with_context(|| format!("No content revision was stored for message {message_id}"))?;

            ensure!(
                revision.content == *expected_content,
                "Message {index} content was not recalled exactly"
            );
            ensure!(revision.original, "Message {index} initial content was not marked original");
        }

        for index in [0, MESSAGE_COUNT - 1] {
            let message_id = sent_messages[index].0.id.to_string();
            let interactions = database
                .interactions(message_id.clone())
                .await
                .with_context(|| format!("Could not retrieve reactions for message {message_id}"))?;

            ensure!(
                interactions.len() == 1,
                "Expected one indexed reaction for fixture message {index}, found {}",
                interactions.len()
            );

            let interaction = &interactions[0];
            ensure!(
                interaction.react_user_id == bot_id_text,
                "The indexed reaction for message {index} has the wrong user ID"
            );
            ensure!(
                interaction.react_emoji_id == "👍",
                "The indexed reaction for message {index} has the wrong emoji: {:?}", interaction.react_emoji_id
            );
            ensure!(
                !interaction.is_super && interaction.is_like,
                "The indexed thumbs-up reaction for message {index} has incorrect flags"
            );
            ensure!(
                interaction.message_timestamp == sent_messages[index].0.timestamp.to_string(),
                "The reaction record did not preserve the parent message timestamp"
            );
            ensure!(
                interaction.added_at.is_none(),
                "A REST reaction snapshot must not invent an individual reaction-add timestamp"
            );
            ensure!(
                !interaction.removed && interaction.removed_at.is_none(),
                "A newly observed historical reaction must start active"
            );
        }

        // A second scan must recognize the already-indexed history, insert
        // nothing, and avoid duplicating either message revisions or reactions.
        let inserted_again = indexer
            .index_channel(&http, channel.id.widen(), guild_id)
            .await
            .context("The second indexing pass failed")?;

        ensure!(
            inserted_again == 0,
            "A second scan should not insert duplicate messages; inserted {inserted_again}"
        );

        for (index, (sent, _)) in sent_messages.iter().enumerate() {
            let message_id = sent.id.to_string();
            ensure!(
                database.revision_count(message_id.clone()).await? == 1,
                "The second scan duplicated the initial content revision for message {index}"
            );
        }

        for index in [0, MESSAGE_COUNT - 1] {
            let message_id = sent_messages[index].0.id.to_string();
            ensure!(
                database.interaction_count(message_id).await? == 1,
                "The second scan duplicated the reaction for fixture message {index}"
            );
        }


        // This integration test uses Discord's HTTP API for history retrieval.
        // It does not start a Gateway client, so exercise the same persistence
        // boundary with explicit event timestamps to verify removal and re-add
        // history independently of Gateway transport.
        let target_message = &sent_messages[0].0;
        let target_message_id = target_message.id.to_string();
        let before_removal = database
            .interactions(target_message_id.clone())
            .await?
            .into_iter()
            .next()
            .context("The oldest fixture reaction was not indexed")?;
        let removed_at = Timestamp::now().to_string();

        ensure!(
            database.remove_interaction(
                target_message_id.clone(),
                "👍".into(),
                bot_id_text.clone(),
                false,
                removed_at.clone(),
            ).await? == 1,
            "The active reaction should have been marked removed"
        );

        let after_removal = database.interactions(target_message_id.clone()).await?;
        ensure!(after_removal.len() == 1, "Removal must retain the original reaction record");
        ensure!(
            after_removal[0].hash == before_removal.hash,
            "Removal must update the original reaction record rather than replace it"
        );
        ensure!(after_removal[0].removed, "The original reaction record was not marked removed");
        ensure!(
            after_removal[0].removed_at.as_deref() == Some(removed_at.as_str()),
            "The reaction removal timestamp was not preserved"
        );

        let added_at = Timestamp::now().to_string();
        let second_hash = database.record_interaction(MessageInteractionInput {
            discord_message_id: target_message_id.clone(),
            react_emoji_id: "👍".into(),
            message_timestamp: target_message.timestamp.to_string(),
            react_user_id: bot_id_text.clone(),
            added_at: Some(added_at.clone()),
            is_super: false,
            is_like: true,
        }).await?;

        ensure!(
            second_hash != before_removal.hash,
            "A re-addition must receive a new reaction record ID"
        );
        let complete_history = database.interactions(target_message_id.clone()).await?;
        ensure!(complete_history.len() == 2, "A removal and later re-addition must retain two records");
        ensure!(complete_history[0].removed, "The first reaction record should remain removed");
        ensure!(!complete_history[1].removed, "The re-added reaction should be active");
        ensure!(
            complete_history[1].added_at.as_deref() == Some(added_at.as_str()),
            "The new reaction's addition timestamp was not stored"
        );

        println!(
            "Verified {MESSAGE_COUNT} messages, two history pages, exact content/metadata recall, and reactions."
        );
        Ok(())
    }
    .await;

    let cleanup_result = channel
        .delete(
            &http,
            Some("Robo-Pope live indexer integration test cleanup"),
        )
        .await
        .map(|_| ())
        .context("Failed to delete the temporary integration-test channel");

    match (test_result, cleanup_result) {
        (Ok(()), Ok(())) => {
            println!("Deleted temporary channel {}", channel.id);
            Ok(())
        }
        (Err(test_error), Ok(())) => Err(test_error),
        (Ok(()), Err(cleanup_error)) => Err(cleanup_error),
        (Err(test_error), Err(cleanup_error)) => Err(anyhow::anyhow!(
            "{test_error:#}; additionally, channel cleanup failed: {cleanup_error:#}"
        )),
    }
}
