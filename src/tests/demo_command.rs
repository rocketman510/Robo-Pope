use std::sync::{Arc, atomic::AtomicU64};

use robo_pope::app::{
    App, CommandScope,
    message_indexer::MessageDatabase,
    store::{MemoryStore, Store},
};
use serenity::{
    all::{CommandType, GuildId},
    http::HttpBuilder,
};

use crate::commands::test::{DemoDatabase, register_demo_command};

#[test]
fn demo_registers_test_as_a_guild_scoped_slash_command() {
    let guild_id = GuildId::new(123456789012345678);
    let database = DemoDatabase {
        button_clicks: Arc::new(AtomicU64::new(0)),
        selections: Arc::new(AtomicU64::new(0)),
        modal_submissions: Arc::new(AtomicU64::new(0)),
        messages: MessageDatabase::open(":memory:").unwrap(),
    };
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let app = App::new(
        Arc::new(HttpBuilder::without_token().build()),
        database,
        store,
    );

    register_demo_command(&app, guild_id).unwrap();

    let commands = app.commands.snapshot().unwrap();
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0].kind(), CommandType::ChatInput);
    assert_eq!(commands[0].name(), "test");
    assert_eq!(commands[0].scope(), CommandScope::Guild(guild_id));
    assert_eq!(
        commands[0].description(),
        Some("Displays the Robo-Pope framework showcase.")
    );
}
