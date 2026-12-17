//! Discord application-command definitions, registry, synchronization, and dispatch.
//!
//! Registration is local and network-free. Synchronization is a deliberate
//! bulk overwrite operation and assumes ownership of every command in each
//! managed scope.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::sync::{Arc, RwLock};

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use serenity::all::{
    Attachment, AttachmentId, ChannelId, ChannelType, Command as SerenityCommand, CommandData,
    CommandDataResolved, CommandOptionType, CommandType, CreateCommand, CreateCommandOption,
    GenericInteractionChannel, GuildId, InstallationContext, InteractionContext, Permissions,
    ResolvedTarget, Role, RoleId, User, UserId,
};

use crate::app::{App, BoxFuture, Ctx};

pub use crate::app::command_audit::{
    AuditInvocation, AuditOutcome, CommandAuditStore, CommandExecutionStatus, SqliteAuditStore,
};

/// Where a Discord application command is registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CommandScope {
    Global,
    Guild(GuildId),
}
impl CommandScope {
    fn sort_key(self) -> (u8, u64) {
        match self {
            Self::Global => (0, 0),
            Self::Guild(id) => (1, id.get()),
        }
    }
}

/// Supported Discord slash-command option types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandOptionKind {
    SubCommand,
    SubCommandGroup,
    String,
    Integer,
    Number,
    Boolean,
    User,
    Channel,
    Role,
    Mentionable,
    Attachment,
}
impl CommandOptionKind {
    fn discord(self) -> CommandOptionType {
        match self {
            Self::SubCommand => CommandOptionType::SubCommand,
            Self::SubCommandGroup => CommandOptionType::SubCommandGroup,
            Self::String => CommandOptionType::String,
            Self::Integer => CommandOptionType::Integer,
            Self::Number => CommandOptionType::Number,
            Self::Boolean => CommandOptionType::Boolean,
            Self::User => CommandOptionType::User,
            Self::Channel => CommandOptionType::Channel,
            Self::Role => CommandOptionType::Role,
            Self::Mentionable => CommandOptionType::Mentionable,
            Self::Attachment => CommandOptionType::Attachment,
        }
    }
    fn is_primitive(self) -> bool {
        !matches!(self, Self::SubCommand | Self::SubCommandGroup)
    }
    fn is_entity(self) -> bool {
        matches!(
            self,
            Self::User | Self::Channel | Self::Role | Self::Mentionable | Self::Attachment
        )
    }
}

/// A statically declared Discord slash-option choice.
#[derive(Debug, Clone, PartialEq)]
pub enum CommandChoiceValue {
    String(String),
    Integer(i64),
    Number(f64),
}

/// One option or nested node in a slash-command option tree.
#[derive(Debug, Clone)]
pub struct CommandOption {
    kind: CommandOptionKind,
    name: String,
    description: String,
    required: bool,
    autocomplete: bool,
    choices: Vec<CommandChoiceValue>,
    choice_names: Vec<(String, HashMap<String, String>)>,
    options: Vec<CommandOption>,
    name_localizations: HashMap<String, String>,
    description_localizations: HashMap<String, String>,
    min_length: Option<u16>,
    max_length: Option<u16>,
    min_integer: Option<i64>,
    max_integer: Option<i64>,
    min_number: Option<f64>,
    max_number: Option<f64>,
    channel_types: Vec<ChannelType>,
}
impl CommandOption {
    /// Starts a primitive option, subcommand, or subcommand-group definition.
    pub fn new(
        kind: CommandOptionKind,
        name: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            name: name.into(),
            description: description.into(),
            required: false,
            autocomplete: false,
            choices: Vec::new(),
            choice_names: Vec::new(),
            options: Vec::new(),
            name_localizations: HashMap::new(),
            description_localizations: HashMap::new(),
            min_length: None,
            max_length: None,
            min_integer: None,
            max_integer: None,
            min_number: None,
            max_number: None,
            channel_types: Vec::new(),
        }
    }
    pub fn required(mut self, required: bool) -> Self {
        self.required = required;
        self
    }
    pub fn autocomplete(mut self, enabled: bool) -> Self {
        self.autocomplete = enabled;
        self
    }
    pub fn add_string_choice(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.choice_names.push((name.into(), HashMap::new()));
        self.choices.push(CommandChoiceValue::String(value.into()));
        self
    }
    pub fn add_integer_choice(mut self, name: impl Into<String>, value: i64) -> Self {
        self.choice_names.push((name.into(), HashMap::new()));
        self.choices.push(CommandChoiceValue::Integer(value));
        self
    }
    pub fn add_number_choice(mut self, name: impl Into<String>, value: f64) -> Self {
        self.choice_names.push((name.into(), HashMap::new()));
        self.choices.push(CommandChoiceValue::Number(value));
        self
    }
    pub fn add_string_choice_localized(
        mut self,
        name: impl Into<String>,
        value: impl Into<String>,
        localizations: HashMap<String, String>,
    ) -> Self {
        self.choice_names.push((name.into(), localizations));
        self.choices.push(CommandChoiceValue::String(value.into()));
        self
    }
    pub fn add_integer_choice_localized(
        mut self,
        name: impl Into<String>,
        value: i64,
        localizations: HashMap<String, String>,
    ) -> Self {
        self.choice_names.push((name.into(), localizations));
        self.choices.push(CommandChoiceValue::Integer(value));
        self
    }
    pub fn add_number_choice_localized(
        mut self,
        name: impl Into<String>,
        value: f64,
        localizations: HashMap<String, String>,
    ) -> Self {
        self.choice_names.push((name.into(), localizations));
        self.choices.push(CommandChoiceValue::Number(value));
        self
    }
    pub fn name_localized(mut self, locale: impl Into<String>, value: impl Into<String>) -> Self {
        self.name_localizations.insert(locale.into(), value.into());
        self
    }
    pub fn description_localized(
        mut self,
        locale: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.description_localizations
            .insert(locale.into(), value.into());
        self
    }
    pub fn min_length(mut self, value: u16) -> Self {
        self.min_length = Some(value);
        self
    }
    pub fn max_length(mut self, value: u16) -> Self {
        self.max_length = Some(value);
        self
    }
    pub fn min_integer(mut self, value: i64) -> Self {
        self.min_integer = Some(value);
        self
    }
    pub fn max_integer(mut self, value: i64) -> Self {
        self.max_integer = Some(value);
        self
    }
    pub fn min_number(mut self, value: f64) -> Self {
        self.min_number = Some(value);
        self
    }
    pub fn max_number(mut self, value: f64) -> Self {
        self.max_number = Some(value);
        self
    }
    pub fn channel_types(mut self, values: impl IntoIterator<Item = ChannelType>) -> Self {
        self.channel_types = values.into_iter().collect();
        self
    }
    pub fn add_sub_option(mut self, option: CommandOption) -> Self {
        self.options.push(option);
        self
    }
    pub fn option(self, option: CommandOption) -> Self {
        self.add_sub_option(option)
    }

    fn validate(&self, depth: usize) -> anyhow::Result<()> {
        anyhow::ensure!(
            depth <= 2,
            "Slash option nesting cannot exceed subcommand groups and subcommands"
        );
        validate_name(&self.name, true, "option")?;
        validate_description(&self.description, "option")?;
        for (locale, value) in &self.name_localizations {
            anyhow::ensure!(
                !locale.is_empty(),
                "Option localization locale cannot be empty"
            );
            validate_name(value, true, "localized option")?;
        }
        for (locale, value) in &self.description_localizations {
            anyhow::ensure!(
                !locale.is_empty(),
                "Option description locale cannot be empty"
            );
            validate_description(value, "localized option")?;
        }
        anyhow::ensure!(
            self.options.len() <= 25,
            "A slash option node cannot contain more than 25 children"
        );
        if self.kind.is_primitive() {
            anyhow::ensure!(
                self.options.is_empty(),
                "Primitive slash options cannot contain nested options"
            );
        } else {
            anyhow::ensure!(
                self.kind != CommandOptionKind::SubCommandGroup || !self.options.is_empty(),
                "Subcommand groups must contain at least one subcommand"
            );
            let mut optional_seen = false;
            let mut names = HashSet::new();
            for child in &self.options {
                anyhow::ensure!(
                    names.insert(child.name.as_str()),
                    "Duplicate nested slash option name '{}'",
                    child.name
                );
                if child.required {
                    anyhow::ensure!(
                        !optional_seen,
                        "Required nested options must appear before optional options"
                    );
                } else if child.kind.is_primitive() {
                    optional_seen = true;
                }
            }
            anyhow::ensure!(
                !self.required,
                "Subcommands and groups cannot be marked required"
            );
            anyhow::ensure!(
                self.choices.is_empty() && !self.autocomplete,
                "Subcommands and groups cannot have choices or autocomplete"
            );
            anyhow::ensure!(
                self.min_length.is_none()
                    && self.max_length.is_none()
                    && self.min_integer.is_none()
                    && self.max_integer.is_none()
                    && self.min_number.is_none()
                    && self.max_number.is_none()
                    && self.channel_types.is_empty(),
                "Subcommands and groups cannot have primitive option constraints"
            );
            for child in &self.options {
                match self.kind {
                    CommandOptionKind::SubCommandGroup => anyhow::ensure!(
                        child.kind == CommandOptionKind::SubCommand,
                        "Subcommand groups may contain only subcommands"
                    ),
                    CommandOptionKind::SubCommand => anyhow::ensure!(
                        child.kind.is_primitive(),
                        "Subcommands may contain only primitive options"
                    ),
                    _ => unreachable!(),
                }
                child.validate(depth + 1)?;
            }
        }
        if self.kind.is_primitive() {
            anyhow::ensure!(
                self.choices.len() <= 25,
                "A slash option cannot contain more than 25 choices"
            );
            anyhow::ensure!(
                !(self.autocomplete && !self.choices.is_empty()),
                "Choices and autocomplete cannot be enabled together"
            );
            anyhow::ensure!(
                !self.autocomplete
                    || matches!(
                        self.kind,
                        CommandOptionKind::String
                            | CommandOptionKind::Integer
                            | CommandOptionKind::Number
                    ),
                "Autocomplete is supported only for string, integer, and number options"
            );
            anyhow::ensure!(
                self.choices.is_empty()
                    || matches!(
                        self.kind,
                        CommandOptionKind::String
                            | CommandOptionKind::Integer
                            | CommandOptionKind::Number
                    ),
                "Choices are supported only for string, integer, and number options"
            );
            for ((name, locales), choice) in self.choice_names.iter().zip(self.choices.iter()) {
                anyhow::ensure!(
                    !name.is_empty() && name.chars().count() <= 100,
                    "Choice names must contain 1 through 100 characters"
                );
                for (locale, localized) in locales {
                    anyhow::ensure!(
                        !locale.is_empty()
                            && !localized.is_empty()
                            && localized.chars().count() <= 100,
                        "Localized choice names must contain 1 through 100 characters"
                    );
                }
                let _ = choice;
            }
            for choice in &self.choices {
                match (self.kind, choice) {
                    (CommandOptionKind::String, CommandChoiceValue::String(value)) => {
                        let length = value.chars().count();
                        anyhow::ensure!(
                            length <= 100,
                            "String choice value exceeds 100 characters"
                        );
                        if let Some(min) = self.min_length {
                            anyhow::ensure!(
                                length >= min as usize,
                                "String choice value is shorter than the option minimum"
                            );
                        }
                        if let Some(max) = self.max_length {
                            anyhow::ensure!(
                                length <= max as usize,
                                "String choice value exceeds the option maximum"
                            );
                        }
                    }
                    (CommandOptionKind::Integer, CommandChoiceValue::Integer(value)) => {
                        anyhow::ensure!(
                            value.unsigned_abs() <= (1_u64 << 53),
                            "Integer choice exceeds Discord's safe integer range"
                        );
                        if let Some(min) = self.min_integer {
                            anyhow::ensure!(
                                *value >= min,
                                "Integer choice is below the option minimum"
                            );
                        }
                        if let Some(max) = self.max_integer {
                            anyhow::ensure!(
                                *value <= max,
                                "Integer choice exceeds the option maximum"
                            );
                        }
                    }
                    (CommandOptionKind::Number, CommandChoiceValue::Number(value)) => {
                        anyhow::ensure!(value.is_finite(), "Number choices must be finite");
                        if let Some(min) = self.min_number {
                            anyhow::ensure!(
                                *value >= min,
                                "Number choice is below the option minimum"
                            );
                        }
                        if let Some(max) = self.max_number {
                            anyhow::ensure!(
                                *value <= max,
                                "Number choice exceeds the option maximum"
                            );
                        }
                    }
                    _ => anyhow::bail!("Choice value type does not match the declared option type"),
                }
            }
            anyhow::ensure!(
                self.min_length.is_none() && self.max_length.is_none()
                    || self.kind == CommandOptionKind::String,
                "String length constraints require a string option"
            );
            if let Some(min) = self.min_length {
                anyhow::ensure!(min <= 6000, "String minimum length cannot exceed 6000");
            }
            if let Some(max) = self.max_length {
                anyhow::ensure!(
                    (1..=6000).contains(&max),
                    "String maximum length must be 1 through 6000"
                );
            }
            if let (Some(min), Some(max)) = (self.min_length, self.max_length) {
                anyhow::ensure!(
                    min <= max,
                    "String minimum length cannot exceed maximum length"
                );
            }
            anyhow::ensure!(
                self.min_integer.is_none() && self.max_integer.is_none()
                    || self.kind == CommandOptionKind::Integer,
                "Integer bounds require an integer option"
            );
            if let Some(value) = self.min_integer {
                anyhow::ensure!(
                    value.unsigned_abs() <= (1_u64 << 53),
                    "Integer minimum exceeds Discord's safe integer range"
                );
            }
            if let Some(value) = self.max_integer {
                anyhow::ensure!(
                    value.unsigned_abs() <= (1_u64 << 53),
                    "Integer maximum exceeds Discord's safe integer range"
                );
            }
            if let (Some(min), Some(max)) = (self.min_integer, self.max_integer) {
                anyhow::ensure!(min <= max, "Integer minimum cannot exceed maximum");
            }
            anyhow::ensure!(
                self.min_number.is_none() && self.max_number.is_none()
                    || self.kind == CommandOptionKind::Number,
                "Number bounds require a number option"
            );
            if let Some(value) = self.min_number {
                anyhow::ensure!(value.is_finite(), "Number minimum must be finite");
            }
            if let Some(value) = self.max_number {
                anyhow::ensure!(value.is_finite(), "Number maximum must be finite");
            }
            if let (Some(min), Some(max)) = (self.min_number, self.max_number) {
                anyhow::ensure!(min <= max, "Number minimum cannot exceed maximum");
            }
            anyhow::ensure!(
                self.channel_types.is_empty() || self.kind == CommandOptionKind::Channel,
                "Channel type restrictions require a channel option"
            );
        }
        Ok(())
    }

    fn to_serenity(&self) -> CreateCommandOption<'static> {
        let mut builder = CreateCommandOption::new(
            self.kind.discord(),
            self.name.clone(),
            self.description.clone(),
        );
        for (locale, value) in &self.name_localizations {
            builder = builder.name_localized(locale.clone(), value.clone());
        }
        for (locale, value) in &self.description_localizations {
            builder = builder.description_localized(locale.clone(), value.clone());
        }
        for ((name, localizations), value) in self.choice_names.iter().zip(self.choices.iter()) {
            let localized = localizations
                .iter()
                .map(|(locale, text)| {
                    (
                        std::borrow::Cow::Owned(locale.clone()),
                        std::borrow::Cow::Owned(text.clone()),
                    )
                })
                .collect::<HashMap<_, _>>();
            builder = match value {
                CommandChoiceValue::String(value) if localizations.is_empty() => {
                    builder.add_string_choice(name.clone(), value.clone())
                }
                CommandChoiceValue::String(value) => {
                    builder.add_string_choice_localized(name.clone(), value.clone(), localized)
                }
                CommandChoiceValue::Integer(value) if localizations.is_empty() => {
                    builder.add_int_choice(name.clone(), *value)
                }
                CommandChoiceValue::Integer(value) => {
                    builder.add_int_choice_localized(name.clone(), *value, localized)
                }
                CommandChoiceValue::Number(value) if localizations.is_empty() => {
                    builder.add_number_choice(name.clone(), *value)
                }
                CommandChoiceValue::Number(value) => {
                    builder.add_number_choice_localized(name.clone(), *value, localized)
                }
            };
        }
        builder = builder
            .required(self.required)
            .set_autocomplete(self.autocomplete);
        if !self.channel_types.is_empty() {
            builder = builder.channel_types(self.channel_types.clone());
        }
        if let Some(value) = self.min_length {
            builder = builder.min_length(value);
        }
        if let Some(value) = self.max_length {
            builder = builder.max_length(value);
        }
        if let Some(value) = self.min_integer {
            builder = builder.min_int_value(value);
        }
        if let Some(value) = self.max_integer {
            builder = builder.max_int_value(value);
        }
        if let Some(value) = self.min_number {
            builder = builder.min_number_value(value);
        }
        if let Some(value) = self.max_number {
            builder = builder.max_number_value(value);
        }
        if !self.options.is_empty() {
            builder = builder.set_sub_options(
                self.options
                    .iter()
                    .map(Self::to_serenity)
                    .collect::<Vec<_>>(),
            );
        }
        builder.into_owned()
    }
}

fn validate_name(value: &str, slash: bool, label: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !value.is_empty() && value.chars().count() <= 32,
        "{label} name must contain between 1 and 32 characters"
    );
    if slash {
        anyhow::ensure!(
            value.bytes().all(|byte| byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'-'),
            "{label} name must use lowercase ASCII letters, digits, underscores, or hyphens"
        );
    }
    Ok(())
}
fn validate_description(value: &str, label: &str) -> anyhow::Result<()> {
    anyhow::ensure!(
        !value.is_empty() && value.chars().count() <= 100,
        "{label} description must contain between 1 and 100 characters"
    );
    Ok(())
}

#[derive(Debug, Clone)]
struct CommandMetadata {
    name: String,
    scope: CommandScope,
    name_localizations: HashMap<String, String>,
    default_member_permissions: Option<Permissions>,
    contexts: Option<Vec<InteractionContext>>,
    integration_types: Option<Vec<InstallationContext>>,
    nsfw: bool,
}
impl CommandMetadata {
    fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            scope: CommandScope::Global,
            name_localizations: HashMap::new(),
            default_member_permissions: None,
            contexts: None,
            integration_types: None,
            nsfw: false,
        }
    }
    fn validate(&self, slash: bool) -> anyhow::Result<()> {
        validate_name(&self.name, slash, "command")?;
        for (locale, value) in &self.name_localizations {
            anyhow::ensure!(
                !locale.is_empty(),
                "Command localization locale cannot be empty"
            );
            validate_name(value, slash, "localized command")?;
        }
        if matches!(self.scope, CommandScope::Guild(_)) {
            anyhow::ensure!(
                self.contexts.is_none() && self.integration_types.is_none(),
                "Discord invocation contexts and installation types may be set only on global commands"
            );
        }
        if let Some(values) = &self.contexts {
            anyhow::ensure!(
                !values.is_empty(),
                "At least one interaction context is required"
            );
        }
        if let Some(values) = &self.integration_types {
            anyhow::ensure!(
                !values.is_empty(),
                "At least one installation type is required"
            );
        }
        Ok(())
    }
    fn add_to_builder(&self, mut builder: CreateCommand<'static>) -> CreateCommand<'static> {
        for (locale, value) in &self.name_localizations {
            builder = builder.name_localized(locale.clone(), value.clone());
        }
        if let Some(permissions) = self.default_member_permissions {
            builder = builder.default_member_permissions(permissions);
        }
        if let Some(contexts) = &self.contexts {
            builder = builder.contexts(contexts.clone().into());
        }
        if let Some(types) = &self.integration_types {
            builder = builder.integration_types(types.clone().into());
        }
        builder.nsfw(self.nsfw)
    }
}

/// A slash command's typed submitted option data.
#[derive(Debug, Clone)]
pub struct CommandInput {
    values: Map<String, Value>,
    resolved: CommandDataResolved,
}
impl CommandInput {
    /// Reads one named option.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    /// Deserializes the selected option tree into an application-defined Serde type.
    pub fn deserialize<T: DeserializeOwned>(&self) -> anyhow::Result<T> {
        Ok(serde_json::from_value(Value::Object(self.values.clone()))?)
    }

    /// Returns the normalized option object as JSON.
    pub fn as_json(&self) -> Value {
        Value::Object(self.values.clone())
    }

    /// Returns the Discord-resolved user referenced by an option.
    pub fn resolved_user(&self, id: UserId) -> Option<&User> {
        self.resolved.users.get(&id)
    }

    /// Returns the Discord-resolved role referenced by an option.
    pub fn resolved_role(&self, id: RoleId) -> Option<&Role> {
        self.resolved.roles.get(&id)
    }

    /// Returns the Discord-resolved channel referenced by an option.
    pub fn resolved_channel(&self, id: ChannelId) -> Option<&GenericInteractionChannel> {
        self.resolved.channels.get(&id.widen())
    }

    /// Returns the Discord-resolved attachment referenced by an option.
    pub fn resolved_attachment(&self, id: AttachmentId) -> Option<&Attachment> {
        self.resolved.attachments.get(&id)
    }

    /// Returns the partial guild member for a resolved user, when Discord supplied one.
    pub fn resolved_member(&self, id: UserId) -> Option<&serenity::all::PartialMember> {
        self.resolved.members.get(&id)
    }

    fn from_command_data(data: &CommandData) -> anyhow::Result<Self> {
        let serialized = serde_json::to_value(&data.options)?;
        let array = serialized
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("Discord command options were not an array"))?;
        let mut values = Map::new();
        for item in array {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Discord command option omitted its name"))?;
            let value = if let Some(children) = item.get("options").and_then(Value::as_array) {
                Self::from_json_option_array(children)?
            } else {
                item.get("value")
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("Discord option '{name}' omitted its value"))?
            };
            anyhow::ensure!(
                !values.contains_key(name),
                "Duplicate Discord command option '{name}'"
            );
            values.insert(name.to_owned(), value);
        }
        Ok(Self {
            values,
            resolved: data.resolved.clone(),
        })
    }

    fn from_json_option_array(array: &[Value]) -> anyhow::Result<Value> {
        let mut map = Map::new();
        for item in array {
            let name = item
                .get("name")
                .and_then(Value::as_str)
                .ok_or_else(|| anyhow::anyhow!("Discord nested option omitted its name"))?;
            let value = if let Some(children) = item.get("options").and_then(Value::as_array) {
                Self::from_json_option_array(children)?
            } else {
                item.get("value").cloned().ok_or_else(|| {
                    anyhow::anyhow!("Discord nested option '{name}' omitted its value")
                })?
            };
            anyhow::ensure!(
                !map.contains_key(name),
                "Duplicate Discord nested option '{name}'"
            );
            map.insert(name.to_owned(), value);
        }
        Ok(Value::Object(map))
    }
}

/// Selected resolved user and optional partial guild member.
#[derive(Debug, Clone)]
pub struct CommandUserTarget {
    pub id: serenity::all::UserId,
    pub user: serenity::all::User,
    pub member: Option<serenity::all::PartialMember>,
}

/// Selected resolved message with immutable identity fields exposed directly.
#[derive(Debug, Clone)]
pub struct CommandMessageTarget {
    pub id: serenity::all::MessageId,
    pub channel_id: serenity::all::GenericChannelId,
    pub guild_id: Option<GuildId>,
    pub author_id: serenity::all::UserId,
    pub message: serenity::all::Message,
}

/// One of the three supported typed command callback inputs.
#[derive(Debug, Clone)]
pub enum CommandEvent {
    ChatInput(CommandInput),
    User(CommandUserTarget),
    Message(CommandMessageTarget),
}

type CommandHandler<D> = Arc<
    dyn Fn(Ctx<D>, CommandEvent) -> BoxFuture<'static, anyhow::Result<()>> + Send + Sync + 'static,
>;

struct CommandDefinition<D> {
    metadata: CommandMetadata,
    kind: CommandType,
    description: Option<String>,
    description_localizations: HashMap<String, String>,
    options: Vec<CommandOption>,
    handler: Option<CommandHandler<D>>,
}
impl<D> CommandDefinition<D> {
    fn validate(&self) -> anyhow::Result<()> {
        self.metadata
            .validate(self.kind == CommandType::ChatInput)?;
        match self.kind {
            CommandType::ChatInput => {
                validate_description(self.description.as_deref().unwrap_or(""), "slash command")?;
                for (locale, value) in &self.description_localizations {
                    anyhow::ensure!(
                        !locale.is_empty(),
                        "Description localization locale cannot be empty"
                    );
                    validate_description(value, "localized slash command")?;
                }
                anyhow::ensure!(
                    self.options.len() <= 25,
                    "A slash command cannot contain more than 25 top-level options"
                );
                let mut saw_optional = false;
                let mut top_level_names = HashSet::new();
                let mut saw_subcommand = false;
                let mut saw_primitive = false;
                for option in &self.options {
                    anyhow::ensure!(
                        top_level_names.insert(option.name.as_str()),
                        "Duplicate top-level slash option name '{}'",
                        option.name
                    );
                    saw_subcommand |= matches!(
                        option.kind,
                        CommandOptionKind::SubCommand | CommandOptionKind::SubCommandGroup
                    );
                    saw_primitive |= option.kind.is_primitive();
                    if option.required {
                        anyhow::ensure!(
                            !saw_optional,
                            "Required options must appear before optional options"
                        );
                    } else if option.kind.is_primitive() {
                        saw_optional = true;
                    }
                    option.validate(0)?;
                }
                anyhow::ensure!(
                    !(saw_subcommand && saw_primitive),
                    "A slash command cannot mix subcommands or groups with primitive options"
                );
            }
            CommandType::User | CommandType::Message => {
                anyhow::ensure!(
                    self.description.is_none() && self.options.is_empty(),
                    "Context-menu commands cannot have slash descriptions or options"
                );
            }
            _ => anyhow::bail!("Unsupported Discord application-command type"),
        }
        Ok(())
    }
    fn to_serenity(&self) -> CreateCommand<'static> {
        let mut builder = CreateCommand::new(self.metadata.name.clone()).kind(self.kind);
        builder = self.metadata.add_to_builder(builder);
        if let Some(description) = &self.description {
            builder = builder.description(description.clone());
        }
        for (locale, value) in &self.description_localizations {
            builder = builder.description_localized(locale.clone(), value.clone());
        }
        if !self.options.is_empty() {
            builder = builder.set_options(
                self.options
                    .iter()
                    .map(CommandOption::to_serenity)
                    .collect::<Vec<_>>(),
            );
        }
        builder.into_owned()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CommandKey {
    kind: CommandType,
    name: String,
    scope: CommandScope,
}
struct RegistryState<D> {
    definitions: HashMap<CommandKey, Arc<CommandDefinition<D>>>,
    managed_scopes: HashSet<CommandScope>,
}

/// Thread-safe immutable-definition registry for all application-command types.
pub struct CommandRegistry<D> {
    state: Arc<RwLock<RegistryState<D>>>,
}
impl<D> Clone for CommandRegistry<D> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
        }
    }
}
impl<D> Default for CommandRegistry<D> {
    fn default() -> Self {
        Self::new()
    }
}
impl<D> CommandRegistry<D> {
    /// Creates an empty command registry.
    pub fn new() -> Self {
        Self {
            state: Arc::new(RwLock::new(RegistryState {
                definitions: HashMap::new(),
                managed_scopes: HashSet::new(),
            })),
        }
    }
    fn insert(
        &self,
        definition: Arc<CommandDefinition<D>>,
    ) -> anyhow::Result<RegisteredCommand<D>> {
        definition.validate()?;
        let key = CommandKey {
            kind: definition.kind,
            name: definition.metadata.name.clone(),
            scope: definition.metadata.scope,
        };
        let mut state = self
            .state
            .write()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?;
        anyhow::ensure!(
            !state.definitions.contains_key(&key),
            "Command '{}' of type {:?} is already registered in scope {:?}",
            key.name,
            key.kind,
            key.scope
        );
        state.managed_scopes.insert(key.scope);
        state.definitions.insert(key, definition.clone());
        Ok(RegisteredCommand { definition })
    }
    /// Takes a stable immutable snapshot of every registered definition.
    pub fn snapshot(&self) -> anyhow::Result<Vec<RegisteredCommand<D>>> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?;
        Ok(state
            .definitions
            .values()
            .cloned()
            .map(|definition| RegisteredCommand { definition })
            .collect())
    }
    /// Returns every owned scope, including scopes with no current definitions.
    pub fn managed_scopes(&self) -> anyhow::Result<HashSet<CommandScope>> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?;
        Ok(state.managed_scopes.clone())
    }
    /// Captures command definitions and managed scopes under one read lock.
    ///
    /// This prevents synchronization from combining definitions from one registry
    /// state with an ownership set from a different state during concurrent writes.
    fn synchronization_snapshot(
        &self,
    ) -> anyhow::Result<(Vec<Arc<CommandDefinition<D>>>, HashSet<CommandScope>)> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?;
        Ok((
            state.definitions.values().cloned().collect(),
            state.managed_scopes.clone(),
        ))
    }
    /// Marks a scope as owned even when it has no local definitions.
    pub fn manage_scope(&self, scope: CommandScope) -> anyhow::Result<()> {
        self.state
            .write()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?
            .managed_scopes
            .insert(scope);
        Ok(())
    }
    /// Removes one definition but keeps its scope managed for remote cleanup.
    pub fn unregister(
        &self,
        kind: CommandType,
        name: &str,
        scope: CommandScope,
    ) -> anyhow::Result<bool> {
        let key = CommandKey {
            kind,
            name: name.to_owned(),
            scope,
        };
        Ok(self
            .state
            .write()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?
            .definitions
            .remove(&key)
            .is_some())
    }
    fn get(
        &self,
        kind: CommandType,
        name: &str,
        scope: CommandScope,
    ) -> anyhow::Result<Option<Arc<CommandDefinition<D>>>> {
        let state = self
            .state
            .read()
            .map_err(|_| anyhow::anyhow!("Command registry lock was poisoned"))?;
        Ok(state
            .definitions
            .get(&CommandKey {
                kind,
                name: name.to_owned(),
                scope,
            })
            .cloned())
    }
}

/// Immutable handle to a command definition after registration.
pub struct RegisteredCommand<D> {
    definition: Arc<CommandDefinition<D>>,
}
impl<D> Clone for RegisteredCommand<D> {
    fn clone(&self) -> Self {
        Self {
            definition: self.definition.clone(),
        }
    }
}
impl<D> RegisteredCommand<D> {
    pub fn kind(&self) -> CommandType {
        self.definition.kind
    }
    pub fn name(&self) -> &str {
        &self.definition.metadata.name
    }
    pub fn scope(&self) -> CommandScope {
        self.definition.metadata.scope
    }
    pub fn options(&self) -> &[CommandOption] {
        &self.definition.options
    }
    pub fn description(&self) -> Option<&str> {
        self.definition.description.as_deref()
    }
}

/// Builder for a Discord CHAT_INPUT slash command.
pub struct ChatInputCommand<D> {
    metadata: CommandMetadata,
    description: String,
    description_localizations: HashMap<String, String>,
    options: Vec<CommandOption>,
    handler: Option<CommandHandler<D>>,
}
impl<D> ChatInputCommand<D> {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            metadata: CommandMetadata::new(name),
            description: String::new(),
            description_localizations: HashMap::new(),
            options: Vec::new(),
            handler: None,
        }
    }
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = value.into();
        self
    }
    pub fn description_localized(
        mut self,
        locale: impl Into<String>,
        value: impl Into<String>,
    ) -> Self {
        self.description_localizations
            .insert(locale.into(), value.into());
        self
    }
    pub fn scope(mut self, scope: CommandScope) -> Self {
        self.metadata.scope = scope;
        self
    }
    pub fn name_localized(mut self, locale: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata
            .name_localizations
            .insert(locale.into(), value.into());
        self
    }
    pub fn default_member_permissions(mut self, value: Permissions) -> Self {
        self.metadata.default_member_permissions = Some(value);
        self
    }
    pub fn contexts(mut self, values: impl IntoIterator<Item = InteractionContext>) -> Self {
        self.metadata.contexts = Some(values.into_iter().collect());
        self
    }
    pub fn integration_types(
        mut self,
        values: impl IntoIterator<Item = InstallationContext>,
    ) -> Self {
        self.metadata.integration_types = Some(values.into_iter().collect());
        self
    }
    pub fn nsfw(mut self, value: bool) -> Self {
        self.metadata.nsfw = value;
        self
    }
    pub fn add_option(mut self, option: CommandOption) -> Self {
        self.options.push(option);
        self
    }
    pub fn option(self, option: CommandOption) -> Self {
        self.add_option(option)
    }

    /// Sets the asynchronous slash-command callback when no option data is needed.
    pub fn on_execute<F, Fut>(mut self, callback: F) -> Self
    where
        D: Clone + Send + Sync + 'static,
        F: Fn(Ctx<D>) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let callback = Arc::new(callback);
        self.handler = Some(Arc::new(move |ctx, event| {
            let callback = callback.clone();
            Box::pin(async move {
                match event {
                    CommandEvent::ChatInput(_input) => callback(ctx).await,
                    _ => anyhow::bail!("Slash command received an incompatible command target"),
                }
            })
        }));
        self
    }

    /// Sets a slash-command callback that receives the normalized option tree.
    pub fn on_execute_with_input<F, Fut>(mut self, callback: F) -> Self
    where
        D: Clone + Send + Sync + 'static,
        F: Fn(Ctx<D>, CommandInput) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let callback = Arc::new(callback);
        self.handler = Some(Arc::new(move |ctx, event| {
            let callback = callback.clone();
            Box::pin(async move {
                match event {
                    CommandEvent::ChatInput(input) => callback(ctx, input).await,
                    _ => anyhow::bail!("Slash command received an incompatible command target"),
                }
            })
        }));
        self
    }
    /// Validates and registers the command locally. No HTTP request is performed.
    pub fn register(self, app: &App<D>) -> anyhow::Result<RegisteredCommand<D>> {
        app.commands.insert(Arc::new(CommandDefinition {
            metadata: self.metadata,
            kind: CommandType::ChatInput,
            description: Some(self.description),
            description_localizations: self.description_localizations,
            options: self.options,
            handler: self.handler,
        }))
    }
}

/// Builder for a Discord USER context-menu command.
pub struct UserCommand<D> {
    metadata: CommandMetadata,
    handler: Option<CommandHandler<D>>,
}
impl<D> UserCommand<D> {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            metadata: CommandMetadata::new(name),
            handler: None,
        }
    }
    pub fn scope(mut self, scope: CommandScope) -> Self {
        self.metadata.scope = scope;
        self
    }
    pub fn name_localized(mut self, locale: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata
            .name_localizations
            .insert(locale.into(), value.into());
        self
    }
    pub fn default_member_permissions(mut self, value: Permissions) -> Self {
        self.metadata.default_member_permissions = Some(value);
        self
    }
    pub fn contexts(mut self, values: impl IntoIterator<Item = InteractionContext>) -> Self {
        self.metadata.contexts = Some(values.into_iter().collect());
        self
    }
    pub fn integration_types(
        mut self,
        values: impl IntoIterator<Item = InstallationContext>,
    ) -> Self {
        self.metadata.integration_types = Some(values.into_iter().collect());
        self
    }
    pub fn nsfw(mut self, value: bool) -> Self {
        self.metadata.nsfw = value;
        self
    }
    /// Sets the asynchronous user-target callback.
    pub fn on_execute<F, Fut>(mut self, callback: F) -> Self
    where
        D: Clone + Send + Sync + 'static,
        F: Fn(Ctx<D>, CommandUserTarget) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let callback = Arc::new(callback);
        self.handler = Some(Arc::new(move |ctx, event| {
            let callback = callback.clone();
            Box::pin(async move {
                match event {
                    CommandEvent::User(target) => callback(ctx, target).await,
                    _ => anyhow::bail!("User context-menu command received an incompatible target"),
                }
            })
        }));
        self
    }
    /// Validates and registers the command locally. No HTTP request is performed.
    pub fn register(self, app: &App<D>) -> anyhow::Result<RegisteredCommand<D>> {
        app.commands.insert(Arc::new(CommandDefinition {
            metadata: self.metadata,
            kind: CommandType::User,
            description: None,
            description_localizations: HashMap::new(),
            options: Vec::new(),
            handler: self.handler,
        }))
    }
}

/// Builder for a Discord MESSAGE context-menu command.
pub struct MessageCommand<D> {
    metadata: CommandMetadata,
    handler: Option<CommandHandler<D>>,
}
impl<D> MessageCommand<D> {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            metadata: CommandMetadata::new(name),
            handler: None,
        }
    }
    pub fn scope(mut self, scope: CommandScope) -> Self {
        self.metadata.scope = scope;
        self
    }
    pub fn name_localized(mut self, locale: impl Into<String>, value: impl Into<String>) -> Self {
        self.metadata
            .name_localizations
            .insert(locale.into(), value.into());
        self
    }
    pub fn default_member_permissions(mut self, value: Permissions) -> Self {
        self.metadata.default_member_permissions = Some(value);
        self
    }
    pub fn contexts(mut self, values: impl IntoIterator<Item = InteractionContext>) -> Self {
        self.metadata.contexts = Some(values.into_iter().collect());
        self
    }
    pub fn integration_types(
        mut self,
        values: impl IntoIterator<Item = InstallationContext>,
    ) -> Self {
        self.metadata.integration_types = Some(values.into_iter().collect());
        self
    }
    pub fn nsfw(mut self, value: bool) -> Self {
        self.metadata.nsfw = value;
        self
    }
    /// Sets the asynchronous message-target callback.
    pub fn on_execute<F, Fut>(mut self, callback: F) -> Self
    where
        D: Clone + Send + Sync + 'static,
        F: Fn(Ctx<D>, CommandMessageTarget) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = anyhow::Result<()>> + Send + 'static,
    {
        let callback = Arc::new(callback);
        self.handler = Some(Arc::new(move |ctx, event| {
            let callback = callback.clone();
            Box::pin(async move {
                match event {
                    CommandEvent::Message(target) => callback(ctx, target).await,
                    _ => anyhow::bail!(
                        "Message context-menu command received an incompatible target"
                    ),
                }
            })
        }));
        self
    }
    /// Validates and registers the command locally. No HTTP request is performed.
    pub fn register(self, app: &App<D>) -> anyhow::Result<RegisteredCommand<D>> {
        app.commands.insert(Arc::new(CommandDefinition {
            metadata: self.metadata,
            kind: CommandType::Message,
            description: None,
            description_localizations: HashMap::new(),
            options: Vec::new(),
            handler: self.handler,
        }))
    }
}

/// One scope's result from a bulk-overwrite synchronization request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandScopeSyncResult {
    pub scope: CommandScope,
    pub command_count: usize,
    pub error: Option<String>,
}
/// Results from synchronizing all locally managed command scopes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandSyncReport {
    pub scopes: Vec<CommandScopeSyncResult>,
}
impl CommandSyncReport {
    pub fn all_succeeded(&self) -> bool {
        self.scopes.iter().all(|result| result.error.is_none())
    }
}

/// Boundary for testing command publication without a live Discord connection.
pub trait CommandSyncTransport: Send + Sync {
    fn bulk_overwrite_global<'a>(
        &'a self,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>>;

    fn bulk_overwrite_guild<'a>(
        &'a self,
        guild_id: GuildId,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>>;
}

/// Production command synchronization transport backed by Serenity's HTTP client.
pub struct SerenityCommandSyncTransport {
    http: Arc<serenity::all::Http>,
}
impl SerenityCommandSyncTransport {
    pub fn new(http: Arc<serenity::all::Http>) -> Self {
        Self { http }
    }
}
impl CommandSyncTransport for SerenityCommandSyncTransport {
    fn bulk_overwrite_global<'a>(
        &'a self,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            SerenityCommand::set_global_commands(&self.http, &commands).await?;
            Ok(())
        })
    }

    fn bulk_overwrite_guild<'a>(
        &'a self,
        guild_id: GuildId,
        commands: Vec<CreateCommand<'static>>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            guild_id.set_commands(&self.http, &commands).await?;
            Ok(())
        })
    }
}

/// Publishes all registered command types grouped by their own registration scopes.
///
/// This is a bulk overwrite operation. Robo-Pope must own the complete command
/// collection in every scope it manages, because Discord removes omitted commands.
pub async fn sync_commands<D: Clone + Send + Sync + 'static>(
    app: &App<D>,
) -> anyhow::Result<CommandSyncReport> {
    // Serenity's command endpoints require an application ID on Http. Resolve it
    // from the authenticated bot connection once, then cache it for command
    // synchronization and interaction webhook responses.
    if app.http.application_id().is_none() {
        let application = app.http.get_current_application_info().await
            .map_err(|error| anyhow::anyhow!(
                "Failed to resolve the Discord application ID before command synchronization: {error}"
            ))?;
        app.http.set_application_id(application.id);
    }

    let transport = SerenityCommandSyncTransport::new(app.http.clone());
    sync_commands_with_transport(app, &transport).await
}

/// Executes the production scope grouping and payload logic against a testable transport.
pub async fn sync_commands_with_transport<D, T>(
    app: &App<D>,
    transport: &T,
) -> anyhow::Result<CommandSyncReport>
where
    D: Clone + Send + Sync + 'static,
    T: CommandSyncTransport,
{
    let (definitions, managed_scopes) = app.commands.synchronization_snapshot()?;
    let mut grouped: HashMap<CommandScope, Vec<Arc<CommandDefinition<D>>>> = HashMap::new();
    for definition in definitions {
        grouped
            .entry(definition.metadata.scope)
            .or_default()
            .push(definition);
    }
    for scope in managed_scopes {
        grouped.entry(scope).or_default();
    }
    let mut scopes: Vec<_> = grouped.into_iter().collect();
    scopes.sort_by_key(|(scope, _)| scope.sort_key());

    let mut report = CommandSyncReport::default();
    for (scope, mut definitions) in scopes {
        definitions.sort_by(|left, right| {
            left.metadata
                .name
                .cmp(&right.metadata.name)
                .then_with(|| left.kind.cmp(&right.kind))
        });
        let commands: Vec<_> = definitions
            .iter()
            .map(|definition| definition.to_serenity())
            .collect();
        let command_count = commands.len();
        let result = match scope {
            CommandScope::Global => transport.bulk_overwrite_global(commands).await,
            CommandScope::Guild(guild_id) => {
                transport.bulk_overwrite_guild(guild_id, commands).await
            }
        };
        report.scopes.push(CommandScopeSyncResult {
            scope,
            command_count,
            error: result.err().map(|error| format!("{error:#}")),
        });
    }
    Ok(report)
}

fn validate_runtime_option_kinds(
    definitions: &[CommandOption],
    supplied: &[serenity::all::CommandDataOption],
    resolved: &CommandDataResolved,
) -> anyhow::Result<()> {
    let has_subcommands = definitions.iter().any(|option| !option.kind.is_primitive());
    if has_subcommands {
        anyhow::ensure!(
            supplied.len() == 1,
            "A slash command with subcommands must select exactly one subcommand or group"
        );
    }

    for supplied_option in supplied {
        let definition = definitions
            .iter()
            .find(|option| option.name == supplied_option.name)
            .ok_or_else(|| anyhow::anyhow!("Unknown slash option '{}'", supplied_option.name))?;

        anyhow::ensure!(
            supplied_option.kind() == definition.kind.discord(),
            "Slash option '{}' has type {:?}, but its definition requires {:?}",
            supplied_option.name,
            supplied_option.kind(),
            definition.kind
        );

        match (&supplied_option.value, definition.kind) {
            (
                serenity::all::CommandDataOptionValue::SubCommand(children),
                CommandOptionKind::SubCommand,
            ) => validate_runtime_option_kinds(&definition.options, children, resolved)?,
            (
                serenity::all::CommandDataOptionValue::SubCommandGroup(children),
                CommandOptionKind::SubCommandGroup,
            ) => validate_runtime_option_kinds(&definition.options, children, resolved)?,
            (serenity::all::CommandDataOptionValue::Autocomplete { .. }, _) => anyhow::bail!(
                "Autocomplete option '{}' cannot be dispatched as a command execution",
                supplied_option.name
            ),
            (
                serenity::all::CommandDataOptionValue::Channel(channel_id),
                CommandOptionKind::Channel,
            ) if !definition.channel_types.is_empty() => {
                let channel = resolved.channels.get(channel_id).ok_or_else(|| {
                    anyhow::anyhow!(
                        "Discord did not resolve channel option '{}'",
                        supplied_option.name
                    )
                })?;
                anyhow::ensure!(
                    definition.channel_types.contains(&channel.base().kind),
                    "Channel option '{}' resolved to disallowed channel type {:?}",
                    supplied_option.name,
                    channel.base().kind
                );
            }
            _ => {}
        }
    }

    Ok(())
}

fn validate_runtime_options(
    definitions: &[CommandOption],
    supplied: &Map<String, Value>,
) -> anyhow::Result<()> {
    let allowed: HashSet<&str> = definitions
        .iter()
        .map(|option| option.name.as_str())
        .collect();
    for name in supplied.keys() {
        anyhow::ensure!(
            allowed.contains(name.as_str()),
            "Unknown slash option '{name}'"
        );
    }
    for option in definitions {
        let Some(value) = supplied.get(&option.name) else {
            anyhow::ensure!(
                !option.required,
                "Required slash option '{}' is missing",
                option.name
            );
            continue;
        };
        match option.kind {
            CommandOptionKind::SubCommand | CommandOptionKind::SubCommandGroup => {
                let nested = value.as_object().ok_or_else(|| {
                    anyhow::anyhow!("Nested slash option '{}' is malformed", option.name)
                })?;
                validate_runtime_options(&option.options, nested)?;
            }
            CommandOptionKind::String => {
                let text = value.as_str().ok_or_else(|| {
                    anyhow::anyhow!("Slash option '{}' must be a string", option.name)
                })?;
                if let Some(min) = option.min_length {
                    anyhow::ensure!(
                        text.chars().count() >= min as usize,
                        "Slash option '{}' is shorter than its minimum",
                        option.name
                    );
                }
                if let Some(max) = option.max_length {
                    anyhow::ensure!(
                        text.chars().count() <= max as usize,
                        "Slash option '{}' exceeds its maximum length",
                        option.name
                    );
                }
            }
            CommandOptionKind::Integer => {
                let integer = value.as_i64().ok_or_else(|| {
                    anyhow::anyhow!("Slash option '{}' must be an integer", option.name)
                })?;
                anyhow::ensure!(
                    integer.unsigned_abs() <= (1_u64 << 53),
                    "Slash option '{}' exceeds Discord's safe integer range",
                    option.name
                );
                if let Some(min) = option.min_integer {
                    anyhow::ensure!(
                        integer >= min,
                        "Slash option '{}' is below its minimum",
                        option.name
                    );
                }
                if let Some(max) = option.max_integer {
                    anyhow::ensure!(
                        integer <= max,
                        "Slash option '{}' exceeds its maximum",
                        option.name
                    );
                }
            }
            CommandOptionKind::Number => {
                let number = value.as_f64().ok_or_else(|| {
                    anyhow::anyhow!("Slash option '{}' must be numeric", option.name)
                })?;
                anyhow::ensure!(
                    number.is_finite(),
                    "Slash option '{}' must be a finite number",
                    option.name
                );
                if let Some(min) = option.min_number {
                    anyhow::ensure!(
                        number >= min,
                        "Slash option '{}' is below its minimum",
                        option.name
                    );
                }
                if let Some(max) = option.max_number {
                    anyhow::ensure!(
                        number <= max,
                        "Slash option '{}' exceeds its maximum",
                        option.name
                    );
                }
            }
            CommandOptionKind::Boolean => anyhow::ensure!(
                value.is_boolean(),
                "Slash option '{}' must be a boolean",
                option.name
            ),
            kind if kind.is_entity() => anyhow::ensure!(
                value.as_str().is_some(),
                "Slash entity option '{}' must contain a Discord ID",
                option.name
            ),
            _ => unreachable!(),
        }
        if !option.choices.is_empty() && !option.autocomplete {
            anyhow::ensure!(
                option.choices.iter().any(|choice| match choice {
                    CommandChoiceValue::String(v) => value == &Value::String(v.clone()),
                    CommandChoiceValue::Integer(v) => value == &Value::from(*v),
                    CommandChoiceValue::Number(v) => value.as_f64() == Some(*v),
                }),
                "Slash option '{}' does not match one of its declared choices",
                option.name
            );
        }
    }
    Ok(())
}

fn validate_resolved_entities(options: &[serenity::all::ResolvedOption<'_>]) -> anyhow::Result<()> {
    use serenity::all::ResolvedValue;
    for option in options {
        match &option.value {
            ResolvedValue::Unresolved(unresolved) => anyhow::bail!(
                "Discord did not resolve entity option '{}': {:?}",
                option.name,
                unresolved
            ),
            ResolvedValue::SubCommand(children) | ResolvedValue::SubCommandGroup(children) => {
                validate_resolved_entities(children)?
            }
            _ => {}
        }
    }
    Ok(())
}

pub(crate) async fn dispatch_command<D: Clone + Send + Sync + 'static>(
    app: &App<D>,
    interaction: serenity::all::CommandInteraction,
) -> anyhow::Result<()> {
    // Guild-scoped commands take precedence in their guild. A global command
    // remains valid when invoked from a guild, so fall back to Global only
    // after an exact guild-scope lookup misses. Never search another guild.
    let guild_scope = interaction.guild_id.map(CommandScope::Guild);
    let definition = match guild_scope {
        Some(scope) => {
            match app.commands.get(interaction.data.kind, &interaction.data.name, scope)? {
                Some(definition) => definition,
                None => app.commands.get(
                    interaction.data.kind,
                    &interaction.data.name,
                    CommandScope::Global,
                )?.ok_or_else(|| anyhow::anyhow!(
                    "No command named '{}' of type {:?} is registered for guild scope {:?} or globally",
                    interaction.data.name, interaction.data.kind, scope
                ))?,
            }
        }
        None => app
            .commands
            .get(
                interaction.data.kind,
                &interaction.data.name,
                CommandScope::Global,
            )?
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "No global command named '{}' of type {:?} is registered",
                    interaction.data.name,
                    interaction.data.kind
                )
            })?,
    };

    let event = match interaction.data.kind {
        CommandType::ChatInput => {
            validate_runtime_option_kinds(
                &definition.options,
                &interaction.data.options,
                &interaction.data.resolved,
            )?;
            let input = CommandInput::from_command_data(&interaction.data)?;
            validate_runtime_options(&definition.options, &input.values)?;
            validate_resolved_entities(&interaction.data.options())?;
            CommandEvent::ChatInput(input)
        }
        CommandType::User => match interaction.data.target() {
            Some(ResolvedTarget::User(user, member)) => CommandEvent::User(CommandUserTarget {
                id: user.id,
                user: user.clone(),
                member: member.cloned(),
            }),
            _ => {
                anyhow::bail!("User context-menu target was not present in Discord's resolved data")
            }
        },
        CommandType::Message => match interaction.data.target() {
            Some(ResolvedTarget::Message(message)) => CommandEvent::Message(CommandMessageTarget {
                id: message.id,
                channel_id: message.channel_id,
                guild_id: message.guild_id,
                author_id: message.author.id,
                message: message.clone(),
            }),
            _ => anyhow::bail!(
                "Message context-menu target was not present in Discord's resolved data"
            ),
        },
        _ => anyhow::bail!("Unsupported Discord application-command type"),
    };

    let audit_store = app.audit_store.as_ref().ok_or_else(|| {
        anyhow::anyhow!("Command execution requires a configured durable audit store")
    })?;
    let raw_options = serde_json::to_string(&interaction.data.options)?;
    let role_ids = interaction
        .member
        .as_ref()
        .map(|member| {
            member
                .roles
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let (target_user_id, target_message_id, target_message_channel_id, target_message_author_id) =
        match &event {
            CommandEvent::User(target) => (Some(target.id.to_string()), None, None, None),
            CommandEvent::Message(target) => (
                None,
                Some(target.id.to_string()),
                Some(target.channel_id.to_string()),
                Some(target.author_id.to_string()),
            ),
            CommandEvent::ChatInput(_) => (None, None, None, None),
        };

    let invocation_id = interaction.id.to_string();
    let audit = AuditInvocation::new(
        invocation_id.clone(),
        Some(interaction.data.id.to_string()),
        interaction.data.name.to_string(),
        interaction.data.kind,
        interaction.guild_id.map(|id| id.to_string()),
        Some(interaction.channel_id.to_string()),
        interaction.user.id.to_string(),
        interaction.id.created_at().to_string(),
        raw_options,
    )
    .with_targets(
        target_user_id,
        target_message_id,
        target_message_channel_id,
        target_message_author_id,
    )
    .with_actor_context(
        role_ids,
        interaction.member.as_ref().and_then(|member| {
            member
                .permissions
                .map(|permissions| permissions.bits().to_string())
        }),
    );

    // Durable invocation first: if it fails, the application callback does not run.
    audit_store.begin_invocation(audit).await?;
    let interaction = serenity::all::Interaction::Command(interaction);
    let failure_context =
        crate::app::interaction_failure::InteractionFailureContext::capture(&interaction);
    let ctx = Ctx::new(app.clone(), Arc::new(interaction), None);
    let execution = match &definition.handler {
        Some(handler) => {
            app.handle_interaction_result(failure_context, handler(ctx, event).await)
                .await
        }
        None => Err(anyhow::anyhow!("Command has no execution callback")),
    };
    let outcome = match &execution {
        Ok(()) => AuditOutcome::Succeeded,
        Err(_) => AuditOutcome::Failed(if definition.handler.is_some() {
            "callback_error".to_owned()
        } else {
            "handler_not_registered".to_owned()
        }),
    };
    let completed_at = serenity::all::Timestamp::now().to_string();
    let audit_result = audit_store
        .finish_invocation(&invocation_id, outcome, &completed_at)
        .await;
    match (execution, audit_result) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(callback_error), Ok(())) => Err(callback_error),
        (Ok(()), Err(audit_error)) => Err(anyhow::anyhow!(
            "Command completed but audit finalization failed: {audit_error:#}"
        )),
        (Err(callback_error), Err(audit_error)) => Err(anyhow::anyhow!(
            "Command callback failed: {callback_error:#}; audit finalization also failed: {audit_error:#}"
        )),
    }
}
