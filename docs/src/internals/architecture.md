# Architecture and lifecycle

## Public module structure

The crate root exposes two primary modules:

- app: application ownership, registries, contexts, Store abstraction, and interaction dispatch.
- page: declarative Pages, Components V2 components, Frames, Modals, dynamic values, and rendered output.

The App and Page modules are public API boundaries. Lower-level modules are public where their types are intentionally exposed, but applications should generally begin with the re-exports in app and page.

## App internals

The app module contains:

| Module | Responsibility |
|---|---|
| context | RenderCtx and Ctx |
| database | Optional type-erased database helper |
| error | Re-exports anyhow error types |
| executions | Process-local execution and Frame resolver registries |
| handler | Serenity Gateway adapter |
| registry | Typed Page and Modal registries |
| router | Resolves custom IDs and invokes executions |
| store | Routing record persistence |

App owns one concrete database type D. The Page and Modal registries can store definitions with different data types T, while typed query handles restore the expected type at the API boundary.

## Page internals

The page module contains:

| Module | Responsibility |
|---|---|
| builder | Page builder, definitions, registration, RegisteredPage rendering |
| component | Framework-owned component descriptions |
| execution | Explicit callback wrappers and selection types |
| frame | Frame resolver and Element wrapper |
| limits | Shared Discord and framework validation constants |
| modal | Modal definitions, inputs, and submission values |
| render | Validation and conversion into Serenity builders |
| select | String and entity selection menus |
| value | Static and dynamic property representations |

The framework-owned component descriptions keep the public builder independent from Serenity's low-level construction details. The render module is the boundary where descriptions become Serenity component builders.

## Page rendering pipeline

A Page render performs these broad operations:

1. Serialize the Page data.
2. Create a RenderCtx for the definition.
3. Validate the static execution-ID namespace.
4. Resolve static and dynamic component properties.
5. Resolve each Frame at its position in the Page.
6. Collect the final component tree and pending routes.
7. Validate the complete message budget.
8. Insert routing records into the Store.
9. Return a RenderedMessage.

The route records are prepared as components are rendered, but are persisted only after the resolved component tree passes the message validation stage. A Store error is returned to the caller.

## Registration and type erasure

The registries must hold definitions with different data types. Internally, that requires type erasure. Public queries restore the expected T and return a typed RegisteredPage<T, D> or RegisteredModal<T, D>.

Executions are also stored in a process-local registry so the interaction router can invoke the right Rust closure after resolving the persisted record. The Store does not serialize closures.

## Interaction dispatch

The router receives a Serenity Interaction. For component interactions it resolves the custom ID through the Store, restores serialized data, finds the matching execution, extracts any selection payload, constructs Ctx, and invokes the callback.

For Modal submissions it resolves the registered Modal execution, parses the submitted component values, and passes a ModalSubmission to the callback adapter. Typed callbacks deserialize that object into the requested Serde type.

## Frame callback resolution

A Frame can generate executions dynamically. The process-local execution registry retains a resolver tied to the Page definition. When a Frame-generated component is interacted with, the framework can resolve the Frame again for the serialized data associated with that route and recover the corresponding callback.

## Serenity boundary

Robo-Pope's public component structs are not Serenity builders. Rendering converts them into Serenity's CreateComponent types. RenderedMessage owns the rendered component list and outgoing attachment list until the caller consumes or sends it.

This boundary keeps Page-building code declarative while still allowing the host application to send the resulting output using Serenity.
