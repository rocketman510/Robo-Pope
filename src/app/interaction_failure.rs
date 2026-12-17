//! Centralized reporting for failed interaction callback executions.
//!
//! The reporter owns only interaction metadata and never retains the original
//! Serenity interaction or its token.
use std::sync::Arc;

use anyhow::Context as _;
use serde::{Deserialize, Serialize};
use serenity::{
    all::{ChannelId, ComponentInteractionDataKind, Interaction, ResolvedTarget},
    builder::{CreateAttachment, CreateMessage},
};

use crate::{
    app::{App, RenderCtx},
    page::{Container, File, Page},
};

pub const ERROR_CHANNEL_ENV: &str = "ROBO_POPE_ERROR_CHANNEL_ID";
pub const ERROR_PAGE_ID: &str = "framework-interaction-failure";
const ERROR_CHAIN_FILENAME: &str = "interaction-error-chain.txt";
const ERROR_ACCENT: u32 = 0xED4245;

/// Owned metadata captured before an interaction callback consumes its context.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InteractionFailureContext {
    pub interaction_kind: String,
    pub interaction_id: String,
    pub user_id: Option<String>,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub source_message_id: Option<String>,
    pub definition_id: Option<String>,
    pub execution_id: Option<String>,
    pub command_name: Option<String>,
    pub error_chain: String,
    pub failed_at: String,
}

impl InteractionFailureContext {
    /// Copies safe interaction metadata without retaining the interaction itself.
    pub fn capture(interaction: &Interaction) -> Self {
        let (interaction_kind, interaction_id, user_id, channel_id, source_message_id, command_name) =
            match interaction {
                Interaction::Command(command) => (
                    "Command".to_owned(),
                    command.id.to_string(),
                    Some(command.user.id.to_string()),
                    Some(command.channel_id.to_string()),
                    match command.data.target() {
                        Some(ResolvedTarget::Message(message)) => Some(message.id.to_string()),
                        _ => None,
                    },
                    Some(command.data.name.to_string()),
                ),
                Interaction::Autocomplete(command) => (
                    "Autocomplete".to_owned(),
                    command.id.to_string(),
                    Some(command.user.id.to_string()),
                    Some(command.channel_id.to_string()),
                    None,
                    Some(command.data.name.to_string()),
                ),
                Interaction::Component(component) => (
                    match &component.data.kind {
                        ComponentInteractionDataKind::Button => "Button",
                        _ => "Select menu",
                    }
                    .to_owned(),
                    component.id.to_string(),
                    Some(component.user.id.to_string()),
                    Some(component.channel_id.to_string()),
                    Some(component.message.id.to_string()),
                    None,
                ),
                Interaction::Modal(modal) => (
                    "Modal submission".to_owned(),
                    modal.id.to_string(),
                    Some(modal.user.id.to_string()),
                    Some(modal.channel_id.to_string()),
                    None,
                    None,
                ),
                _ => (
                    "Other interaction".to_owned(),
                    String::new(),
                    None,
                    None,
                    None,
                    None,
                ),
            };

        Self {
            interaction_kind,
            interaction_id,
            user_id,
            guild_id: interaction.guild_id().map(|id| id.to_string()),
            channel_id,
            source_message_id,
            definition_id: None,
            execution_id: None,
            command_name,
            error_chain: String::new(),
            failed_at: serenity::all::Timestamp::now().to_string(),
        }
    }

    /// Adds the resolved Page or Modal and execution identity to the snapshot.
    pub fn with_execution(
        mut self,
        definition_id: impl Into<String>,
        execution_id: impl Into<String>,
    ) -> Self {
        self.definition_id = Some(definition_id.into());
        self.execution_id = Some(execution_id.into());
        self
    }

    fn metadata_text(&self) -> String {
        fn display(value: &Option<String>) -> &str {
            value.as_deref().unwrap_or("Unavailable")
        }

        format!(
            "## Interaction execution failed\n\
             **Kind:** {}\n\
             **Interaction ID:** {}\n\
             **Command:** {}\n\
             **User ID:** {}\n\
             **Guild ID:** {}\n\
             **Channel ID:** {}\n\
             **Source message ID:** {}\n\
             **Definition ID:** {}\n\
             **Execution ID:** {}\n\
             **Failed at:** {}\n\n\
             The complete error chain is attached as {}.",
            self.interaction_kind,
            self.interaction_id,
            self.command_name.as_deref().unwrap_or("Not applicable"),
            display(&self.user_id),
            display(&self.guild_id),
            display(&self.channel_id),
            display(&self.source_message_id),
            display(&self.definition_id),
            display(&self.execution_id),
            self.failed_at,
            ERROR_CHAIN_FILENAME,
        )
    }
}

/// Parses a configured Discord channel ID and rejects zero or malformed values.
pub fn parse_error_channel_id(value: &str) -> anyhow::Result<ChannelId> {
    let value = value.trim();
    anyhow::ensure!(
        !value.is_empty(),
        "{ERROR_CHANNEL_ENV} must contain a Discord channel ID"
    );
    let id = value.parse::<u64>().with_context(|| {
        format!("{ERROR_CHANNEL_ENV} must be a numeric Discord channel ID")
    })?;
    anyhow::ensure!(id != 0, "{ERROR_CHANNEL_ENV} must be nonzero");
    Ok(ChannelId::new(id))
}

/// Reads and validates the required diagnostic channel configuration.
pub fn error_channel_id_from_env() -> anyhow::Result<ChannelId> {
    let value = std::env::var(ERROR_CHANNEL_ENV)
        .with_context(|| format!("Missing required {ERROR_CHANNEL_ENV} environment variable"))?;
    parse_error_channel_id(&value)
        .with_context(|| format!("Invalid {ERROR_CHANNEL_ENV} configuration"))
}

fn register_failure_page<D>(app: &App<D>) -> anyhow::Result<()>
where
    D: Clone + Send + Sync + 'static,
{
    let page = Page::<InteractionFailureContext, D>::new(ERROR_PAGE_ID).add_container(
        Container::new()
            .set_accent_color(ERROR_ACCENT)
            .add_text(
                |_: RenderCtx<D>, context: Arc<InteractionFailureContext>| async move {
                    Ok(context.metadata_text())
                },
            )
            .add_file(File::new(format!("attachment://{ERROR_CHAIN_FILENAME}"))),
    );
    page.register(app)?;
    Ok(())
}

impl<D> App<D>
where
    D: Clone + Send + Sync + 'static,
{
    /// Configures the developer channel and registers the diagnostic Page once.
    pub fn with_interaction_error_channel(
        mut self,
        channel_id: ChannelId,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            channel_id.get() != 0,
            "{ERROR_CHANNEL_ENV} must be nonzero"
        );

        if self.pages.contains(ERROR_PAGE_ID) {
            self.pages
                .query::<InteractionFailureContext>(ERROR_PAGE_ID)
                .context("The registered interaction failure Page has an unexpected data type")?;
        } else {
            register_failure_page(&self)?;
        }

        self.interaction_error_channel = Some(channel_id);
        Ok(self)
    }

    /// Reports a callback failure, then returns the original callback result.
    ///
    /// Reporting errors are logged independently and never replace the callback
    /// error or enter the interaction reporting boundary again.
    pub(crate) async fn handle_interaction_result(
        &self,
        mut context: InteractionFailureContext,
        result: anyhow::Result<()>,
    ) -> anyhow::Result<()> {
        let Err(callback_error) = result else {
            return Ok(());
        };

        if let Some(channel_id) = self.interaction_error_channel {
            context.error_chain = format!("{callback_error:#}");
            if let Err(reporting_error) = self
                .report_interaction_failure(channel_id, context)
                .await
            {
                eprintln!("Interaction failure reporting failed: {reporting_error:#}");
            }
        }

        Err(callback_error)
    }

    async fn report_interaction_failure(
        &self,
        channel_id: ChannelId,
        context: InteractionFailureContext,
    ) -> anyhow::Result<()> {
        let page = self
            .pages
            .query::<InteractionFailureContext>(ERROR_PAGE_ID)
            .context("Looking up the registered interaction failure Page")?;
        let rendered = page
            .render(self, context.clone())
            .await
            .context("Rendering the interaction failure Page")?;
        let rendered = rendered.add_attachment(
            ERROR_CHAIN_FILENAME,
            context.error_chain.into_bytes(),
        );
        let (components, attachments) = rendered.into_parts();
        let files: Vec<CreateAttachment<'static>> = attachments
            .into_iter()
            .map(|attachment| {
                CreateAttachment::bytes((*attachment.bytes).clone(), attachment.filename)
            })
            .collect();
        let message = CreateMessage::new()
            .components(components)
            .add_files(files)
            .flags(serenity::all::MessageFlags::IS_COMPONENTS_V2);

        channel_id
            .widen()
            .send_message(&self.http, message)
            .await
            .context("Delivering the interaction failure Page to the configured channel")?;
        Ok(())
    }
}
