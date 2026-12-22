<!-- page: physics | Physics Components -->
# Physics Components

Physics is rebuilt from entity/component state when structural inputs change,
then stepped with `dt` clamped to at most `0.25` seconds. Entity position and
rotation are synchronized back from Rapier after each step.

## `core.Collider2D`

See [Collider2D](component-collider2d.md).

## `core.Rigidbody2D`

See [Rigidbody2D](component-rigidbody2d.md).

## `core.Bolt2D` and `core.LegacyBolt2D`

See [Bolt2D](component-bolt2d.md), [LegacyBolt2D](component-legacybolt2d.md).

## `core.Rope2D` and `core.String2D`

See [Rope2D](component-rope2d.md), [String2D](component-string2d.md).
