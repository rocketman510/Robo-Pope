# Interaction Failure Reporting

**Status:** Planned  
**Target branch:** `refactor/application-structure`

## 1. Goal

Provide one framework-level path for reporting failed Discord interaction executions to a configured developer channel.

When an execution fails, Robo-Pope must capture the interaction metadata and the complete `anyhow` error chain, render a diagnostic message through the ordinary Page system, and send that message to one configured Discord channel. The callback API remains unchanged.

This plan replaces the previous general-purpose diagnostic reporter proposal. It is specifically about centralized interaction failure reporting. It does not introduce a general warning/event system, a plugin system, or a new logging abstraction.

## 2. Required behavior

- Keep execution callbacks returning `anyhow::Result<()>`.
- Keep `.context(...)` as the existing way to add meaningful failure context.
- Handle failures centrally at the interaction dispatch boundary, covering commands, Buttons, select menus, Modal submissions, and every other supported interaction execution path.
- Capture an owned interaction snapshot before moving `Ctx` into the callback. Do not retain or clone the full `Ctx` or Serenity interaction.
- On callback failure, create one `InteractionFailureContext`, render the registered failure Page using that context, and send the resulting message to the configured diagnostic channel.
- Diagnostic reporting is additive. After the reporting attempt, propagate the original callback `anyhow` error through the normal dispatch result path so the existing AppHandler error output still runs.
- A failure in diagnostic Page lookup, rendering, or delivery must be logged separately. It must never recurse into the same reporting path or hide the original callback error; the original error must still propagate through normal dispatch.
- Do not send a second response to the originating interaction. The diagnostic is a separate message in the configured developer channel.
- Preserve existing frame cleanup behavior even when a callback fails.

## 3. Configuration

Use exactly one environment variable:

```text
ROBO_POPE_ERROR_CHANNEL_ID
```

It contains the Discord channel ID to which diagnostic messages are sent. No guild ID is required.

Parse and validate the value during application startup. A missing or invalid value must produce a clear startup configuration error. Do not silently disable reporting or defer discovering the configuration problem until the first interaction failure.

Do not add other environment variables for this feature.

## 4. Interaction failure context

Create one shared context type named `InteractionFailureContext`. Prefer one common type for all supported interaction kinds. Add specialized variants only if the existing interaction model makes a single representation genuinely inadequate.

The context should own the information needed to render a useful report:

- Interaction kind, such as command, Button, select menu, or Modal submission.
- Interaction ID.
- User ID, when available.
- Guild ID, when available.
- Channel ID, when available.
- Source message ID, when available.
- Page or Modal definition ID, when applicable.
- Execution ID, when applicable.
- The formatted `anyhow` error chain.
- Failure timestamp.

Unavailable values remain absent. Do not fabricate values for interaction kinds that do not provide them.

Do not include interaction tokens, credentials, or arbitrary user/message content.

Capture the snapshot before invoking the callback because the callback consumes `Ctx`. The snapshot must be sufficient for reporting without retaining the original interaction object.

## 5. Diagnostic Page

Create a dedicated module/file for the interaction failure Page and register it once during App initialization.

- Use the ordinary Robo-Pope Page definition, registration, lookup, rendering, and message-send pipeline.
- Use `InteractionFailureContext` as the Page data type.
- At failure time, retrieve the registered Page through the existing typed Page registry lookup, then render it with the captured context.
- Keep presentation and formatting inside the Page. The central error handler must not manually construct embeds, Components V2 layouts, or duplicate the Page's presentation logic.
- The Page should clearly identify the failed interaction, available invocation metadata, and full error chain.
- The failure Page must use a red visual accent if and only if the existing documented Page/component API provides one. Use that existing capability; do not invent new styling APIs or properties.
- Do not create a second diagnostic Page for failures that occur while reporting a failure.

The demo failure Button must use a red style if and only if the existing documented Button API provides one. Use that existing capability; do not invent new Button styling.

## 6. Dispatch and reporting boundary

Use one common boundary around interaction execution. Do not implement separate reporting logic in each Button, select menu, Modal, or command callback.

The intended flow is:

1. Resolve the interaction using the existing router and routing records.
2. Build an owned `InteractionFailureContext` snapshot from the interaction and resolved execution metadata before moving `Ctx` into the callback.
3. Invoke the callback using the existing signature and behavior.
4. If it succeeds, continue normally.
5. If it fails, attach the formatted error chain to the context.
6. Look up the registered failure Page, render it through the normal Page API, and send the rendered message to `ROBO_POPE_ERROR_CHANNEL_ID`.
7. After the reporting attempt, propagate the original callback `anyhow` error through the normal dispatch result path. This preserves the existing AppHandler error output whether diagnostic delivery succeeds or fails.
8. If any reporting step fails, log that reporting failure separately. Do not retry through the same reporting boundary or recursively report the reporting failure; never replace or hide the original callback error.

Keep the original callback error intact through the reporting attempt and return it as the dispatch result. A reporting failure is a separate error to log, not a replacement for the callback error.

The diagnostic send is independent of the source interaction's acknowledgement state. Do not add interaction acknowledgement, fallback response, retry, or follow-up behavior as part of this feature.

## 7. Compatibility constraints and non-goals

Do not change:

- Public callback signatures or the use of `anyhow::Result<()>`.
- How Buttons, select menus, Modals, commands, or other executions are declared.
- Existing `.context(...)` usage.
- Page/Modal routing persistence, custom-ID derivation, `RoutingRecord`, SQLite schema, or Store traits.
- Execution registration semantics, except for the minimum internal integration required to capture the already-available execution identity.
- Frame expansion, callback reconstruction, or frame cleanup semantics.
- Command auditing or message indexing.
- The existing Page system or its public API, except that the failure Page must use the APIs that already exist.

Do not introduce a generalized diagnostics framework, a new logging dependency, an event bus, or a second reporting mechanism.

Do not implement new red-accent styling if the current documented component API does not already provide it.

## 8. Implementation phases

Follow strict RED / GREEN / BLUE sequencing. Complete all RED work before beginning GREEN. Complete GREEN before BLUE. Documentation is the final phase.

### Phase 1: RED — contract tests

Write the tests first. They should fail because the required behavior does not yet exist. Do not add implementation code to make the tests pass during RED.

Use F.I.R.S.T. as the test-quality guideline:

- **Fast:** no real Discord network calls, sleeps, or unnecessary expensive setup.
- **Independent:** no shared mutable global state or execution-order dependencies.
- **Repeatable:** deterministic IDs, timestamps, and fixtures.
- **Self-validating:** assert observable structured values and effects, not vague log output.
- **Timely:** write the tests before the implementation they specify.

Add focused tests for these contracts:

**Configuration**
- The configured channel ID is read from `ROBO_POPE_ERROR_CHANNEL_ID` and valid values are parsed correctly.
- The test environment supplies the required variable; integration tests may assume it is present.
- The test suite and project-standard test targets must be runnable with `cargo test`.
- No additional environment variables are required.

**Failure context**
- The common `InteractionFailureContext` represents every supported interaction kind.
- Required metadata is retained accurately.
- Optional metadata remains absent when unavailable.
- The complete `anyhow` cause/context chain is retained in the report.
- The context contains no interaction token, credentials, or arbitrary user/message content.
- The snapshot is owned and remains usable after the callback consumes `Ctx`.

**Dispatch coverage**
- A failing Button execution is reported.
- A failing select-menu execution is reported.
- A failing Modal submission execution is reported.
- A failing command execution is reported.
- Every other supported execution route is covered by the same common boundary.
- A successful callback produces no diagnostic message.
- One failed callback produces exactly one reporting attempt.
- Existing frame cleanup still occurs after callback failure.

**Page integration**
- The failure Page is registered once during App initialization.
- The typed registry lookup retrieves the failure Page using `InteractionFailureContext`.
- The Page renders the supplied context through the normal Page rendering pipeline.
- The rendered message is sent to the configured channel, not the source interaction channel.
- The central handler delegates presentation to the Page rather than manually building a separate layout.
- Verify the failure Page uses a red visual accent when the existing documented Page/component API provides one; do not create or test a hypothetical styling API.

**Failure containment**
- After a successful diagnostic send, the original callback error still propagates through dispatch and the existing AppHandler error output still runs.
- Page lookup failure does not recursively invoke reporting; it is logged separately, and the original callback error still propagates.
- Page rendering failure does not recursively invoke reporting; it is logged separately, and the original callback error still propagates.
- Discord delivery failure does not recursively invoke reporting; it is logged separately, and the original callback error still propagates.
- A reporting failure never replaces or hides the original callback error.
- A reporting failure does not crash or terminate the gateway event loop.

Use in-memory/fake dependencies and the repository's existing test fixtures. Do not require a live Discord connection.

### Phase 2: GREEN — implement the contracts

Implement only what is needed to make the RED tests pass.

1. Add startup configuration parsing and validation for `ROBO_POPE_ERROR_CHANNEL_ID`.
2. Add the owned `InteractionFailureContext` type.
3. Add the dedicated failure Page module using the existing Page API.
4. Register the Page once during App initialization.
5. Capture the interaction snapshot before moving `Ctx` into the callback.
6. Add the common dispatch-level failure handling for all supported interaction execution kinds.
7. Render and send the Page through the existing Page and Serenity message pipeline.
8. Contain reporting errors so they cannot recursively trigger reporting; log reporting failures separately and preserve the original callback error.
9. Preserve the existing AppHandler error output. The original callback error must remain the dispatch result after the diagnostic reporting attempt, including when reporting succeeds.

Do not change public callback APIs or add speculative component styling capabilities. Do not begin demo integration or documentation in this phase.

### Phase 3: BLUE — demo integration and end-to-end verification

Update the existing demo Page.

- Add one new Button specifically for testing interaction failure reporting.
- Clicking it must deliberately return an error through the ordinary callback result path. Use the existing `anyhow` error and `.context(...)` conventions.
- Do not panic. The test should exercise the normal callback error path, not panic recovery.
- The demo failure Button must use a red style if and only if the existing documented Button API provides one. Use that existing capability; do not invent new Button styling.
- Verify that clicking the Button produces a diagnostic message in the configured developer channel.
- Verify the report identifies the interaction and contains the deliberate error and its context.
- Verify the originating interaction is not given an extra acknowledgement or response by this reporting feature.
- Verify the bot remains operational and can process another interaction after the deliberate failure.

The demo Button is an intentional test fixture, not a new framework behavior or a replacement for automated tests.

### Phase 4: Documentation and final verification

Only after RED, GREEN, and BLUE are complete:

- Update the relevant project documentation with the environment variable, startup validation behavior, failure Page registration, supported interaction metadata, and reporting-failure behavior.
- Document the demo Button and how to use it to verify reporting.
- Document any styling limitation if the existing API does not support a red accent.
- Run formatting, all relevant test targets, and documentation tests.
- Review the diff for unrelated API, persistence, routing, or component changes.

## 9. Acceptance criteria

The plan is complete when:

1. The callback API remains unchanged.
2. One environment variable configures the diagnostic channel and is validated at startup.
3. All supported interaction execution kinds share one reporting boundary.
4. The failure context is captured before the callback consumes `Ctx`.
5. A registered ordinary Page owns the diagnostic presentation.
6. The Page is rendered and sent to the configured channel.
7. A callback failure triggers one diagnostic reporting attempt, then the original callback error propagates through the normal dispatch result path and the existing AppHandler error output still runs.
8. Reporting failures are logged separately, do not recurse, and never replace or hide the original callback error.
9. Existing frame cleanup and routing/persistence behavior remain intact.
10. The failure Page uses a red visual accent if and only if the existing documented Page/component API provides one; no new styling API or property is invented.
11. The demo Page contains a deliberately failing Button, using a red style if and only if the existing documented Button API provides one.
12. RED tests were written before implementation, all GREEN tests pass, and BLUE demo verification succeeds.
13. Documentation is updated last, and the final diff contains no unrelated changes.

## 10. Execution boundary

This document is an implementation plan only. Writing or updating this plan does not authorize implementation of the feature. Do not perform RED, GREEN, or BLUE work until separately requested.
