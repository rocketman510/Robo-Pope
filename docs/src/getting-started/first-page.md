# Your first Page

This example shows the main public API flow:

1. Construct an App.
2. Build a Page with a serializable data type.
3. Register the Page.
4. Render it with data.
5. Send the rendered components through Serenity.
6. Let an App event handler dispatch component interactions.

The code is intentionally small. It demonstrates a Button callback without introducing a custom database.

## Example

~~~rust
use std::sync::Arc;

use anyhow::Result;
use robo_pope::{
    app::{
        handler::AppHandler,
        store::{SqliteStore, Store},
        App, Ctx,
    },
    page::{Button, ButtonStyle},
};
use serde::{Deserialize, Serialize};
use serenity::{
    all::{CreateMessage, GatewayIntents, GenericChannelId, Http, MessageFlags, Token},
    Client,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WelcomeData {
    username: String,
}

#[tokio::main]
async fn main() -> Result<()> {
    let token = Token::from_env("DISCORD_TOKEN")?;
    let http = Arc::new(Http::new(token.clone()));

    std::fs::create_dir_all(".robo-pope")?;
    let store: Arc<dyn Store> =
        Arc::new(SqliteStore::open(".robo-pope/routing.sqlite").await?);

    // The host database is () in this small example. A real application
    // can pass its repository aggregate or database pool instead.
    let app = App::new(http.clone(), (), store);

    let page = app
        .page::<WelcomeData>("welcome")
        .add_text("# Welcome")
        .add_button(Button::new("say-hello")
            .set_label("Say hello")
            .set_style(ButtonStyle::Primary)
            .set_emoji(None)
            .set_disabled(false)
            .set_execution(|ctx: Ctx<()>, data: WelcomeData| async move {
                ctx.reply(format!("Hello, {}!", data.username)).await?;
                Ok(())
            }))
        .register(&app)?;

    let rendered = page
        .render(&app, WelcomeData {
            username: "Ada".to_owned(),
        })
        .await?;

    let message = CreateMessage::new()
        .components(rendered.into_components())
        .flags(MessageFlags::IS_COMPONENTS_V2);

    GenericChannelId::new(123456789012345678)
        .send_message(&http, message)
        .await?;

    // AppHandler forwards incoming interactions to the App router.
    let mut client = Client::builder(token, GatewayIntents::GUILDS)
        .event_handler(Arc::new(AppHandler::new(app)))
        .await?;

    client.start().await?;
    Ok(())
}
~~~

Replace the example channel ID with a channel your bot can access. The bot must have permission to send messages in that channel.

## What each step does

**App construction.** App receives the Serenity HTTP client, the host database value, and a Store implementation. The database type is generic and remains concrete throughout the callback API.

**Page construction.** The Page is created through `app.page::<WelcomeData>("welcome")`. The ID identifies the reusable definition inside this App. Its data type must implement Serde serialization and deserialization because the framework stores the rendered data with interaction routing records.

**Button execution.** The Button has a stable developer-defined execution ID, `say-hello`. Its callback receives the interaction context and the original Page data. It sends the initial interaction response with `reply`.

**Registration.** `register` consumes the mutable builder and returns an immutable RegisteredPage handle. Duplicate Page or Modal definition IDs are rejected in the App's shared namespace.

**Rendering.** `render` resolves the Page using the supplied data and persists the interactive component's routing record before returning the RenderedMessage.

**Sending.** RenderedMessage is converted into Serenity components and sent with the Components V2 message flag. If the message includes outgoing attachments, use `into_parts` instead of `into_components`; see [File attachments](../components/layout.md#file-attachments).

**Dispatch.** AppHandler is a Serenity EventHandler adapter. It forwards Gateway interaction events to the App router. It does not create your message commands or send initial Pages; your application still owns those behaviors.

## Where to go next

- Learn the type and lifecycle model in [App, Page, and data](../concepts/lifecycle.md).
- Add dynamic display properties in [Static and dynamic values](../concepts/dynamic-values.md).
- Add more components in [Layout and content components](../components/layout.md).
- Choose a production Store in [Persistence and routing](../persistence.md).
