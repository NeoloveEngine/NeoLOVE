<!-- page: runtime-model | Runtime Model -->
# Runtime Model

## Startup

1. The Luau VM and optimized compiler are configured.
2. Project-relative `require`, forwarded `print`, platform tables, and all
   NeoLOVE globals are installed.
3. `ecs.root` is created at id `0` with the current logical window size.
4. Python/C# projects start their language adapter after the shared globals are installed.
   C# compiles project sources before calling `IGame.Start(GameContext)`.
5. The selected entry point (`main.luau`, `main.py`, `main.cs`, `main.js`, or `main.ts`) executes.
5. Deferred custom-component `awake` callbacks run at the start of a frame.

`require` uses the project filesystem and normal Luau module caching. Paths in
all NeoLOVE loaders are project-relative unless their section specifies the
writable data root.

## Frame order

Each update performs:

1. reset per-frame UI popup state;
2. synchronize `mouse`, `window`, and `ecs.root` size;
3. deliver completed HTTP, media-device, and server work;
4. resume each unfinished `async` task once;
5. run pending custom-component `awake` callbacks;
6. advance tween and animation players, and run [timers](timers.md) that are due;
7. dispatch entity listeners;
8. resolve `app.bg` and anti-aliasing;
9. run system `update` callbacks in registration order;
10. run newly queued component `awake` callbacks;
11. run non-rendering component `update` callbacks in entity/component order;
12. simulate rigidbodies, colliders, bolts, and ropes;
13. resolve enabled Camera components in a dedicated camera pre-pass;
14. run drawable rendering-component updates in stable draw order; and
15. translate the scene and lighting by the resolved camera before submitting
    commands to the selected presenter.

`NEOLOVE_RENDERING = true` delays a component's update until the render pass.
Draw order is ascending `z`, then ascending entity id, with component order
stable within an entity. Front-to-back queries reverse that order.

::: warning
`System.lateUpdate` and `System.fixedUpdate` exist in the generated declaration
shape for compatibility, but this runtime does not schedule them. Only
`awake(self)` and `update(self, dt)` are invoked.
:::
