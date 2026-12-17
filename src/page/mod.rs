//! Declarative Pages, Components V2 components, Frames, and Modals.
//!
//! A Page definition is built with [Page], registered with an
//! [crate::app::App], and rendered through [RegisteredPage::render]. The
//! rendered result is [RenderedMessage], which can be sent using Serenity.
//!
//! T is the serializable Page or Modal data type. D is the concrete host
//! database type carried by App-scoped builders and callback contexts.
//! Display properties may be static or asynchronous; interactive executions
//! are separate callbacks invoked by the App interaction router.
pub mod builder;
pub mod component;
pub mod execution;
pub mod frame;
pub mod limits;
pub mod modal;
pub mod render;
pub mod select;
pub mod value;

pub use builder::{Page, PageDefinition, PageItem, RegisteredPage};
pub use component::{
    Button, ButtonRow, ButtonSlot, ButtonSlots, ButtonStyle, Component, Container, ContainerItem,
    File, IntoMediaItem, LinkButton, MediaGallery, MediaItem, Section, SectionAccessory, Separator,
    SeparatorSpacing, Text, Thumbnail,
};
pub use execution::{
    Execution, SelectedChannel, SelectedMentionable, SelectedRole, SelectedUser, Selection,
};
pub use frame::{Element, Frame};
pub use modal::{
    Modal, ModalInput, ModalOption, ModalRender, ModalSubmission, RegisteredModal, SubmittedValue,
    TextInputStyle,
};
pub use render::{OutgoingAttachment, RenderedComponent, RenderedMessage};
pub use select::{
    ChannelSelect, MentionableSelect, RoleSelect, SelectMenu, SelectOption, StringSelect,
    UserSelect,
};
pub use value::{Dynamic, IntoSlot, IntoValue, Slot, Value, dynamic, dynamic_for, resolve};
