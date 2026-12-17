use super::support::{
    TestData, app_with_http_and_store, component_interaction, modal_submit_interaction,
};
use crate::app::interaction_failure::{
    ERROR_PAGE_ID, InteractionFailureContext, parse_error_channel_id,
};
use crate::app::store::{MemoryStore, Store, derive_custom_id};
use crate::page::{Button, ButtonStyle, Page};
use serenity::all::{ApplicationId, ChannelId, Http};
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Duration, timeout},
};

const MESSAGE_JSON: &str = r#"{"id":"800","channel_id":"700","author":{"id":"200","username":"bot","discriminator":"0","global_name":null,"avatar":null},"content":"","timestamp":"2024-01-01T00:00:00.000000+00:00","edited_timestamp":null,"tts":false,"mention_everyone":false,"mentions":[],"mention_roles":[],"attachments":[],"embeds":[],"pinned":false,"type":0,"flags":0,"components":[]}"#;

async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut bytes = Vec::new();
    let mut expected_len = None;
    let mut header_end = None;

    loop {
        let mut buffer = [0_u8; 4096];
        let read = stream.read(&mut buffer).await.unwrap();
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);

        if header_end.is_none() {
            if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                header_end = Some(index + 4);
                let headers = String::from_utf8_lossy(&bytes[..index]);
                expected_len = headers.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                });
            }
        }

        if let (Some(end), Some(length)) = (header_end, expected_len) {
            if bytes.len() >= end + length {
                break;
            }
        }
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

async fn mock_discord(reject: bool) -> (Arc<Http>, tokio::task::JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let server = tokio::spawn(async move {
        let mut requests = Vec::new();
        for _ in 0..2 {
            let accepted = timeout(Duration::from_millis(300), listener.accept()).await;
            let Ok(Ok((mut stream, _))) = accepted else {
                break;
            };
            requests.push(read_request(&mut stream).await);
            let (status, body) = if reject {
                (
                    "500 Internal Server Error",
                    r#"{"message":"diagnostic delivery failed","code":500}"#,
                )
            } else {
                ("200 OK", MESSAGE_JSON)
            };
            let response = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
        }
        requests
    });

    let http = Arc::new(
        serenity::http::HttpBuilder::without_token()
            .application_id(ApplicationId::new(200))
            .proxy(format!("http://{address}"))
            .ratelimiter_disabled(true)
            .build(),
    );

    (http, server)
}

async fn failing_button_app(http: Arc<Http>) -> (crate::app::App<Arc<()>>, String) {
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let app = app_with_http_and_store(http, store)
        .with_interaction_error_channel(ChannelId::new(700))
        .unwrap();

    let data = TestData::default();
    let custom_id = derive_custom_id(
        "failing-button-page",
        "fail",
        &serde_json::to_vec(&data).unwrap(),
    )
    .unwrap()
    .0;

    let page = Page::<TestData>::new("failing-button-page")
        .add_button(
            Button::new("fail")
                .set_label("Fail deliberately")
                .set_style(ButtonStyle::Danger)
                .set_execution(|_ctx, _data: TestData| async move {
                    Err(anyhow::anyhow!("root callback failure").context("button callback context"))
                }),
        )
        .register(&app)
        .unwrap();
    page.render(&app, data).await.unwrap();

    (app, custom_id)
}

#[test]
fn diagnostic_channel_configuration_requires_a_nonzero_numeric_id() {
    assert_eq!(parse_error_channel_id("700").unwrap(), ChannelId::new(700));
    assert!(parse_error_channel_id("").is_err());
    assert!(parse_error_channel_id("not-a-channel").is_err());
    assert!(parse_error_channel_id("0").is_err());
}


#[test]
fn failure_context_captures_modal_source_message_when_available() {
    let serialized = serde_json::to_string(&modal_submit_interaction("test")).unwrap();
    let mut payload: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    payload["message"] = serde_json::from_str(MESSAGE_JSON).unwrap();
    let interaction =
        serde_json::from_str(&serde_json::to_string(&payload).unwrap()).unwrap();

    let context = InteractionFailureContext::capture(&interaction);

    assert_eq!(context.interaction_kind, "Modal submission");
    assert_eq!(context.source_message_id.as_deref(), Some("800"));
}

#[test]
fn failure_context_owns_only_metadata_and_execution_identity() {
    let serialized = serde_json::to_string(&component_interaction("test")).unwrap();
    let mut payload: serde_json::Value = serde_json::from_str(&serialized).unwrap();
    payload["token"] = serde_json::Value::String("do-not-retain-this-token".into());
    payload["message"]["content"] =
        serde_json::Value::String("do-not-retain-this-message-content".into());
    let interaction =
        serde_json::from_str(&serde_json::to_string(&payload).unwrap()).unwrap();

    let context =
        InteractionFailureContext::capture(&interaction).with_execution("demo-page", "refresh");

    assert_eq!(context.interaction_kind, "Button");
    assert_eq!(context.interaction_id, "9001");
    assert_eq!(context.user_id.as_deref(), Some("400"));
    assert_eq!(context.channel_id.as_deref(), Some("300"));
    assert_eq!(context.source_message_id.as_deref(), Some("500"));
    assert_eq!(context.definition_id.as_deref(), Some("demo-page"));
    assert_eq!(context.execution_id.as_deref(), Some("refresh"));

    let serialized = serde_json::to_string(&context).unwrap();
    assert!(!serialized.contains("do-not-retain-this-token"));
    assert!(!serialized.contains("do-not-retain-this-message-content"));
}

#[tokio::test]
async fn app_registers_the_typed_failure_page_once() {
    let app = super::support::app()
        .with_interaction_error_channel(ChannelId::new(700))
        .unwrap();

    assert!(app.pages.contains(ERROR_PAGE_ID));
    let page = app
        .pages
        .query::<InteractionFailureContext>(ERROR_PAGE_ID)
        .unwrap();
    assert_eq!(page.id(), ERROR_PAGE_ID);
}

#[tokio::test]
async fn failing_button_sends_one_diagnostic_and_preserves_the_original_error() {
    let (http, server) = mock_discord(false).await;
    let (app, custom_id) = failing_button_app(http).await;

    let error = app
        .dispatch_interaction(component_interaction(&custom_id))
        .await
        .unwrap_err();
    let chain = format!("{error:#}");
    assert!(chain.contains("button callback context"));
    assert!(chain.contains("root callback failure"));

    let requests = server.await.unwrap();
    assert_eq!(
        requests.len(),
        1,
        "one callback failure must send one report"
    );
    let request = &requests[0];
    assert!(request.starts_with("POST /api/v10/channels/700/messages "));
    assert!(request.contains("Button"));
    assert!(request.contains("button callback context"));
    assert!(request.contains("root callback failure"));
    assert!(!request.contains("/interactions/9001/"));
}

#[tokio::test]
async fn successful_button_execution_does_not_send_a_diagnostic() {
    let (http, server) = mock_discord(false).await;
    let store: Arc<dyn Store> = Arc::new(MemoryStore::default());
    let app = app_with_http_and_store(http, store)
        .with_interaction_error_channel(ChannelId::new(700))
        .unwrap();

    let data = TestData::default();
    let custom_id = derive_custom_id(
        "successful-button-page",
        "succeed",
        &serde_json::to_vec(&data).unwrap(),
    )
    .unwrap()
    .0;
    let page = Page::<TestData>::new("successful-button-page")
        .add_button(
            Button::new("succeed")
                .set_label("Succeed")
                .set_style(ButtonStyle::Primary)
                .set_execution(|_ctx, _data: TestData| async move { Ok(()) }),
        )
        .register(&app)
        .unwrap();
    page.render(&app, data).await.unwrap();

    app.dispatch_interaction(component_interaction(&custom_id))
        .await
        .unwrap();

    assert!(server.await.unwrap().is_empty());
}

#[tokio::test]
async fn diagnostic_delivery_failure_does_not_replace_the_callback_error() {
    let (http, server) = mock_discord(true).await;
    let (app, custom_id) = failing_button_app(http).await;

    let error = app
        .dispatch_interaction(component_interaction(&custom_id))
        .await
        .unwrap_err();
    let chain = format!("{error:#}");
    assert!(chain.contains("button callback context"));
    assert!(chain.contains("root callback failure"));
    assert!(!chain.contains("diagnostic delivery failed"));

    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].starts_with("POST /api/v10/channels/700/messages "));
}
