//! Rendered output is the framework/Serenity boundary.
use serenity::builder::CreateComponent;
use std::sync::Arc;

/// One Serenity component builder produced by the render layer.
#[derive(Clone)]
pub struct RenderedComponent {
    pub(crate) component: CreateComponent<'static>,
}

/// File bytes that should be included with the outgoing Discord message.
pub struct OutgoingAttachment {
    /// Filename used by the Discord attachment and by attachment:// component URIs.
    pub filename: String,
    /// Shared bytes for the outgoing attachment.
    pub bytes: Arc<Vec<u8>>,
}

/// One complete Components V2 message and its outgoing attachments.
pub struct RenderedMessage {
    pub(crate) components: Vec<RenderedComponent>,
    pub(crate) attachments: Vec<OutgoingAttachment>,
}
impl std::fmt::Debug for RenderedMessage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RenderedMessage")
            .field("component_count", &self.components.len())
            .field("attachment_count", &self.attachments.len())
            .finish()
    }
}
impl RenderedMessage {
    /// Borrows the rendered Serenity component builders.
    pub fn components(&self) -> &[RenderedComponent] {
        &self.components
    }

    /// Borrows the outgoing attachments associated with this message.
    pub fn attachments(&self) -> &[OutgoingAttachment] {
        &self.attachments
    }

    /// Adds file bytes to send with the message.
    ///
    /// The filename should match the attachment URI referenced by a File
    /// component, for example attachment://report.pdf.
    pub fn add_attachment(mut self, filename: impl Into<String>, bytes: Vec<u8>) -> Self {
        self.attachments.push(OutgoingAttachment {
            filename: filename.into(),
            bytes: Arc::new(bytes),
        });
        self
    }
    /// Consumes the message into Serenity components and outgoing attachments.
    pub fn into_parts(self) -> (Vec<CreateComponent<'static>>, Vec<OutgoingAttachment>) {
        let components = self
            .components
            .into_iter()
            .map(|part| part.component)
            .collect();
        (components, self.attachments)
    }
    /// Consumes the message and returns only its Serenity components.
    ///
    /// This drops the outgoing attachment collection. Use into_parts when the
    /// message includes files that must be sent with the components.
    pub fn into_components(self) -> Vec<CreateComponent<'static>> {
        self.components
            .into_iter()
            .map(|part| part.component)
            .collect()
    }
}

/// Validates a resolved component tree against the Discord component and text budgets.
/// Validation occurs after dynamic properties and Frame contents have been expanded.
pub(crate) fn validate_component<T, D>(
    component: &super::component::Component<T, D>,
) -> anyhow::Result<()> {
    use super::component::{ButtonSlot, Component, ContainerItem, SectionAccessory};
    use super::value::{Slot, Value};

    fn text_chars<T, D>(value: &super::value::Value<String, T, D>) -> usize {
        match value {
            Value::Static(text) => text.chars().count(),
            Value::Dynamic(_) => 0, // The resolved value is checked during rendering.
        }
    }

    fn validate_static_length<T, D>(
        value: &Value<String, T, D>,
        maximum: usize,
        field: &str,
    ) -> anyhow::Result<()> {
        if let Value::Static(text) = value {
            anyhow::ensure!(
                text.chars().count() <= maximum,
                "{field} exceeds {maximum} characters"
            );
        }
        Ok(())
    }

    match component {
        Component::Text(text) => {
            anyhow::ensure!(
                text_chars(&text.content) <= super::limits::MESSAGE_MAX_TEXT_DISPLAY_CHARS,
                "Text Display exceeds {} characters",
                super::limits::MESSAGE_MAX_TEXT_DISPLAY_CHARS
            );
        }
        Component::Section(section) => {
            let slots = [&section.text.0, &section.text.1, &section.text.2];
            let populated = slots
                .iter()
                .filter(|slot| matches!(slot, Slot::Value(_)))
                .count();
            anyhow::ensure!(
                populated >= super::limits::SECTION_MIN_TEXT_DISPLAYS,
                "Section must contain at least one Text Display"
            );
            anyhow::ensure!(
                populated <= super::limits::SECTION_MAX_TEXT_DISPLAYS,
                "Section contains too many Text Displays"
            );
            anyhow::ensure!(
                section.accessory.is_some(),
                "Section requires a Button or Thumbnail accessory"
            );
            let chars = slots
                .iter()
                .map(|slot| match slot {
                    Slot::Empty => 0,
                    Slot::Value(value) => text_chars(value),
                })
                .sum::<usize>();
            anyhow::ensure!(
                chars <= super::limits::MESSAGE_MAX_TEXT_DISPLAY_CHARS,
                "Section Text Displays exceed the message text budget"
            );
            if let Some(accessory) = &section.accessory {
                match accessory {
                    SectionAccessory::Thumbnail(thumbnail) => {
                        if let Some(Value::Static(description)) = &thumbnail.description {
                            anyhow::ensure!(
                                description.chars().count() <= 1_024,
                                "Thumbnail description exceeds 1024 characters"
                            );
                        }
                    }
                    SectionAccessory::Button(button) => {
                        validate_static_length(
                            &button.label,
                            super::limits::BUTTON_LABEL_MAX_CHARS,
                            "Button label",
                        )?;
                    }
                }
            }
        }
        Component::Container(container) => {
            anyhow::ensure!(
                container.children.len() <= super::limits::CONTAINER_MAX_DIRECT_CHILDREN,
                "Container has {} direct children; maximum is {}",
                container.children.len(),
                super::limits::CONTAINER_MAX_DIRECT_CHILDREN
            );
            for child in &container.children {
                if let ContainerItem::Component(component) = child {
                    validate_component(component)?;
                }
            }
        }
        Component::ButtonRow(row) => {
            anyhow::ensure!(
                (super::limits::BUTTON_ROW_MIN_BUTTONS..=super::limits::BUTTON_ROW_MAX_BUTTONS)
                    .contains(&row.populated()),
                "Button Action Row must contain between {} and {} buttons",
                super::limits::BUTTON_ROW_MIN_BUTTONS,
                super::limits::BUTTON_ROW_MAX_BUTTONS
            );
            for slot in [
                &row.slots.0,
                &row.slots.1,
                &row.slots.2,
                &row.slots.3,
                &row.slots.4,
            ] {
                match slot {
                    ButtonSlot::Button(button) => validate_static_length(
                        &button.label,
                        super::limits::BUTTON_LABEL_MAX_CHARS,
                        "Button label",
                    )?,
                    ButtonSlot::LinkButton(button) => {
                        validate_static_length(
                            &button.label,
                            super::limits::BUTTON_LABEL_MAX_CHARS,
                            "Link Button label",
                        )?;
                        validate_static_length(
                            &button.url,
                            super::limits::LINK_BUTTON_URL_MAX_CHARS,
                            "Link Button URL",
                        )?;
                    }
                    ButtonSlot::Empty => {}
                }
            }
        }
        Component::MediaGallery(gallery) => {
            anyhow::ensure!(
                !gallery.items.is_empty(),
                "Media Gallery must contain at least one item"
            );
            anyhow::ensure!(
                gallery.items.len() <= super::limits::MEDIA_GALLERY_MAX_ITEMS,
                "Media Gallery has {} items; maximum is {}",
                gallery.items.len(),
                super::limits::MEDIA_GALLERY_MAX_ITEMS
            );
            for item in &gallery.items {
                if let Some(Value::Static(description)) = &item.description {
                    anyhow::ensure!(
                        description.chars().count() <= 1_024,
                        "Media Gallery item description exceeds 1024 characters"
                    );
                }
            }
        }
        Component::Select(crate::page::select::SelectMenu::String(menu)) => {
            anyhow::ensure!(
                menu.options.len() <= super::limits::STRING_SELECT_MAX_OPTIONS,
                "String Select has too many options"
            );
            if let Some(Value::Static(placeholder)) = &menu.placeholder {
                anyhow::ensure!(
                    placeholder.chars().count() <= super::limits::SELECT_PLACEHOLDER_MAX_CHARS,
                    "String Select placeholder exceeds {} characters",
                    super::limits::SELECT_PLACEHOLDER_MAX_CHARS
                );
            }
            for option in &menu.options {
                validate_static_length(
                    &option.label,
                    super::limits::SELECT_OPTION_MAX_CHARS,
                    "String Select option label",
                )?;
                anyhow::ensure!(
                    option.value.chars().count() <= super::limits::SELECT_OPTION_MAX_CHARS,
                    "String Select option value exceeds {} characters",
                    super::limits::SELECT_OPTION_MAX_CHARS
                );
                if let Some(Value::Static(description)) = &option.description {
                    anyhow::ensure!(
                        description.chars().count() <= super::limits::SELECT_OPTION_MAX_CHARS,
                        "String Select option description exceeds {} characters",
                        super::limits::SELECT_OPTION_MAX_CHARS
                    );
                }
                if let Value::Static(disabled) = &option.disabled {
                    anyhow::ensure!(
                        !disabled,
                        "Discord String Select options do not support per-option disabled state"
                    );
                }
            }
        }
        Component::Select(_) => {}
        Component::Button(button) => {
            validate_static_length(
                &button.label,
                super::limits::BUTTON_LABEL_MAX_CHARS,
                "Button label",
            )?;
        }
        Component::LinkButton(button) => {
            validate_static_length(
                &button.label,
                super::limits::BUTTON_LABEL_MAX_CHARS,
                "Link Button label",
            )?;
            validate_static_length(
                &button.url,
                super::limits::LINK_BUTTON_URL_MAX_CHARS,
                "Link Button URL",
            )?;
        }
        Component::Separator(_) | Component::File(_) => {}
    }
    Ok(())
}
