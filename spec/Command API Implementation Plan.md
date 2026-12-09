# Command API and Audit System: Implementation Plan

**Status:** Implemented on `feature/command-api` and merged into `rewrite/rust`. See §16 for delivered phases, verification evidence, integration notes, and explicit deferrals.

**Implementation branch:** `feature/command-api` (merged through PR #32).

**Current integration branch:** `rewrite/rust`.

**Primary goal:** Add a first-class Discord application-command system to Robo-Pope that makes it straightforward to define, register, synchronize, dispatch, and audit slash commands and context-menu commands. The design must preserve Discord's actual command model, fit the existing App, Page, Modal, registry, and Ctx architecture, and provide a durable foundation for future moderation features without prematurely implementing a guild-specific authorization system or database-defined custom commands.

---

## 1. Original goal

The command system must let an application developer define commands in ordinary Rust modules, register those definitions with an App, and synchronize the complete set of locally registered commands with Discord in a deliberate startup operation.

It must support Discord's distinct application-command types:

1. Chat input commands (slash commands).
2. User context-menu commands.
3. Message context-menu commands.

Each command definition must own its registration scope. A single synchronization operation must group definitions by scope and synchronize every applicable command type together. The API must not require a caller to pass one global scope that incorrectly applies to every registered command.

Command definitions must support Discord's native metadata and capabilities, including descriptions, options, subcommands, subcommand groups, default member permissions, invocation contexts, installation types, and localization where applicable.

When a command is invoked, Robo-Pope must dispatch it to the correct typed handler and persist an audit record containing the important immutable facts about the invocation. A message-context command must retain the identity of the selected message so future moderation records can refer back to it.

The implementation must use the existing framework architecture and must not duplicate Serde, Discord's command model, or the existing message indexer.

## 2. Explicit non-goals

The first implementation must not include:

- A custom guild permission or role-authorization engine.
- A server settings UI.
- Database-defined custom commands.
- Arbitrary executable Rust code stored in SQLite.
- A moderation module implementing bans, kicks, timeouts, or other actions.
- Activity entry-point commands.
- An elaborate command derive macro.
- A rewrite of the message indexer.
- An automatic HTTP request every time a command is locally registered.

These features may be considered later. Their likely requirements should not force premature implementation now.

---

## 3. Repository architecture and existing constraints

The original implementation was developed against `feature/message-indexer`, delivered on `feature/command-api`, and merged into `rewrite/rust`. Follow-on work must inspect the current `rewrite/rust` source rather than relying on an older feature-branch snapshot.

Relevant existing architecture:

- App<D> owns the concrete application database value and framework services.
- Pages and Modals have builder/definition types, registration methods, and immutable registered representations.
- PageRegistry<D> and ModalRegistry<D> use a type-erased registry pattern with shared ownership and typed downcasting.
- Ctx<D> already provides interaction response functionality, including reply, defer, edit, follow-up, and modal operations.
- The interaction router already dispatches Page/Modal-related interactions.
- The demo currently has message-indexing Gateway logic in its demo handler. Historical indexing and live message events exist in the demo, but that logic is not yet fully integrated as reusable framework behavior in AppHandler.
- The demo currently separates message history and routing persistence into different SQLite files.

Before implementation begins, re-read the current source and specs for these components. If their APIs have changed since this plan was written, update this plan before writing tests.

### 3.1 Existing message indexer behavior to preserve

The current message-indexing implementation covers historical indexing and live message events, including message creation, edits, deletion, bulk deletion, and reaction changes. Preserve its established behavior and schema.

Do not create another message-history implementation as part of command auditing.

The future audit record should store immutable references such as message ID, channel ID, guild ID, and author/user ID. The message indexer remains responsible for message content and message revision history.

A separate future phase may move reusable Gateway event handling from the demo handler into the framework's general event-handling architecture. That refactor must not be silently bundled into the first command implementation.

---

## 4. Discord command model

The public API must accurately model Discord's application commands.

### 4.1 Command types

#### Chat input

Discord command type CHAT_INPUT.

- Invoked through slash-command input.
- Has a name and description.
- Supports options.
- Supports subcommands and subcommand groups.
- Supports typed option values, choices, autocomplete, and applicable validation constraints.

#### User context menu

Discord command type USER.

- Invoked by opening the Apps menu on a user.
- Has a name.
- Does not have a description or an options tree.
- Receives the selected user as its target.

#### Message context menu

Discord command type MESSAGE.

- Invoked by opening the Apps menu on a message.
- Has a name.
- Does not have a description or an options tree.
- Receives the selected message as its target.
- Must expose the selected message's immutable identifiers and resolved information when Discord supplies it.

These are distinct command types, not three invocation modes of one slash-command builder. The public Rust API should therefore have distinct builders and typed execution inputs.

The special Discord Activity entry-point command type is outside the first implementation.

### 4.2 Command scope

Each command definition declares its own scope:

- Global.
- A specific guild.

Scope is part of the definition and is immutable after registration.

A global command and a guild command may have the same name and type. A user context-menu command and message context-menu command may also share a name because their Discord command types differ.

The registry's uniqueness key must reflect Discord identity: command type, name, and scope. It must not incorrectly reject commands merely because their names match while their types or scopes differ.

### 4.3 Common Discord metadata

Support the applicable Discord definition fields:

- Command type.
- Name and name localizations.
- Description and description localizations for chat-input commands.
- Options for chat-input commands.
- Default member permissions.
- Contexts.
- Integration types.
- NSFW flag.
- Registration scope.

The implementation must distinguish fields that are valid only for chat-input commands from fields that apply to context-menu commands. It must validate definitions before making HTTP requests.

### 4.4 Slash option tree

Represent options as a structured tree, not as one flat list.

Support the Discord option types:

- String.
- Integer.
- Number.
- Boolean.
- User.
- Channel.
- Role.
- Mentionable.
- Attachment.
- Subcommand.
- Subcommand group.

The model must be extensible for:

- Required/optional state.
- Choices.
- Autocomplete.
- String length constraints.
- Numeric minimum/maximum constraints.
- Channel-type restrictions.
- Nested subcommands and groups.

Respect Discord's structural constraints, including option-count limits, required-before-optional ordering, and the mutual exclusion of choices and autocomplete.

Do not implement unsupported or invalid option combinations and hope Discord rejects them. Validate them locally and provide useful errors.

---

## 5. Proposed public Rust API

The following is a target API sketch, not a final signature contract. The Red phase must refine names and types against the existing repository conventions before tests are committed.

### 5.1 Distinct builders

The public API should expose three distinct builders:

- ChatInputCommand
- UserCommand
- MessageCommand

Shared metadata and registration behavior may use private/internal shared types. Do not force developers to navigate methods that are invalid for their command type.

### 5.2 Example slash command

    app.chat_input_command("ping")
        .description("Replies with pong.")
        .scope(CommandScope::Global)
        .on_execute(|ctx| async move {
            ctx.reply("pong").await?;
            Ok(())
        })
        .register(&app)?;

### 5.3 Example message context-menu command

    app.message_command("Ban Message Author")
        .scope(CommandScope::Global)
        .on_execute(|ctx, message| async move {
            // The selected message is the source of the target identity.
            // A future moderation implementation can retain message,
            // channel, guild, and author IDs in its action record.
            Ok(())
        })
        .register(&app)?;

### 5.4 Example user context-menu command

    app.user_command("Inspect User")
        .scope(CommandScope::Global)
        .on_execute(|ctx, user| async move {
            Ok(())
        })
        .register(&app)?;

### 5.5 Registration lifecycle

Follow the Page/Modal lifecycle:

1. Create a mutable builder.
2. Configure it.
3. Consume it with register(&app).
4. Receive an immutable registered-command handle.
5. Store the definition in the App-owned command registry.

The builder must not remain mutable after registration. The returned registered handle should expose useful read-only metadata and identity, not builder mutators.

Registration is local. It must not call Discord or require a working HTTP token.

Use the existing App factory and type-inference conventions where possible. Avoid an awkward API that requires constructing a builder from App and then redundantly supplying App in a way that contradicts the existing patterns.

### 5.6 Callback and typed input design

Callbacks must be asynchronous and consistent with existing callback/future/error conventions.

- Chat-input handlers receive a command context and typed option data.
- User context-menu handlers receive a command context and a typed selected-user target.
- Message context-menu handlers receive a command context and a typed selected-message target.

Do not expose raw Serenity interaction structures as the only public API. Provide typed framework inputs while retaining an advanced escape hatch to the underlying interaction where appropriate.

Autocomplete is a distinct interaction type and should be designed for, but can be implemented after ordinary execution works.

---

## 6. Registry and synchronization design

### 6.1 Local registry

Add a CommandRegistry<D> alongside the existing Page and Modal registries.

It must:

- Own registered command definitions.
- Preserve each definition's command type and scope.
- Reject duplicate Discord identities within the same scope.
- Permit same-name commands when their type or scope differs.
- Expose read-only snapshots for synchronization and introspection.
- Keep callback storage safe for concurrent dispatch.
- Avoid making network calls during registration.

### 6.2 One synchronization entry point

The intended public operation is conceptually:

    app.sync_commands().await?;

There must not be one caller-supplied global scope argument. Every registered definition already knows its scope.

Synchronization must:

1. Take a stable snapshot of registered command definitions.
2. Group definitions by their declared scope.
3. Include all command types for each scope.
4. Convert the definitions to Discord API command payloads.
5. Bulk-overwrite each managed scope.
6. Return structured errors identifying the scope and failure.

Global definitions are sent to the global command endpoint. Each guild scope is sent to its corresponding guild command endpoint.

### 6.3 Bulk overwrite semantics and ownership

Discord bulk overwrite replaces the complete application-command collection for that scope. It can remove commands that are not included in the request, including commands of other application-command types.

The initial implementation assumes Robo-Pope owns every command in every scope it bulk-overwrites. This ownership assumption must be explicit in documentation.

The synchronization implementation must not accidentally omit one command type when constructing a scope's desired command list.

A future system may load database-backed custom command definitions into the desired command collection before synchronization. Arbitrary Rust callbacks must not be serialized into SQLite.

### 6.4 Empty and removed scopes

A scope with zero current local definitions may still contain stale remote commands from an earlier run. Synchronization therefore needs a way to know which scopes Robo-Pope manages, even if their last local definition has been removed.

The plan must evaluate a minimal managed-scope record or equivalent explicit configuration. Do not silently assume that iterating current command definitions is enough to clear old commands from now-empty scopes.

### 6.5 Incremental operations

Do not implement per-command synchronization in the initial milestone. Local registration followed by explicit startup bulk synchronization is the initial model.

Document the future possibility of individual create/upsert, edit, and delete operations for dynamically created commands. Those operations must preserve ownership boundaries and must not be confused with local builder registration.

---

## 7. Interaction dispatch

Integrate command dispatch with the existing interaction routing architecture.

Route at least:

- Chat-input command execution.
- User context-menu command execution.
- Message context-menu command execution.

Keep command dispatch separate from Page/Modal component routing internally where their interaction semantics differ, but integrate them under the App's central interaction dispatch entry point.

The dispatcher must:

1. Identify the incoming command type and identity.
2. Find the matching registered definition.
3. Validate and extract the typed input.
4. Record the invocation audit entry before running the callback.
5. Execute the callback.
6. Record the execution outcome.
7. Return useful errors for unknown commands, malformed options, and callback failures.

The framework must correctly handle Discord-resolved user, role, channel, and message data. Do not assume all target data is present in the same location for every command type.

Autocomplete should eventually dispatch to the matching option's autocomplete handler rather than the normal command execution callback. It is not required for the first end-to-end milestone.

---

## 8. Serde boundary

Do not reimplement Serde.

Use Serde for Rust data serialization/deserialization where it is appropriate. Use Serenity for Discord interaction and API types.

Robo-Pope is responsible for the adapter between Discord's option representation and developer-defined typed arguments:

1. Read Discord's option tree.
2. Validate the supplied values against the registered option definition.
3. Resolve entity IDs using Discord's resolved data.
4. Convert the values into the Rust argument representation.
5. Use Serde where it provides a clean and safe conversion boundary.

Serde does not itself understand Discord option semantics, requiredness, subcommands, or resolved entity maps. Those are the command adapter's responsibility.

Do not introduce a derive macro until explicit typed option definitions and a conversion layer have demonstrated a real need for one.

---

## 9. Command audit persistence

Command invocation logging is a framework responsibility. It must not depend on every command author remembering to write a log entry.

Keep invocation facts separate from the actions a command may perform.

### 9.1 Invocation record

A command invocation record should preserve at least:

- Discord interaction ID (unique identity).
- Discord application command ID, where supplied.
- Command name.
- Command type.
- Invocation scope/guild ID, where applicable.
- Channel ID, where applicable.
- Invoking user ID.
- Invocation timestamp.
- Submitted option data in a structured representation.
- Selected target user ID, when applicable.
- Selected target message ID, when applicable.
- Actor role IDs and effective permissions where available and useful for historical explanation.
- Final execution status.
- Completion timestamp.
- A safe error classification/code when execution fails.

Use Discord snowflake IDs as strings or a suitable lossless integer representation. Do not store mutable display names as the authoritative identity of a user, role, channel, or guild.

Do not store transient or expiring data merely because it is available. Preserve immutable identifiers and facts that are useful for later administrative investigation.

### 9.2 Invocation and result lifecycle

Record the invocation before executing the handler. Then record the final outcome.

A callback failure must not erase the invocation.

The audit lifecycle must handle interruption/crash cases. A process that terminates after recording invocation but before recording completion should leave an identifiable incomplete/pending record rather than losing the invocation.

Do not silently overwrite an existing invocation or final result when the same Discord interaction ID is submitted again.

### 9.3 Moderation action records

A future moderation module can write a separate action record associated with the command invocation.

A moderation action should be capable of recording:

- Action ID.
- Invocation ID.
- Guild ID.
- Actor user ID.
- Target user ID.
- Action type.
- Reason.
- Source message ID, if invoked from a message.
- Source channel ID.
- Timestamp.
- Outcome/result.

Do not implement moderation actions in this command-system milestone. Define the relationship so that the future module can add it without redesigning invocation logging.

### 9.4 Database file and table boundaries

SQLite databases are files containing tables. Do not create one SQLite file per table or per command.

The current demo already separates message history and routing persistence into different files. Preserve the operational benefit of being able to reset/rebuild message history without destroying audit history or routing state.

The implementation phase must inspect the current database aggregate and choose the smallest compatible arrangement. The expected direction is a dedicated audit SQLite file/store, separate from the rebuildable message-history database and separate from the framework routing Store.

Do not casually place audit history in the message database: message history may be intentionally deleted and rebuilt, while audit history should survive that operation.

All SQL must use parameterized statements or the equivalent safe query API. Never construct SQL by interpolating user-controlled option strings, reasons, command arguments, IDs, or other input.

---

## 10. Message indexer relationship

The command audit system must not duplicate message history.

For a message context-menu command, persist the selected message's immutable identity in the invocation record. The future moderation action can reference that same message ID.

The message indexer remains the source of message content, revisions, deletion state, and reaction history.

The current demo's Gateway message event handling must be reviewed before integration. The existing implementation handles historical indexing and live message events in the demo handler, but reusable framework integration is a separate task.

A future integration phase should:

- Move or expose the reusable message-indexing event handling through the App's Gateway architecture.
- Avoid processing a Gateway event twice.
- Preserve historical backfill behavior.
- Preserve live creation, edit, deletion, bulk deletion, and reaction behavior.
- Keep message indexing independent from command audit storage.

---

## 11. Red phase: tests to write before implementation

The Red phase must write actual Rust tests against the intended public API before implementing the production API.

The tests are expected to fail to compile initially because the command and audit APIs do not yet exist. This is an intentional Red result. The tests must not be hidden behind ignore attributes, conditional compilation, or comments.

Before writing tests, inspect the current test conventions, imports, fixture helpers, async runtime, database test patterns, and existing test names. Adapt the tests to the actual crate layout rather than assuming module paths.

### 11.1 Definition and registration tests

Write tests proving:

1. A chat-input command can be constructed, configured, and registered.
2. A user context-menu command can be constructed, configured, and registered.
3. A message context-menu command can be constructed, configured, and registered.
4. Each registered definition retains its correct Discord command type.
5. Registration consumes the builder and returns an immutable registered handle.
6. Registration is local and does not make an HTTP request.
7. Duplicate command type + name + scope is rejected.
8. Same name with different command types is accepted.
9. Same name and type in different guild scopes is accepted.
10. Invalid names, descriptions, localizations, or incompatible metadata are rejected locally.

### 11.2 Option tree tests

Write tests proving:

1. Each supported Discord primitive option type can be represented.
2. Required and optional options are represented correctly.
3. Required options after optional options are rejected.
4. Subcommands can contain typed options.
5. Subcommand groups can contain subcommands.
6. Invalid nesting is rejected.
7. Choices and autocomplete cannot be enabled simultaneously.
8. Choice values match the declared option type.
9. String and numeric bounds are validated.
10. Discord option-count and structural limits are enforced.
11. Context-menu builders do not expose slash-only description/options methods.

### 11.3 Registry tests

Write tests proving:

1. Registered definitions can be looked up by command type, name, and scope.
2. A registry snapshot is stable while being used for synchronization.
3. Duplicate registration does not replace the original callback.
4. Concurrent reads/dispatch do not mutate registered definitions.
5. Registered metadata is read-only.
6. Empty managed scopes can still be represented for stale-command cleanup.

### 11.4 Synchronization tests

Use a mock HTTP/API boundary where possible. Do not make ordinary unit tests depend on a live Discord application.

Write tests proving:

1. One global slash command is sent to the global endpoint.
2. Global user and message commands are included in the same global bulk payload.
3. Guild-scoped commands are sent to their corresponding guild endpoints.
4. Commands are grouped by their own scopes, not by one global sync argument.
5. A scope's payload contains every locally registered command type in that scope.
6. A managed scope with no remaining definitions can be synchronized as empty to remove stale remote commands.
7. Registration makes no HTTP requests.
8. Synchronization makes only the expected bulk requests.
9. A failed scope synchronization returns a useful error and does not falsely report success.
10. One failed guild does not cause unrelated scopes to be silently reported as synchronized.
11. The generated payload respects Discord's command type and metadata restrictions.
12. The synchronization code does not accidentally submit only slash commands and erase context-menu commands.

### 11.5 Dispatch tests

Write tests proving:

1. Chat-input interactions dispatch to the matching slash handler.
2. User context-menu interactions dispatch to the matching user handler.
3. Message context-menu interactions dispatch to the matching message handler.
4. A message command receives the selected message and its immutable IDs.
5. A user command receives the selected target user.
6. Typed slash arguments are extracted correctly.
7. Missing required options are rejected.
8. Wrong option types are rejected.
9. Unknown command identities return a controlled error.
10. A callback's successful response works through the existing Ctx response mechanism.
11. Callback errors are propagated and audited.
12. Autocomplete is not accidentally sent through ordinary command execution.

### 11.6 Audit storage tests

Write tests proving:

1. Invocation records persist and can be retrieved.
2. Discord snowflake IDs round-trip without loss.
3. Guild, channel, actor, target-user, and target-message IDs persist correctly.
4. Structured options persist and round-trip.
5. Actor role IDs and permission snapshots persist when supplied.
6. Invocation timestamp and completion timestamp persist correctly.
7. Invocation is recorded before callback execution.
8. Failed callbacks still leave an invocation record.
9. An interrupted/pending invocation can be identified.
10. Duplicate interaction IDs are rejected or handled idempotently without overwriting original facts.
11. A final result cannot be silently rewritten by a duplicate completion.
12. Audit history remains available when the message-history database is reset.
13. Message-context invocations retain the source message ID independently of message content retention.

### 11.7 Security and adversarial tests

Write tests that attempt to break the storage and dispatch boundaries:

1. SQL injection-shaped strings in every text option are stored as data and cannot alter schema or query behavior.
2. SQL injection-shaped command names, reasons, and error text cannot alter SQL statements.
3. Very long option values are rejected according to Discord/API constraints or bounded application policy before persistence.
4. Unicode, null bytes where representable, quotes, backslashes, and newlines are safely handled.
5. Malformed serialized option JSON is rejected without panicking.
6. Unexpected or missing resolved Discord entities produce controlled errors.
7. A forged/mismatched target ID cannot cause the handler to use an unrelated resolved object.
8. An interaction from one guild cannot be dispatched to a guild-scoped command belonging to another guild.
9. A command registered in one scope cannot accidentally match a command of the same name in another scope.
10. Concurrent duplicate interactions cannot create contradictory audit outcomes.
11. A database failure while recording an invocation prevents execution if the framework's audit guarantee requires a durable record first; this behavior must be explicitly chosen and tested.
12. A database failure while recording completion does not erase the initial invocation and is surfaced for operational recovery.
13. User-controlled strings never become SQL identifiers, SQL fragments, or dynamically selected table names.
14. Error reporting does not leak bot tokens, authorization headers, or sensitive connection data.

For each discovered vulnerability, first add a failing regression test, then fix the implementation, then retain the test permanently.

### 11.8 Test execution and Red proof

After writing the tests:

1. Run formatting and compilation checks as appropriate.
2. Run the new test targets.
3. Confirm they fail for the intended missing API/behavior, not because of unrelated syntax mistakes, missing dependencies, or malformed test fixtures.
4. Record the exact failing command and failure category in this plan.
5. Commit the Red tests separately from the specification.
6. Do not begin Green implementation until the Red state is confirmed.

A compile-failing Red commit is expected for APIs that do not yet exist. It is not acceptable to claim a behavioral test passed when it never compiled.

---

## 12. Green phase: implementation plan

Implement only enough production code to make the Red tests pass, while preserving the repository's existing conventions and architecture.

### Green 1: command primitives

- Add the public command module.
- Implement the three distinct command builders.
- Implement common metadata and command scope.
- Implement option and subcommand tree types.
- Implement local validation.
- Add exports from the crate root.

Run the definition and option tests.

### Green 2: immutable registration and registry

- Add CommandRegistry<D> following existing registry patterns.
- Integrate it into App<D>.
- Implement consuming registration methods.
- Return immutable registered handles.
- Enforce uniqueness by command type, name, and scope.

Run registration and registry tests.

### Green 3: Discord payload conversion

- Convert registered definitions into Serenity command builders/API payloads.
- Ensure context-menu commands do not acquire slash-only fields.
- Ensure slash option trees map correctly.
- Keep Discord-specific conversion internal.

Run payload conversion tests.

### Green 4: scoped bulk synchronization

- Implement app.sync_commands().
- Group definitions by per-command scope.
- Include all command types in each scope.
- Track managed scopes sufficiently to clear stale commands.
- Return per-scope synchronization outcomes/errors.
- Document the bulk-overwrite ownership behavior.

Run mock synchronization tests.

### Green 5: typed interaction dispatch

- Extend App's central interaction dispatch.
- Add typed command contexts/targets.
- Implement slash option extraction.
- Implement user and message target extraction.
- Route each command type to its registered callback.
- Preserve the existing Page/Modal dispatch behavior.

Run dispatch tests.

### Green 6: audit storage

- Add an audit storage abstraction.
- Add a SQLite implementation.
- Use parameterized queries for all values.
- Keep audit persistence separate from rebuildable message history.
- Store invocation facts and execution results separately.
- Add migration/schema initialization behavior consistent with existing SQLite conventions.

Run audit persistence tests.

### Green 7: automatic audit integration

- Record invocation before executing the command.
- Record final outcome after execution.
- Preserve incomplete invocation records after interrupted execution.
- Surface persistence failures according to the chosen audit durability policy.

Run end-to-end dispatch/audit tests.

### Green 8: security hardening

- Run all adversarial tests.
- Fix each demonstrated vulnerability.
- Add regression tests for every fix.
- Review SQL statement construction and parameter binding manually.
- Review deserialization, resolved entity handling, ID/scope matching, concurrency, and error paths.

Run the complete test suite.

---

## 13. Goal verification after Green

After all planned Green work passes, restate the original goal:

> Add a first-class Discord application-command system that allows developers to define slash, user context-menu, and message context-menu commands in Rust; register them locally with App; synchronize all definitions in one deliberate startup operation grouped by each command's own scope; dispatch them through typed handlers; and durably audit important invocation facts, including selected message identity.

Then explicitly answer each question with evidence from tests and implementation:

1. Can a developer define all three Discord command types?
2. Are slash-only features restricted to slash commands?
3. Can commands have different scopes in the same App?
4. Does one synchronization operation correctly group and publish every command type by scope?
5. Does registration remain local and network-free?
6. Does bulk synchronization include all command types and correctly handle managed empty scopes?
7. Are typed callbacks dispatched correctly?
8. Does a message-context invocation preserve the selected message identity?
9. Are invocation facts persisted before execution?
10. Are failures and incomplete executions retained?
11. Can message history be reset without deleting audit history?
12. Does the implementation preserve existing Page, Modal, routing, and message-indexer behavior?

Do not simply say that the goal was achieved because tests pass. Compare the tests and actual implementation against every clause of the original goal.

If a requirement is not satisfied, explain the gap, write a regression test that demonstrates it, implement the missing behavior, and repeat verification.

---

## 14. Blue phase: adversarial implementation review

After the original goal is demonstrably achieved, perform a separate review as a skeptical maintainer and attacker.

Do not assume that passing planned tests means the implementation is correct.

Inspect the internal logic for:

- SQL injection and unsafe dynamic SQL.
- Incorrect SQLite parameter binding.
- Data loss during schema initialization or migration.
- Duplicate or conflicting interaction records.
- Incorrect command identity matching.
- Guild-scope isolation failures.
- Global/guild command overwrite mistakes.
- Accidental deletion of commands not owned by Robo-Pope.
- Empty-scope cleanup errors.
- Invalid Discord payload construction.
- Incorrect handling of resolved entities.
- Panics on malformed interaction payloads.
- Deserialization edge cases.
- Integer/snowflake truncation.
- Timestamp precision or timezone mistakes.
- Callback futures, locks, and deadlocks.
- Race conditions between registration snapshots and synchronization.
- Race conditions between duplicate interactions and audit writes.
- Partial failures across multiple scope synchronization requests.
- Audit records lost when callbacks fail or the process terminates.
- Sensitive data leaking into logs or error messages.
- Unbounded storage of user-controlled strings.
- Message-indexer and command-event double processing.

### 14.1 Required bug-finding loop

For every suspected bug:

1. Explain the suspected failure mode.
2. Write a focused test that would fail if the bug exists.
3. Run that test and establish whether the bug is real.
4. If it reproduces, fix the implementation.
5. Keep the regression test.
6. Run the focused test and relevant surrounding tests.
7. Repeat the review for related edge cases.

Do not add speculative production complexity for a bug that cannot be demonstrated or justified. Do not remove a test merely because the implementation makes it inconvenient.

### 14.2 SQL injection review

Treat every command option, reason, command name, target identifier, error string, and other interaction-derived value as untrusted input.

Verify that all user-controlled values are passed as SQL parameters. Table names and SQL structure must be static or selected from a closed internal enum, never interpolated from user input.

A test using a value such as:

    review'); DROP TABLE command_invocations; --

must prove that the string is stored literally and that the audit table remains intact and queryable.

This test is necessary but not sufficient: manually inspect every SQL query path as well.

---

## 15. Final acceptance criteria

The work is complete only when:

- The command API specification matches the implementation.
- All three ordinary Discord command types are supported.
- Builders expose only valid fields for their command type.
- Registration is local, consuming, and returns an immutable handle.
- Registry uniqueness follows Discord command identity and scope.
- Synchronization groups definitions by their individual scopes.
- Bulk overwrite behavior and ownership are documented.
- Dispatch uses typed inputs and correct target resolution.
- Invocation audit records are durable and retain immutable IDs.
- Message-context invocations retain selected message identity.
- Audit storage is isolated from rebuildable message history.
- All Red tests pass after Green implementation.
- Adversarial tests pass and every demonstrated bug has a retained regression test.
- Existing tests, documentation builds, and relevant live integration tests pass.
- The final review explicitly compares the delivered behavior with the original goal and reports any remaining limitations.

**Implementation authorization:** The user explicitly authorized implementation of this plan on `feature/command-api`. The implementation and review record below supersedes the original planning-only status.


---

## 16. Implementation completion record

This record describes the implementation delivered on `feature/command-api`. The original goal and constraints above remain authoritative.

### 16.1 Green phase disposition

| Phase | Status | Delivered behavior |
|---|---|---|
| Green 1: command primitives | Complete | Separate chat-input, user-context, and message-context builders; common metadata; typed option trees; local validation; public crate exports. |
| Green 2: registry | Complete | App-owned registry; consuming registration; immutable registered handles; uniqueness by command type, name, and scope; read-only snapshots; managed scopes retained after unregister. |
| Green 3: Discord payload conversion | Complete | Serenity command builders receive command types, localizations, permissions, contexts, installation types, NSFW state, and supported slash-option metadata. Context-menu definitions do not receive slash-only fields. |
| Green 4: scoped bulk synchronization | Complete | One sync entry point groups all registered command types by their own scopes, includes explicitly managed empty scopes, sends one bulk overwrite per scope, and reports each scope's result independently. |
| Green 5: typed interaction dispatch | Complete for ordinary execution | Chat-input, user, and message commands route to typed callbacks through App's central interaction dispatcher. Page/Modal routing remains in place. |
| Green 6: audit storage | Complete | Dedicated SQLite audit store, separate from message history and component/modal routing persistence; parameterized SQL; durable invocation identity and immutable target facts. |
| Green 7: automatic audit integration | Complete | Pending invocation is committed before callback execution; callback result is finalized afterward; audit insertion failure blocks callback execution; finalization failure is surfaced while preserving the pending invocation. |
| Green 8: security hardening | Complete for the reviewed attack surface | Runtime option/type/bounds/choice checks; resolved-entity and channel-type validation; command-scope isolation; snowflake validation; duplicate interaction protection; SQL parameterization and adversarial regression coverage. |

### 16.2 Implementation details confirmed during review

- Command identity is the tuple of Discord command type, name, and registration scope. A guild invocation is looked up using the guild in which the interaction occurred, then falls back to a global definition. It never searches another guild. This deliberately uses the interaction's guild ID rather than Serenity's command-registration guild ID.
- Synchronization captures command definitions and managed scopes under one registry read lock. This avoids combining definitions and ownership information from different registry states during concurrent registration.
- A failed bulk overwrite is recorded in that scope's result, and synchronization still attempts unrelated scopes. The caller can inspect each error or use `all_succeeded()`.
- The dispatcher verifies received option names and types against the registered tree, checks required values and supported constraints, rejects unresolved entity references, and checks a resolved channel's actual type against the option's configured channel types.
- Context-menu targets are resolved by Serenity using the submitted target ID. The framework exposes the selected message's ID, channel ID, guild ID, and author ID, and persists the immutable message identity in the invocation record.
- The audit database is separate from the rebuildable message database. The regression suite removes the message database and reopens the audit database to prove the invocation remains available.
- The audit store uses an interaction-ID primary key, parameterized SQL, a pending/succeeded/failed state, and guarded completion updates. Duplicate interaction IDs cannot overwrite the original invocation. Error classification does not persist callback error text that could contain sensitive runtime details.
- A failed initial audit write prevents the command callback. A failed completion write is surfaced and leaves the initial record pending for recovery/review.
- The command guide is linked from the mdBook table of contents and documents builder usage, audit setup, per-command scopes, bulk-overwrite ownership, option validation, response behavior, and known deferrals.

### 16.3 Retained regression and adversarial coverage

The command API tests exercise all three command types, typed slash input, nested subcommands, metadata/option validation, registry uniqueness, local registration, mixed-type synchronization, empty managed scopes, partial synchronization failure, target identity, and audit lifecycle.

Additional adversarial cases cover SQL-injection-shaped option/error data, duplicate and conflicting audit writes, malformed or mismatched option values, missing required options, unresolved and forged context-menu targets, cross-guild dispatch, disallowed resolved channel types, concurrent duplicate interactions, audit insertion failure, audit completion failure, and audit isolation from message-history deletion.

The HTTP-context tests also verify that `Ctx::reply()` from a command interaction uses the Discord command callback endpoint. Existing Page, Modal, and message-indexer tests remain part of the repository's normal test workflow.

### 16.4 Blue-phase findings and fixes

The separate review identified and corrected these demonstrated defects:

1. The interaction's registration guild was being used as the dispatch guild. Global commands invoked in guilds could consequently fail lookup. Dispatch now uses the invoking guild and falls back to global only after an exact guild lookup misses.
2. Serenity's current channel ID type is `GenericChannelId`, not `ChannelId`; command target and context handling now use the correct type at the boundary.
3. Resolved Serenity command data does not implement `PartialEq`; the public command input type no longer derives that unsupported trait.
4. Runtime command validation did not originally recheck the declared channel-type restriction against the actual resolved channel. That check is now performed before the callback.
5. The registry's definition and managed-scope snapshots could previously be taken under separate locks. They are now captured atomically for synchronization.
6. Audit snowflake validation now checks the unsigned 64-bit Discord ID domain rather than accepting arbitrary longer decimal strings.

These fixes are retained as code and test changes. SQL statements were manually reviewed and use parameter binding for values; user-controlled strings are not used to select tables or construct SQL fragments.

### 16.5 Explicit deferrals and limitations

These items remain outside the first end-to-end milestone, consistent with the plan's stated non-goals or staged requirements:

- Autocomplete option definitions can be published, but autocomplete callbacks are not implemented. An autocomplete interaction is rejected by the ordinary execution router rather than accidentally invoking a command's normal callback. The plan explicitly allows autocomplete execution to follow the initial ordinary-command milestone.
- Moderation action records, authorization policy engines, database-defined custom commands, Discord Activity entry-point commands, and incremental remote command create/edit/delete operations are not implemented.
- The demo keeps live/history message-indexing behavior separate from command audit storage. A reusable Gateway message-indexer integration/refactor remains a separate project; this command milestone does not duplicate message history or change its event processing.
- Synchronization uses the production Serenity HTTP transport and a mock transport for deterministic tests. The automated test suite does not make destructive live bulk-overwrite requests against a real Discord application. Operators must own the complete remote command collection for every scope they synchronize.

### 16.6 Goal verification

1. **All three command types:** Yes. Separate typed builders and callbacks are registered and dispatched.
2. **Slash-only features:** Yes. Context-menu builders do not expose slash descriptions/options; validation rejects incompatible definitions.
3. **Different scopes in one App:** Yes. Global and multiple guild scopes coexist in the registry.
4. **One sync operation by per-command scope:** Yes. The sync operation groups all command types, uses each definition's scope, and reports results per scope.
5. **Local registration:** Yes. Registration only validates and updates the in-memory registry; it does not call Discord.
6. **All command types and empty scopes:** Yes. Mixed-type payloads are tested, and managed empty scopes are submitted as empty arrays for stale-command cleanup.
7. **Typed callbacks:** Yes for ordinary slash, user, and message command execution.
8. **Selected message identity:** Yes. Message ID, channel ID, guild ID, and author ID are exposed and the relevant immutable IDs are audited.
9. **Audit before callback:** Yes. The pending audit insert completes before handler execution, and an insert failure blocks the callback.
10. **Failures and interruption:** Yes. Callback failure is recorded; a process interruption or failed finalization leaves a pending row; a completion-write failure is surfaced.
11. **Message-history independence:** Yes. Audit uses a separate database and a regression test proves it survives message DB removal.
12. **Existing framework behavior:** Page/Modal response routing and message-indexer behavior remain separate; the full repository workflow includes their regression suites.

### 16.7 Verification status

The feature implementation passed the repository workflow at commit `c77616a85a1c44011f857d36619cd1bf0592d822`: **236 tests passed**, including all-target tests and integration tests; Rust documentation tests, API documentation generation, and the mdBook user-guide build also succeeded. The completion-record commit `b9cd99694aab0be07932482c3aea74065b0c8fed` changed only this plan document.

The implementation was merged into `rewrite/rust` by PR #32, merge commit `182f57da1c607055738370ea73f35f7028fe8fe0`. The former workflow push filter omitted `rewrite/rust`, so merge-commit validation depended on the successful pull-request workflow. The post-merge integration commit adds `rewrite/rust` to the push trigger so direct commits to the integration branch receive the same test, rustdoc, API-doc, and mdBook checks.

### 16.8 Post-merge demonstration integration

The runnable binary registers a guild-scoped `/test` chat-input command that renders the existing framework showcase Page. It defers the initial command response before rendering, then edits that deferred response into the Components V2 message. The command therefore exercises the same central command dispatcher, audit lifecycle, and Page interaction routing exposed to library consumers.

The demo requires `DISCORD_GUILD_ID` and synchronizes only that guild scope. This is deliberately narrower than a global overwrite, but it still replaces all application commands in the configured guild. That guild must be dedicated to the demo or otherwise fully owned by it. The message Gateway events remain enabled for the message indexer; the privileged Message Content intent is required for indexing and is no longer used to recognize `/test`.

Production synchronization now resolves the current application ID through Serenity's authenticated current-application endpoint when the `Http` client does not already have one, then caches it on the shared client before issuing command overwrites. This is required because Serenity's global and guild command endpoints require that application ID; mock transport tests alone did not exercise this production precondition.

### 16.9 Post-merge verification

The integration branch's push workflow completed successfully at commit `78b4f5df4541355ce82cc02292043393aca33539` (GitHub Actions run [48250489703](https://github.com/rocketman510/Robo-Pope/actions/runs/48250489703)). All test targets compiled; the main suite passed **237 tests**, the additional test targets passed, Rust documentation tests passed, `cargo doc --no-deps` completed, and `mdbook build docs` completed. The new production-sync regression test verified that `sync_commands()` resolves and caches the application ID before making the guild command-overwrite request.

**Overall disposition:** The ordinary command API and durable audit milestone is implemented and integrated. Autocomplete callback execution and the separately listed future systems remain explicit deferrals, not hidden claims of completion.
