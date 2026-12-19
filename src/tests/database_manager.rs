use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use crate::database_manager::{DatabaseManager, MigrateFrom, Previous, RootVersion, SchemaVersion};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V1 {
    name: String,
}
impl SchemaVersion for V1 {
    const VERSION: u32 = 1;
    type Previous = RootVersion;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V2 {
    name: String,
    count: u32,
}
impl SchemaVersion for V2 {
    const VERSION: u32 = 2;
    type Previous = Previous<V1>;
}
impl MigrateFrom<V1> for V2 {
    fn migrate(previous: V1) -> anyhow::Result<Self> {
        Ok(Self {
            name: previous.name,
            count: 7,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V3 {
    name: String,
    count: u32,
    enabled: bool,
}
impl SchemaVersion for V3 {
    const VERSION: u32 = 3;
    type Previous = Previous<V2>;
}
static FAIL_V3_ONCE: AtomicBool = AtomicBool::new(false);
static FAIL_V3_WITH_RECOVERY_ONCE: AtomicBool = AtomicBool::new(false);
impl MigrateFrom<V2> for V3 {
    fn migrate(previous: V2) -> anyhow::Result<Self> {
        if previous.name == "fail-once" && FAIL_V3_ONCE.swap(false, Ordering::SeqCst) {
            anyhow::bail!("controlled V2 to V3 migration failure");
        }
        if previous.name == "fail-with-recovery"
            && FAIL_V3_WITH_RECOVERY_ONCE.swap(false, Ordering::SeqCst)
        {
            anyhow::bail!("controlled V2 to V3 migration failure with recovery configured");
        }
        Ok(Self {
            name: previous.name,
            count: previous.count,
            enabled: true,
        })
    }
}


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LossyV2 {
    name: String,
}
impl SchemaVersion for LossyV2 {
    const VERSION: u32 = 2;
    type Previous = RootVersion;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct LossyV3 {
    name: String,
    #[serde(skip)]
    transient: String,
}
impl SchemaVersion for LossyV3 {
    const VERSION: u32 = 3;
    type Previous = Previous<LossyV2>;
}
impl MigrateFrom<LossyV2> for LossyV3 {
    fn migrate(previous: LossyV2) -> anyhow::Result<Self> {
        Ok(Self {
            name: previous.name,
            transient: "migration-only".into(),
        })
    }
}

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
fn database_path() -> std::path::PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "robo-pope-database-manager-{}-{}-{}.sqlite",
        std::process::id(),
        unique,
        NEXT_FILE.fetch_add(1, Ordering::Relaxed),
    ))
}
fn remove_database(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
}
fn seed(path: &std::path::Path, table: &str, identity: &str, version: u32, data: &[u8]) {
    let connection = Connection::open(path).unwrap();
    connection
        .execute(
            &format!(
                "INSERT INTO \"{table}\" (identity, revision, version, data, created_at)
                 VALUES (?1, 1, ?2, ?3, 'seeded')"
            ),
            params![identity, i64::from(version), data],
        )
        .unwrap();
}

#[tokio::test]
async fn defaults_are_committed_before_the_value_is_returned() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_default_factory(|identity| V3 {
            name: identity.to_owned(),
            count: 0,
            enabled: false,
        });

    let value = manager.get("guild-1").await.unwrap();
    assert_eq!(value.name, "guild-1");

    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].revision, 1);
    assert_eq!(history[0].version, V3::VERSION);

    let reopened = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    assert_eq!(reopened.get("guild-1").await.unwrap(), value);
    remove_database(&path);
}

#[tokio::test]
async fn saves_append_complete_snapshots_and_history_uses_revision_order() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();

    manager
        .save(
            "guild-1",
            V3 {
                name: "first".into(),
                count: 1,
                enabled: false,
            },
        )
        .await
        .unwrap();
    manager
        .save(
            "guild-1",
            V3 {
                name: "second".into(),
                count: 2,
                enabled: true,
            },
        )
        .await
        .unwrap();

    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(
        history.iter().map(|item| item.revision).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert!(history.iter().all(|item| item.version == V3::VERSION));
    assert!(
        manager
            .timestamp_for_revision("guild-1", 1)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(manager.timestamps("guild-1").await.unwrap().len(), 2);
    assert_eq!(manager.get("guild-1").await.unwrap().name, "second");
    assert_eq!(manager.history("guild-1").await.unwrap().len(), 2);

    remove_database(&path);
}

#[tokio::test]
async fn historical_snapshots_are_migrated_and_every_hop_is_persisted() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild_settings",
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            name: "legacy".into(),
        })
        .unwrap(),
    );

    let current = manager.get("guild-1").await.unwrap();
    assert_eq!(
        current,
        V3 {
            name: "legacy".into(),
            count: 7,
            enabled: true,
        }
    );
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(
        history.iter().map(|item| item.version).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(
        history.iter().map(|item| item.revision).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    remove_database(&path);
}

#[tokio::test]
async fn a_failed_later_migration_keeps_committed_hops_and_resumes_from_them() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild_settings",
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            name: "fail-once".into(),
        })
        .unwrap(),
    );
    FAIL_V3_ONCE.store(true, Ordering::SeqCst);

    assert!(manager.get("guild-1").await.is_err());
    let partial = manager.history("guild-1").await.unwrap();
    assert_eq!(
        partial.iter().map(|item| item.version).collect::<Vec<_>>(),
        vec![1, 2]
    );

    let current = manager.get("guild-1").await.unwrap();
    assert_eq!(current.name, "fail-once");
    let complete = manager.history("guild-1").await.unwrap();
    assert_eq!(
        complete.iter().map(|item| item.version).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    remove_database(&path);
}

#[tokio::test]
async fn future_schema_versions_are_rejected_without_mutating_history() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild_settings",
        "guild-1",
        99,
        br#"{"future":true}"#,
    );

    let error = manager.get("guild-1").await.unwrap_err();
    assert!(format!("{error:#}").contains("future"));
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version, 99);

    remove_database(&path);
}

#[tokio::test]
async fn recovery_appends_a_fallback_without_rewriting_the_corrupt_revision() {
    let path = database_path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_recovery(|identity, _revision, _version, _error| {
            Ok(V3 {
                name: format!("recovered-{identity}"),
                count: 0,
                enabled: false,
            })
        });
    seed(&path, "guild_settings", "guild-1", V3::VERSION, b"not-json");

    let value = manager.get("guild-1").await.unwrap();
    assert_eq!(value.name, "recovered-guild-1");
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].revision, 1);
    assert_eq!(history[1].revision, 2);
    assert_eq!(history[0].version, V3::VERSION);
    assert_eq!(history[1].version, V3::VERSION);

    remove_database(&path);
}

#[tokio::test]
async fn identity_uniqueness_is_scoped_to_each_manager_table() {
    let path = database_path();
    let guilds = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    let users = DatabaseManager::<V3>::open(&path, "user_settings")
        .await
        .unwrap();

    guilds
        .save(
            "same-id",
            V3 {
                name: "guild".into(),
                count: 1,
                enabled: true,
            },
        )
        .await
        .unwrap();
    users
        .save(
            "same-id",
            V3 {
                name: "user".into(),
                count: 2,
                enabled: false,
            },
        )
        .await
        .unwrap();

    assert_eq!(guilds.get("same-id").await.unwrap().name, "guild");
    assert_eq!(users.get("same-id").await.unwrap().name, "user");

    remove_database(&path);
}

#[tokio::test]
async fn separate_manager_instances_do_not_duplicate_a_migration_sequence() {
    let path = database_path();
    let first = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    let second = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild_settings",
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            name: "concurrent".into(),
        })
        .unwrap(),
    );

    let (left, right) = tokio::join!(first.get("guild-1"), second.get("guild-1"));
    assert_eq!(left.unwrap(), right.unwrap());
    let history = first.history("guild-1").await.unwrap();
    assert_eq!(
        history.iter().map(|item| item.version).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    remove_database(&path);
}


#[tokio::test]
async fn recovery_does_not_hide_a_failure_in_a_migration_of_valid_data() {
    let path = database_path();
    let recovery_called = std::sync::Arc::new(AtomicBool::new(false));
    let recovery_flag = recovery_called.clone();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_recovery(move |identity, _, _, _| {
            recovery_flag.store(true, Ordering::SeqCst);
            Ok(V3 {
                name: format!("recovered-{identity}"),
                count: 0,
                enabled: false,
            })
        });
    seed(
        &path,
        "guild_settings",
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            name: "fail-with-recovery".into(),
        })
        .unwrap(),
    );
    FAIL_V3_WITH_RECOVERY_ONCE.store(true, Ordering::SeqCst);

    let error = manager.get("guild-1").await.unwrap_err();
    assert!(format!("{error:#}").contains("controlled V2 to V3 migration failure"));
    assert!(!recovery_called.load(Ordering::SeqCst));
    assert_eq!(
        manager
            .history("guild-1")
            .await
            .unwrap()
            .iter()
            .map(|revision| revision.version)
            .collect::<Vec<_>>(),
        vec![1, 2]
    );

    let resumed = manager.get("guild-1").await.unwrap();
    assert_eq!(resumed.name, "fail-with-recovery");
    assert!(!recovery_called.load(Ordering::SeqCst));
    remove_database(&path);
}

#[tokio::test]
async fn defaults_migrations_and_recovery_return_the_serialized_round_trip_value() {
    let path = database_path();
    let manager = DatabaseManager::<LossyV3>::open(&path, "lossy_settings")
        .await
        .unwrap()
        .with_default_factory(|identity| LossyV3 {
            name: identity.to_owned(),
            transient: "default-only".into(),
        })
        .with_recovery(|identity, _, _, _| {
            Ok(LossyV3 {
                name: identity.to_owned(),
                transient: "recovery-only".into(),
            })
        });
    seed(
        &path,
        "lossy_settings",
        "legacy",
        LossyV2::VERSION,
        &serde_json::to_vec(&LossyV2 {
            name: "legacy".into(),
        })
        .unwrap(),
    );
    seed(
        &path,
        "lossy_settings",
        "corrupt",
        LossyV3::VERSION,
        b"not-json",
    );

    let defaulted = manager.get("defaulted").await.unwrap();
    let migrated = manager.get("legacy").await.unwrap();
    let recovered = manager.get("corrupt").await.unwrap();

    assert_eq!(defaulted.transient, "");
    assert_eq!(migrated.transient, "");
    assert_eq!(recovered.transient, "");
    assert_eq!(manager.get("defaulted").await.unwrap(), defaulted);
    assert_eq!(manager.get("legacy").await.unwrap(), migrated);
    assert_eq!(manager.get("corrupt").await.unwrap(), recovered);

    remove_database(&path);
}
