# Application Structure Refactor

**Status:** Planned  
**Target branch:** `rewrite/rust`

## 1. Goal

Refactor the runnable Robo-Pope demo so that `src/main.rs` is primarily application startup and orchestration, while command definitions and demo-specific message-indexing integration live in small, clearly owned modules.

The refactor must preserve the current behavior and public framework APIs. It is an organization and separation-of-responsibilities change, not a redesign of the command, Page, Modal, or message-indexing systems.

The desired result is straightforward:

- `src/commands/mod.rs` is the single, explicit entry point for registering application commands.
- `src/commands/test.rs` owns the `/test` demo command and the Page and Modal definitions it uses.
- An application-owned indexing module contains the demo's Serenity Gateway-to-message-indexer integration.
- `src/main.rs` constructs the application, initializes its modules, synchronizes commands, configures the Discord client, and starts it.
- The existing command-registration structure test is moved out of the bottom of `main.rs` into the existing test-suite directory, without inventing command-execution tests.

## 2. Explicit non-goals

This refactor must not:

- Redesign the command API, command registry, command dispatch, or audit system.
- Change the Page or Modal APIs, their registration lifecycle, or their query/render behavior.
- Change button APIs or component callback behavior.
- Redesign framework error handling or introduce a new error-handling abstraction.
- Rewrite, duplicate, or move the reusable library message-indexer implementation.
- Add automatic command discovery or module loading.
- Add tests that simulate command execution merely for coverage.
- Change database schemas, persistence semantics, Discord intents, command synchronization semantics, or runtime behavior unless a concrete issue is discovered that prevents the refactor.
- Introduce additional layers, traits, registries, or configuration systems without a demonstrated need.

## 3. Source constraints and current behavior

Before editing, inspect the current `rewrite/rust` source and follow its actual APIs. This spec describes the intended organization, not permission to guess at implementation details.

### 3.1 Commands and demo UI

The current demo registers three related pieces:

1. The `framework-demo` Page.
2. The `framework-demo-modal` Modal.
3. The guild-scoped `/test` slash command.

The slash-command callback intentionally queries the already-registered Page through:

```rust
ctx.app.pages.query::<DemoData>("framework-demo")?
```

It then renders that Page with invocation-specific data and edits the deferred interaction response.

This is intentional. Page definition/registration and later Page lookup/rendering are distinct operations. Preserve this lifecycle and the existing API. Do not replace the query with a newly constructed Page, remove the registry, or otherwise collapse the distinction.

The Page and Modal are part of the demo command feature and should be initialized alongside its command registration.

### 3.2 Command initialization

Command modules are manually declared and initialized. There is no automatic discovery.

`commands/mod.rs` must be the one place that declares command modules and calls their initialization functions. Adding a future command should require an explicit module declaration and explicit initialization call there.

The current demo has one command module, `test.rs`. Its initializer should register its associated Page, Modal, and command in the correct order. The exact function signature should follow the current App and database types.

### 3.3 Message indexing boundary

The reusable message-indexing implementation currently lives in the framework library at `robo_pope::app::message_indexer`. It includes the database, historical indexer, conversion helpers, and message/reaction persistence operations. Keep that library functionality where it is.

What is application-specific is the demo's Serenity Gateway integration: handling Ready, Message, MessageUpdate, MessageDelete, MessageDeleteBulk, ReactionAdd, and ReactionRemove events; invoking the reusable indexer/database operations; and reporting indexing errors.

Extract that integration into a small application-owned module, for example `src/indexing.rs`. This is an organizational extraction of the existing event-handling glue. Preserve its current behavior, ordering, fallbacks, and error handling. Do not redesign the reusable indexer or create a second indexing abstraction.

The normal interaction event must continue to be dispatched to `app.dispatch_interaction(...)`. Indexing extraction must not interfere with command, Page, or Modal interaction routing.

### 3.4 Main's remaining responsibility

After the refactor, `main.rs` should remain responsible for application composition and startup:

- Load environment configuration and the Discord token.
- Construct the concrete demo database and framework stores.
- Construct `App<DemoDatabase>`.
- Parse and validate the configured demo guild ID.
- Initialize the command modules through `commands::...`.
- Synchronize the registered commands and report synchronization failures.
- Configure Gateway intents and construct/start the Serenity client.
- Connect the event handler to the App and the application indexing integration.

Do not turn `main.rs` into an empty forwarding layer. Startup orchestration belongs there.

## 4. Target module organization

The intended structure is:

```text
src/
  main.rs
  commands/
    mod.rs
    test.rs
  indexing.rs
  tests/
    ...
    demo_command.rs
```

This is the target organization, not a requirement to create unrelated modules.

### 4.1 `commands/mod.rs`

- Declare `mod test;`.
- Expose one command-initialization entry point for the application.
- Call each command module's initializer explicitly.
- Keep initialization order explicit.
- Do not use filesystem scanning, macros, dynamic registration, or implicit discovery.

### 4.2 `commands/test.rs`

Own the demo feature's registration code and its associated demo Page/Modal data types where appropriate:

- `DemoData`.
- `DemoForm`.
- Demo Page registration.
- Demo Modal registration.
- `/test` command registration.
- A single initializer that registers the Page, Modal, and command.

The command callback must continue to defer promptly, query the registered Page by its existing identifier, render it with the current invocation data, and edit the original response.

Keep the Page's existing components and callbacks functionally unchanged. Keep the Modal's existing typed submission behavior unchanged.

The concrete `DemoDatabase` remains the App's application-owned database type. Do not introduce a new database abstraction merely to move the registration functions.

### 4.3 `indexing.rs`

Own the demo-specific integration between Serenity Gateway events and the library message indexer.

Move the existing event-related indexing helpers and their associated startup behavior out of `main.rs` into this module. Keep the implementation as close to the existing code as practical; this is not an opportunity to rewrite its logic.

The module may expose a small handler/state type or focused functions, whichever fits the existing event-handler structure with the least complexity. Do not create a generalized event framework.

Keep using `robo_pope::app::message_indexer` for the underlying indexing operations. Do not move or fork that library module.

### 4.4 Test placement

Remove the demo command-registration test from the bottom of `main.rs` and place it in the existing `src/tests/` test-suite directory, following the repository's existing test organization.

Because the test verifies binary/demo registration code, preserve its ability to exercise that code in the binary's test target. If necessary, wire the test file into the binary test target explicitly rather than moving demo-only code into the framework library just to make the test compile.

Keep the test's purpose narrow: verify that the demo registers the expected slash-command definition and guild scope. Do not invoke the command callback or simulate a Discord interaction.

Do not add new command-execution tests. Existing command API and dispatch tests remain authoritative for framework behavior.

## 5. Implementation phases

Use the same disciplined phase structure that worked well for the command API implementation: establish the current contract, make one coherent change at a time, run the relevant existing checks, then perform a separate regression review.

### Phase 1: Baseline and source mapping

- Re-read `main.rs`, the command API, Page/Modal registration APIs, message-indexer API, and existing test organization on the target branch.
- Identify the exact code and dependencies that belong in `commands/test.rs`.
- Identify the exact Gateway indexing integration that belongs in `indexing.rs`.
- Record the existing startup sequence, Gateway event behavior, command synchronization behavior, and relevant test commands.
- Resolve any mismatch between this spec and the current source before changing code.

**Exit condition:** The extraction boundaries are clear, and no proposed change requires altering framework APIs.

### Phase 2: Extract command registration

- Create `src/commands/mod.rs` and `src/commands/test.rs`.
- Move the demo Page, Modal, and slash-command registration into the test command module.
- Have the test command module expose one initializer that registers all three in the correct order.
- Have `commands/mod.rs` explicitly declare and initialize the test command module.
- Replace the direct registration calls in `main.rs` with the centralized command initialization call.
- Preserve the existing Page query/render lifecycle and all demo component behavior.

**Verification:** Compile the binary and run the existing relevant command, Page, and Modal test suites. Do not add command-execution tests.

### Phase 3: Extract application indexing integration

- Create the application-owned indexing module.
- Move the existing demo-specific Gateway indexing helpers and startup/indexing state into it.
- Make the Serenity event handler delegate indexing-related events to that module.
- Keep interaction dispatch in the event handler and preserve its existing behavior.
- Keep the reusable `robo_pope::app::message_indexer` implementation and API unchanged.
- Preserve all current event cases, message hydration behavior, pre-edit preservation, deletion handling, reaction identity handling, historical indexing startup, and error reporting.

**Verification:** Run the existing message database, message indexer, and reaction-history test suites, plus the full test suite. Do not create duplicate tests for unchanged library indexer behavior.

### Phase 4: Move the demo registration test

- Move the existing `demo_registers_test_as_a_guild_scoped_slash_command` test out of `main.rs`.
- Place it under `src/tests/` using the repository's established test organization.
- Keep it testing registration metadata only: command count, command type, name, scope, and description.
- Wire it to the binary test target if needed so it tests the actual demo registration function.
- Remove the inline test module from `main.rs`.

**Verification:** Run the specific moved test and the existing command API test suite. Confirm no duplicate test remains.

### Phase 5: Main cleanup and integration verification

- Remove imports and definitions that moved to the new modules.
- Keep `main.rs` focused on composition, initialization, synchronization, and startup.
- Confirm module initialization occurs before command synchronization.
- Confirm the same configured guild scope is used.
- Confirm the same database files, Gateway intents, and event behavior remain in effect.
- Run formatting, all test targets, Rust documentation tests, and the repository's documented build checks.

## 6. Regression and adversarial review

After the phases pass, review the diff independently rather than assuming that a successful build proves behavior was preserved.

Check for:

- Missing or reordered Page, Modal, or command registration.
- Accidental changes to Page registry query/render behavior.
- Changed command scope or synchronization order.
- Missing Gateway event cases.
- Historical indexing no longer starting on Ready, or starting more than once.
- Message edits losing their pre-edit/original content behavior.
- Reaction events no longer hydrating a missing parent message.
- Reaction emoji values or add/remove semantics changing.
- Message deletions no longer being recorded.
- Interaction dispatch being dropped, duplicated, or routed through indexing code.
- Changed Gateway intents or database paths.
- New unnecessary abstractions, duplicated logic, or unrelated API changes.
- Tests that accidentally exercise only a copy of the registration logic rather than the real demo initializer.

Only fix issues demonstrated by the source or tests. Do not add speculative production complexity.

## 7. Final acceptance criteria

The refactor is complete only when:

1. `commands/mod.rs` explicitly declares and initializes command modules.
2. `commands/test.rs` owns the demo Page, Modal, and `/test` command registration.
3. The demo command still queries and renders the already-registered Page through the existing public API.
4. `main.rs` performs startup orchestration and calls the centralized command initializer.
5. Demo-specific Gateway indexing integration is separated into an application-owned module.
6. The reusable library message-indexer implementation remains in the library and is not redesigned or duplicated.
7. All existing Gateway indexing behaviors are preserved.
8. The existing demo command-registration test is moved into the existing test-suite directory and still tests the real registration code.
9. No command-execution tests are added.
10. No command API, Page API, Modal API, button API, or framework error-handling redesign is included.
11. Existing tests and repository build/documentation checks pass.
12. The final report identifies the files changed, the checks run, their results, and any remaining limitations.

## 8. Completion report

At completion, compare the delivered changes against every acceptance criterion above. Report concrete evidence from the diff and test/build output. Do not claim success based only on compilation, and do not silently expand the scope if an unrelated issue is discovered.
