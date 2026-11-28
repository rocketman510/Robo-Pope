# Components

Robo-Pope exposes a Rust composition API for the Components V2 types currently implemented by the library. The public builders describe the interface; the render layer creates the Serenity component builders.

The component hierarchy matters. Some components can appear directly in a Page, some can be children of a Container, and a Thumbnail is only a Section accessory. See the individual component pages for the accepted positions and validation rules.
