<!-- page: troubleshooting | Troubleshooting -->
# Troubleshooting

## `neolove run` or `build` says the entry point is missing

Check `[project].language`: Luau requires `main.luau`, Python requires `main.py`, C# requires `main.cs` implementing `IGame`, JavaScript requires `main.js`, and TypeScript requires `main.ts`.
Projects without a language setting use Luau.

Run from the project directory or pass it explicitly. The editor can open
without an entry point; use **Export** to generate one.

## The editor runs a different scene

Check `[project].start_scene` in `neolove.toml`. The path must remain inside the
project and use `.neoscene`. Saving another tab does not change the configured
start scene.

## Loading a scene deleted my entities

This is current behavior: `ecs.loadScene` clears every non-root runtime entity
before instantiating the requested scene. Use prefabs when you want to add a
subtree without replacing the scene.

## A custom component read prototype defaults in `awake`

Use the second callback argument (`component` or `self`), not the module table.
The engine deep-copies the prototype and the editor writes Inspector values onto
that instance before deferred custom `awake` runs.

## A UI callback's value argument is a component table

Widget callbacks receive `(entity, component, ...)`. For example:

::: tabs
== Luau
```luau
slider.onChanged = function(entity, component, value)
    print(value)
end

dropdown.onChanged = function(entity, component, index, value)
    print(index, value)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

def onEvent1(entity, component, value):
    print(value)
slider.onChanged = onEvent1
def onEvent2(entity, component, index, value):
    print(index, value)
dropdown.onChanged = onEvent2
```

== C#
```csharp
slider.onChanged = (Action<dynamic, dynamic, dynamic>)((entity, component, value) => {
    print(value);
});
dropdown.onChanged = (Action<dynamic, dynamic, dynamic, dynamic>)((entity, component, index, value) => {
    print(index, value);
});
```

== JavaScript
```javascript
slider.onChanged = (entity, component, value) => {
    print(value);
};
dropdown.onChanged = (entity, component, index, value) => {
    print(index, value);
};
```

== TypeScript
```typescript
slider.onChanged = (entity: any, component: any, value: any) => {
    print(value);
};
dropdown.onChanged = (entity: any, component: any, index: any, value: any) => {
    print(index, value);
};
```
:::

## An image or sound cannot be found in a packaged game

Use project-relative paths and exact filename case. Reads check the writable
data override first, then embedded resources. Avoid constructing paths from the
temporary extracted resource location.

## Export wrote to an unexpected directory

Relative `fs`, image, and sound writes use `fs.getDataDirectory()`. Use
`fs.dataPath(relative)` to inspect the resolved destination. Absolute and
parent-relative paths intentionally follow OS path rules.

## A command working directory is rejected

Unlike filesystem writes, command `cwd` is confined to the project. Pass `.` or
a project-contained subdirectory and put each argument in the argument array.

## Browser requests fail but native requests work

Check CORS, mixed-content rules, HTTPS certificates, and the browser console.
NeoLOVE cannot bypass browser origin policy.

## Browser audio is silent

Start playback after a click/tap. Browser autoplay policy may suspend audio
created before user interaction.

## A custom shader fails on desktop

Check the diagnostic from the first shader draw for GLSL errors or unsupported
operations. Use `loadFragment` and the portable contract for 2D effects. For
mesh materials, use `load3DFragment` (the default build includes the Vulkan renderer).
`shaders.supports3DShaders()` reports 3D shader build support. A Vulkan
initialization failure is also reported in the runtime log.

## A table or component field seems absent from autocomplete

Run `neolove api` after upgrading. The runtime has a few implemented fields and
aliases which are documented here before they appear in the generated file;
the component definitions in this manual are the behavior reference.

## The engine cannot open a window on Linux

Launch within an X11 or Wayland graphical session. Sandboxes must expose
`DISPLAY` or `WAYLAND_DISPLAY` and the corresponding socket.

## Android build setup fails

Verify free space, network access, archive tools, and write permission under
`~/.neolove/toolchains`. Re-run the build after correcting the reported failed
download or tool invocation.
