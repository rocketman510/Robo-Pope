# Interaction contexts

Robo-Pope uses two different context types because rendering and responding to an interaction are different phases.

## RenderCtx

RenderCtx<D> is passed to dynamic property callbacks and Frame resolvers. Its public fields are:

- app: a clone of App<D>.
- definition_id: the Page or Modal definition ID being rendered.

RenderCtx is available while values are being resolved. It has no active Discord interaction, so it cannot reply, defer, edit an interaction response, or open a Modal.

Use RenderCtx to query application state and compute display values. Keep side effects out of callbacks that may run on every render.

## Ctx

Ctx<D> is passed to an interactive execution callback. It contains:

- app: the App.
- interaction: the Serenity Interaction that triggered the callback.
- http: the Serenity HTTP client.
- selection: an optional typed selection payload.

It also tracks whether the initial interaction response has already been acknowledged.

## Initial response and acknowledgement

Discord allows one initial response to an interaction. In Robo-Pope, the following methods use that initial-response slot:

- reply
- defer
- edit_message
- open_modal

Calling more than one initial-response method for the same Ctx fails with an already-acknowledged error.

Choose the method based on the response you need:

### reply

Sends the initial Channel Message With Source response using plain message content:

~~~rust
ctx.reply("Saved successfully.").await?;
~~~

Use reply when a short text response is sufficient. This method does not render a Components V2 message.

### defer

Acknowledges the interaction with a deferred channel message response:

~~~rust
ctx.defer().await?;
~~~

Use defer when the callback needs to perform work before sending or editing the response. After deferring, use edit_original_response or followup to send output.

### edit_message

Updates the message that contained the component which triggered the interaction:

~~~rust
let updated = page.render(&ctx.app, new_data).await?;
ctx.edit_message(updated).await?;
~~~

edit_message is only valid for a Component interaction. It sends a Components V2 update and can include outgoing attachments contained in the RenderedMessage.

### open_modal

Opens a Modal as the initial response:

~~~rust
let form = ctx.app
    .modals
    .query::<TicketData>("edit-ticket")?
    .render(&ctx.app, ticket_data)
    .await?;

ctx.open_modal(form).await?;
~~~

A Modal must be rendered before it can be opened. open_modal consumes the initial response slot, so do not call reply or defer first.

## Follow-up operations

These methods use the interaction webhook after the initial acknowledgement:

### edit_original_response

Edits the original response associated with the interaction:

~~~rust
ctx.defer().await?;
let rendered = page.render(&ctx.app, updated_data).await?;
ctx.edit_original_response(rendered).await?;
~~~

### followup

Sends an additional webhook message containing a RenderedMessage:

~~~rust
let rendered = notice_page.render(&ctx.app, notice_data).await?;
ctx.followup(rendered).await?;
~~~

### delete_response

Deletes the original interaction webhook response:

~~~rust
ctx.delete_response().await?;
~~~

Use follow-up operations after the initial response has been created or deferred. They do not replace the initial acknowledgement.

## Interaction metadata

Ctx exposes small helpers for common metadata:

- user_id returns an optional Serenity UserId.
- guild_id returns an optional GuildId; it is None when the interaction has no guild.
- channel_id returns an optional ChannelId.
- selected returns a borrowed Selection when the interaction carried a select-menu payload.

Selection is an enum with Strings, Users, Roles, Mentionables, and Channels variants. The typed callback argument on a select component is usually more convenient than manually inspecting Ctx::selected.

## Keep authorization in your callback

The router identifies which registered execution was invoked. It does not determine whether the interacting user is allowed to perform the action.

Check user identity, guild membership, role permissions, resource ownership, and any application-specific policy before mutating data. A custom ID or a successful route lookup is not proof of authorization.


## Application-command callbacks

The same Ctx response methods are available to slash, user context-menu, and message context-menu callbacks. A command can send its initial response with reply or defer, then use the corresponding follow-up methods.

For slash commands, on_execute receives only Ctx when no option data is needed. on_execute_with_input receives Ctx and a typed CommandInput. Context-menu callbacks receive Ctx and their selected CommandUserTarget or CommandMessageTarget.

edit_message remains restricted to component interactions because an application command does not originate from a component message. See Application commands for builders, option trees, scope synchronization, and audit storage.
