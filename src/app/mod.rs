//! App ownership, typed host database, persistent routing, and interaction routing.
pub mod command;
pub mod command_audit;
pub mod context;
pub mod database;
pub mod error;
pub mod executions;
pub mod handler;
pub mod interaction_failure;
pub mod message_indexer;
pub mod registry;
pub mod router;
pub mod store;

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use executions::ExecutionRegistry;
use registry::{ModalRegistry, PageRegistry};
use router::InteractionRouter;
use serenity::all::Http;
use store::Store;

pub use anyhow::{Context, Error, Result};
pub use command::{
    ChatInputCommand, CommandChoiceValue, CommandInput, CommandMessageTarget, CommandOption,
    CommandOptionKind, CommandRegistry, CommandScope, CommandScopeSyncResult, CommandSyncReport,
    CommandSyncTransport, CommandUserTarget, MessageCommand, RegisteredCommand,
    SerenityCommandSyncTransport, UserCommand,
};
pub use command_audit::{
    AuditInvocation, AuditOutcome, CommandAuditStore, CommandExecutionStatus, SqliteAuditStore,
};
pub use context::{Ctx, RenderCtx};
pub use database::Database;

/// A boxed Send future used by asynchronous callback and Store interfaces.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// App owns the host application's concrete database type and the framework's
/// separate interaction Store.
pub struct App<D = Arc<()>> {
    /// The concrete database or repository aggregate supplied by the host application.
    pub db: D,
    /// Framework persistence for custom-ID routing records.
    pub(crate) store: Arc<dyn Store>,
    /// Registry of immutable Page definitions.
    pub pages: PageRegistry<D>,
    /// Registry of immutable Modal definitions.
    pub modals: ModalRegistry<D>,
    /// Registry of immutable Discord application-command definitions.
    pub commands: CommandRegistry<D>,
    /// Optional durable audit store. Command dispatch refuses to execute without one.
    pub(crate) audit_store: Option<Arc<dyn CommandAuditStore>>,
    pub(crate) http: Arc<Http>,
    pub(crate) interaction_error_channel: Option<serenity::all::ChannelId>,
    pub(crate) router: InteractionRouter,
    pub(crate) executions: ExecutionRegistry<D>,
    definition_ids: Arc<Mutex<HashSet<String>>>,
}

impl<D: Clone> Clone for App<D> {
    fn clone(&self) -> Self {
        Self {
            db: self.db.clone(),
            store: self.store.clone(),
            pages: self.pages.clone(),
            modals: self.modals.clone(),
            commands: self.commands.clone(),
            audit_store: self.audit_store.clone(),
            http: self.http.clone(),
            interaction_error_channel: self.interaction_error_channel,
            router: self.router.clone(),
            executions: self.executions.clone(),
            definition_ids: self.definition_ids.clone(),
        }
    }
}

impl<D> App<D> {
    /// Creates an App with empty registries and the supplied host database and Store.
    pub fn new(http: Arc<Http>, db: D, store: Arc<dyn Store>) -> Self {
        Self {
            db,
            store,
            pages: PageRegistry::<D>::new(),
            modals: ModalRegistry::<D>::new(),
            commands: CommandRegistry::<D>::new(),
            audit_store: None,
            http,
            interaction_error_channel: None,
            router: InteractionRouter::default(),
            executions: ExecutionRegistry::default(),
            definition_ids: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    /// Atomically reserves a Page or Modal ID in the shared namespace.
    pub(crate) fn reserve_definition_id(&self, id: &str) -> anyhow::Result<()> {
        let mut ids = self
            .definition_ids
            .lock()
            .map_err(|_| anyhow::anyhow!("Definition ID registry lock was poisoned"))?;
        anyhow::ensure!(
            ids.insert(id.to_owned()),
            "Page or Modal ID is already registered: {id}"
        );
        Ok(())
    }

    /// Releases a reservation when definition registration fails.
    pub(crate) fn release_definition_id(&self, id: &str) {
        if let Ok(mut ids) = self.definition_ids.lock() {
            ids.remove(id);
        }
    }

    /// Borrows the Store used for persisted interaction execution records.
    pub fn store(&self) -> &dyn Store {
        self.store.as_ref()
    }

    /// Configures the durable database used to audit every command invocation.
    pub fn with_audit_store(mut self, store: Arc<dyn CommandAuditStore>) -> Self {
        self.audit_store = Some(store);
        self
    }

    /// Creates a builder for a Discord CHAT_INPUT command.
    pub fn chat_input_command(&self, name: impl Into<String>) -> ChatInputCommand<D> {
        ChatInputCommand::new(name)
    }

    /// Creates a builder for a Discord USER context-menu command.
    pub fn user_command(&self, name: impl Into<String>) -> UserCommand<D> {
        UserCommand::new(name)
    }

    /// Creates a builder for a Discord MESSAGE context-menu command.
    pub fn message_command(&self, name: impl Into<String>) -> MessageCommand<D> {
        MessageCommand::new(name)
    }

    /// Declares a command scope as owned, including an empty scope used to remove stale commands.
    pub fn manage_command_scope(&self, scope: command::CommandScope) -> anyhow::Result<()> {
        self.commands.manage_scope(scope)
    }

    /// Bulk-overwrites all command scopes owned by this App.
    ///
    /// This operation can remove remote commands not registered in this App. Only manage
    /// scopes whose full command collection is owned by Robo-Pope.
    pub async fn sync_commands(&self) -> anyhow::Result<command::CommandSyncReport>
    where
        D: Clone + Send + Sync + 'static,
    {
        command::sync_commands(self).await
    }

    /// Testable equivalent of `sync_commands`, using a supplied transport boundary.
    pub async fn sync_commands_with_transport<T: command::CommandSyncTransport>(
        &self,
        transport: &T,
    ) -> anyhow::Result<command::CommandSyncReport>
    where
        D: Clone + Send + Sync + 'static,
    {
        command::sync_commands_with_transport(self, transport).await
    }
    /// Removes a local command definition while retaining ownership of its scope.
    pub fn unregister_command(
        &self,
        kind: serenity::all::CommandType,
        name: &str,
        scope: command::CommandScope,
    ) -> anyhow::Result<bool> {
        self.commands.unregister(kind, name, scope)
    }
}

impl<D: Clone> App<D> {
    /// Creates a Page builder scoped to this App's concrete database type.
    pub fn page<T>(&self, id: impl Into<String>) -> crate::page::Page<T, D> {
        crate::page::Page::new(id)
    }

    /// Creates a Modal builder scoped to this App's concrete database type.
    pub fn modal<T>(&self, id: impl Into<String>) -> crate::page::Modal<T, D> {
        crate::page::Modal::new(id)
    }

    /// Routes an incoming Discord interaction without erasing the host database type.
    pub async fn dispatch_interaction(
        &self,
        interaction: serenity::all::Interaction,
    ) -> anyhow::Result<()>
    where
        D: Send + Sync + 'static,
    {
        self.router.dispatch(self, interaction).await
    }

    /// Creates a render-time context tied to the typed App and definition ID.
    pub fn render_context(&self, definition_id: impl Into<Arc<str>>) -> RenderCtx<D> {
        RenderCtx::new(self.clone(), definition_id.into())
    }
}
