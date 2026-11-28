# Frames

A Frame is a dynamic region in a Page. Unlike a normal component property, which resolves one value, a Frame resolver returns a Vec<Element<T, D>> containing zero or more heterogeneous components.

Use a Frame when the structure or number of components depends on data or current application state.

## Create a Frame

~~~rust
let page = app
    .page::<DashboardData>("dashboard")
    .add_text("# Dashboard")
    .add_frame(
        |ctx: RenderCtx<BotDatabase>, data: Arc<DashboardData>| async move {
            let jobs = ctx.app.db.jobs.for_user(&data.user_id).await?;

            let mut elements = Vec::new();
            elements.push(Element::text(format!("You have {} jobs.", jobs.len())));

            for job in jobs {
                elements.push(Element::section(
                    Section::new().set_text(job.name, job.status, None),
                ));
            }

            Ok(elements)
        },
    )
    .register(&app)?;
~~~

The resolver receives RenderCtx<D> and Arc<T>. It returns a future resolving to anyhow::Result<Vec<Element<T, D>>>.

A Frame is stored at the position where add_frame was called. Its resolved elements appear at that position, preserving the overall order of Page items.

## Element constructors

Element is the heterogeneous wrapper used by a Frame. The current constructors are:

- Element::text
- Element::section
- Element::container
- Element::separator
- Element::button
- Element::button_row
- Element::link_button
- Element::gallery
- Element::file
- Element::selection_menu

The constructors accept the corresponding component builder. Text accepts a static or dynamic value.

A Frame can generate interactive Buttons and selection menus. Those components use the same execution callback model as static Page components.

## Execution IDs in Frames

The execution ID namespace belongs to the whole Page, not to an individual Frame result. A Frame-generated ID must not collide with another Frame-generated ID or a statically declared Page execution ID.

Because the Frame's contents are not available during registration, the framework validates generated IDs and the expanded component tree during rendering.

The framework associates generated callbacks with the exact serialized Page data that produced the Frame. Before dispatching a Frame-generated interaction, it can resolve the Frame again for that stored Page instance and recover the corresponding callback.

## Validation and failure

Frames are resolved during Page rendering. Their elements contribute to the message-wide component and text budgets. Invalid or over-budget output fails the render; it is not truncated or automatically paginated.

The framework validates the completed tree before it persists the routing records prepared by that render. This prevents invalid dynamic properties or invalid Frame output from leaving routes for a message that was never successfully rendered.

## When to use a Frame

Use ordinary builder methods when the component hierarchy is fixed and only properties change. Use a Frame when the set or structure of components itself must be generated at render time.

Frames are not a pagination system. If a list is too large for one message, implement pagination in your application: include the desired page or cursor in your Page data, render the appropriate slice, and provide executions that produce the next Page state.
