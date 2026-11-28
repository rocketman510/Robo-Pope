# App, Page, and data

## App

App is the root owner of one Robo-Pope application instance. Its generic parameter D is the concrete type of the host application's database or repository aggregate.

~~~rust
let app = App::new(http, database, store);
~~~

The App owns:

- The host database value, exposed as app.db.
- The Page registry.
- The Modal registry.
- The framework Store used for interaction routing.
- The Serenity HTTP client.
- The interaction router and process-local execution registry.

The host database and the framework Store have different responsibilities. The host database stores your application's domain data. The Store stores framework routing records that map Discord custom IDs back to a definition, execution, and serialized Page or Modal data.

App is cloneable when D is cloneable. Clones share the framework's registries and internal state; the database value is cloned according to D's Clone implementation.

### App database type

The database type does not need to be a particular database library. It can be a connection pool, repository struct, application state object, or unit value:

~~~rust
#[derive(Clone)]
struct BotDatabase {
    users: UserRepository,
    tickets: TicketRepository,
}

let app = App::new(http, bot_database, store);
~~~

The generic type remains available in RenderCtx and Ctx, so callbacks can access the concrete fields without repeatedly downcasting a type-erased object.

The library also exposes a type-erased Database helper, but the main App API is designed to carry a concrete D type.

## Page and Page data

A Page is a reusable blueprint for one Components V2 message. It is not itself a Discord message.

~~~rust
let definition = app
    .page::<AccountData>("account")
    .add_text("# Account")
    .register(&app)?;
~~~

The generic parameters are:

- T: data associated with a rendered Page. It is serialized and restored for interactions.
- D: the App's concrete host database type.

A Page definition can contain ordinary components, dynamic properties, execution callbacks, and Frames. Each dynamic property and execution belongs to the same Page data type T.

### Registration creates a typestate boundary

Before registration, Page is a mutable builder. Calling register consumes it, validates its statically knowable configuration, reserves its definition ID, and returns RegisteredPage.

A RegisteredPage is an immutable handle to a definition retained by the App. It cannot be modified by adding more components.

~~~rust
let registered = app
    .page::<AccountData>("account")
    .add_text("Account overview")
    .register(&app)?;

let rendered = registered.render(&app, account_data).await?;
~~~

Page and Modal IDs share one App-level namespace. Use stable, non-empty IDs and do not register two definitions with the same ID.

## Page data is serialized per rendered instance

The value passed to render is the data for that specific message instance. It must implement Serialize and DeserializeOwned and satisfy the Send and Sync bounds required by the asynchronous callback implementation.

The data is not mutated by Robo-Pope callbacks. When an interaction arrives, the framework deserializes the original value and passes it to the selected execution callback.

If an interaction changes application state, update your own database and render a new Page using the new data. The old data is not silently modified in place.

A common design is to keep Page data small: user IDs, record IDs, page indexes, or other stable identifiers. Dynamic values can use those identifiers to query the App database during rendering.

## Rendered output

render returns RenderedMessage, not a Serenity Message. The rendered output contains Serenity component builders and any outgoing attachments supplied by the caller.

Use into_components when there are no outgoing attachments. Use into_parts when you need both components and attachment data. See [File attachments](../components/layout.md#file-attachments).

## Registries

App exposes pages and modals registries. Their query methods recover a typed RegisteredPage or RegisteredModal:

~~~rust
let page = app.pages.query::<AccountData>("account")?;
let modal = app.modals.query::<AccountData>("edit-account")?;
~~~

A query fails when the ID is unknown or when the requested T does not match the registered definition's data type. Registering an existing ID is an error, not replacement.

## Recommended mental model

Think of a Page definition as a reusable program and the value passed to render as the input for one message instance. The registered definition owns the UI structure and callbacks; the rendered message contains resolved Discord components; the Store connects later interactions back to the execution that created them.
