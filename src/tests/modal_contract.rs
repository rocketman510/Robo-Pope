use super::support::{TestData, app};
use crate::app::store::derive_custom_id;
use crate::page::modal::input::{ModalSelectInput, TextInput};
use crate::page::value::Value;
use crate::page::{
    Modal, ModalInput, ModalOption, ModalSubmission, SubmittedValue, TextInputStyle,
};
use serde::Deserialize;

fn assert_label_wrapped_input(value: &serde_json::Value, input_id: &str, component_type: u64) {
    let inputs = value
        .as_array()
        .expect("Modal components must serialize as an array");
    let label = inputs
        .first()
        .expect("Modal must contain the configured input");
    assert_eq!(label["type"], 18, "Modal input must be wrapped in a Label");
    assert_eq!(label["component"]["type"], component_type);
    assert_eq!(label["component"]["custom_id"], input_id);
    assert!(label.get("label").is_some());
    assert!(
        label["component"].get("disabled").is_none(),
        "Modal inputs must not serialize a disabled property"
    );
}

fn entity_input(id: &str, label: &str, kind: &str) -> ModalInput<TestData> {
    let input = ModalSelectInput {
        id: id.into(),
        label: Value::Static(label.into()),
        options: vec![],
    };
    match kind {
        "user" => ModalInput::UserSelect(input),
        "role" => ModalInput::RoleSelect(input),
        "mentionable" => ModalInput::MentionableSelect(input),
        "channel" => ModalInput::ChannelSelect(input),
        _ => unreachable!(),
    }
}

#[tokio::test]
async fn modal_string_select_input_renders() {
    // FIRST: String Select is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-string-select")
        .set_title("Choose")
        .add_select(
            "choice",
            "Choice",
            [
                ModalOption::new("Alpha", "a"),
                ModalOption::new("Beta", "b"),
            ],
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "choice", 3);
}

#[tokio::test]
async fn modal_checkbox_input_renders() {
    // FIRST: Checkbox is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-checkbox")
        .set_title("Confirm")
        .add_checkbox("urgent", "Urgent")
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "urgent", 23);
}

#[tokio::test]
async fn modal_checkbox_group_input_renders() {
    // FIRST: Checkbox Group is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-checkbox-group")
        .set_title("Features")
        .add_checkbox_group(
            "features",
            "Features",
            [
                ModalOption::new("One", "one"),
                ModalOption::new("Two", "two"),
            ],
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "features", 22);
}

#[tokio::test]
async fn modal_radio_group_input_renders() {
    // FIRST: Radio Group is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-radio")
        .set_title("Level")
        .add_radio_group(
            "level",
            "Level",
            [
                ModalOption::new("Low", "low"),
                ModalOption::new("High", "high"),
            ],
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "level", 21);
}

#[tokio::test]
async fn modal_file_upload_input_renders() {
    // FIRST: File Upload is explicitly listed as a supported Modal input.
    let app = app();
    let modal = Modal::<TestData>::new("modal-file-upload")
        .set_title("Upload")
        .add_file_upload("attachment", "Attachment")
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "attachment", 19);
}

#[tokio::test]
async fn modal_user_select_input_renders() {
    // FIRST: User Select is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-user-select")
        .set_title("Users")
        .add_input(entity_input("users", "Users", "user"))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "users", 5);
}

#[tokio::test]
async fn modal_role_select_input_renders() {
    // FIRST: Role Select is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-role-select")
        .set_title("Roles")
        .add_input(entity_input("roles", "Roles", "role"))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "roles", 6);
}

#[tokio::test]
async fn modal_mentionable_select_input_renders() {
    // FIRST: Mentionable Select is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-mentionable-select")
        .set_title("Mentions")
        .add_input(entity_input("mentions", "Mentions", "mentionable"))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "mentions", 7);
}

#[tokio::test]
async fn modal_channel_select_input_renders() {
    // FIRST: Channel Select is an advertised Modal input type.
    let app = app();
    let modal = Modal::<TestData>::new("modal-channel-select")
        .set_title("Channels")
        .add_input(entity_input("channels", "Channels", "channel"))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    assert_label_wrapped_input(&payload, "channels", 8);
}

#[tokio::test]
async fn modal_render_wraps_each_input_in_a_discord_label_component() {
    // FIRST: the public Modal builder accepts bare inputs, while rendering
    // supplies the Discord Label wrapper around each component.
    let app = app();
    let modal = Modal::<TestData>::new("modal-label-wrappers")
        .set_title("Edit profile")
        .add_text_input("username", "Username", TextInputStyle::Short)
        .add_select(
            "category",
            "Category",
            [ModalOption::new("Support", "support")],
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();

    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let components = serde_json::to_value(&rendered.components).unwrap();
    let inputs = components
        .as_array()
        .expect("Modal components must serialize as an array");

    assert_eq!(inputs.len(), 2);
    assert_eq!(inputs[0]["label"], "Username");
    assert_eq!(inputs[1]["label"], "Category");
    assert_label_wrapped_input(&components, "username", 4);
    let second = serde_json::json!([inputs[1].clone()]);
    assert_label_wrapped_input(&second, "category", 3);
}

#[tokio::test]
async fn failed_modal_render_does_not_leave_a_persisted_submit_record() {
    // FIRST: failed dynamic resolution must not leave an orphan custom-ID record.
    let app = app();
    let modal = Modal::<TestData>::new("modal-no-orphan")
        .set_title("Failure")
        .add_text_input(
            "field",
            crate::page::dynamic(
                |_ctx, _data| async move { anyhow::bail!("dynamic label failed") },
            ),
            TextInputStyle::Short,
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();
    assert!(modal.render(&app, TestData::default()).await.is_err());
    let data = serde_json::to_vec(&TestData::default()).unwrap();
    let id = derive_custom_id("modal-no-orphan", "submit", &data).unwrap();
    assert!(app.store().resolve(&id).await.unwrap().is_none());
}

#[test]
fn modal_string_and_checkbox_values_deserialize_to_their_declared_types() {
    // FIRST: String Select and Checkbox values retain Vec<String> and bool types.
    #[derive(Deserialize)]
    struct Form {
        choices: Vec<String>,
        urgent: bool,
    }
    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "choices".into(),
        SubmittedValue::Strings(vec!["one".into(), "two".into()]),
    );
    submission
        .values
        .insert("urgent".into(), SubmittedValue::Boolean(true));
    let form: Form = submission.deserialize().unwrap();
    assert_eq!(form.choices, vec!["one", "two"]);
    assert!(form.urgent);
}

#[test]
fn modal_user_values_deserialize_to_user_ids() {
    // FIRST: User Select values deserialize as Vec<UserId>.
    #[derive(Deserialize)]
    struct Form {
        users: Vec<serenity::all::UserId>,
    }
    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "users".into(),
        SubmittedValue::Users(vec![crate::page::SelectedUser {
            id: serenity::all::UserId::new(123),
            resolved: None,
        }]),
    );
    assert_eq!(
        submission.deserialize::<Form>().unwrap().users,
        vec![serenity::all::UserId::new(123)]
    );
}

#[test]
fn modal_role_values_deserialize_to_role_ids() {
    // FIRST: Role Select values deserialize as Vec<RoleId>.
    #[derive(Deserialize)]
    struct Form {
        roles: Vec<serenity::all::RoleId>,
    }
    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "roles".into(),
        SubmittedValue::Roles(vec![crate::page::SelectedRole {
            id: serenity::all::RoleId::new(456),
            resolved: None,
        }]),
    );
    assert_eq!(
        submission.deserialize::<Form>().unwrap().roles,
        vec![serenity::all::RoleId::new(456)]
    );
}

#[test]
fn modal_channel_values_deserialize_to_channel_ids() {
    // FIRST: Channel Select values deserialize as Vec<ChannelId>.
    #[derive(Deserialize)]
    struct Form {
        channels: Vec<serenity::all::ChannelId>,
    }
    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "channels".into(),
        SubmittedValue::Channels(vec![crate::page::SelectedChannel {
            id: serenity::all::ChannelId::new(789),
            resolved: None,
        }]),
    );
    assert_eq!(
        submission.deserialize::<Form>().unwrap().channels,
        vec![serenity::all::ChannelId::new(789)]
    );
}

#[test]
fn modal_mentionable_values_preserve_user_or_role_discriminants() {
    // FIRST: Mentionable values retain their user-versus-role identity.
    #[derive(Deserialize)]
    struct Form {
        mentions: Vec<serde_json::Value>,
    }
    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "mentions".into(),
        SubmittedValue::Mentionables(vec![crate::page::SelectedMentionable::User(
            crate::page::SelectedUser {
                id: serenity::all::UserId::new(123),
                resolved: None,
            },
        )]),
    );
    let form: Form = submission.deserialize().unwrap();
    assert_eq!(form.mentions[0]["kind"], "user");
    assert_eq!(form.mentions[0]["id"], 123);
}

#[test]
fn modal_file_upload_values_deserialize_to_attachment_metadata() {
    // FIRST: uploaded file metadata survives typed Serde conversion without downloading bytes.
    #[derive(Deserialize)]
    struct FileMetadata {
        id: serenity::all::AttachmentId,
        filename: String,
        url: String,
        size: u32,
        content_type: Option<String>,
    }
    #[derive(Deserialize)]
    struct Form {
        files: Vec<FileMetadata>,
    }
    let attachment: serenity::all::Attachment = serde_json::from_value(serde_json::json!({
        "id":"900","filename":"report.txt","title":null,"description":null,"content_type":"text/plain",
        "size":12,"url":"https://cdn.example.test/report.txt","proxy_url":"https://media.example.test/report.txt",
        "height":null,"width":null,"placeholder":null,"placeholder_version":null,"ephemeral":false,
        "duration_secs":null,"waveform":null,"flags":null,"clip_participants":[],"clip_created_at":null,"application":null
    })).unwrap();
    let mut submission = ModalSubmission::default();
    submission
        .values
        .insert("files".into(), SubmittedValue::Files(vec![attachment]));
    let form: Form = submission.deserialize().unwrap();
    assert_eq!(form.files[0].id, serenity::all::AttachmentId::new(900));
    assert_eq!(form.files[0].filename, "report.txt");
    assert_eq!(form.files[0].size, 12);
    assert_eq!(form.files[0].content_type.as_deref(), Some("text/plain"));
    assert!(form.files[0].url.ends_with("/report.txt"));
}

#[test]
fn modal_rejects_text_input_maximum_above_discord_limit_at_registration() {
    // FIRST: invalid static Text Input limits are definition errors.
    let app = app();
    let modal = Modal::<TestData>::new("modal-max-length")
        .set_title("Length")
        .add_input(ModalInput::Text(TextInput {
            id: "body".into(),
            label: Value::Static("Body".into()),
            style: TextInputStyle::Paragraph,
            required: true,
            placeholder: None,
            min_length: None,
            max_length: Some(4_001),
        }))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_rejects_minimum_text_length_greater_than_maximum() {
    // FIRST: impossible input ranges are rejected at registration.
    let app = app();
    let modal = Modal::<TestData>::new("modal-invalid-range")
        .set_title("Range")
        .add_input(ModalInput::Text(TextInput {
            id: "body".into(),
            label: Value::Static("Body".into()),
            style: TextInputStyle::Paragraph,
            required: true,
            placeholder: None,
            min_length: Some(100),
            max_length: Some(50),
        }))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_select_rejects_more_than_twenty_five_options() {
    // FIRST: String Select is limited to 25 options.
    let app = app();
    let modal = Modal::<TestData>::new("modal-too-many-select")
        .set_title("Options")
        .add_select(
            "choice",
            "Choice",
            (0..26).map(|n| ModalOption::new(format!("S{n}"), format!("s{n}"))),
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_radio_group_rejects_more_than_ten_options() {
    // FIRST: Radio Group is limited to 25 options.
    let app = app();
    let modal = Modal::<TestData>::new("modal-too-many-radio")
        .set_title("Options")
        .add_radio_group(
            "choice",
            "Choice",
            (0..11).map(|n| ModalOption::new(format!("R{n}"), format!("r{n}"))),
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_checkbox_group_rejects_more_than_ten_options() {
    // FIRST: Checkbox Group is limited to 25 options.
    let app = app();
    let modal = Modal::<TestData>::new("modal-too-many-checkboxes")
        .set_title("Options")
        .add_checkbox_group(
            "choice",
            "Choice",
            (0..11).map(|n| ModalOption::new(format!("C{n}"), format!("c{n}"))),
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_rejects_more_than_five_inputs() {
    // FIRST: a Modal cannot contain more than five top-level inputs.
    let app = app();
    let modal = Modal::<TestData>::new("modal-too-many-inputs")
        .set_title("Too many")
        .add_text_input("a", "A", TextInputStyle::Short)
        .add_text_input("b", "B", TextInputStyle::Short)
        .add_text_input("c", "C", TextInputStyle::Short)
        .add_text_input("d", "D", TextInputStyle::Short)
        .add_text_input("e", "E", TextInputStyle::Short)
        .add_text_input("f", "F", TextInputStyle::Short)
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_rejects_duplicate_input_ids() {
    // FIRST: every input in one Modal must have a unique field ID.
    let app = app();
    let modal = Modal::<TestData>::new("modal-duplicate-input")
        .set_title("Duplicate")
        .add_text_input("same", "First", TextInputStyle::Short)
        .add_text_input("same", "Second", TextInputStyle::Short)
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_rejects_a_static_input_label_over_forty_five_characters_at_registration() {
    // FIRST: the static Label text limit is known when the Modal is registered.
    let app = app();
    let modal = Modal::<TestData>::new("modal-long-input-label")
        .set_title("Label")
        .add_text_input("field", "x".repeat(46), TextInputStyle::Short)
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[tokio::test]
async fn modal_rejects_a_dynamic_input_label_over_forty_five_characters_after_resolution() {
    // FIRST: a dynamic Label is validated only after its callback resolves.
    let app = app();
    let modal = Modal::<TestData>::new("modal-dynamic-long-input-label")
        .set_title("Label")
        .add_text_input(
            "field",
            |_ctx, _data| async move { Ok("x".repeat(46)) },
            TextInputStyle::Short,
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();

    assert!(modal.render(&app, TestData::default()).await.is_err());
}

#[test]
fn modal_rejects_a_static_text_input_placeholder_over_one_hundred_characters_at_registration() {
    // FIRST: Text Input placeholders use Discord's 100-character limit.
    let app = app();
    let modal = Modal::<TestData>::new("modal-long-placeholder")
        .set_title("Placeholder")
        .add_input(ModalInput::Text(TextInput {
            id: "field".into(),
            label: Value::Static("Field".into()),
            style: TextInputStyle::Short,
            required: true,
            placeholder: Some(Value::Static("x".repeat(101))),
            min_length: None,
            max_length: None,
        }))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[tokio::test]
async fn modal_text_input_placeholder_accepts_the_full_one_hundred_character_limit() {
    // FIRST: a 100-character Text Input placeholder is valid. This distinguishes
    // Discord's placeholder limit from the shorter Label text limit.
    let app = app();
    let modal = Modal::<TestData>::new("modal-max-placeholder")
        .set_title("Placeholder")
        .add_input(ModalInput::Text(TextInput {
            id: "field".into(),
            label: Value::Static("Field".into()),
            style: TextInputStyle::Short,
            required: true,
            placeholder: Some(Value::Static("x".repeat(100))),
            min_length: None,
            max_length: None,
        }))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();

    let rendered = modal.render(&app, TestData::default()).await.unwrap();
    let payload = serde_json::to_value(&rendered.components).unwrap();
    let input = &payload[0]["component"];
    assert_eq!(input["placeholder"].as_str().unwrap().chars().count(), 100);
}

#[tokio::test]
async fn modal_rejects_a_dynamic_text_input_placeholder_over_one_hundred_characters_after_resolution()
 {
    // FIRST: dynamically resolved placeholders are checked before the Modal
    // response is constructed, using the same 100-character limit.
    let app = app();
    let modal = Modal::<TestData>::new("modal-dynamic-long-placeholder")
        .set_title("Placeholder")
        .add_input(ModalInput::Text(TextInput {
            id: "field".into(),
            label: Value::Static("Field".into()),
            style: TextInputStyle::Short,
            required: true,
            placeholder: Some(crate::page::dynamic(|_ctx, _data| async move {
                Ok("x".repeat(101))
            })),
            min_length: None,
            max_length: None,
        }))
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) })
        .register(&app)
        .unwrap();

    assert!(modal.render(&app, TestData::default()).await.is_err());
}

#[test]
fn modal_rejects_static_select_option_description_over_one_hundred_characters() {
    // FIRST: a static option description is validated before registration succeeds.
    let app = app();
    let modal = Modal::<TestData>::new("modal-long-description")
        .set_title("Description")
        .add_select(
            "choice",
            "Choice",
            [ModalOption::new("A", "a").set_description("x".repeat(101))],
        )
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });
    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_radio_group_rejects_fewer_than_two_options() {
    // Page API §13: a Radio Group requires between two and ten options.
    let app = app();
    let modal = Modal::<TestData>::new("radio-too-few-options")
        .set_title("Choose")
        .add_radio_group("choice", "Choice", [ModalOption::new("Only", "only")])
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });

    assert!(modal.register(&app).is_err());
}

#[test]
fn modal_checkbox_group_rejects_zero_options() {
    // Page API §13: a Checkbox Group requires at least one option.
    let app = app();
    let modal = Modal::<TestData>::new("checkbox-no-options")
        .set_title("Choose")
        .add_checkbox_group("choice", "Choice", std::iter::empty())
        .on_submit(|_ctx, _data, _submission: ModalSubmission| async move { Ok(()) });

    assert!(modal.register(&app).is_err());
}

#[test]
fn radio_group_submissions_deserialize_as_scalar_strings() {
    // Page API §13: a Radio Group submits one selected value, not a list.
    // This matches extract_modal_submission's current SubmittedValue::Strings
    // output and tests the typed callback contract independently.
    #[derive(Deserialize)]
    struct Form {
        level: String,
    }

    let mut submission = ModalSubmission::default();
    submission.values.insert(
        "level".into(),
        SubmittedValue::Strings(vec!["medium".into()]),
    );

    let form: Form = submission.deserialize().unwrap();
    assert_eq!(form.level, "medium");
}

#[test]
fn optional_radio_group_submission_deserializes_as_none() {
    // Page API §13: an optional Radio Group is represented as Option<String>.
    #[derive(Deserialize)]
    struct Form {
        level: Option<String>,
    }

    let mut submission = ModalSubmission::default();
    submission
        .values
        .insert("level".into(), SubmittedValue::Strings(vec![]));

    let form: Form = submission.deserialize().unwrap();
    assert_eq!(form.level, None);
}
