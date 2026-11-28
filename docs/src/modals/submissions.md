# Reading Modal submissions

A Modal submission contains values from Discord. It is separate from the original Page data passed to the Modal.

Robo-Pope provides two callback styles:

- on_submit receives a ModalSubmission so application code can read fields manually.
- on_submit_typed asks Serde to deserialize the submitted fields into a developer-defined type.

## Typed submissions

The field names in the target struct must match the Modal input IDs.

~~~rust
#[derive(Debug, Deserialize)]
struct TicketForm {
    subject: String,
    details: String,
    priority: String,
    acknowledged: bool,
}

Modal::<TicketData, BotDatabase>::new("create-ticket")
    .set_title("Create a ticket")
    .add_text_input("subject", "Subject", TextInputStyle::Short)
    .add_text_input("details", "Details", TextInputStyle::Paragraph)
    .add_select(
        "priority",
        "Priority",
        [
            ModalOption::new("Low", "low"),
            ModalOption::new("High", "high"),
        ],
    )
    .add_checkbox("acknowledged", "I agree")
    .on_submit_typed(
        |ctx: Ctx<BotDatabase>, original: TicketData, form: TicketForm| async move {
            ctx.app.db.tickets
                .create(&original.user_id, form)
                .await?;
            ctx.reply("Ticket submitted.").await?;
            Ok(())
        },
    )
    .register(&app)?;
~~~

The typed callback receives the original serialized Page or Modal data as its second argument and the deserialized form as its third argument.

Missing fields, unexpected value types, or Serde errors cause deserialization to fail and are returned through anyhow.

## Raw ModalSubmission

Use on_submit when the form has optional fields, dynamic field sets, or values that should be handled manually:

~~~rust
.on_submit(
    |ctx: Ctx<BotDatabase>, data: TicketData, submission: ModalSubmission| async move {
        let subject = submission.text("subject")?;
        let agreed = submission.boolean("acknowledged")?;

        if !agreed {
            ctx.reply("You must acknowledge the policy.").await?;
            return Ok(());
        }

        ctx.app.db.tickets
            .create_from_raw(&data.user_id, subject, &submission)
            .await?;
        ctx.reply("Submitted.").await?;
        Ok(())
    },
)
~~~

ModalSubmission exposes these typed accessors:

| Accessor | Expected input |
|---|---|
| text(id) | Text Input |
| strings(id) | String Select, Radio Group, or Checkbox Group |
| users(id) | User selection |
| roles(id) | Role selection |
| mentionables(id) | Mentionable selection |
| channels(id) | Channel selection |
| files(id) | File Upload |
| boolean(id) | Checkbox |

Each accessor returns an error if the ID is missing or the submitted value has the wrong kind.

## Serde shape of values

The deserialize method maps each submitted value into JSON before handing it to Serde.

- Text Input becomes a String.
- Checkbox becomes a Boolean.
- String Select and Checkbox Group become arrays of strings, including an empty array when no values are selected.
- Radio Group becomes null for no selection, a String for one value, or an array for multiple values.
- User, Role, and Channel selections become arrays of numeric IDs.
- Mentionable selections become arrays of objects with kind and id fields.
- File Upload becomes an array of attachment metadata objects.

The distinction between Radio Group and Checkbox Group is intentional. A Radio Group can represent an optional scalar choice, while a Checkbox Group is a list.

## File Uploads are references

ModalSubmission::files returns Serenity Attachment objects. It does not fetch or persist the uploaded file content. Use the attachment metadata and URL according to your application's file-handling and security requirements.

## Opening a Modal

A registered Modal is rendered before it is opened:

~~~rust
let registered = ctx.app.modals.query::<TicketData>("create-ticket")?;
let modal = registered.render(&ctx.app, original_data).await?;
ctx.open_modal(modal).await?;
~~~

open_modal sends the Modal as the initial response to the component interaction. It cannot be used after that interaction has already been acknowledged with reply or defer.
