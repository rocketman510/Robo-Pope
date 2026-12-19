# Persistence and interaction routing

Interactive components need a route from the Discord custom ID back to the execution that should handle it. Robo-Pope separates persistent routing data from the callback closures that live in the running application.

## The Store trait

Store is an asynchronous interface with three operations:

- durability reports whether records survive process exit.
- insert stores a RoutingRecord.
- resolve retrieves a RoutingRecord by CustomId.
- remove deletes a record by CustomId.

Every implementation stores the same four-field RoutingRecord:

| Field | Meaning |
|---|---|
| hash | The Discord custom ID value |
| definition_id | The Page or Modal definition ID |
| execution_id | The callback ID within that definition |
| serialized_data | Serde bytes for the rendered Page or Modal data |

A Store implementation must be Send + Sync and must preserve the complete record. An identical insert is idempotent; a different record under the same hash is treated as a collision rather than silently overwriting the existing record.

## Store implementations

### MemoryStore

MemoryStore keeps records in process memory. Its durability is ProcessLocal. It is useful for unit tests, ephemeral applications, and development.

~~~rust
let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
~~~

All records are lost when the process exits.

### SqliteStore

SqliteStore stores records in a SQLite database and reports Durable:

~~~rust
std::fs::create_dir_all(".robo-pope")?;
let store: Arc<dyn Store> =
    Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);
~~~

The current implementation uses a routing_records table keyed by the hash, enables SQLite WAL mode, and sets synchronous to FULL. Preserve the database file across restarts.

### FileStore

FileStore stores a JSON snapshot on disk and reports Durable:

~~~rust
let store: Arc<dyn Store> =
    Arc::new(FileStore::open(".robo-pope/routing.json")?);
~~~

The implementation writes a temporary snapshot, syncs it, and renames it into place. This is useful when a simple file-backed snapshot is preferable to SQLite.

## Versioned application data

`DatabaseManager<T>` is a typed, append-only SQLite snapshot store for application-owned data. It is separate from the component-routing `Store` and the command invocation audit store. One manager is configured with one table name; managers can share a database file by using different table names.

### Declaring schema versions

A model implements `SchemaVersion`, which gives it a numeric version and names its immediate predecessor. The first supported model uses `RootVersion`. Every later model uses `Previous<ThePreviousModel>` and implements `MigrateFrom<ThePreviousModel>`:

~~~rust
use robo_pope::{DatabaseManager, MigrateFrom, Previous, RootVersion, SchemaVersion};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GuildSettingsV1 {
    prefix: String,
}

impl SchemaVersion for GuildSettingsV1 {
    const VERSION: u32 = 1;
    type Previous = RootVersion;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GuildSettings {
    prefix: String,
    audit_enabled: bool,
}

impl SchemaVersion for GuildSettings {
    const VERSION: u32 = 2;
    type Previous = Previous<GuildSettingsV1>;
}

impl MigrateFrom<GuildSettingsV1> for GuildSettings {
    fn migrate(previous: GuildSettingsV1) -> anyhow::Result<Self> {
        Ok(Self {
            prefix: previous.prefix,
            audit_enabled: false,
        })
    }
}
~~~

The predecessor chain is type-checked: a concrete predecessor requires the matching `MigrateFrom` implementation. The version numbers in the chain must be consecutive. A missing or invalid migration path is an error; the manager does not guess how to convert unknown data.

Migration functions convert one typed value to the next. They do not open connections or write rows. The manager owns serialization and persistence, and commits every successful migration hop as its own revision.

### Opening and using a manager

Open a database file and choose a table for the data domain:

~~~rust
let settings = DatabaseManager::<GuildSettings>::open(
    ".robo-pope/application.sqlite",
    "guild_settings",
)
.await?
.with_default_factory(|_| GuildSettings {
    prefix: "!".into(),
    audit_enabled: false,
});

let current = settings.get("guild:123").await?;

let mut updated = current;
updated.audit_enabled = true;
let revision = settings.save("guild:123", updated).await?;
~~~

`get` returns the latest value in the manager's current model type. If the identity does not exist, a configured default factory creates the value and the manager persists it as revision one before returning it. Without a default policy, getting an unknown identity returns an error. `with_default_value` is also available when every identity should receive the same cloned value.

`save` appends a complete snapshot and returns its `RevisionMetadata`. It never updates or removes an earlier revision. Reading an already-current snapshot does not create another revision.

Use a stable identity for each record. Identities cannot be empty or contain a NUL character. Table names must start with an ASCII letter or underscore and contain only ASCII letters, digits, or underscores; the maximum table-name length is 48 bytes.

### Lazy migration and recovery

Opening a manager does not scan or rewrite existing records. The first `get` of an older record follows its declared predecessor chain, deserializes the stored model, runs each migration in order, and persists each complete intermediate value before continuing.

If a later migration step fails, earlier committed revisions remain in history. Without a recovery policy, `get` returns the error; a later call starts from the latest successfully persisted schema version rather than repeating completed steps. A stored schema version newer than the running model is rejected. `save` also refuses to append an older schema over a newer stored version.

When a stored snapshot cannot be deserialized into the concrete schema type declared by its revision, an optional recovery factory can provide a full current-model value. Migration-function failures and missing migration steps are not treated as corrupt data and are returned as errors:

~~~rust
let settings = DatabaseManager::<GuildSettings>::open(
    ".robo-pope/application.sqlite",
    "guild_settings",
)
.await?
.with_recovery(|_identity, _revision, _stored_version, _error| {
    Ok(GuildSettings {
        prefix: "!".into(),
        audit_enabled: false,
    })
});
~~~

The recovery factory receives the identity, failing revision, stored schema version, and error. A fallback is serialized and appended as a new current-version revision before it is returned; the malformed historical row is preserved. Database read/write failures and future-version data are not replaced by the recovery value.

### Revision history and timestamps

`history(identity)` returns revision metadata in revision order. Each `RevisionMetadata` contains the identity, revision number, schema version, and creation timestamp. `timestamps(identity)` returns the timestamps in the same order, and `timestamp_for_revision(identity, revision)` returns one timestamp when that revision exists.

~~~rust
let history = settings.history("guild:123").await?;
let timestamps = settings.timestamps("guild:123").await?;
let first_timestamp = settings
    .timestamp_for_revision("guild:123", 1)
    .await?;
~~~

The table stores one complete serialized snapshot for each `(identity, revision)` pair. Revision allocation and insertion occur in an immediate SQLite transaction. Calls for the same identity through manager instances in the same process are serialized, while SQLite transactions protect revision allocation. SQLite work runs on Tokio's blocking thread pool; on-disk databases use WAL mode and `synchronous = FULL`.

For tests or ephemeral use, `open_in_memory(table_name)` creates a private in-memory database. Clones of that manager share the same in-memory connection; independently opened in-memory managers are separate databases.
## Custom ID derivation

The framework derives a CustomId from exactly three values:

1. Definition ID.
2. Execution ID.
3. Serialized Page or Modal data.

The current implementation emits an ID with the rp: prefix followed by two 64-bit hash values. The result is checked against the Discord custom-ID length limit.

This derivation is deterministic: the same three inputs produce the same custom ID. It is an identity mechanism for routing, not a cryptographic signature and not an authorization mechanism. Do not treat a custom ID as a secret or as proof that an operation is permitted.

## Render-time routing lifecycle

For an interactive Page component, the lifecycle is:

1. The Page is rendered with a data value.
2. The data is serialized.
3. A custom ID is derived from the Page ID, execution ID, and serialized data.
4. A RoutingRecord is prepared for the Store.
5. The completed component tree is validated.
6. The routing records are inserted into the Store.
7. The application sends the rendered components to Discord.

Modal rendering follows the same identity principle for its submit execution.

The application should not send a message when rendering fails. The rendered output and the Store records must correspond to the same Page definition and data.

## What survives a restart

A durable Store persists the routing records. It does **not** persist Rust callback closures.

The actual execution callbacks and Frame resolvers live in the process-local execution registry. After a restart, the application must recreate the App and register the same Page and Modal definitions, including their callback code, before interactions can be dispatched successfully.

This has practical consequences:

- Keep Page and Modal definition IDs stable across deployments.
- Keep execution IDs stable across deployments.
- Keep Page data serializable and compatible with the code that will deserialize it.
- Open the same durable Store after restart.
- Register the definitions and executions before accepting interactions.

Changing a definition ID or execution ID changes the routing identity. Changing the Page data serialization shape can make older stored records impossible to deserialize. Plan schema migrations or expire old messages when making incompatible changes.

## Authorization and cleanup

Successful routing only proves that the custom ID resolved to a registered execution. It does not prove that the user is allowed to invoke the action. Enforce authorization in the callback.

The Store trait exposes remove for explicit record cleanup. The application should decide when old messages and their records can be retired. Do not assume that callback closures are stored alongside records or that deleting a Discord message automatically cleans the Store.


## Command invocation audit

Command audit history has its own CommandAuditStore interface and SQLite implementation. It is deliberately separate from the component/modal routing Store and the rebuildable message-history database.

Configure the audit store on the App before dispatching application commands:

~~~rust
let audit = Arc::new(
    SqliteAuditStore::open(".robo-pope/command-audit.sqlite").await?
);
let app = App::new(http, database, routing_store)
    .with_audit_store(audit);
~~~

Each incoming command creates a pending invocation row before its callback can execute. The row preserves the interaction and application-command IDs, command identity and type, guild/channel/actor IDs, invocation time, option JSON, context-menu target IDs, actor role IDs, available permissions, and final execution outcome.

A pending row is intentionally retained when the process terminates before the callback outcome is persisted. Duplicate interaction IDs do not overwrite existing invocation facts, and a final outcome can only be recorded once. Removing or rebuilding the message-history database does not remove the separate audit database.

The audit database is an administrative record, not a replacement for message history. A message context-menu invocation stores the selected message ID and author/channel identity; the message indexer remains responsible for content, revisions, deletion state, and reaction history.
