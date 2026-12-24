<!-- page: physics | Physics Components -->
# Physics Components

Changes to entities and components reach the simulation in the next step, which
advances by at most `0.25` seconds. Entity position and
rotation are synchronized back from Rapier after each step.

## `core.Collider2D`

See [Collider2D](component-collider2d.md).

## `core.Rigidbody2D`

See [Rigidbody2D](component-rigidbody2d.md).

## `core.Bolt2D` and `core.LegacyBolt2D`

See [Bolt2D](component-bolt2d.md), [LegacyBolt2D](component-legacybolt2d.md).

## `core.Rope2D` and `core.String2D`

See [Rope2D](component-rope2d.md), [String2D](component-string2d.md).

## `physics2d`

Ray casts and overlap tests against Collider2D shapes. See
[2D physics queries](physics-queries-2d.md).
