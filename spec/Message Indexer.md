# Message Indexer

## Purpose

The message indexer maintains an application-owned catalogue of Discord messages, message content revisions, and observed message interactions.

The database is owned by the concrete application database aggregate at `App.db`. It is independent from the framework routing `Store`, which stores interaction-routing records only.

The indexer has two concurrent inputs:

1. Historical indexing, which retrieves existing Discord messages in batches.
2. Live Gateway observation, which records new messages, observed edits, deletions, and reaction events as they arrive.

Both inputs write to the same SQLite database. Their writes are serialized through one shared database connection and transactions. Historical indexing must not pause live ingestion.

## Database schema

### `message_metadata`

One row per Discord message, keyed by `discord_message_id`.

Fields:

- `discord_message_id`: Discord message snowflake, primary key.
- `guild_id`: guild ID, nullable for messages outside a guild.
- `channel_id`: channel or thread ID.
- `timestamp`: original message creation timestamp.
- `author_id`: author user ID.
- `author_nickname_at_time_of_send`: nickname snapshot when provided by Discord.
- `author_username_at_time_of_send`: username snapshot.
- `reply_to_id`: referenced message ID, if any.
- `bot`: whether the author is a bot.
- `deleted_at`: timestamp when a deletion event was observed, if the bot received one.

Discord does not expose a historical nickname snapshot for every message. The field is nullable when the message object does not contain the member snapshot.

### `message_registry`

An append-only record of message content states. A message can have multiple rows, one for its original content and one for every distinct edit observed by the bot.

Fields:

- `hash`: XXH3-128 fingerprint and primary key.
- `discord_message_id`: parent Discord message ID.
- `timestamp`: message creation time for the original row, or the edit timestamp for an observed revision.
- `content`: exact message content received from Discord.
- `original`: true only for the original content row.

The Discord message ID is the lookup key for revisions. The hash identifies a revision record; it is not the message's identity. Hash input fields are length-prefixed before hashing so concatenated values cannot be ambiguously split.

A repeated delivery of the same latest edit with the same timestamp and content is idempotent. Different content at the same timestamp produces a distinct revision.

### `message_interactions`

An append-only history of individual reaction additions. A row represents one
addition, not merely the current relationship between a user and an emoji.

Fields:

- `hash`: XXH3-128 fingerprint and primary key for this individual reaction addition.
- `discord_message_id`: message receiving the reaction.
- `react_emoji_id`: canonical emoji identity. Unicode emoji are stored as
  their Unicode representation; custom emoji retain identifying information.
- `message_timestamp`: the parent message's creation timestamp. This preserves
  the information stored in the previous schema; it is not the reaction-add
  time.
- `react_user_id`: user who added the reaction.
- `added_at`: time Robo-Pope observed the add event, when available. This is
  not a timestamp supplied by Discord and must not be described as the exact
  moment the user clicked. Historical REST snapshots have no per-reaction
  addition time, so this field is `NULL` for those rows.
- `is_super`: whether Discord marked the reaction as a burst/super reaction.
- `is_like`: whether the reaction was a thumbs-up.
- `removed`: whether a corresponding removal event has been observed. New
  rows start as `false`.
- `removed_at`: time Robo-Pope observed the removal event, or `NULL` while
  the reaction is active.

Adding a reaction creates a record. A duplicate delivery while the same
reaction is still active is idempotent. Removing a reaction updates the active
record matching the message, user, emoji, and reaction type: it sets
`removed = true` and records `removed_at`. It does not delete the row.
If the user later adds the same reaction again, a new row with a new `hash` is
created. The earlier row remains unchanged.

A partial unique index permits at most one active record for the same
(message, user, emoji, reaction type), while allowing any number of removed
historical records for that identity.

No field attributes a removal to a moderator or the reacting user. Discord
does not provide reliable actor attribution for the reaction-removal event, so
Robo-Pope records only that the reaction was removed.

The old schema stored one current-state row with a deterministic `hash` and a
`timestamp` that represented the parent message's creation time. Migration
preserves that old timestamp as `message_timestamp`, retains the old hash as the new record's primary key, and converts each
existing row into an active reaction record.
Its `added_at` remains `NULL`; migration must not misrepresent the message
timestamp as the reaction-add timestamp.

Discord's REST reaction-user listing supplies the current users but not
individual add timestamps. Historical indexing therefore creates active
records with unknown `added_at`. Only live Gateway observations can populate
the observation timestamp for an addition.

## Historical indexing algorithm

The indexer enumerates guild channels, active threads, and archived threads accessible to the bot. A forum post is a thread and is indexed as its own channel.

For each channel or thread:

1. Request up to 100 messages, newest first.
2. In one immediate SQLite transaction, determine which message IDs existed before the batch started.
3. Insert metadata and the original content revision for every message not already indexed.
4. Pass the pre-insertion existence flags to the channel's boundary detector.
5. When the detector requests more history, fetch the next page using the oldest message ID from the previous page as the `before` cursor.
6. Stop at a confirmed contiguous indexed boundary or when Discord returns no more history.

The database transaction returns the original existence flags before inserting the page. This is essential: after insertion, every message in that page would appear indexed and the indexer would lose the information needed to detect gaps.

### Contiguous boundary detection

The logical order is chronological, oldest to newest. A clean boundary has this pattern:

`Indexed, Indexed, Indexed, Not indexed, Not indexed, Not indexed`

Discord returns messages newest to oldest, so the same pattern arrives in reverse:

`Not indexed, Not indexed, Not indexed, Indexed, Indexed, Indexed`

The boundary detector carries its state across page boundaries.

- Before seeing an indexed message, unindexed messages are expected.
- Once an indexed message is encountered, an older unindexed message is a discontinuity.
- A clean-looking boundary is provisional until the next older page confirms that the indexed run continues.
- If that older page is mixed or unindexed, the candidate is rejected and the detector continues looking further back.
- After a discontinuity, indexing continues until a complete older page is already indexed. Only that full indexed run confirms the boundary.
- An empty API response or a short final page means the accessible history has been exhausted.

This prevents a message inserted by the live Gateway handler from making the indexer stop while older messages are still missing. It also detects discontinuities spanning two adjacent batches.

## Live Gateway ingestion

- Message create: insert metadata and initial content, if the message ID is new.
- Message update: append the updated content as a revision. When a cached old copy exists for a previously unseen message, record it first as the original content. Otherwise, the current content is the only version Discord has supplied.
- Message delete: mark the metadata row deleted when it is already known.
- Reaction add: create an individual reaction record, with the time the bot observed the event.
- Reaction remove: update the matching active reaction record by setting `removed` and `removed_at`. Never delete the historical record.
- If the parent message is not yet indexed, hydrate it from the event's cached message or fetch it before writing the reaction record.
- Discord does not reveal who initiated a reaction removal; no user or moderator attribution is stored.

The Gateway listener is active while historical indexing runs. Both paths share the same database and all SQL values are parameter-bound rather than interpolated into SQL strings.

## Failure handling and limitations

A failure listing one guild or indexing one channel is logged; the other guilds and channels continue.

The bot can only index channels and threads it can access and for which Discord permits message-history retrieval. Private thread enumeration is permission-limited.

Discord does not provide a historical message edit log or deletion log. Edits and deletions are preserved only when the bot observes their events. If the bot was offline, the REST history contains the current message state, not all prior edits or deleted messages.

## Test coverage

The message-indexer tests are part of the crate's existing `src/tests` module and run with the normal Cargo test suite.

Coverage includes:

- Clean, empty, patchy, and cross-page index boundaries.
- The live-message race condition.
- Atomic batch existence checks and inserts.
- Idempotent message ingestion.
- Append-only revision history and latest-revision selection.
- Same-timestamp revision identities.
- Append-only reaction-addition records, in-place removal tombstones, repeated add/remove cycles, active-event idempotency, and exact user/emoji/reaction-type matching.
- Nullable addition timestamps for historical REST observations, with no invented timestamps.
- Reaction-history migration from the previous hash-keyed current-state table, including preservation of legacy hashes and message timestamps.
- Reaction-history persistence after close/reopen and hostile reaction fields stored as bound data.
- Deletion tombstones preserving content history.
- Concurrent historical/live writes.
- SQLite persistence after close and reopen.
- Hostile message text and metadata strings to verify they remain data, not executable SQL.
