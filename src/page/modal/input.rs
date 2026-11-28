//! Modal form input definitions.
//!
//! The Modal builder provides convenience methods for common inputs. These
//! public types are also available for lower-level configuration through
//! Modal::add_input.
use crate::page::value::{IntoValue, Value};

/// Discord Text Input style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextInputStyle {
    /// A single-line text input.
    Short,
    /// A multi-line paragraph input.
    Paragraph,
}

/// One Modal select or group option.
pub struct ModalOption<T, D = std::sync::Arc<()>> {
    /// Visible label, which may be static or dynamically resolved.
    pub label: Value<String, T, D>,
    /// Stable value submitted when this option is selected.
    pub value: String,
    /// Optional description displayed with the option.
    pub description: Option<Value<String, T, D>>,
}

impl<T, D> ModalOption<T, D> {
    /// Creates an option whose submitted value is independent of its display label.
    pub fn new<L: IntoValue<String, T, D>>(label: L, value: impl Into<String>) -> Self {
        Self {
            label: label.into_value(),
            value: value.into(),
            description: None,
        }
    }

    /// Sets an optional static or dynamic description.
    pub fn set_description<V: IntoValue<String, T, D>>(mut self, value: V) -> Self {
        self.description = Some(value.into_value());
        self
    }
}

/// Text Input definition with a stable field ID and Discord length constraints.
pub struct TextInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible input label.
    pub label: Value<String, T, D>,
    /// Single-line or paragraph presentation.
    pub style: TextInputStyle,
    /// Whether Discord requires a value for this input.
    pub required: bool,
    /// Optional placeholder shown while the input is empty.
    pub placeholder: Option<Value<String, T, D>>,
    /// Optional minimum number of input characters.
    pub min_length: Option<u16>,
    /// Optional maximum number of input characters.
    pub max_length: Option<u16>,
}

/// Select-style Modal input and its available options.
pub struct ModalSelectInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible input label.
    pub label: Value<String, T, D>,
    /// Available options in display order.
    pub options: Vec<ModalOption<T, D>>,
}

/// Single Checkbox input definition.
pub struct CheckboxInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible Checkbox label.
    pub label: Value<String, T, D>,
    /// Initial Checkbox state.
    pub default: bool,
}

/// Checkbox Group input definition.
pub struct CheckboxGroupInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible group label.
    pub label: Value<String, T, D>,
    /// Available options; the current validator requires one to ten.
    pub options: Vec<ModalOption<T, D>>,
}

/// Radio Group input definition.
pub struct RadioGroupInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible group label.
    pub label: Value<String, T, D>,
    /// Available options; the current validator requires two to ten.
    pub options: Vec<ModalOption<T, D>>,
}

/// File Upload input definition. Submitted values are attachment references.
pub struct FileUploadInput<T, D = std::sync::Arc<()>> {
    /// Developer-defined input ID; also used as the submitted field name.
    pub id: String,
    /// Visible File Upload label.
    pub label: Value<String, T, D>,
    /// Whether a file must be supplied.
    pub required: bool,
}

/// Supported Modal input definitions. Discord Label wrappers are added by rendering.
pub enum ModalInput<T, D = std::sync::Arc<()>> {
    /// Text Input.
    Text(TextInput<T, D>),
    /// String Select input.
    StringSelect(ModalSelectInput<T, D>),
    /// User Select input.
    UserSelect(ModalSelectInput<T, D>),
    /// Role Select input.
    RoleSelect(ModalSelectInput<T, D>),
    /// Mentionable Select input.
    MentionableSelect(ModalSelectInput<T, D>),
    /// Channel Select input.
    ChannelSelect(ModalSelectInput<T, D>),
    /// File Upload input.
    FileUpload(FileUploadInput<T, D>),
    /// Single-choice Radio Group input.
    RadioGroup(RadioGroupInput<T, D>),
    /// Multiple-choice Checkbox Group input.
    CheckboxGroup(CheckboxGroupInput<T, D>),
    /// Single Checkbox input.
    Checkbox(CheckboxInput<T, D>),
}
