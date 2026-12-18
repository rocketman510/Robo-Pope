//! The /test demo command and the Page and Modal it presents.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};
use serenity::all::{GuildId, Interaction};

use robo_pope::app::message_indexer::MessageDatabase;
use robo_pope::{
    app::{App, CommandScope, Ctx, RenderCtx},
    page::{
        Button, ButtonStyle, Container, Element, LinkButton, MediaGallery, Modal, Page, Section,
        SelectOption, Separator, StringSelect, TextInputStyle, Thumbnail,
    },
};

#[derive(Clone)]
pub(crate) struct DemoDatabase {
    pub(crate) button_clicks: Arc<AtomicU64>,
    pub(crate) selections: Arc<AtomicU64>,
    pub(crate) modal_submissions: Arc<AtomicU64>,
    pub(crate) messages: MessageDatabase,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DemoData {
    username: String,
    visits: u64,
}

#[derive(Debug, Deserialize)]
struct DemoForm {
    message: String,
}

pub(crate) fn register_demo_page(app: &App<DemoDatabase>) -> anyhow::Result<()> {
    let page = Page::<DemoData, DemoDatabase>::new("framework-demo")
        .add_text("# Robo-Pope framework showcase")
        .add_text(|ctx: RenderCtx<DemoDatabase>, data: Arc<DemoData>| async move {
            let clicks = ctx.app.db.button_clicks.load(Ordering::Relaxed);
            let selections = ctx.app.db.selections.load(Ordering::Relaxed);
            let submissions = ctx.app.db.modal_submissions.load(Ordering::Relaxed);

            Ok(format!(
                "Welcome, {}. Visits: {}.\n\nButton clicks: {} · Selections: {} · Form submissions: {}",
                data.username, data.visits, clicks, selections, submissions
            ))
        })
        .add_section(
            Section::new()
                .set_text(
                    "Section component",
                    "Three independently configurable text slots.",
                    None,
                )
                .set_accessory(
                    Thumbnail::new("https://cdn.discordapp.com/embed/avatars/0.png")
                        .set_description("Discord default avatar"),
                ),
        )
        .add_container(
            Container::new()
                .set_accent_color(0x5865F2)
                .add_text("## Container component")
                .add_separator(Separator::new())
                .add_text("Container children retain their declared order."),
        )
        .add_button_row((
            Button::new("demo-refresh")
                .set_label("Refresh stats")
                .set_style(ButtonStyle::Primary)
                .set_emoji(None)
                .set_disabled(false)
                .set_execution(|ctx: Ctx<DemoDatabase>, data: DemoData| async move {
                    ctx.app.db.button_clicks.fetch_add(1, Ordering::Relaxed);

                    let updated = ctx
                        .app
                        .pages
                        .query::<DemoData>("framework-demo")?
                        .render(&ctx.app, data)
                        .await?;

                    ctx.edit_message(updated).await?;
                    Ok(())
                }),
            Button::new("demo-open-form")
                .set_label("Open demo form")
                .set_style(ButtonStyle::Secondary)
                .set_emoji(None)
                .set_disabled(false)
                .set_execution(|ctx, data: DemoData| async move {
                    let modal = ctx
                        .app
                        .modals
                        .query::<DemoData>("framework-demo-modal")?
                        .render(&ctx.app, data)
                        .await?;

                    ctx.open_modal(modal).await?;
                    Ok(())
                }),
            Button::new("demo-trigger-failure")
                .set_label("Trigger test failure")
                .set_style(ButtonStyle::Danger)
                .set_emoji(None)
                .set_disabled(false)
                .set_execution(|_ctx: Ctx<DemoDatabase>, _data: DemoData| async move {
                    Err(anyhow::anyhow!("Intentional demo callback failure"))
                }),
            Button::new("demo-default-success")
                .set_style(ButtonStyle::Success),
            None,
        ))
        .add_link_button(LinkButton::new(
            "Robo-Pope repository",
            "https://github.com/rocketman510/Robo-Pope",
            None,
            false,
        ))
        .add_selection_menu(StringSelect::new(
            "Choose an option",
            "demo-select",
            [
                SelectOption::new("First option", "first"),
                SelectOption::new("Second option", "second"),
                SelectOption::new("Third option", "third"),
            ],
            |ctx: Ctx<DemoDatabase>, _data: DemoData, selected: Vec<String>| async move {
                ctx.app.db.selections.fetch_add(1, Ordering::Relaxed);
                ctx.reply(format!("Selected: {}", selected.join(", ")))
                    .await?;
                Ok(())
            },
        ))
        .add_gallery(
            MediaGallery::new()
                .add_media("https://cdn.discordapp.com/embed/avatars/0.png")
                .add_media("https://cdn.discordapp.com/embed/avatars/1.png"),
        )
        .add_frame(|ctx: RenderCtx<DemoDatabase>, _data: Arc<DemoData>| async move {
            let clicks = ctx.app.db.button_clicks.load(Ordering::Relaxed);
            let selections = ctx.app.db.selections.load(Ordering::Relaxed);
            let submissions = ctx.app.db.modal_submissions.load(Ordering::Relaxed);

            Ok(vec![Element::text(format!(
                "**Live application state**\nButton clicks: {clicks}\nSelection events: {selections}\nModal submissions: {submissions}"
            ))])
        });

    page.register(app)?;
    println!("Registered demo Page: framework-demo");

    Ok(())
}

pub(crate) fn register_demo_modal(app: &App<DemoDatabase>) -> anyhow::Result<()> {
    let modal = Modal::<DemoData, DemoDatabase>::new("framework-demo-modal")
        .set_title("Framework Demo Form")
        .add_text_input("message", "Your message", TextInputStyle::Short)
        .on_submit_typed(
            |ctx: Ctx<DemoDatabase>, _data: DemoData, form: DemoForm| async move {
                ctx.app.db.modal_submissions.fetch_add(1, Ordering::Relaxed);

                ctx.reply(format!("Modal submitted: {}", form.message))
                    .await?;
                Ok(())
            },
        );

    modal.register(app)?;
    println!("Registered demo Modal: framework-demo-modal");

    Ok(())
}

pub(crate) fn register_demo_command(
    app: &App<DemoDatabase>,
    guild_id: GuildId,
) -> anyhow::Result<()> {
    app.chat_input_command("test")
        .description("Displays the Robo-Pope framework showcase.")
        .scope(CommandScope::Guild(guild_id))
        .on_execute(|ctx: Ctx<DemoDatabase>| async move {
            let username = match ctx.interaction.as_ref() {
                Interaction::Command(command) => command.user.name.to_string(),
                _ => anyhow::bail!("The framework showcase requires a chat-input command"),
            };

            // Acknowledge promptly, then replace the deferred response with the Page.
            ctx.defer().await?;

            let page = ctx.app.pages.query::<DemoData>("framework-demo")?;
            let rendered = page
                .render(
                    &ctx.app,
                    DemoData {
                        username,
                        visits: 1,
                    },
                )
                .await?;

            ctx.edit_original_response(rendered).await?;
            Ok(())
        })
        .register(app)?;

    println!("Registered demo slash command /test for guild {guild_id}.");
    Ok(())
}
