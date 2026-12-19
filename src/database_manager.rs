//! Strongly typed, append-only SQLite snapshots with sequential schema migration.
//!
//! The predecessor adapter is intentionally sealed. A non-root schema must
//! use `Previous<ConcreteVersion>` and implement the matching
//! `MigrateFrom<ConcreteVersion>` migration.
//!
//! A downstream crate cannot substitute an arbitrary predecessor adapter:
//!
//! ```compile_fail
//! use robo_pope::database_manager::PreviousVersion;
//!
//! struct CustomPrevious;
//!
//! impl PreviousVersion<()> for CustomPrevious {
//!     fn migrate_from_version(
//!         _: u32,
//!         _: &[u8],
//!         _: &mut dyn FnMut(u32, Vec<u8>) -> anyhow::Result<()>,
//!     ) -> anyhow::Result<()> {
//!         Ok(())
//!     }
//! }
//! ```
//!
//! A declared concrete predecessor also requires its corresponding migration:
//!
//! ```compile_fail
//! use robo_pope::database_manager::{Previous, RootVersion, SchemaVersion};
//!
//! #[derive(serde::Serialize, serde::Deserialize)]
//! struct V1;
//! impl SchemaVersion for V1 {
//!     const VERSION: u32 = 1;
//!     type Previous = RootVersion;
//! }
//!
//! #[derive(serde::Serialize, serde::Deserialize)]
//! struct V2;
//! impl SchemaVersion for V2 {
//!     const VERSION: u32 = 2;
//!     type Previous = Previous<V1>;
//! }
//! ```
//!

use std::collections::HashMap;
use std::fmt;
use std::marker::PhantomData;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex as AsyncMutex;

static NEXT_MEMORY_DATABASE: AtomicU64 = AtomicU64::new(1);
static IDENTITY_LOCKS: OnceLock<Mutex<HashMap<String, Weak<AsyncMutex<()>>>>> = OnceLock::new();

/// Marker used by the first concrete schema version.
#[derive(Debug, Clone, Copy, Default)]
pub struct RootVersion;

/// Type-level link to a concrete immediate predecessor schema.
pub struct Previous<T>(PhantomData<fn() -> T>);

mod sealed {
    pub trait Sealed {}

    impl Sealed for super::RootVersion {}
    impl<T> Sealed for super::Previous<T> {}
}

/// A type-level predecessor capable of producing the current model.
#[doc(hidden)]
#[allow(private_bounds)]
pub trait PreviousVersion<Current>: sealed::Sealed + Send + Sync + 'static {
    /// Deserializes the stored version through the predecessor chain and
    /// exposes each migrated snapshot to persist.
    fn migrate_from_version(
        stored_version: u32,
        data: &[u8],
        persist: &mut dyn FnMut(u32, Vec<u8>) -> Result<()>,
    ) -> Result<Current>;
}

impl<Current> PreviousVersion<Current> for RootVersion {
    fn migrate_from_version(
        stored_version: u32,
        _data: &[u8],
        _persist: &mut dyn FnMut(u32, Vec<u8>) -> Result<()>,
    ) -> Result<Current> {
        anyhow::bail!(
            "Missing historical migration step for stored schema version {stored_version}: \
             the declared migration chain has reached its root"
        )
    }
}

/// A concrete serializable schema version. Every non-root model names its
/// immediate predecessor through the associated type.
pub trait SchemaVersion: Serialize + DeserializeOwned + Send + Sync + 'static {
    /// Schema number represented by this model.
    const VERSION: u32;

    /// Immediate predecessor link, or RootVersion for the first version.
    type Previous: PreviousVersion<Self>;
}

/// Migration from one concrete immediate predecessor to the next schema.
pub trait MigrateFrom<Previous>: SchemaVersion {
    /// Converts the complete previous snapshot into this schema version.
    fn migrate(previous: Previous) -> Result<Self>;
}

impl<PreviousModel, Current> PreviousVersion<Current> for Previous<PreviousModel>
where
    PreviousModel: SchemaVersion,
    Current: MigrateFrom<PreviousModel>,
{
    fn migrate_from_version(
        stored_version: u32,
        data: &[u8],
        persist: &mut dyn FnMut(u32, Vec<u8>) -> Result<()>,
    ) -> Result<Current> {
        anyhow::ensure!(
            stored_version <= PreviousModel::VERSION,
            "Missing historical migration step: stored schema version {stored_version} \
             is not present in the declared predecessor chain"
        );
        anyhow::ensure!(
            PreviousModel::VERSION.checked_add(1) == Some(Current::VERSION),
            "Invalid migration chain: schema version {} must immediately follow predecessor version {}",
            Current::VERSION,
            PreviousModel::VERSION
        );

        let previous = deserialize_version::<PreviousModel>(stored_version, data, persist)
            .with_context(|| {
                format!(
                    "Could not deserialize or migrate historical schema version {stored_version} \
                     to predecessor version {}",
                    PreviousModel::VERSION
                )
            })?;
        let current = Current::migrate(previous).with_context(|| {
            format!(
                "Migration from schema version {} to {} failed",
                PreviousModel::VERSION,
                Current::VERSION
            )
        })?;
        let snapshot = serde_json::to_vec(&current).with_context(|| {
            format!(
                "Could not serialize migrated schema version {}",
                Current::VERSION
            )
        })?;
        let persisted_value: Current = serde_json::from_slice(&snapshot).with_context(|| {
            format!(
                "Could not round-trip migrated schema version {}",
                Current::VERSION
            )
        })?;
        persist(Current::VERSION, snapshot).with_context(|| {
            format!(
                "Could not persist migrated schema version {}",
                Current::VERSION
            )
        })?;
        Ok(persisted_value)
    }
}

fn deserialize_version<T: SchemaVersion>(
    stored_version: u32,
    data: &[u8],
    persist: &mut dyn FnMut(u32, Vec<u8>) -> Result<()>,
) -> Result<T> {
    if stored_version == T::VERSION {
        return serde_json::from_slice(data)
            .map_err(|error| anyhow::Error::new(StoredDataDeserializationFailure(error)))
            .with_context(|| {
                format!("Could not deserialize stored schema version {}", T::VERSION)
            });
    }
    anyhow::ensure!(
        stored_version < T::VERSION,
        "Unsupported future schema version {stored_version}; this application supports version {}",
        T::VERSION
    );
    T::Previous::migrate_from_version(stored_version, data, persist).with_context(|| {
        format!(
            "No complete migration path from schema version {stored_version} \
             to current schema version {}",
            T::VERSION
        )
    })
}

/// Metadata for one immutable persisted snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RevisionMetadata {
    /// Stable identity within this manager's table.
    pub identity: String,
    /// Monotonically increasing revision number for this identity.
    pub revision: u64,
    /// Schema version represented by the complete snapshot.
    pub version: u32,
    /// Timestamp recorded when this revision was committed.
    pub created_at: String,
}

struct DatabaseManagerInner {
    connection: Mutex<rusqlite::Connection>,
    database_key: String,
    table_name: String,
}

type DefaultFactory<T> = Arc<dyn Fn(&str) -> T + Send + Sync>;
type RecoveryFactory<T> = Arc<dyn Fn(&str, u64, i64, &anyhow::Error) -> Result<T> + Send + Sync>;

/// Append-only, version-aware storage for one concrete current model type.
///
/// Use the same database path and table name when multiple manager instances
/// must share a record space. SQLite work runs on Tokio's blocking pool.
pub struct DatabaseManager<T: SchemaVersion> {
    inner: Arc<DatabaseManagerInner>,
    default_factory: Option<DefaultFactory<T>>,
    recovery_factory: Option<RecoveryFactory<T>>,
    model: PhantomData<fn() -> T>,
}

impl<T: SchemaVersion> Clone for DatabaseManager<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
            default_factory: self.default_factory.clone(),
            recovery_factory: self.recovery_factory.clone(),
            model: PhantomData,
        }
    }
}

impl<T: SchemaVersion> DatabaseManager<T> {
    /// Opens or creates a SQLite database and this manager's dedicated table.
    pub async fn open(path: impl AsRef<Path>, table_name: impl Into<String>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let table_name = validate_table_name(table_name.into())?;
        let initialization_table = table_name.clone();

        let (connection, database_key) =
            tokio::task::spawn_blocking(move || -> Result<(rusqlite::Connection, String)> {
                if let Some(parent) = path
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    std::fs::create_dir_all(parent).with_context(|| {
                        format!("Could not create database directory {}", parent.display())
                    })?;
                }
                let connection = rusqlite::Connection::open(&path).with_context(|| {
                    format!("Could not open SQLite database {}", path.display())
                })?;
                connection
                    .busy_timeout(Duration::from_secs(5))
                    .context("Could not configure SQLite busy timeout")?;
                connection
                    .execute_batch(
                        "PRAGMA journal_mode = WAL;
                         PRAGMA synchronous = FULL;
                         PRAGMA foreign_keys = ON;",
                    )
                    .context("Could not configure SQLite durability")?;
                initialize_table(&connection, &initialization_table)?;
                let canonical = std::fs::canonicalize(&path).unwrap_or(path);
                Ok((connection, canonical.to_string_lossy().into_owned()))
            })
            .await
            .context("SQLite database initialization task failed")??;

        Ok(Self::from_parts(connection, database_key, table_name))
    }

    /// Creates a manager backed by a private in-memory SQLite database.
    ///
    /// Cloned instances share the same in-memory database. Independently
    /// constructed in-memory managers do not share state.
    pub async fn open_in_memory(table_name: impl Into<String>) -> Result<Self> {
        let table_name = validate_table_name(table_name.into())?;
        let initialization_table = table_name.clone();
        let connection = tokio::task::spawn_blocking(move || -> Result<rusqlite::Connection> {
            let connection = rusqlite::Connection::open_in_memory()
                .context("Could not create in-memory SQLite database")?;
            connection
                .busy_timeout(Duration::from_secs(5))
                .context("Could not configure SQLite busy timeout")?;
            connection
                .execute_batch("PRAGMA foreign_keys = ON;")
                .context("Could not configure in-memory SQLite database")?;
            initialize_table(&connection, &initialization_table)?;
            Ok(connection)
        })
        .await
        .context("In-memory SQLite initialization task failed")??;

        let id = NEXT_MEMORY_DATABASE.fetch_add(1, Ordering::Relaxed);
        Ok(Self::from_parts(
            connection,
            format!("memory:{id}"),
            table_name,
        ))
    }

    fn from_parts(
        connection: rusqlite::Connection,
        database_key: String,
        table_name: String,
    ) -> Self {
        Self {
            inner: Arc::new(DatabaseManagerInner {
                connection: Mutex::new(connection),
                database_key,
                table_name,
            }),
            default_factory: None,
            recovery_factory: None,
            model: PhantomData,
        }
    }

    /// Configures a value factory for identities with no stored revision.
    ///
    /// The factory result is committed as revision one before get returns it.
    pub fn with_default_factory<F>(mut self, factory: F) -> Self
    where
        F: Fn(&str) -> T + Send + Sync + 'static,
    {
        self.default_factory = Some(Arc::new(factory));
        self
    }

    /// Configures a cloned default value for identities with no stored revision.
    pub fn with_default_value(self, value: T) -> Self
    where
        T: Clone,
    {
        self.with_default_factory(move |_| value.clone())
    }

    /// Configures recovery for malformed or otherwise unrecoverable snapshots.
    ///
    /// The factory receives the identity, failing revision, stored schema
    /// version, and deserialization or migration error. SQLite failures and
    /// unsupported future versions do not invoke it. A successful fallback is
    /// committed as a new current-version revision before it is returned.
    pub fn with_recovery<F>(mut self, factory: F) -> Self
    where
        F: Fn(&str, u64, i64, &anyhow::Error) -> Result<T> + Send + Sync + 'static,
    {
        self.recovery_factory = Some(Arc::new(factory));
        self
    }

    /// Returns this manager's physical table name.
    pub fn table_name(&self) -> &str {
        &self.inner.table_name
    }

    /// Returns the current model schema version.
    pub fn schema_version(&self) -> u32 {
        T::VERSION
    }

    /// Retrieves the current value, lazily migrating or initializing as needed.
    ///
    /// A value is returned only after its current-version snapshot has been
    /// committed. Each migration hop is committed separately.
    pub async fn get(&self, identity: impl Into<String>) -> Result<T> {
        let identity = validate_identity(identity.into())?;
        let lock = self.identity_lock(&identity)?;
        let _identity_guard = lock.lock().await;

        let inner = self.inner.clone();
        let default_factory = self.default_factory.clone();
        let recovery_factory = self.recovery_factory.clone();
        tokio::task::spawn_blocking(move || {
            get_sync(inner, identity, default_factory, recovery_factory)
        })
        .await
        .context("Database retrieval task failed")?
    }

    /// Appends a complete current-version snapshot and returns its metadata.
    pub async fn save(&self, identity: impl Into<String>, value: T) -> Result<RevisionMetadata> {
        let identity = validate_identity(identity.into())?;
        let lock = self.identity_lock(&identity)?;
        let _identity_guard = lock.lock().await;

        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || -> Result<RevisionMetadata> {
            let snapshot =
                serde_json::to_vec(&value).context("Could not serialize current database model")?;
            append_snapshot(
                &inner,
                &identity,
                T::VERSION,
                &snapshot,
                AppendMode::User,
            )
        })
        .await
        .context("Database save task failed")?
    }

    /// Returns revision metadata for an identity, ordered by revision number.
    pub async fn history(&self, identity: impl Into<String>) -> Result<Vec<RevisionMetadata>> {
        let identity = validate_identity(identity.into())?;
        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || history_sync(&inner, &identity))
            .await
            .context("Database history task failed")?
    }

    /// Returns timestamps for every revision, ordered by revision number.
    pub async fn timestamps(&self, identity: impl Into<String>) -> Result<Vec<String>> {
        Ok(self
            .history(identity)
            .await?
            .into_iter()
            .map(|revision| revision.created_at)
            .collect())
    }

    /// Returns the timestamp for one identity and revision, if it exists.
    pub async fn timestamp_for_revision(
        &self,
        identity: impl Into<String>,
        revision: u64,
    ) -> Result<Option<String>> {
        let identity = validate_identity(identity.into())?;
        let revision = i64::try_from(revision)
            .context("Revision number exceeds SQLite's signed 64-bit integer range")?;
        anyhow::ensure!(revision > 0, "Revision numbers start at one");

        let inner = self.inner.clone();
        tokio::task::spawn_blocking(move || -> Result<Option<String>> {
            let connection = inner
                .connection
                .lock()
                .map_err(|_| anyhow::anyhow!("Database Manager SQLite lock was poisoned"))?;
            let sql = format!(
                "SELECT created_at FROM {} WHERE identity = ?1 AND revision = ?2",
                quoted_table(&inner.table_name)
            );
            connection
                .query_row(&sql, params![identity, revision], |row| row.get(0))
                .optional()
                .context("Could not retrieve revision timestamp")
        })
        .await
        .context("Database timestamp task failed")?
    }

    fn identity_lock(&self, identity: &str) -> Result<Arc<AsyncMutex<()>>> {
        let key = format!(
            "{}\0{}\0{}",
            self.inner.database_key, self.inner.table_name, identity
        );
        let locks = IDENTITY_LOCKS.get_or_init(|| Mutex::new(HashMap::new()));
        let mut locks = locks
            .lock()
            .map_err(|_| anyhow::anyhow!("Database Manager identity-lock registry was poisoned"))?;
        if let Some(existing) = locks.get(&key).and_then(Weak::upgrade) {
            return Ok(existing);
        }
        locks.retain(|_, lock| lock.strong_count() > 0);
        let lock = Arc::new(AsyncMutex::new(()));
        locks.insert(key, Arc::downgrade(&lock));
        Ok(lock)
    }
}

#[derive(Debug)]
struct StoredRevision {
    revision: u64,
    version: i64,
    data: Vec<u8>,
}

#[derive(Debug)]
struct PersistenceFailure(anyhow::Error);

#[derive(Debug)]
struct StoredDataDeserializationFailure(serde_json::Error);

impl fmt::Display for StoredDataDeserializationFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "Stored snapshot is not valid for its declared schema: {}", self.0)
    }
}
impl std::error::Error for StoredDataDeserializationFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

#[derive(Debug)]
struct ConcurrentRevision;

impl fmt::Display for ConcurrentRevision {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("A newer revision was committed concurrently")
    }
}
impl std::error::Error for ConcurrentRevision {}

#[derive(Debug, Clone, Copy)]
enum AppendMode {
    User,
    Initial,
    Migration,
    Recovery { expected_revision: u64 },
}

fn is_concurrent_revision(error: &anyhow::Error) -> bool {
    error.downcast_ref::<ConcurrentRevision>().is_some()
}

fn is_stored_data_deserialization_failure(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<StoredDataDeserializationFailure>()
        .is_some()
}

impl fmt::Display for PersistenceFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "Database Manager could not persist a migration revision: {:#}",
            self.0
        )
    }
}
impl std::error::Error for PersistenceFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(self.0.as_ref())
    }
}

fn get_sync<T: SchemaVersion>(
    inner: Arc<DatabaseManagerInner>,
    identity: String,
    default_factory: Option<DefaultFactory<T>>,
    recovery_factory: Option<RecoveryFactory<T>>,
) -> Result<T> {
    loop {
        let Some(stored) = latest_revision(&inner, &identity)? else {
            let Some(default_factory) = default_factory.as_ref() else {
                anyhow::bail!(
                    "Identity '{identity}' does not exist in table '{}' and no default-value policy is configured",
                    inner.table_name
                );
            };
            let value = default_factory(&identity);
            let snapshot = serde_json::to_vec(&value).with_context(|| {
                format!("Could not serialize default value for identity '{identity}'")
            })?;
            let persisted_value: T = serde_json::from_slice(&snapshot).with_context(|| {
                format!("Could not round-trip default value for identity '{identity}'")
            })?;
            match append_snapshot(
                &inner,
                &identity,
                T::VERSION,
                &snapshot,
                AppendMode::Initial,
            ) {
                Ok(_) => return Ok(persisted_value),
                Err(error) if is_concurrent_revision(&error) => continue,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!("Could not persist default value for identity '{identity}'")
                    });
                }
            }
        };

        if stored.version > i64::from(T::VERSION) {
            anyhow::bail!(
                "Unsupported future schema version {} for identity '{}' at revision {}; \
                 this application supports version {}",
                stored.version,
                identity,
                stored.revision,
                T::VERSION
            );
        }

        let decoded = if stored.version < 0 {
            Err(anyhow::anyhow!(
                "Invalid negative schema version {} in identity '{}' revision {}",
                stored.version,
                identity,
                stored.revision
            ))
        } else {
            let source_version = u32::try_from(stored.version)
                .context("Stored schema version is outside the supported integer range")?;
            let mut persist = |version: u32, snapshot: Vec<u8>| -> Result<()> {
                append_snapshot(
                    &inner,
                    &identity,
                    version,
                    &snapshot,
                    AppendMode::Migration,
                )
                .map(|_| ())
                .map_err(|error| {
                    if is_concurrent_revision(&error) {
                        error
                    } else {
                        anyhow::Error::new(PersistenceFailure(error))
                    }
                })
            };
            deserialize_version::<T>(source_version, &stored.data, &mut persist)
        };

        match decoded {
            Ok(value) => return Ok(value),
            Err(error) if is_concurrent_revision(&error) => continue,
            Err(error) if error.downcast_ref::<PersistenceFailure>().is_some() => {
                return Err(error).with_context(|| {
                    format!(
                        "Migration persistence failed for identity '{}' after revision {}",
                        identity, stored.revision
                    )
                });
            }
            Err(error) if is_stored_data_deserialization_failure(&error) => {
                let Some(recovery_factory) = recovery_factory.as_ref() else {
                    return Err(error).with_context(|| {
                        format!(
                            "Could not deserialize identity '{}' from revision {} (schema version {})",
                            identity, stored.revision, stored.version
                        )
                    });
                };

                let fallback = recovery_factory(
                    &identity,
                    stored.revision,
                    stored.version,
                    &error,
                )
                .with_context(|| {
                    format!(
                        "Recovery policy could not produce a value for identity '{}' from revision {}",
                        identity, stored.revision
                    )
                })?;
                let snapshot = serde_json::to_vec(&fallback).with_context(|| {
                    format!("Could not serialize recovery value for identity '{identity}'")
                })?;
                let persisted_value: T = serde_json::from_slice(&snapshot).with_context(|| {
                    format!("Could not round-trip recovery value for identity '{identity}'")
                })?;

                match append_snapshot(
                    &inner,
                    &identity,
                    T::VERSION,
                    &snapshot,
                    AppendMode::Recovery {
                        expected_revision: stored.revision,
                    },
                ) {
                    Ok(_) => return Ok(persisted_value),
                    Err(error) if is_concurrent_revision(&error) => continue,
                    Err(error) => {
                        return Err(error).with_context(|| {
                            format!(
                                "Could not persist recovery value for identity '{}' after revision {}",
                                identity, stored.revision
                            )
                        });
                    }
                }
            }
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "Could not retrieve identity '{}' from revision {} (schema version {})",
                        identity, stored.revision, stored.version
                    )
                });
            }
        }
    }
}

fn initialize_table(connection: &rusqlite::Connection, table_name: &str) -> Result<()> {
    let table = quoted_table(table_name);
    connection
        .execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS {table} (
                 identity TEXT NOT NULL,
                 revision INTEGER NOT NULL CHECK(revision > 0),
                 version INTEGER NOT NULL,
                 data BLOB NOT NULL,
                 created_at TEXT NOT NULL,
                 PRIMARY KEY (identity, revision)
             ) WITHOUT ROWID;"
        ))
        .with_context(|| format!("Could not initialize Database Manager table '{table_name}'"))
}

fn quoted_table(table_name: &str) -> String {
    format!("\"{table_name}\"")
}

fn validate_table_name(table_name: String) -> Result<String> {
    let mut characters = table_name.chars();
    let first = characters
        .next()
        .ok_or_else(|| anyhow::anyhow!("Database Manager table name cannot be empty"))?;
    anyhow::ensure!(
        table_name.len() <= 48
            && (first == '_' || first.is_ascii_alphabetic())
            && characters.all(|character| character == '_' || character.is_ascii_alphanumeric()),
        "Database Manager table name must start with an ASCII letter or underscore and contain only ASCII letters, digits, or underscores (maximum 48 bytes)"
    );
    Ok(table_name)
}

fn validate_identity(identity: String) -> Result<String> {
    anyhow::ensure!(
        !identity.is_empty() && !identity.contains('\0'),
        "Database Manager identity cannot be empty or contain a NUL character"
    );
    Ok(identity)
}

fn timestamp_now() -> String {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = elapsed.as_secs() as i64;
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);

    // Convert days since the Unix epoch to a Gregorian calendar date.
    let shifted_days = days + 719_468;
    let era = shifted_days.div_euclid(146_097);
    let day_of_era = shifted_days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524
        - day_of_era / 146_096)
        / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era
        - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);

    let hour = seconds_of_day / 3_600;
    let minute = (seconds_of_day % 3_600) / 60;
    let second = seconds_of_day % 60;
    format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{:09}Z",
        elapsed.subsec_nanos()
    )
}

fn latest_revision(inner: &DatabaseManagerInner, identity: &str) -> Result<Option<StoredRevision>> {
    let connection = inner
        .connection
        .lock()
        .map_err(|_| anyhow::anyhow!("Database Manager SQLite lock was poisoned"))?;
    let sql = format!(
        "SELECT revision, version, data FROM {} \
         WHERE identity = ?1 ORDER BY revision DESC LIMIT 1",
        quoted_table(&inner.table_name)
    );
    let raw = connection
        .query_row(&sql, params![identity], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })
        .optional()
        .with_context(|| format!("Could not retrieve latest revision for identity '{identity}'"))?;

    raw.map(|(revision, version, data)| {
        let revision =
            u64::try_from(revision).context("Stored revision number is not a positive integer")?;
        anyhow::ensure!(revision > 0, "Stored revision number must be positive");
        Ok(StoredRevision {
            revision,
            version,
            data,
        })
    })
    .transpose()
}

fn append_snapshot(
    inner: &DatabaseManagerInner,
    identity: &str,
    version: u32,
    data: &[u8],
    mode: AppendMode,
) -> Result<RevisionMetadata> {
    let mut connection = inner
        .connection
        .lock()
        .map_err(|_| anyhow::anyhow!("Database Manager SQLite lock was poisoned"))?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .context("Could not begin immediate revision transaction")?;

    let table = quoted_table(&inner.table_name);
    let latest: Option<(i64, i64)> = transaction
        .query_row(
            &format!(
                "SELECT revision, version FROM {table} \
                 WHERE identity = ?1 ORDER BY revision DESC LIMIT 1"
            ),
            params![identity],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .context("Could not inspect the latest revision before append")?;

    let revision = match mode {
        AppendMode::User => match latest {
            Some((latest_revision, latest_version)) => {
                anyhow::ensure!(
                    latest_version <= i64::from(version),
                    "Refusing to append schema version {version} for identity '{identity}': \
                     latest revision {latest_revision} has a future schema version {latest_version}"
                );
                latest_revision.checked_add(1).ok_or_else(|| {
                    anyhow::anyhow!("Revision number overflow for identity '{identity}'")
                })?
            }
            None => 1,
        },
        AppendMode::Initial => match latest {
            Some(_) => return Err(anyhow::Error::new(ConcurrentRevision)),
            None => 1,
        },
        AppendMode::Migration => match latest {
            Some((latest_revision, latest_version)) => {
                if latest_version >= i64::from(version) {
                    return Err(anyhow::Error::new(ConcurrentRevision));
                }
                anyhow::ensure!(
                    latest_version.checked_add(1) == Some(i64::from(version)),
                    "Cannot append migration schema version {version} for identity '{identity}' \
                     after schema version {latest_version}"
                );
                latest_revision.checked_add(1).ok_or_else(|| {
                    anyhow::anyhow!("Revision number overflow for identity '{identity}'")
                })?
            }
            None => anyhow::bail!(
                "Cannot append migration schema version {version} for missing identity '{identity}'"
            ),
        },
        AppendMode::Recovery { expected_revision } => match latest {
            Some((latest_revision, latest_version)) => {
                if u64::try_from(latest_revision).ok() != Some(expected_revision) {
                    return Err(anyhow::Error::new(ConcurrentRevision));
                }
                anyhow::ensure!(
                    latest_version <= i64::from(version),
                    "Refusing recovery for identity '{identity}': latest revision {latest_revision} \
                     has a future schema version {latest_version}"
                );
                latest_revision.checked_add(1).ok_or_else(|| {
                    anyhow::anyhow!("Revision number overflow for identity '{identity}'")
                })?
            }
            None => return Err(anyhow::Error::new(ConcurrentRevision)),
        },
    };

    let created_at = timestamp_now();
    transaction
        .execute(
            &format!(
                "INSERT INTO {table} (identity, revision, version, data, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)"
            ),
            params![identity, revision, i64::from(version), data, created_at],
        )
        .with_context(|| {
            format!(
                "Could not append revision {revision} (schema version {version}) for identity '{identity}'"
            )
        })?;
    transaction.commit().with_context(|| {
        format!("Could not commit revision {revision} for identity '{identity}'")
    })?;

    Ok(RevisionMetadata {
        identity: identity.to_owned(),
        revision: u64::try_from(revision).context("Allocated revision is negative")?,
        version,
        created_at,
    })
}

fn history_sync(inner: &DatabaseManagerInner, identity: &str) -> Result<Vec<RevisionMetadata>> {
    let connection = inner
        .connection
        .lock()
        .map_err(|_| anyhow::anyhow!("Database Manager SQLite lock was poisoned"))?;
    let sql = format!(
        "SELECT revision, version, created_at FROM {} \
         WHERE identity = ?1 ORDER BY revision ASC",
        quoted_table(&inner.table_name)
    );
    let mut statement = connection
        .prepare(&sql)
        .context("Could not prepare revision history query")?;
    let mut rows = statement
        .query(params![identity])
        .context("Could not query revision history")?;
    let mut history = Vec::new();

    while let Some(row) = rows.next().context("Could not read revision history row")? {
        let revision: i64 = row.get(0).context("Could not read revision number")?;
        let version: i64 = row.get(1).context("Could not read schema version")?;
        let created_at: String = row.get(2).context("Could not read revision timestamp")?;
        let revision_number =
            u64::try_from(revision).context("Stored revision number is not a positive integer")?;
        anyhow::ensure!(
            revision_number > 0,
            "Stored revision number must be positive"
        );
        history.push(RevisionMetadata {
            identity: identity.to_owned(),
            revision: revision_number,
            version: u32::try_from(version).with_context(|| {
                format!("Invalid schema version {version} in revision {revision}")
            })?,
            created_at,
        });
    }
    Ok(history)
}
