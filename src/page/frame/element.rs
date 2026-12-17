//! Heterogeneous components emitted by a dynamic Frame.
use crate::page::component::*;
use crate::page::select::SelectMenu;
use std::sync::Arc;

/// One heterogeneous component emitted by a Frame.
pub struct Element<T, D = Arc<()>> {
    /// The component description emitted by this Frame element.
    pub component: Component<T, D>,
}
impl<T, D> Element<T, D> {
    /// Emits a Text Display with static or dynamic Markdown content.
    pub fn text<V: crate::page::value::IntoValue<String, T, D>>(value: V) -> Self {
        Self {
            component: Component::Text(Text::new(value)),
        }
    }
    /// Emits a Section.
    pub fn section(value: Section<T, D>) -> Self {
        Self {
            component: Component::Section(value),
        }
    }
    /// Emits a Container.
    pub fn container(value: Container<T, D>) -> Self {
        Self {
            component: Component::Container(value),
        }
    }
    /// Emits a Separator.
    pub fn separator(value: Separator<T, D>) -> Self {
        Self {
            component: Component::Separator(value),
        }
    }
    /// Emits an interactive Button with its registered execution.
    pub fn button(value: Button<T, D>) -> Self {
        Self {
            component: Component::Button(value),
        }
    }
    /// Emits a fixed five-slot Button Action Row.
    pub fn button_row(value: ButtonRow<T, D>) -> Self {
        Self {
            component: Component::ButtonRow(value),
        }
    }
    /// Emits a URL LinkButton.
    pub fn link_button(value: LinkButton<T, D>) -> Self {
        Self {
            component: Component::LinkButton(value),
        }
    }
    /// Emits a Media Gallery.
    pub fn gallery(value: MediaGallery<T, D>) -> Self {
        Self {
            component: Component::MediaGallery(value),
        }
    }
    /// Emits a reference to an outgoing attachment.
    pub fn file(value: File) -> Self {
        Self {
            component: Component::File(value),
        }
    }
    /// Emits a String or entity selection menu.
    pub fn selection_menu(value: SelectMenu<T, D>) -> Self {
        Self {
            component: Component::Select(value),
        }
    }
}
