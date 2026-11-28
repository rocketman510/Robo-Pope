# Modal inputs and configuration

## Define and register a Modal

~~~rust
let modal = app
    .modal::<TicketData>("create-ticket")
    .set_title("Create a ticket")
    .add_text_input("subject", "Subject", TextInputStyle::Short)
    .add_text_input("details", "Details", TextInputStyle::Paragraph)
    .on_submit_typed(
        |ctx: Ctx<BotDatabase>, data: TicketData, form: TicketForm| async move {
            ctx.app.db.tickets.create(&data.user_id, &form.subject, &form.details).await?;
            ctx.reply("Ticket created.").await?;
            Ok(())
        },
    )
    .register(&app)?;
~~~

A Modal is built with Modal::new or App::modal, configured, and registered. register validates the definition and returns RegisteredModal. Rendering a registered Modal produces ModalRender and persists the submit route.

## Text Input

add_text_input accepts a stable input ID, label, and TextInputStyle:

~~~rust
.add_text_input("summary", "Summary", TextInputStyle::Short)
.add_text_input("description", "Description", TextInputStyle::Paragraph)
~~~

TextInputStyle is Short or Paragraph. The convenience method creates a required input. The underlying TextInput definition exposes the optional placeholder and minimum and maximum lengths. For configuration beyond the convenience method, construct the corresponding ModalInput::Text value through the public input module and pass it to add_input.

Text inputs are addressed by the ID supplied to add_text_input. Those IDs become the submitted object field names when using typed Serde deserialization.

## String Select

add_select accepts an ID, label, and iterator of ModalOption values:

~~~rust
.add_select(
    "priority",
    "Priority",
    [
        ModalOption::new("Low", "low"),
        ModalOption::new("Normal", "normal"),
        ModalOption::new("High", "high")
            .set_description("Needs prompt attention"),
    ],
)
~~~

ModalOption separates the visible label from the submitted value. It also supports an optional description.

The add_select convenience method creates a String Select. The lower-level ModalInput enum also contains entity-select variants for User, Role, Mentionable, and Channel selections.

## Checkbox

A single Checkbox is added with:

~~~rust
.add_checkbox("acknowledged", "I have read the policy")
~~~

The convenience constructor initializes its default state to false.

## Checkbox Group and Radio Group

Both group inputs use ModalOption values:

~~~rust
.add_checkbox_group(
    "topics",
    "Topics of interest",
    [
        ModalOption::new("Announcements", "announcements"),
        ModalOption::new("Events", "events"),
        ModalOption::new("Development", "development"),
    ],
)
.add_radio_group(
    "contact",
    "Preferred contact method",
    [
        ModalOption::new("Email", "email"),
        ModalOption::new("Discord", "discord"),
    ],
)
~~~

The current validator allows one to ten Checkbox Group options and two to ten Radio Group options.

## File Upload

add_file_upload adds a required File Upload field:

~~~rust
.add_file_upload("attachment", "Attach a screenshot")
~~~

The submission contains Serenity attachment references. The framework does not download the file bytes for you.

## Input IDs and limits

Input IDs must be stable and unique within a Modal. Labels, descriptions, option counts, Modal title length, top-level input count, and Text Input lengths are validated against the limits in the implementation.

A Modal currently supports at most five top-level input components. See [Validation and limits](../reference/limits.md).

## Important implementation detail

The convenience methods are intentionally small. For properties not exposed by a convenience setter, the public ModalInput and input definitions allow lower-level construction. Check the Rust API reference for the exact fields and type paths before relying on a lower-level configuration.
