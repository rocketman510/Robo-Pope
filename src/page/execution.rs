//! Explicit callbacks for interactive components. Dynamic values are not executions.
use serde::de::DeserializeOwned;
use std::future::Future;
use std::sync::Arc;

use crate::app::executions::{ErasedCallback, ExecutionKey, InteractionPayload};
use crate::app::{App, BoxFuture, Ctx};
use crate::page::ModalSubmission;

/// Callback bound to an execution ID within a Page or Modal definition.
///
/// The input type I is empty for Buttons and carries selection or Modal data
/// for controls that submit an interaction payload.
pub struct Execution<T, I = (), D = Arc<()>> {
    /// Stable ID within the containing Page or Modal definition.
    pub id: String,
    pub(crate) callback:
        Arc<dyn Fn(Ctx<D>, T, I) -> BoxFuture<'static, anyhow::Result<()>> + Send + Sync>,
}

/// Converts the erased router payload back into the callback's declared input.
pub(crate) trait FromInteractionPayload: Sized + Send + 'static {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self>;
}
impl FromInteractionPayload for () {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::None => Ok(()),
            _ => anyhow::bail!("Unexpected selection payload for Button execution"),
        }
    }
}
impl FromInteractionPayload for Vec<String> {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Selection(Selection::Strings(v)) => Ok(v),
            _ => anyhow::bail!("Expected String Select payload"),
        }
    }
}
impl FromInteractionPayload for Vec<SelectedUser> {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Selection(Selection::Users(v)) => Ok(v),
            _ => anyhow::bail!("Expected User Select payload"),
        }
    }
}
impl FromInteractionPayload for Vec<SelectedRole> {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Selection(Selection::Roles(v)) => Ok(v),
            _ => anyhow::bail!("Expected Role Select payload"),
        }
    }
}
impl FromInteractionPayload for Vec<SelectedMentionable> {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Selection(Selection::Mentionables(v)) => Ok(v),
            _ => anyhow::bail!("Expected Mentionable Select payload"),
        }
    }
}
impl FromInteractionPayload for Vec<SelectedChannel> {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Selection(Selection::Channels(v)) => Ok(v),
            _ => anyhow::bail!("Expected Channel Select payload"),
        }
    }
}
impl FromInteractionPayload for ModalSubmission {
    fn from_payload(payload: InteractionPayload) -> anyhow::Result<Self> {
        match payload {
            InteractionPayload::Modal(v) => Ok(v),
            _ => anyhow::bail!("Expected Modal submission payload"),
        }
    }
}
impl<T, D> Execution<T, (), D> {
    /// Creates an execution with no additional interaction payload.
    pub fn new<F, Fut>(id: impl Into<String>, callback: F) -> Self
    where
        F: Fn(Ctx<D>, T) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        T: Send + 'static,
    {
        Self {
            id: id.into(),
            callback: Arc::new(move |ctx, data, _input| Box::pin(callback(ctx, data))),
        }
    }
}
impl<T, I, D> Execution<T, I, D> {
    /// Creates an execution whose callback also receives a typed interaction payload.
    pub fn with_input<F, Fut>(id: impl Into<String>, callback: F) -> Self
    where
        F: Fn(Ctx<D>, T, I) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
        T: Send + 'static,
        I: Send + 'static,
    {
        Self {
            id: id.into(),
            callback: Arc::new(move |ctx, data, input| Box::pin(callback(ctx, data, input))),
        }
    }

    fn erased_callback(&self) -> ErasedCallback<D>
    where
        T: DeserializeOwned + Send + 'static,
        I: FromInteractionPayload,
        D: Clone + Send + Sync + 'static,
    {
        let callback = self.callback.clone();
        Arc::new(move |ctx, json, payload| {
            let callback = callback.clone();
            Box::pin(async move {
                let data: T = serde_json::from_value(json)
                    .map_err(|error| anyhow::anyhow!("Deserializing execution data: {error}"))?;
                let input = I::from_payload(payload)?;
                callback(ctx, data, input).await
            })
        })
    }

    /// Registers a type-erased adapter under the definition and execution IDs.
    pub(crate) fn register(&self, app: &App<D>, definition_id: &str) -> anyhow::Result<()>
    where
        T: DeserializeOwned + Send + 'static,
        I: FromInteractionPayload,
        D: Clone + Send + Sync + 'static,
    {
        let key = ExecutionKey {
            definition_id: definition_id.to_owned(),
            execution_id: self.id.clone(),
        };
        app.executions
            .insert_or_replace(key, self.erased_callback())
    }

    /// Registers a Frame callback under the exact serialized data that produced it.
    pub(crate) fn register_frame(
        &self,
        app: &App<D>,
        definition_id: &str,
        serialized_data: &[u8],
    ) -> anyhow::Result<()>
    where
        T: DeserializeOwned + Send + 'static,
        I: FromInteractionPayload,
        D: Clone + Send + Sync + 'static,
    {
        let key = ExecutionKey {
            definition_id: definition_id.to_owned(),
            execution_id: self.id.clone(),
        };
        app.executions
            .insert_frame(key, serialized_data.to_vec(), self.erased_callback())
    }
}

#[derive(Debug, Clone)]
/// Typed values returned by a Discord Select menu interaction.
pub enum Selection {
    /// Values selected from a String Select menu.
    Strings(Vec<String>),
    /// Users selected from a User Select menu.
    Users(Vec<SelectedUser>),
    /// Roles selected from a Role Select menu.
    Roles(Vec<SelectedRole>),
    /// Users or Roles selected from a Mentionable Select menu.
    Mentionables(Vec<SelectedMentionable>),
    /// Channels selected from a Channel Select menu.
    Channels(Vec<SelectedChannel>),
}
/// A selected Discord User and its optional resolved User object.
#[derive(Debug, Clone)]
pub struct SelectedUser {
    /// Stable Discord user ID.
    pub id: serenity::all::UserId,
    /// Resolved user details when Discord included them in the interaction.
    pub resolved: Option<Arc<serenity::all::User>>,
}
/// A selected Discord Role and its optional resolved Role object.
#[derive(Debug, Clone)]
pub struct SelectedRole {
    /// Stable Discord role ID.
    pub id: serenity::all::RoleId,
    /// Resolved role details when Discord included them in the interaction.
    pub resolved: Option<Arc<serenity::all::Role>>,
}
/// One selected mentionable entity, either a User or a Role.
#[derive(Debug, Clone)]
pub enum SelectedMentionable {
    /// The selected entity is a User.
    User(SelectedUser),
    /// The selected entity is a Role.
    Role(SelectedRole),
}
/// A selected Discord Channel and its optional resolved channel object.
#[derive(Debug, Clone)]
pub struct SelectedChannel {
    /// Stable Discord channel ID.
    pub id: serenity::all::ChannelId,
    /// Resolved channel details when Discord included them in the interaction.
    pub resolved: Option<Arc<serenity::all::GenericInteractionChannel>>,
}
