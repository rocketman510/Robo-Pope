use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use super::support::{TestData, app, component_interaction};
use crate::app::executions::ExecutionKey;
use crate::app::store::derive_custom_id;
use crate::page::{Button, ButtonStyle, Page};

fn find_button<'a>(value: &'a serde_json::Value, label: &str) -> Option<&'a serde_json::Value> {
    match value {
        serde_json::Value::Object(object) => {
            if object.get("label").and_then(serde_json::Value::as_str) == Some(label)
                && object.get("custom_id").is_some()
            {
                Some(value)
            } else {
                object.values().find_map(|child| find_button(child, label))
            }
        }
        serde_json::Value::Array(items) => items.iter().find_map(|child| find_button(child, label)),
        _ => None,
    }
}

#[tokio::test]
async fn constructor_creates_a_renderable_button_with_default_properties() {
    // FIRST: an ID alone produces valid defaults and a registered placeholder execution.
    let app = app();
    let data = TestData::default();
    let serialized = serde_json::to_vec(&data).unwrap();
    let expected_custom_id = derive_custom_id("button-defaults", "refresh", &serialized).unwrap();

    let page = Page::<TestData>::new("button-defaults")
        .add_button_row((Button::new("refresh"), None, None, None, None))
        .register(&app)
        .unwrap();

    assert!(app.executions.contains(&ExecutionKey {
        definition_id: "button-defaults".into(),
        execution_id: "refresh".into(),
    }));

    let rendered = page.render(&app, data).await.unwrap();
    let json = serde_json::to_value(rendered.into_components()).unwrap();
    let button = find_button(&json, "Unimplemented")
        .expect("the default Button should render with its default label");

    assert_eq!(button["style"], 2);
    assert!(
        !button
            .get("disabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
    );
    assert!(button.get("emoji").is_none() || button["emoji"].is_null());
    assert_eq!(button["custom_id"], expected_custom_id.0);

    let error = app
        .dispatch_interaction(component_interaction(&expected_custom_id.0))
        .await
        .expect_err("the default execution should remain an identifiable placeholder");
    assert!(
        format!("{error:#}").contains("Button 'refresh' has no execution configured"),
        "unexpected default execution error: {error:#}"
    );
}

#[test]
fn fluent_setters_replace_defaults_and_the_last_call_wins() {
    // FIRST: each presentation setter replaces its own property independently.
    let button = Button::<TestData>::new("refresh")
        .set_label("Temporary")
        .set_label("Refresh")
        .set_style(ButtonStyle::Danger)
        .set_style(ButtonStyle::Primary)
        .set_emoji(Some("⏳".to_owned()))
        .set_emoji(None)
        .set_disabled(true)
        .set_disabled(false);

    assert_eq!(button.id, "refresh");
    assert_eq!(button.execution.id, "refresh");
    assert!(matches!(
        &button.label,
        crate::page::Value::Static(label) if label == "Refresh"
    ));
    assert!(matches!(
        &button.style,
        crate::page::Value::Static(ButtonStyle::Primary)
    ));
    assert!(matches!(&button.emoji, crate::page::Value::Static(None)));
    assert!(matches!(
        &button.disabled,
        crate::page::Value::Static(false)
    ));
}

#[tokio::test]
async fn all_display_setters_accept_dynamic_values() {
    // FIRST: all four presentation properties resolve through IntoValue at render time.
    let app = app();
    let page =
        Page::<TestData>::new("dynamic-button-properties")
            .add_button_row(
                (
                    Button::new("dynamic")
                        .set_label(
                            |_ctx: crate::app::RenderCtx<std::sync::Arc<()>>,
                             data: Arc<TestData>| async move {
                                Ok(format!("Hello {}", data.label))
                            },
                        )
                        .set_style(|_ctx, _data| async move { Ok(ButtonStyle::Success) })
                        .set_emoji(|_ctx, _data| async move { Ok(Some("✨".to_owned())) })
                        .set_disabled(|_ctx, _data| async move { Ok(true) }),
                    None,
                    None,
                    None,
                    None,
                ),
            )
            .register(&app)
            .unwrap();

    let rendered = page.render(&app, TestData::default()).await.unwrap();
    let json = serde_json::to_value(rendered.into_components()).unwrap();
    let button =
        find_button(&json, "Hello sample").expect("the dynamic Button label should resolve");

    assert_eq!(button["style"], 3);
    assert_eq!(button["disabled"], true);
    assert!(button.to_string().contains("✨"));
}

#[tokio::test]
async fn set_execution_replaces_the_default_and_previous_execution() {
    // FIRST: the latest execution setter replaces both the placeholder and an earlier callback.
    let app = app();
    let calls = Arc::new(AtomicUsize::new(0));
    let first_calls = calls.clone();
    let last_calls = calls.clone();
    let data = TestData::default();
    let serialized = serde_json::to_vec(&data).unwrap();
    let custom_id = derive_custom_id("replace-button-execution", "refresh", &serialized).unwrap();

    let page = Page::<TestData>::new("replace-button-execution")
        .add_button_row((
            Button::new("refresh")
                .set_execution(move |_ctx, _data: TestData| {
                    let calls = first_calls.clone();
                    async move {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    }
                })
                .set_execution(move |_ctx, _data: TestData| {
                    let calls = last_calls.clone();
                    async move {
                        calls.fetch_add(10, Ordering::SeqCst);
                        Ok(())
                    }
                }),
            None,
            None,
            None,
            None,
        ))
        .register(&app)
        .unwrap();

    page.render(&app, data).await.unwrap();
    app.dispatch_interaction(component_interaction(&custom_id.0))
        .await
        .unwrap();

    assert_eq!(calls.load(Ordering::SeqCst), 10);
}
