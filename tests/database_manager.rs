use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use robo_pope::database_manager::{
    DatabaseManager, MigrateFrom, Previous, RootVersion, SchemaVersion,
};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V1 {
    label: String,
}
impl SchemaVersion for V1 {
    const VERSION: u32 = 1;
    type Previous = RootVersion;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V2 {
    label: String,
    enabled: bool,
}
impl SchemaVersion for V2 {
    const VERSION: u32 = 2;
    type Previous = Previous<V1>;
}
impl MigrateFrom<V1> for V2 {
    fn migrate(previous: V1) -> anyhow::Result<Self> {
        Ok(Self {
            label: previous.label,
            enabled: true,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V3 {
    label: String,
    enabled: bool,
    count: u64,
}
impl SchemaVersion for V3 {
    const VERSION: u32 = 3;
    type Previous = Previous<V2>;
}
impl MigrateFrom<V2> for V3 {
    fn migrate(previous: V2) -> anyhow::Result<Self> {
        Ok(Self {
            label: previous.label,
            enabled: previous.enabled,
            count: 1,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V3MigrationFailure {
    label: String,
    enabled: bool,
    count: u64,
}
impl SchemaVersion for V3MigrationFailure {
    const VERSION: u32 = 3;
    type Previous = Previous<V2>;
}
impl MigrateFrom<V2> for V3MigrationFailure {
    fn migrate(_: V2) -> anyhow::Result<Self> {
        anyhow::bail!("intentional V2 to V3 migration failure")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct V3Gap {
    label: String,
    count: u64,
}
impl SchemaVersion for V3Gap {
    const VERSION: u32 = 3;
    type Previous = Previous<V1>;
}
impl MigrateFrom<V1> for V3Gap {
    fn migrate(previous: V1) -> anyhow::Result<Self> {
        Ok(Self {
            label: previous.label,
            count: 1,
        })
    }
}

static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
fn path() -> std::path::PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!(
        "robo-pope-database-manager-integration-{}-{}-{}.sqlite",
        std::process::id(),
        unique,
        NEXT_FILE.fetch_add(1, Ordering::Relaxed),
    ))
}
fn clean(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("sqlite-wal"));
    let _ = std::fs::remove_file(path.with_extension("sqlite-shm"));
}
fn seed(path: &std::path::Path, identity: &str, version: u32, data: &[u8]) {
    Connection::open(path)
        .unwrap()
        .execute(
            "INSERT INTO guild_settings (identity, revision, version, data, created_at)
             VALUES (?1, 1, ?2, ?3, 'seeded')",
            params![identity, i64::from(version), data],
        )
        .unwrap();
}

#[tokio::test]
async fn public_api_reopens_persisted_snapshots_and_exposes_ordered_metadata() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();

    manager
        .save(
            "guild-1",
            V3 {
                label: "first".into(),
                enabled: true,
                count: 4,
            },
        )
        .await
        .unwrap();
    manager
        .save(
            "guild-1",
            V3 {
                label: "second".into(),
                enabled: false,
                count: 8,
            },
        )
        .await
        .unwrap();
    drop(manager);

    let reopened = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    assert_eq!(reopened.get("guild-1").await.unwrap().label, "second");
    let history = reopened.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].revision, 1);
    assert_eq!(history[1].revision, 2);
    assert!(history.iter().all(|revision| {
        let Some((seconds, nanoseconds)) = revision.created_at.split_once('.') else {
            return false;
        };
        seconds.parse::<u64>().is_ok()
            && nanoseconds.len() == 9
            && nanoseconds.parse::<u32>().is_ok()
    }));

    clean(&path);
}

#[tokio::test]
async fn public_api_lazily_persists_each_schema_migration_step() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            label: "legacy".into(),
        })
        .unwrap(),
    );

    let current = manager.get("guild-1").await.unwrap();
    assert_eq!(current.label, "legacy");
    assert!(current.enabled);
    assert_eq!(current.count, 1);
    assert_eq!(
        manager
            .history("guild-1")
            .await
            .unwrap()
            .iter()
            .map(|revision| revision.version)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    clean(&path);
}

#[tokio::test]
async fn public_api_serializes_same_identity_migrations_across_manager_instances() {
    let path = path();
    let first = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    let second = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            label: "parallel".into(),
        })
        .unwrap(),
    );

    let (first_result, second_result) = tokio::join!(first.get("guild-1"), second.get("guild-1"));
    assert_eq!(first_result.unwrap(), second_result.unwrap());
    assert_eq!(first.history("guild-1").await.unwrap().len(), 3);

    clean(&path);
}

#[tokio::test]
async fn future_schema_versions_are_not_downgraded_or_replaced_by_defaults() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_default_factory(|_| V3 {
            label: "default".into(),
            enabled: false,
            count: 0,
        });
    seed(&path, "guild-1", 99, br#"{"future":true}"#);

    assert!(manager.get("guild-1").await.is_err());
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version, 99);

    clean(&path);
}

#[tokio::test]
async fn older_schema_writer_cannot_append_over_a_future_schema_revision() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild-1",
        V3::VERSION + 1,
        br#"{"label":"future","enabled":true,"count":10}"#,
    );

    let error = manager
        .save(
            "guild-1",
            V3 {
                label: "stale write".into(),
                enabled: false,
                count: 0,
            },
        )
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("future"));

    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].revision, 1);
    assert_eq!(history[0].version, V3::VERSION + 1);

    clean(&path);
}

#[tokio::test]
async fn missing_intermediate_schema_version_is_rejected_without_mutating_history() {
    let path = path();
    let manager = DatabaseManager::<V3Gap>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            label: "legacy".into(),
        })
        .unwrap(),
    );

    let error = manager.get("guild-1").await.unwrap_err();
    assert!(format!("{error:#}").contains("migration chain"));
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version, V1::VERSION);

    clean(&path);
}

#[tokio::test]
async fn migration_function_failure_does_not_trigger_recovery() {
    let path = path();
    let recovery_called = Arc::new(AtomicBool::new(false));
    let recovery_flag = recovery_called.clone();
    let manager = DatabaseManager::<V3MigrationFailure>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_recovery(move |_, _, _, _| {
            recovery_flag.store(true, Ordering::SeqCst);
            Ok(V3MigrationFailure {
                label: "fallback".into(),
                enabled: false,
                count: 0,
            })
        });
    seed(
        &path,
        "guild-1",
        V2::VERSION,
        &serde_json::to_vec(&V2 {
            label: "valid-v2".into(),
            enabled: true,
        })
        .unwrap(),
    );

    let error = manager.get("guild-1").await.unwrap_err();
    assert!(format!("{error:#}").contains("intentional V2 to V3 migration failure"));
    assert!(!recovery_called.load(Ordering::SeqCst));
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version, V2::VERSION);

    clean(&path);
}

#[tokio::test]
async fn migration_write_failure_is_not_misclassified_as_recoverable_data() {
    let path = path();
    let recovery_called = Arc::new(AtomicBool::new(false));
    let recovery_flag = recovery_called.clone();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_recovery(move |identity, _, _, _| {
            recovery_flag.store(true, Ordering::SeqCst);
            Ok(V3 {
                label: format!("recovered-{identity}"),
                enabled: false,
                count: 0,
            })
        });
    seed(
        &path,
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            label: "legacy".into(),
        })
        .unwrap(),
    );
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_v2_snapshot
             BEFORE INSERT ON guild_settings
             WHEN NEW.identity = 'guild-1' AND NEW.version = 2
             BEGIN
                 SELECT RAISE(ABORT, 'controlled migration write failure');
             END;",
        )
        .unwrap();

    assert!(manager.get("guild-1").await.is_err());
    assert!(!recovery_called.load(Ordering::SeqCst));
    let history = manager.history("guild-1").await.unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].version, V1::VERSION);

    clean(&path);
}

#[tokio::test]
async fn failed_default_persistence_never_returns_an_unpersisted_value() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap()
        .with_default_factory(|identity| V3 {
            label: format!("default-{identity}"),
            enabled: false,
            count: 0,
        });
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER reject_default_snapshot
             BEFORE INSERT ON guild_settings
             WHEN NEW.identity = 'guild-1'
             BEGIN
                 SELECT RAISE(ABORT, 'controlled default write failure');
             END;",
        )
        .unwrap();

    assert!(manager.get("guild-1").await.is_err());
    assert!(manager.history("guild-1").await.unwrap().is_empty());

    clean(&path);
}

#[tokio::test]
async fn concurrent_saves_from_separate_manager_instances_allocate_unique_revisions() {
    let path = path();
    let first = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    let second = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();

    let mut tasks = Vec::new();
    for index in 0..16_u64 {
        let manager = if index % 2 == 0 {
            first.clone()
        } else {
            second.clone()
        };
        tasks.push(tokio::spawn(async move {
            manager
                .save(
                    "guild-1",
                    V3 {
                        label: format!("save-{index}"),
                        enabled: index % 2 == 0,
                        count: index,
                    },
                )
                .await
        }));
    }

    for task in tasks {
        task.await.unwrap().unwrap();
    }

    let history = first.history("guild-1").await.unwrap();
    assert_eq!(
        history
            .iter()
            .map(|revision| revision.revision)
            .collect::<Vec<_>>(),
        (1..=16).collect::<Vec<_>>()
    );
    assert!(
        history
            .iter()
            .all(|revision| revision.version == V3::VERSION)
    );

    clean(&path);
}

#[tokio::test]
async fn migration_retries_from_a_newer_revision_written_after_its_initial_read() {
    let path = path();
    let manager = DatabaseManager::<V3>::open(&path, "guild_settings")
        .await
        .unwrap();
    seed(
        &path,
        "guild-1",
        V1::VERSION,
        &serde_json::to_vec(&V1 {
            label: "legacy".into(),
        })
        .unwrap(),
    );

    Connection::open(&path)
        .unwrap()
        .execute_batch(
            r#"CREATE TRIGGER simulate_peer_migration
               AFTER INSERT ON guild_settings
               WHEN NEW.identity = 'guild-1' AND NEW.version = 2
               BEGIN
                   INSERT INTO guild_settings
                       (identity, revision, version, data, created_at)
                   VALUES (
                       NEW.identity,
                       NEW.revision + 1,
                       3,
                       CAST('{"label":"peer-won","enabled":true,"count":99}' AS BLOB),
                       'peer'
                   );
               END;"#,
        )
        .unwrap();

    let current = manager.get("guild-1").await.unwrap();
    assert_eq!(current.label, "peer-won");
    assert_eq!(current.count, 99);
    assert_eq!(
        manager
            .history("guild-1")
            .await
            .unwrap()
            .iter()
            .map(|revision| revision.version)
            .collect::<Vec<_>>(),
        vec![1, 2, 3]
    );

    clean(&path);
}
