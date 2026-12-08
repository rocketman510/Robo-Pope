# Message Reaction History Red Phase

This document defines the failing tests for replacing the current-state
`message_interactions` table with per-addition reaction history.

## Data contract

Each observed reaction addition has its own durable row with:

- An XXH3-128 `hash` primary key unique to this individual addition.
- `discord_message_id`.
- `react_user_id`.
- `react_emoji_id`, retaining Unicode or custom emoji identity.
- `message_timestamp`, retained from the previous schema for compatibility.
- Nullable `added_at`.
- `is_super` and `is_like`.
- `removed`, initially false.
- Nullable `removed_at`.

`added_at` and `removed_at` are bot-observation timestamps, not timestamps
provided by Discord. REST snapshots do not expose individual reaction-add
times, so historical rows use `added_at = NULL`.

A removal updates the active row for the exact message, user, emoji, and
reaction type. It never deletes the row. A later addition creates a new row.
Duplicate delivery of an add while its corresponding reaction remains active
must not create a duplicate active row.

No removal actor or moderator attribution is stored.

## Required Red tests

The reaction test suite must prove:

1. A removal changes the existing row's `removed` and `removed_at` fields
   without changing its hash or deleting it.
2. Five add/remove cycles produce five distinct rows, all retained as removed.
3. Duplicate delivery of an active add is idempotent, while a genuine re-add
   after removal receives a new hash.
4. Removal updates only the matching user, emoji, message, and normal/burst
   reaction type.
5. Removing a reaction that is not active changes no rows.
6. Historical REST observations leave `added_at` unknown instead of copying
   the parent message timestamp.
7. Existing databases migrate their current-state rows into active historical
   records, preserving every stored association, the old message timestamp,
   and the legacy hash.
8. Reaction history survives closing and reopening the database.
9. Concurrent duplicate add delivery creates only one active row.
10. Untrusted emoji and user identifiers remain parameter-bound SQL data.

## Integration test

The opt-in live indexer integration test must verify that REST reaction
snapshots create active records with unknown `added_at`, and that a second
history scan does not duplicate those records. It must then exercise the
persistence boundary with a removal and later re-addition, verifying that the
original hash remains on the removed row and the later addition receives a new hash.

The existing test uses Discord HTTP calls but does not start a Gateway client.
Its lifecycle simulation therefore tests the database boundary, not the
Gateway transport itself. Gateway event dispatch remains covered separately.

## Red-phase boundary

These tests define the expected API and schema. The implementation has not
been changed in this phase. Compilation failures caused by the not-yet-added
reaction-history fields or removal timestamp parameter are intentional inputs
to the subsequent Green implementation; do not weaken the assertions to make
the current implementation pass.
