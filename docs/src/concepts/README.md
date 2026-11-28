# Core concepts

Robo-Pope is organized around a small set of concepts. Understanding their boundaries makes the API much easier to use:

- App owns registered definitions and framework services.
- Page is a reusable message definition.
- Page data is the serializable input shared by all parts of one rendered Page.
- Dynamic values resolve display properties during rendering.
- Executions handle interactions after Discord sends an event.
- Store persists the identity and data needed to route an interaction.
