# Layout and content components

A Page is an ordered sequence of top-level items. Each builder call appends one item; separate Text Display calls remain separate components.

## Text Display

Text is Markdown content displayed by Discord. Use Page::add_text or Container::add_text:

~~~rust
app.page::<ProfileData>("profile")
    .add_text("# Profile")
    .add_text("This is a second, separate Text Display.");
~~~

The content accepts either a static String or an asynchronous dynamic callback. It is validated against the message-wide Text Display character budget after dynamic values and Frames have been resolved.

## Section

A Section displays one to three Text Displays alongside one optional accessory. The accessory can be a Thumbnail or an interactive Button.

~~~rust
Section::new()
    .set_text(
        "Account status",
        "Active member",
        None,
    )
    .set_accessory(
        Thumbnail::new("https://example.com/avatar.png")
            .set_description("Member avatar"),
    )
~~~

set_text replaces all three slots. Each slot accepts a static string, a dynamic string callback, or an empty optional string. At least one slot must be populated.

set_accessory replaces the current accessory. Only one accessory is allowed. A Button accessory is interactive and therefore needs its own execution ID and callback.

## Container

A Container groups supported components in insertion order. It supports an optional accent color and a spoiler flag.

~~~rust
Container::new()
    .set_accent_color(0x5865F2)
    .set_spoiler(false)
    .add_text("## Recent activity")
    .add_separator(Separator::new())
    .add_text("No recent activity.")
~~~

The current Container builder exposes methods to append Text Displays, Sections, Separators, Buttons, Button Rows, Link Buttons, selection menus, Media Galleries, and File references. A Container cannot contain another Container.

Discord permits at most ten direct Container children in the current implementation. Nested component counts also contribute to the message-wide component budget.

## Separator

A Separator adds spacing and can show a divider:

~~~rust
Separator::new()
    .set_spacing(SeparatorSpacing::Large)
    .set_divider(true)
~~~

The default is small spacing with the divider visible. The spacing and divider properties can be resolved dynamically.

## Thumbnail

A Thumbnail is an image accessory for a Section. It cannot be inserted as a standalone Page or Container child.

~~~rust
Thumbnail::new("https://example.com/avatar.png")
    .set_description("Account avatar")
    .set_spoiler(false)
~~~

The URL, optional description, and spoiler state support static or dynamic values.

## Media Gallery

A Media Gallery contains an ordered collection of Media Items. The implementation allows up to ten items.

~~~rust
MediaGallery::new()
    .add_media(
        MediaItem::new("https://example.com/one.png")
            .set_description("First image"),
    )
    .add_media("https://example.com/two.png")
~~~

A URL can be supplied directly to add_media, or callers can construct a MediaItem to set its description and spoiler state.

- set_media replaces the whole collection.
- add_media appends a URL or MediaItem.
- add_item appends an already configured MediaItem.

An empty gallery is invalid when rendered. Each item's URL, description, and spoiler property can be dynamic.

## File attachments

A File component refers to an attachment that is sent with the message. The component itself does not read a file from disk or upload bytes.

~~~rust
let page = app
    .page::<ReportData>("report")
    .add_text("The report is attached below.")
    .add_file(File::new("attachment://report.pdf"))
    .register(&app)?;

let rendered = page
    .render(&app, report_data)
    .await?
    .add_attachment("report.pdf", report_bytes);

let (components, attachments) = rendered.into_parts();
let files = attachments
    .into_iter()
    .map(|file| CreateAttachment::bytes((*file.bytes).clone(), file.filename))
    .collect::<Vec<_>>();

let message = CreateMessage::new()
    .components(components)
    .add_files(files)
    .flags(MessageFlags::IS_COMPONENTS_V2);

channel_id.send_message(&http, message).await?;
~~~

The filename in the File URI must match the filename supplied to add_attachment. Use into_parts when outgoing attachments are present. Calling into_components consumes the RenderedMessage and returns only its components, so it is not the appropriate conversion when attachments must also be sent.

## Top-level Page composition

The Page builder currently provides these append operations:

| Builder method | Component |
|---|---|
| add_text | Text Display |
| add_section | Section |
| add_container | Container |
| add_separator | Separator |
| add_button | Interactive Button |
| add_link_button | URL Link Button |
| add_button_row | Five-position Button Action Row |
| add_selection_menu | String or entity Select menu |
| add_gallery | Media Gallery |
| add_file | File reference |
| add_frame | Dynamic region |

Use the [validation reference](../reference/limits.md) to check the current size constraints.
