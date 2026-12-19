# Generic Versioned Database Manager

## 1. Purpose

Provide a reusable, strongly typed database manager for versioned structured records stored in SQLite. The initial use case is guild settings, with the same infrastructure intended to support other record types such as user settings.

The manager owns persistence, revision allocation, historical retrieval, and lazy schema migration. Application code works with the current Rust model type and does not need to handle historical model types or untyped JSON.

The implementation uses `rusqlite` and SQLite. This specification defines the required behavior and contracts; it does not prescribe unnecessary internal abstractions or exact method signatures.

## 2. Core architecture

The public manager is generic over its current model type:

```rust
DatabaseManager<T>
```

Each `DatabaseManager<T>` owns its own SQLite table. Different model types use separate manager instances and separate tables. Identity uniqueness is scoped to one manager's table; the same identity may exist in another manager's table.

The manager stores complete serialized snapshots. It does not store deltas or require callers to calculate differences.

The manager is responsible for:
- Loading the latest persisted revision for an identity.
- Deserializing current or historical model versions.
- Running sequential schema migrations.
- Persisting every intermediate migration result as a new revision.
- Persisting defaults and recovery values before returning them.
- Exposing revision history and timestamps.
- Reporting persistence, serialization, and migration failures without silently returning unpersisted data.

Application code supplies the identity and works with the current model type.

## 3. Database representation

Each manager owns a table using a consistent infrastructure-defined schema. The table contains these logical fields:

| Field | Purpose |
|---|---|
| `identity` | Stable identity of the stored record within this manager's table. |
| `revision` | Monotonically increasing revision number for this identity. |
| `version` | Schema version of the serialized model snapshot. |
| `data` | Complete serialized snapshot for that revision. |
| `created_at` | Timestamp when the revision was persisted. |

The pair `(identity, revision)` is unique within the table. The latest revision is determined by the revision number, not by timestamp.

The schema version and revision number are distinct concepts:
- `version` identifies the Rust model/schema format represented by `data`.
- `revision` identifies the chronological persisted state of one identity.

Timestamps are supplementary metadata. They must not be used as the authority for revision ordering.

The exact SQL column types, identity encoding, timestamp representation, indexes, and physical table naming are implementation details, provided the required behavior and constraints are preserved.

## 4. Append-only revision model

The database is append-only at the revision level.

- Every persisted state is a complete snapshot.
- A new state is inserted as a new revision.
- Existing revisions are never updated or deleted.
- Revision numbers increase monotonically per identity and are never reused.
- A revision is immutable after insertion.
- Every schema migration step that is persisted creates a revision, even when the logical data is unchanged.

Schema migrations therefore appear in normal revision history. A migration-only revision is not temporary metadata and must not be discarded. Callers that want to distinguish logical user changes from schema-only changes may filter the history themselves.

Revision allocation and insertion must be safe under concurrent access. Two operations for the same identity must never allocate the same revision number or interleave writes in a way that violates revision order.

## 5. Versioning and migration traits

Each schema version is represented by a concrete Rust type. The current model type is the type parameter `T` of `DatabaseManager<T>`.

The type-level contract must express:
- The schema version represented by a model type.
- The concrete immediate predecessor type of each non-root version.
- The migration from that immediate predecessor to the current version.
- The root of the version chain.

A migration trait may be parameterized by its predecessor:

```rust
trait MigrateFrom<Previous> {
    fn migrate(previous: Previous) -> anyhow::Result<Self>
    where
        Self: Sized;
}
```

Each version identifies its immediate predecessor through an associated type or equivalent type-level mechanism. For example, V15 identifies V14 as its predecessor, and V14 identifies V13.

The first supported version uses a dedicated root marker such as `InitialVersion`. It must not model the absence of a predecessor as a nullable or fake data value.

The Rust type system must enforce that a version declares its immediate predecessor and implements the corresponding migration from that predecessor. This compile-time guarantee is local to each version step. It does not, by itself, prove that every historical version that might be encountered in an existing database has a complete path to the current type.

The manager must detect a missing historical step at runtime when that version is encountered and return a clear migration-chain error. It must not skip a version or guess a conversion.

Migration functions are fallible. Errors must preserve useful context about the source version, destination version, and identity being migrated.

## 6. Recursive historical deserialization

The current model type provides the entry point for deserializing stored data from any supported historical schema version.

The historical deserialization mechanism works backwards through the declared predecessor chain until it reaches the concrete type corresponding to the stored schema version. That historical type deserializes the JSON into its own strongly typed structure.

Once the matching historical type has been deserialized, the data is migrated forwards one version at a time until it reaches the current model type.

For example, when the current model is V15 and the database contains V13:
1. The V15 entry point delegates through its predecessor chain to locate V13.
2. V13 deserializes the stored JSON into the concrete V13 type.
3. The migration chain converts V13 to V14.
4. The migration chain converts V14 to V15.
5. The caller receives V15.

The public manager returns only the current model type. Historical model types remain internal to deserialization and migration.

The historical deserialization and model migration mechanism must remain separate from database persistence. It is responsible for producing typed migration results; the database manager is responsible for persisting those results as revisions.

Unsupported versions, malformed JSON, and missing migration steps must produce explicit errors. A version newer than the running application supports must never be silently downgraded or overwritten.

## 7. Intermediate migration results

The migration mechanism must make every intermediate schema result available to the database manager.

Returning only the final current model is insufficient, because the manager must persist every schema hop as a separate revision.

For a V13 to V15 migration, the manager persists:
1. The V14 snapshot as a new revision.
2. The V15 snapshot as the next new revision.

The exact mechanism for exposing these intermediate results is an implementation decision. It may use a callback, iterator, or another suitable interface. It must preserve sequential order and allow each intermediate value to be serialized using the schema version it represents.

Each intermediate revision is permanent. If a later migration step or persistence operation fails, already committed intermediate revisions remain intact. They must not be rolled back by updating or deleting historical rows.

On a later access, migration resumes from the latest successfully persisted revision. The manager must not repeat already persisted schema hops.

## 8. Retrieval and lazy migration

Migration is lazy and occurs on first access to an outdated identity after the application has moved to a newer schema version.

The manager must not require a coordinated global migration at startup or deployment. Each identity is migrated as normal application traffic accesses it. This spreads migration work across ordinary use and avoids requiring a large migration window or downtime.

A retrieval operation follows these rules:

### Current schema

If the latest revision already uses the current schema version, deserialize and return it without creating an unnecessary revision.

### Historical schema

If the latest revision uses an older supported schema:
1. Deserialize it into the matching historical type.
2. Migrate forward sequentially.
3. Persist every intermediate schema version as a new revision.
4. Return the current model only after its revision has been successfully persisted.

### Missing identity and defaults

If the identity does not exist and the manager has a default-value policy, create the default value, persist it as the first revision, and only then return it.

### Malformed or unrecoverable data

If the configured recovery policy produces a fallback value, persist that fallback as a new revision before returning it. Preserve all existing revisions. Recovery must not rewrite or delete the malformed historical row.

If no valid recovery value can be produced, return an error.

### Future schema

If the latest stored schema version is newer than the version supported by the running application, return an explicit unsupported-future-version error. Do not downgrade, overwrite, or replace the record with a default.

### Concurrency

Concurrent access to the same outdated identity must be serialized. Only one migration sequence may proceed for that identity at a time. Other callers must wait or coordinate, then retrieve the resulting current revision rather than independently creating duplicate migration revisions.

Revision allocation and insertion must also remain safe across concurrent operations and manager instances that share the same underlying table.

## 9. Persistence invariant

**No value may be returned unless that value has already been successfully persisted as a revision.**

This invariant applies to every successful retrieval path:
- Ordinary reads of current data.
- Historical data after migration.
- Newly created defaults.
- Recovery or fallback values.

A manager must not return a value held only in memory when the corresponding database write failed.

If persistence fails, return an error. This remains true even when the value itself was successfully deserialized or migrated.

For a multi-step migration, each intermediate revision is committed before proceeding to the next step. If a later step fails, earlier committed revisions remain available and the next retrieval continues from the latest persisted version.

## 10. Revision history and timestamps

The manager exposes revision metadata and history for an identity.

The public API must support:
- Retrieving the timestamp associated with a particular identity and revision.
- Retrieving the timestamps for all revisions of an identity.
- Retrieving revision history metadata, including revision number, schema version, and creation timestamp.
- Retrieving the serialized or typed historical content only if the API explicitly supports that operation; ordinary application retrieval still returns the current model type.

Revision history is ordered by revision number. Timestamps are returned as metadata and must not replace revision numbers as the ordering authority.

Migration-only revisions are included in history. The manager does not hide or collapse them.

## 11. Public manager API

The manager provides a strongly typed interface centered on the current model type. The exact signatures may be chosen during implementation, but the public surface must cover these capabilities:

- Retrieve the current value for an identity, performing lazy migration or initialization when required.
- Persist a new complete value as a new revision.
- Retrieve revision metadata and timestamps.
- Retrieve the revision history for an identity.
- Apply the configured default and recovery behavior without violating the persistence invariant.

The API must not expose historical model types as the normal return type. It must not require callers to supply SQL, manually serialize JSON, allocate revision numbers, or select historical migration functions.

The manager is not a general-purpose SQL query abstraction, ORM, or repository framework. Its responsibility is the versioned snapshot lifecycle described here.

## 12. Error handling

Operations that may fail return `Result` values. Errors should use `anyhow` or an equivalent error mechanism that preserves context.

Errors must distinguish, at minimum:
- SQLite connection, query, transaction, or persistence failures.
- Serialization and deserialization failures.
- Unsupported schema versions, including future versions.
- Missing historical migration steps.
- Migration function failures.
- Invalid or corrupt stored records.
- Revision allocation or append failures.

A database outage is not equivalent to malformed data or a migration failure. The manager must not treat an inability to access or write the database as permission to return a fallback value.

Errors should include the identity and relevant schema/revision information where available.

## 13. SQLite and asynchronous execution

The implementation uses `rusqlite` for SQLite access.

Because `rusqlite` operations are synchronous, asynchronous application-facing operations must execute blocking database work through `tokio::task::spawn_blocking` or an equivalent safe blocking-work boundary.

The implementation must ensure that connection access, transactions, revision allocation, and same-identity migration serialization are coordinated correctly. The exact locking and connection ownership strategy is an implementation detail.

Database transactions must preserve append-only semantics and prevent duplicate revision numbers. A failed transaction must not expose an uncommitted revision as persisted.

## 14. Non-goals

This system does not provide:
- Delta or patch storage.
- In-place updates or deletion of historical revisions.
- A general-purpose SQL query language or ORM.
- A central registry containing every historical model type.
- Automatic global migration of every identity at startup.
- Automatic pruning or compaction of revision history.
- A guarantee that arbitrary historical migration paths are complete solely from the current type's compile-time bounds.

Callers may build higher-level filtering or application-specific behavior on top of the manager, but those concerns are outside this specification.

## 15. Acceptance criteria

The implementation is complete only when all of the following hold:

1. `DatabaseManager<T>` exposes the current model as its strongly typed public value.
2. Each manager owns a separate table; identity uniqueness is scoped to that table.
3. Each revision stores a complete serialized snapshot.
4. Revisions are append-only, immutable, and monotonically numbered per identity.
5. Schema version and revision number are distinct.
6. Every schema version is represented by a concrete Rust type.
7. The type system enforces each version's immediate predecessor and matching migration implementation.
8. The root version uses a dedicated root marker rather than a null predecessor.
9. Historical data is deserialized into its matching historical type and migrated sequentially to the current type.
10. Missing historical migration steps are detected at runtime with a clear error.
11. Every intermediate migration result is persisted as its own permanent revision.
12. Lazy migration occurs on first access to an outdated identity, not through a required global migration.
13. Concurrent access to one outdated identity cannot create duplicate or interleaved migration sequences.
14. Defaults and recovery values are persisted before being returned.
15. No successful retrieval returns a value that has not already been persisted.
16. Failed later migration steps leave earlier committed intermediate revisions intact.
17. Future schema versions are rejected without downgrade or overwrite.
18. Revision history exposes revision numbers, schema versions, and timestamps, ordered by revision number.
19. SQLite access uses `rusqlite`, with blocking work kept off asynchronous executor threads.
20. Database failures remain distinct from malformed-data and migration failures.
21. Existing historical revisions are never updated or deleted.
