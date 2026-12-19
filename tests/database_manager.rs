use std::sync::atomic::{AtomicU64, Ordering};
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
    assert!(
        history
            .iter()
            .all(|revision| !revision.created_at.is_empty())
    );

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
