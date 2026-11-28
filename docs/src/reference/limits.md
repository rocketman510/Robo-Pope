# Validation and limits

Robo-Pope validates component definitions and rendered output against limits encoded in src/page/limits.rs and component-specific checks.

These values describe the current implementation. If Discord changes its component schema or this library updates its validation policy, the source constants and tests are the place to verify the current behavior.

## Message constraints

| Constraint | Current limit |
|---|---:|
| Total Components V2 component count, including nested components | 40 |
| Combined Text Display character budget | 4,000 |
| Section text slots | 1 to 3 |
| Populated Button Row slots | 1 to 5 |
| String Select options | At most 25 |
| Media Gallery items | At most 10 |
| Direct Container children | At most 10 |
| Button label | At most 80 characters |
| Link Button URL | At most 512 characters |
| Select placeholder | At most 150 characters |
| String Select option label, value, or description | At most 100 characters |
| Custom ID | At most 100 characters |

A Section must contain at least one Text Display. A Button Row must have at least one populated position. A Media Gallery cannot be empty.

## Modal constraints

| Constraint | Current limit |
|---|---:|
| Modal title | At most 45 characters |
| Top-level Modal input components | At most 5 |
| Modal input label | At most 45 characters |
| Modal label description | At most 100 characters |
| Text Input placeholder | At most 100 characters |
| Text Input length | At most 4,000 characters |
| Modal Select options | At most 25 |
| Checkbox Group options | 1 to 10 |
| Radio Group options | 2 to 10 |

## When validation happens

Validation is split by when the framework can know the relevant value.

### Registration-time validation

register can reject invalid information that is statically available from the definition. Examples include:

- Empty Page or Modal IDs.
- Duplicate Page or Modal definition IDs.
- Duplicate statically declared execution IDs.
- Invalid static component properties and option counts.
- Static component trees that already exceed known limits.

Registration consumes the builder. A failed registration returns an error instead of a RegisteredPage or RegisteredModal.

### Render-time validation

Dynamic properties and Frame output are not known until render. The framework resolves them and validates the final component tree before it writes the routing records for that render.

Examples include:

- A dynamic label or URL that exceeds its allowed length.
- A Frame that creates too many components.
- Duplicate execution IDs produced by Frames.
- A dynamic property that resolves to an invalid value.
- A completed Page that exceeds the message-wide component or text budget.

An invalid render returns an error. The framework does not silently truncate Frame output or paginate it.

### Dispatch-time failures

Interaction dispatch can fail when the custom ID has no Store record, the definition is not registered, the expected data type does not match, the process has not recreated the needed execution, or the interaction payload cannot be converted to the callback's declared type.

### Discord response failures

Even a valid rendered message can fail when sent to Discord. Examples include missing channel permissions, invalid message state, expired interaction tokens, or attempting an initial response after the interaction has already been acknowledged.

## Character counting

The implementation validates strings using Rust character counts rather than byte lengths for the documented text constraints. Do not use byte length as a substitute when checking strings containing multibyte Unicode characters.

## Keep this page synchronized

The numeric limits above mirror the constants in src/page/limits.rs. When changing a limit, update this table and the relevant tests in the same change.
