# Static and dynamic values

Most display properties accept either a normal Rust value or an asynchronous callback that produces that value. Both are passed to the same constructor or builder method.

## Static values

A static value is copied into the Page definition and reused during each render:

~~~rust
Page::<WelcomeData>::new("welcome")
    .add_text("# Welcome")
    .add_text("Choose an action below.");
~~~

## Dynamic values

A dynamic value is evaluated during rendering. A callback receives:

- RenderCtx<D>, which contains a clone of the App and the definition ID.
- Arc<T>, the shared Page data for this render.

It returns an asynchronous future whose output is anyhow::Result<V>, where V is the property type.

~~~rust
.add_text(
    |ctx: RenderCtx<BotDatabase>, data: Arc<WelcomeData>| async move {
        let visits = ctx.app.db.users.visit_count(&data.user_id).await?;
        Ok(format!("You have visited {visits} times."))
    },
)
~~~

The exact callback argument types are often inferred. Add explicit types when inference is ambiguous, especially for closures nested inside generic component constructors.

## One interface for both forms

The IntoValue conversion trait accepts ordinary values, an existing Value, a Dynamic callback, or a callback directly. The goal is to keep the public call site consistent:

~~~rust
.add_text("A fixed heading")
.add_text(|ctx, data| async move {
    Ok(format!("Hello, {}.", data.username))
})
~~~

Use dynamic or dynamic_for when you need to construct a Value explicitly or when Rust cannot infer the database type.

- dynamic is the adapter for the default App database type, Arc<()>.
- dynamic_for<D, ...> is the adapter for a concrete App database type D.

The Value enum distinguishes Static from Dynamic values. resolve evaluates one Value using the supplied RenderCtx and Page data.

## Supported property types

The current IntoValue implementations cover strings, optional strings, booleans, common numeric primitives, and the framework's own value types. Component-specific types such as ButtonStyle and SeparatorSpacing implement the conversion where required.

Do not assume every setter accepts every type. Consult the method signature in rustdoc. For example, optional emoji setters expect Option<String>, while Button styles expect ButtonStyle.

## Fixed slots and optional values

Some Discord components have a fixed number of positions. Section has three text slots, while a ButtonRow has five positions.

Section::set_text accepts a static string, a dynamic text callback, or an empty optional string for each slot. At least one slot must be populated.

Button rows accept a Button, LinkButton, or None in each tuple position. Pass the component directly when a position is populated:

~~~rust
.add_button_row((
    confirm_button,
    cancel_button,
    None,
    None,
    None,
))
~~~

Do not wrap a present Button in Some. The builder converts Button and LinkButton into the internal ButtonSlot representation.

## Dynamic properties are not executions

A dynamic callback answers: "What should this property be when the message is rendered?"

An execution callback answers: "What should happen after a user interacts with this component?"

For example, a dynamic Button label might display the current number of pending tasks. The Button's execution is a separate callback that runs when a user clicks it.

Dynamic callbacks receive RenderCtx. They do not have a live interaction to acknowledge or reply to. Execution callbacks receive Ctx and can respond to Discord.

## When callbacks run

Dynamic properties are resolved as part of Page rendering. Frames are also resolved during rendering. A rerender evaluates those callbacks again for the new render.

Keep render callbacks safe to run whenever the Page is rendered. Avoid placing irreversible side effects in a callback whose purpose is to compute display data. Put actions that should happen because a user clicked or submitted something in execution callbacks instead.
