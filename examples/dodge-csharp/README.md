# Dodge (csharp)

Run with `neolove .`. Move the mouse to dodge falling red squares; survive to increase your score.

Requires .NET 8+ SDK. Port of the sibling Luau Dodge sample, using the same NeoLOVE API. Spawn bounds are clamped at high scores; deleted entities are not accessed again.

The instance `Game : IGame` receives a `GameContext`. Each game creates its own
`DodgeSession`, injected into `Component` and `GameSystem` subclasses. Gameplay
state and the random generator belong to that session; no gameplay statics or
global singletons are used.
