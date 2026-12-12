# Error Handling and Developer Diagnostics

**Status:** Planned  
**Target branch:** `refactor/application-structure`  
**Prerequisite:** Fluent Button builder is implemented and its test suite passes.

## 1. Goal

Give Robo-Pope one consistent way to report framework warnings and errors to the application developer, with structured information that identifies where an event originated and, when it came from a Discord interaction, where and how it was invoked.

The first concrete use case is the default execution installed by `Button::new(id)`. If somebody clicks a Button whose execution has not been replaced, the developer should receive a warning that identifies the Button declaration and the actual interaction. The warning must not be a vague line such as "unimplemented button clicked".

The same reporting interface should allow application code to emit its own warnings. Framework errors and warnings must remain distinguishable, and reporting must not silently swallow the original error.

This is a new task. It does not retroactively expand the strict scope of the Button builder change.

## 2. Current implementation baseline

The current branch has these relevant properties:

- `src/app/error.rs` re-exports `anyhow::{Context, Error, Result}`. There is no framework diagnostic type, warning type, or configurable reporting hook.
- `AppHandler` catches errors returned by `App::dispatch_interaction` and prints them with `eprintln!`. This is currently the only general interaction-routing error report.
- `Execution<T, I, D>` stores an execution ID and a callback closure.
- `ExecutionRegistry` stores type-erased callbacks keyed by definition ID and execution ID. Frame-generated callbacks are stored separately against the serialized data that generated them.
- Page registration walks the component tree and registers each execution. Frame executions are registered when the Frame is expanded during rendering.
- The persistent `RoutingRecord` contains only the routing hash, definition ID, execution ID, and serialized Page/Modal data.
- The interaction router resolves that record before invoking the callback. It therefore knows the definition ID and execution ID at dispatch time.
- `Ctx` retains the original Serenity interaction and already exposes user, guild, and channel IDs. Component interactions also contain the source message ID.
- The default Button execution currently returns an ordinary `anyhow` error identifying its Button ID. It does not retain declaration location or structured invocation context.
- The project does not currently depend on a logging facade. Gateway-ready output and indexing errors use `println!` / `eprintln!`.

These are the seams to extend. Do not introduce a parallel event-dispatch system.

## 3. Required concepts

### 3.1 Diagnostic

A diagnostic is a report intended for the developer. It is not the same thing as an application callback error.

A diagnostic must have:

- Severity: at minimum `Warning` or `Error`.
- Stable code/category: for example `unimplemented_button`, `interaction_execution_failed`, or `interaction_routing_failed`.
- Human-readable message.
- Emission timestamp.
- Optional source location.
- Optional execution/invocation context.
- Optional underlying error information.

The diagnostic should be structured data first. Human-readable formatting belongs to the default reporter, not to the code that creates the diagnostic.

### 3.2 Source location

Represent source location with owned or safely retainable fields:

- File path.
- Line.
- Column.

Capture the call site, not the location inside Robo-Pope's constructor implementation. Use `#[track_caller]` and `std::panic::Location::caller()` where appropriate.

For an unimplemented Button, the primary source location is the `Button::new(...)` declaration that created the placeholder. Replacing the execution with `set_execution` must not overwrite that declaration location. A separate callback-definition location may be retained later for ordinary callback failures, but it must not replace the component declaration location.

### 3.3 Invocation context

For an interaction-driven diagnostic, retain the fields that are actually available:

- Page or Modal definition ID.
- Execution ID / Button ID.
- Interaction ID.
- Interaction kind.
- Guild ID, when present.
- Channel ID, when present.
- Message ID, when present.
- User ID, when present.
- Diagnostic emission timestamp.

Unavailable values must remain absent. Do not fabricate guild, message, or user values for interaction types that do not provide them.

Do not include interaction tokens, credentials, or arbitrary user message contents in diagnostics by default.

### 3.4 Diagnostic reporting hook

Applications must be able to receive diagnostics without scraping console text.

Provide one configurable application-level reporting hook. A simple synchronous callback or a small sink trait is sufficient; do not introduce a plugin system or a generalized event bus.

Requirements:

- The default reporter writes useful, formatted output to stderr.
- An application can replace the default reporter with its own handler, such as a logger or monitoring integration.
- Cloned `App` handles share the same reporter.
- The reporter must not panic across the framework boundary. A reporter panic must not replace or hide the original application/framework error.
- A warning-emission API must be available to application code, with a call-site location captured for direct warning calls.

No new logging dependency is required for the initial implementation. The configurable hook can be adapted to an application's existing logging stack.

## 4. Default unimplemented Button behavior

The default execution remains a valid execution and continues to return a recognizable typed failure when invoked. Do not infer that an arbitrary error containing the word "unimplemented" is a placeholder.

Introduce a concrete marker error (for example, `UnimplementedButton`) with stable fields for the Button ID and declaration location. The marker must be downcastable from the existing `anyhow::Error` result.

When the error-reporting boundary receives this marker:

- Emit a `Warning`, not a generic `Error`.
- Use a stable diagnostic code such as `unimplemented_button`.
- Include the Button ID and declaration location.
- Include the Page ID, interaction IDs, guild/channel/message/user context available for the click.
- Preserve the marker error for the caller; reporting the warning does not turn a failed execution into success.

Do not put logging or diagnostic formatting inside the Button callback. The callback should produce the typed marker; the common reporting boundary classifies and reports it.

Do not add registration-time or render-time warnings in this task unless a separate requirement is approved. The required warning occurs when the default execution is actually invoked.

## 5. Where the metadata lives

Keep declaration metadata process-local. Do not change `RoutingRecord`, the SQLite schema, custom-ID derivation, or the Store trait.

The execution descriptor/registry is the appropriate owner:

1. `Button::new` captures its declaration location.
2. The Button's default Execution retains the marker and declaration metadata.
3. `set_execution` replaces the callback while preserving the Button declaration location in the Button's execution descriptor.
4. Static Page registration stores the callback and its metadata together in `ExecutionRegistry`.
5. Frame registration stores the callback and metadata together in the Frame entry keyed by execution and serialized Page data.
6. The router already resolves definition and execution IDs from the `RoutingRecord`. Pass this invocation context into `Ctx` or the internal diagnostic boundary when dispatching.
7. When the default execution returns its marker, the reporting boundary combines the retained declaration metadata with the runtime invocation context.

The metadata survives for the lifetime of the registered execution in the running process. After restart, Page/Modal registration recreates it from the source definitions. The durable Store remains responsible only for persistent routing identity and Page/Modal data.

Frame-generated Buttons must follow the same lifecycle. Their declaration location is the call site where the Frame's component definition creates the Button; runtime Page and interaction context is attached when the generated execution is dispatched.

## 6. Error-reporting boundary

Use one boundary for framework interaction dispatch rather than printing independently from each callback, component, or router branch.

The desired behavior is:

- `App::dispatch_interaction` continues returning the original `anyhow::Result`.
- Before returning an error, the common App-level boundary sends one corresponding structured diagnostic to the configured reporter.
- A recognized `UnimplementedButton` is reported as a warning.
- Other dispatch/execution failures are reported as errors, retaining the anyhow cause chain.
- Reporting happens exactly once for one dispatch attempt.
- `AppHandler` delegates to this boundary and must not print a duplicate copy.
- Direct callers of `App::dispatch_interaction` receive the original error even though the configured reporter has also been notified.

The reporting hook is synchronous and must not block on Discord API calls or perform interaction responses.

### Interaction responses are a separate concern

Do not make the diagnostic reporter decide what the Discord user sees. Developer reporting and interaction acknowledgement/recovery are separate responsibilities.

This task must not add public fallback responses, retry initial responses, or silently acknowledge interactions. User-facing handling for an unimplemented execution and for callback failures must be specified as a separate interaction-response policy. Until that is implemented, preserve the existing response behavior.

## 7. Public API direction

The exact names may be adjusted to match repository conventions, but the API should support these capabilities without requiring application code to depend on private internals:

- A public `Diagnostic` value with severity, code, message, timestamp, source, and optional context.
- A public severity type.
- A public source-location type.
- A configurable diagnostic handler on `App`.
- A direct warning-emission method on `App` and/or `Ctx`.
- A typed unimplemented-Button marker that can be recognized by the framework.

Illustrative usage:

```rust
let app = App::new(http, database, store)
    .with_diagnostic_handler(|diagnostic| {
        my_logger.emit(diagnostic);
    });

// From application code:
ctx.warn("The requested resource is approaching its quota limit");
```

The final API must use concrete public types and lifetimes appropriate to this repository. The example is an intent sketch, not a required exact signature.

## 8. Implementation phases

Use RED / GREEN / BLUE and F.I.R.S.T. tests. Preserve existing test suites; add focused tests for new behavior.

### Phase 1: RED — diagnostic contract tests

Add tests for:

- Diagnostic severity, code, message, timestamp, source, and context values.
- A custom reporter receives a warning exactly once.
- A custom reporter receives an error exactly once.
- Reporter configuration is shared by cloned App handles.
- A reporter panic does not replace the original dispatch error.
- Application code can emit a warning and the call-site source is retained.
- The default reporter formats a useful warning without leaking interaction tokens or message contents.

Use an in-memory test reporter. Do not assert against stderr text when the structured event can be inspected directly.

### Phase 2: RED — execution metadata and invocation context

Add tests for:

- `Button::new` captures the caller's file, line, and column rather than Robo-Pope's constructor line.
- `set_execution` preserves the original Button declaration location.
- Execution registration retains metadata alongside the callback.
- The router supplies the correct definition and execution IDs to invocation context.
- Component interaction context includes interaction, guild, channel, message, and user IDs.
- Missing optional values remain absent for DM/non-component interaction cases.
- Frame-generated Buttons retain their declaration location and receive the correct runtime Page and interaction context.
- A changed or missing execution remains an ordinary routing error, not an unimplemented-Button warning.

Tests must use deterministic test interactions and memory sinks. Avoid Discord network calls, wall-clock sleeps, and shared mutable global state.

### Phase 3: GREEN — diagnostic types and App reporter

Implement the minimal public diagnostic model, default stderr reporter, configurable handler, safe emission, and application warning API.

Keep `anyhow` as the callback/result boundary in this phase. Do not replace every existing `anyhow` call with a new framework error enum.

### Phase 4: GREEN — metadata retention and typed placeholder marker

Capture Button declaration location, retain it in the execution descriptor, and introduce the typed unimplemented marker. Preserve declaration metadata when `set_execution` replaces the placeholder.

Extend execution registry entries to retain metadata with both static and Frame-generated callbacks. Keep the existing routing identity and persistence behavior unchanged.

### Phase 5: GREEN — invocation context and common reporting boundary

Carry the resolved definition/execution identity into the invocation context. Implement the App-level reporting boundary so each failed dispatch produces exactly one structured diagnostic while the original error is still returned.

Classify the typed unimplemented marker as a warning and ordinary failures as errors. Remove duplicate printing from `AppHandler`.

### Phase 6: BLUE — integration and regression review

Refactor duplicated diagnostic construction/formatting only after behavior passes.

Verify:

- Existing execution registration and dispatch semantics remain unchanged.
- Frame callback reconstruction and cleanup remain unchanged.
- Page and Modal routing records remain byte/schema compatible.
- The reporter cannot swallow callback failures or cause duplicate reports.
- A warning has complete source and invocation metadata.
- No interaction response retry/fallback behavior was introduced.
- No logging or diagnostic work was placed in component rendering.
- No unrelated command auditing or message-indexing behavior changed.

### Phase 7: Documentation and verification

Document:

- Diagnostic severity and stable codes.
- How applications configure the reporter.
- How applications emit their own warnings.
- What context a diagnostic may contain.
- How the default unimplemented Button warning is produced.
- The separation between developer diagnostics and Discord user-facing responses.

Run formatting, all test targets, and documentation tests.

## 9. F.I.R.S.T. test requirements

All new tests must be:

- **Fast:** no network calls, sleeps, or unnecessary expensive setup.
- **Independent:** no execution-order dependence or shared mutable global state.
- **Repeatable:** deterministic values and in-memory reporters.
- **Self-validating:** assertions inspect structured data and side effects directly.
- **Timely:** tests are added in RED before the corresponding implementation.

Prefer pure diagnostic construction tests, an in-memory reporter, and the existing fake interaction/store fixtures. Test source location without hardcoding fragile absolute checkout paths; compare the captured line to a `line!()`-derived expected value.

## 10. Explicit non-goals

This task must not:

- Change callback signatures or the static/dynamic `Value` system.
- Redesign Page, Modal, Button, Frame, or command APIs unrelated to diagnostics.
- Change custom-ID derivation, `RoutingRecord`, Store interfaces, or persistence schemas.
- Introduce a global event bus, plugin discovery, or a generalized observability framework.
- Add automatic registration-time or render-time warnings for every placeholder Button.
- Send public Discord fallback responses.
- Retry an initial interaction response after acknowledgement.
- Put user-facing response policy inside the diagnostic reporter.
- Add tracing/log dependencies without demonstrating that the reporter hook is insufficient.
- Capture or report secrets, interaction tokens, or user-provided content by default.

## 11. Acceptance criteria

The task is complete only when:

1. Applications can receive structured warnings and errors through one configurable reporter.
2. Applications can emit their own warnings through a public API.
3. The default unimplemented Button produces a typed, recognizable warning diagnostic when invoked.
4. The diagnostic identifies the Button ID and original source file/line/column.
5. The diagnostic includes the Page and interaction context available at invocation.
6. Static and Frame-generated executions retain metadata correctly.
7. Each failed dispatch is reported once, and the original error remains available to callers.
8. `AppHandler` does not duplicate reports.
9. Existing Store schemas and routing identity remain unchanged.
10. Existing tests, all new F.I.R.S.T. tests, formatting, and documentation tests pass.
11. The final report lists concrete files changed, test commands and results, and any limitations.

## 12. Separate follow-up: user-facing interaction recovery

The developer diagnostic does not acknowledge the Discord interaction. A separate follow-up must define what the end user sees when an execution fails or is unimplemented.

That follow-up must consider initial response, deferred response, already-acknowledged response, follow-up, and failed HTTP response states. It must never assume a second initial response is valid after acknowledgement. Do not implement this policy as part of the diagnostic reporter.
