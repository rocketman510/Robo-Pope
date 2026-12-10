//! Durable application-command invocation audit storage.
//! This database is independent from rebuildable message history and the routing Store.

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serenity::all::CommandType;

use crate::app::BoxFuture;

/// Durable state of one application-command invocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandExecutionStatus {
    Pending,
    Succeeded,
    Failed,
}
impl CommandExecutionStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
    fn parse(value: &str) -> anyhow::Result<Self> {
        match value {
            "pending" => Ok(Self::Pending),
            "succeeded" => Ok(Self::Succeeded),
            "failed" => Ok(Self::Failed),
            other => anyhow::bail!("Unknown command audit status: {other}"),
        }
    }
}

/// Immutable facts captured when Discord delivers a command interaction.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditInvocation {
    pub interaction_id: String,
    pub application_command_id: Option<String>,
    pub command_name: String,
    pub command_type: CommandType,
    pub guild_id: Option<String>,
    pub channel_id: Option<String>,
    pub actor_user_id: String,
    pub invoked_at: String,
    pub options_json: String,
    pub target_user_id: Option<String>,
    pub target_message_id: Option<String>,
    pub target_message_channel_id: Option<String>,
    pub target_message_author_id: Option<String>,
    pub actor_role_ids_json: String,
    pub permissions_snapshot: Option<String>,
    pub status: CommandExecutionStatus,
    pub completed_at: Option<String>,
    pub error_code: Option<String>,
}
impl AuditInvocation {
    /// Creates an invocation with no context-menu target or role snapshot.
    pub fn new(
        interaction_id: impl Into<String>,
        application_command_id: Option<String>,
        command_name: impl Into<String>,
        command_type: CommandType,
        guild_id: Option<String>,
        channel_id: Option<String>,
        actor_user_id: impl Into<String>,
        invoked_at: impl Into<String>,
        options_json: impl Into<String>,
    ) -> Self {
        Self {
            interaction_id: interaction_id.into(),
            application_command_id,
            command_name: command_name.into(),
            command_type,
            guild_id,
            channel_id,
            actor_user_id: actor_user_id.into(),
            invoked_at: invoked_at.into(),
            options_json: options_json.into(),
            target_user_id: None,
            target_message_id: None,
            target_message_channel_id: None,
            target_message_author_id: None,
            actor_role_ids_json: "[]".to_owned(),
            permissions_snapshot: None,
            status: CommandExecutionStatus::Pending,
            completed_at: None,
            error_code: None,
        }
    }

    /// Adds immutable context-menu target identities.
    pub fn with_targets(
        mut self,
        target_user_id: Option<String>,
        target_message_id: Option<String>,
        target_message_channel_id: Option<String>,
        target_message_author_id: Option<String>,
    ) -> Self {
        self.target_user_id = target_user_id;
        self.target_message_id = target_message_id;
        self.target_message_channel_id = target_message_channel_id;
        self.target_message_author_id = target_message_author_id;
        self
    }

    /// Adds the invoking member's role IDs and an optional permission snapshot.
    pub fn with_actor_context(
        mut self,
        role_ids: impl IntoIterator<Item = String>,
        permissions_snapshot: Option<String>,
    ) -> Self {
        self.actor_role_ids_json = serde_json::to_string(&role_ids.into_iter().collect::<Vec<_>>())
            .expect("serializing a vector of strings cannot fail");
        self.permissions_snapshot = permissions_snapshot;
        self
    }

    fn validate(&self) -> anyhow::Result<()> {
        fn valid_id(value: &str, field: &str) -> anyhow::Result<()> {
            anyhow::ensure!(
                !value.is_empty()
                    && value.len() <= 20
                    && value.bytes().all(|b| b.is_ascii_digit())
                    && value.parse::<u64>().is_ok(),
                "{field} must be a valid unsigned 64-bit Discord snowflake"
            );
            Ok(())
        }
        valid_id(&self.interaction_id, "interaction_id")?;
        valid_id(&self.actor_user_id, "actor_user_id")?;
        for (value, field) in [
            (
                self.application_command_id.as_deref(),
                "application_command_id",
            ),
            (self.guild_id.as_deref(), "guild_id"),
            (self.channel_id.as_deref(), "channel_id"),
            (self.target_user_id.as_deref(), "target_user_id"),
            (self.target_message_id.as_deref(), "target_message_id"),
            (
                self.target_message_channel_id.as_deref(),
                "target_message_channel_id",
            ),
            (
                self.target_message_author_id.as_deref(),
                "target_message_author_id",
            ),
        ] {
            if let Some(value) = value {
                valid_id(value, field)?;
            }
        }
        anyhow::ensure!(
            !self.command_name.is_empty() && self.command_name.chars().count() <= 32,
            "command_name must contain between 1 and 32 characters"
        );
        anyhow::ensure!(self.invoked_at.len() <= 64, "invoked_at is too long");
        anyhow::ensure!(
            self.options_json.len() <= 100_000,
            "command options exceed the audit size limit"
        );
        let _: serde_json::Value = serde_json::from_str(&self.options_json)
            .map_err(|_| anyhow::anyhow!("options_json is not valid JSON"))?;
        let roles: Vec<String> = serde_json::from_str(&self.actor_role_ids_json)
            .map_err(|_| anyhow::anyhow!("actor_role_ids_json is not valid JSON"))?;
        anyhow::ensure!(
            roles.len() <= 250,
            "actor role snapshot exceeds the audit size limit"
        );
        for role_id in &roles {
            valid_id(role_id, "actor role ID")?;
        }
        if let Some(permissions) = &self.permissions_snapshot {
            anyhow::ensure!(permissions.len() <= 128, "permission snapshot is too long");
        }
        Ok(())
    }
}

/// Final result written after a command handler returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditOutcome {
    Succeeded,
    Failed(String),
}

/// Storage contract for durable command invocation history.
pub trait CommandAuditStore: Send + Sync {
    fn begin_invocation<'a>(
        &'a self,
        invocation: AuditInvocation,
    ) -> BoxFuture<'a, anyhow::Result<()>>;
    fn finish_invocation<'a>(
        &'a self,
        interaction_id: &'a str,
        outcome: AuditOutcome,
        completed_at: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>>;
    fn find_invocation<'a>(
        &'a self,
        interaction_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<AuditInvocation>>>;
}

/// SQLite implementation of the durable command audit store.
pub struct SqliteAuditStore {
    connection: Arc<Mutex<rusqlite::Connection>>,
}
impl SqliteAuditStore {
    /// Opens an audit database and initializes the invocation schema.
    pub async fn open(path: impl AsRef<Path>) -> anyhow::Result<Self> {
        let connection = rusqlite::Connection::open(path)?;
        connection.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS command_invocations (
                 interaction_id TEXT PRIMARY KEY NOT NULL,
                 application_command_id TEXT,
                 command_name TEXT NOT NULL,
                 command_type TEXT NOT NULL,
                 guild_id TEXT,
                 channel_id TEXT,
                 actor_user_id TEXT NOT NULL,
                 invoked_at TEXT NOT NULL,
                 options_json TEXT NOT NULL,
                 target_user_id TEXT,
                 target_message_id TEXT,
                 target_message_channel_id TEXT,
                 target_message_author_id TEXT,
                 actor_role_ids_json TEXT NOT NULL,
                 permissions_snapshot TEXT,
                 status TEXT NOT NULL CHECK(status IN ('pending', 'succeeded', 'failed')),
                 completed_at TEXT,
                 error_code TEXT
             );
             CREATE INDEX IF NOT EXISTS command_invocations_guild_time
                 ON command_invocations(guild_id, invoked_at);
             CREATE INDEX IF NOT EXISTS command_invocations_actor_time
                 ON command_invocations(actor_user_id, invoked_at);",
        )?;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }
}

impl CommandAuditStore for SqliteAuditStore {
    fn begin_invocation<'a>(
        &'a self,
        invocation: AuditInvocation,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        let connection = self.connection.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                invocation.validate()?;
                let connection = connection
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Command audit SQLite lock was poisoned"))?;
                let command_type = serde_json::to_string(&invocation.command_type)?;
                connection.execute(
                    "INSERT INTO command_invocations (
                        interaction_id, application_command_id, command_name, command_type,
                        guild_id, channel_id, actor_user_id, invoked_at, options_json,
                        target_user_id, target_message_id, target_message_channel_id,
                        target_message_author_id, actor_role_ids_json, permissions_snapshot,
                        status, completed_at, error_code
                     ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9,
                        ?10, ?11, ?12, ?13, ?14, ?15, 'pending', NULL, NULL
                     )",
                    params![
                        invocation.interaction_id,
                        invocation.application_command_id,
                        invocation.command_name,
                        command_type,
                        invocation.guild_id,
                        invocation.channel_id,
                        invocation.actor_user_id,
                        invocation.invoked_at,
                        invocation.options_json,
                        invocation.target_user_id,
                        invocation.target_message_id,
                        invocation.target_message_channel_id,
                        invocation.target_message_author_id,
                        invocation.actor_role_ids_json,
                        invocation.permissions_snapshot,
                    ],
                )?;
                Ok(())
            })
            .await?
        })
    }

    fn finish_invocation<'a>(
        &'a self,
        interaction_id: &'a str,
        outcome: AuditOutcome,
        completed_at: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        let connection = self.connection.clone();
        let id = interaction_id.to_owned();
        let timestamp = completed_at.to_owned();
        Box::pin(async move {
            anyhow::ensure!(timestamp.len() <= 64, "completed_at is too long");
            tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
                let connection = connection.lock()
                    .map_err(|_| anyhow::anyhow!("Command audit SQLite lock was poisoned"))?;
                let (status, error_code) = match outcome {
                    AuditOutcome::Succeeded => ("succeeded", None),
                    AuditOutcome::Failed(code) => {
                        anyhow::ensure!(code.len() <= 512, "audit error code exceeds 512 bytes");
                        ("failed", Some(code))
                    }
                };
                let changed = connection.execute(
                    "UPDATE command_invocations
                     SET status = ?2, completed_at = ?3, error_code = ?4
                     WHERE interaction_id = ?1 AND status = 'pending'",
                    params![id, status, timestamp, error_code],
                )?;
                anyhow::ensure!(changed == 1,
                    "No pending invocation exists for interaction '{id}', or it already has a final outcome");
                Ok(())
            }).await?
        })
    }

    fn find_invocation<'a>(
        &'a self,
        interaction_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<AuditInvocation>>> {
        let connection = self.connection.clone();
        let id = interaction_id.to_owned();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || -> anyhow::Result<Option<AuditInvocation>> {
                let connection = connection
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Command audit SQLite lock was poisoned"))?;
                let row = connection
                    .query_row(
                        "SELECT interaction_id, application_command_id, command_name, command_type,
                            guild_id, channel_id, actor_user_id, invoked_at, options_json,
                            target_user_id, target_message_id, target_message_channel_id,
                            target_message_author_id, actor_role_ids_json, permissions_snapshot,
                            status, completed_at, error_code
                     FROM command_invocations WHERE interaction_id = ?1",
                        params![id],
                        |row| {
                            Ok((
                                row.get::<_, String>(0)?,
                                row.get::<_, Option<String>>(1)?,
                                row.get::<_, String>(2)?,
                                row.get::<_, String>(3)?,
                                row.get::<_, Option<String>>(4)?,
                                row.get::<_, Option<String>>(5)?,
                                row.get::<_, String>(6)?,
                                row.get::<_, String>(7)?,
                                row.get::<_, String>(8)?,
                                row.get::<_, Option<String>>(9)?,
                                row.get::<_, Option<String>>(10)?,
                                row.get::<_, Option<String>>(11)?,
                                row.get::<_, Option<String>>(12)?,
                                row.get::<_, String>(13)?,
                                row.get::<_, Option<String>>(14)?,
                                row.get::<_, String>(15)?,
                                row.get::<_, Option<String>>(16)?,
                                row.get::<_, Option<String>>(17)?,
                            ))
                        },
                    )
                    .optional()?;
                row.map(|row| {
                    let command_type: CommandType = serde_json::from_str(&row.3)?;
                    Ok(AuditInvocation {
                        interaction_id: row.0,
                        application_command_id: row.1,
                        command_name: row.2,
                        command_type,
                        guild_id: row.4,
                        channel_id: row.5,
                        actor_user_id: row.6,
                        invoked_at: row.7,
                        options_json: row.8,
                        target_user_id: row.9,
                        target_message_id: row.10,
                        target_message_channel_id: row.11,
                        target_message_author_id: row.12,
                        actor_role_ids_json: row.13,
                        permissions_snapshot: row.14,
                        status: CommandExecutionStatus::parse(&row.15)?,
                        completed_at: row.16,
                        error_code: row.17,
                    })
                })
                .transpose()
            })
            .await?
        })
    }
}
