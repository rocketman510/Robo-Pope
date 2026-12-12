//! Interactive Button with display properties and an explicit execution.
use crate::app::{Ctx, Result};
use crate::page::execution::Execution;
use crate::page::value::{IntoValue, Value};
use std::future::Future;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Discord Button style. Link buttons use their own type and do not have executions.
pub enum ButtonStyle {
    Primary,
    Secondary,
    Success,
    Danger,
}

impl<T, D> IntoValue<ButtonStyle, T, D> for ButtonStyle {
    fn into_value(self) -> Value<ButtonStyle, T, D> {
        Value::Static(self)
    }
}

/// Interactive Button. Its display properties may be static or dynamic, while
/// its execution is tied to the containing Page's data.
pub struct Button<T, D = std::sync::Arc<()>> {
    /// Stable developer-defined execution ID within the containing Page.
    pub id: String,
    /// Label shown on the Button after render-time resolution.
    pub label: Value<String, T, D>,
    /// Visual Button style after render-time resolution.
    pub style: Value<ButtonStyle, T, D>,
    /// Optional Unicode emoji shown beside the Button label.
    pub emoji: Value<Option<String>, T, D>,
    /// Whether the Button is disabled in the rendered message.
    pub disabled: Value<bool, T, D>,
    pub(crate) execution: Execution<T, (), D>,
}

impl<T, D> Button<T, D> {
    /// Creates a Button using its stable developer-defined execution ID.
    ///
    /// The Button starts with a usable presentation and a placeholder execution.
    /// Replace the placeholder with set_execution when the behavior is implemented.
    pub fn new(id: impl Into<String>) -> Self
    where
        T: Send + 'static,
    {
        let id = id.into();
        let placeholder_id = id.clone();

        Self {
            id: id.clone(),
            label: Value::Static("Unimplemented".to_owned()),
            style: Value::Static(ButtonStyle::Secondary),
            emoji: Value::Static(None),
            disabled: Value::Static(false),
            execution: Execution::new(id, move |_ctx, _data| {
                let id = placeholder_id.clone();
                async move {
                    anyhow::bail!("Button '{id}' has no execution configured")
                }
            }),
        }
    }

    /// Sets a static or dynamic Button label.
    pub fn set_label<V: IntoValue<String, T, D>>(mut self, label: V) -> Self {
        self.label = label.into_value();
        self
    }

    /// Sets a static or dynamic Button style.
    pub fn set_style<V: IntoValue<ButtonStyle, T, D>>(mut self, style: V) -> Self {
        self.style = style.into_value();
        self
    }

    /// Sets a static or dynamic optional emoji.
    pub fn set_emoji<V: IntoValue<Option<String>, T, D>>(mut self, emoji: V) -> Self {
        self.emoji = emoji.into_value();
        self
    }

    /// Sets a static or dynamic disabled state.
    pub fn set_disabled<V: IntoValue<bool, T, D>>(mut self, disabled: V) -> Self {
        self.disabled = disabled.into_value();
        self
    }

    /// Replaces the placeholder or previously configured execution callback.
    ///
    /// The execution ID always remains the Button's developer-supplied ID.
    pub fn set_execution<F, Fut>(mut self, callback: F) -> Self
    where
        F: Fn(Ctx<D>, T) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
        T: Send + 'static,
    {
        self.execution = Execution::new(self.id.clone(), callback);
        self
    }
}
