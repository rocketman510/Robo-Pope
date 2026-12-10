//! Explicit registration of the application's demo commands.

pub(crate) mod test;

use anyhow::Result;
use robo_pope::app::App;
use serenity::all::GuildId;
use test::DemoDatabase;

/// Register the demo feature's Page, Modal, and slash command in dependency order.
pub(crate) fn initialize(app: &App<DemoDatabase>, guild_id: GuildId) -> Result<()> {
    test::register_demo_page(app)?;
    test::register_demo_modal(app)?;
    test::register_demo_command(app, guild_id)?;
    Ok(())
}
