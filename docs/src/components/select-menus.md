# Selection menus

Robo-Pope supports String, User, Role, Mentionable, and Channel Select menus. Add one to a Page with add_selection_menu. A menu has an execution ID and a callback that receives the selected values.

## String Select

A String Select returns the stable option values selected by the user, in selection order.

~~~rust
StringSelect::new(
    "Choose a deployment",
    "select-deployment",
    [
        SelectOption::new("Production", "prod"),
        SelectOption::new("Staging", "stage"),
        SelectOption::new("Development", "dev"),
    ],
    |ctx: Ctx<BotDatabase>, data: DeploymentPageData, selected: Vec<String>| async move {
        ctx.app.db.deployments
            .set_target(&data.user_id, &selected)
            .await?;

        ctx.reply(format!("Selected: {}", selected.join(", "))).await?;
        Ok(())
    },
)
.set_min_values(1)
.set_max_values(2)
~~~

The constructor arguments are placeholder, execution ID, options, and callback. SelectOption separates the visible label from the submitted value:

~~~rust
SelectOption::new("Visible label", "stable-value")
    .set_description("Optional explanatory text")
    .set_emoji(Some("🚀".to_owned()))
    .set_disabled(false)
~~~

The option label, optional description, optional emoji, and disabled state support dynamic values where the property type allows it. The option value is a stable String chosen by the application. Disabled state can be dynamic, so the renderer validates the resolved option rather than silently discarding unsupported static configuration.

String Select menus support at most 25 options. The placeholder and option text lengths are also validated; see [Validation and limits](../reference/limits.md).

## Entity Select menus

Entity menus return Discord entity wrappers rather than strings.

~~~rust
UserSelect::<MemberPageData, BotDatabase>::new(
    "select-user",
    |ctx: Ctx<BotDatabase>, data: MemberPageData, users: Vec<SelectedUser>| async move {
        let ids = users.iter().map(|user| user.id).collect::<Vec<_>>();
        ctx.app.db.members.assign(&data.team_id, ids).await?;
        ctx.reply("Members updated.").await?;
        Ok(())
    },
)
.set_placeholder("Choose members")
.set_min_values(1)
.set_max_values(5)
~~~

The public aliases are:

| Type | Callback input |
|---|---|
| UserSelect | Vec<SelectedUser> |
| RoleSelect | Vec<SelectedRole> |
| MentionableSelect | Vec<SelectedMentionable> |
| ChannelSelect | Vec<SelectedChannel> |

SelectedUser, SelectedRole, and SelectedChannel expose an ID and an optional resolved Serenity object. Resolved data may be absent, so use the ID as the stable identifier and treat the resolved object as optional context.

SelectedMentionable is an enum containing either SelectedMentionable::User or SelectedMentionable::Role.

All entity menus support a stable execution ID, a callback, optional placeholder, minimum and maximum selection counts, and a disabled property. ChannelSelect additionally supports set_channel_types to restrict the kinds of channels users can select.

## Callback payloads

The callback arguments are:

- Ctx<D>: the live interaction context.
- T: the serialized Page data restored for the message.
- A vector of selected values: String values or one of the typed entity wrappers.

The callback receives the full selected list, not just the first item. Respect the configured minimum and maximum counts, but still validate application-specific authorization and business rules inside the callback.

## Placement

Use Page::add_selection_menu for a top-level menu. Containers also expose add_selection_menu; the menu occupies its own Action Row in Discord's component layout.

Select menus are interaction components. They create routing records. A URL LinkButton does not.
