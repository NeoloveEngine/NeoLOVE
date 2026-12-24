<!-- page: component-collider3d | Collider3D -->
# Collider3D

Gives an entity a 3D collision shape. On its own, a Collider3D is a **static
obstacle**: things collide with it and it never moves. Add a
[Rigidbody3D](component-rigidbody3d.md) to the same entity to make it fall and
react to hits. A [CharacterController3D](component-charactercontroller3d.md)
also stops against it, and raycasts hit it.

A collider is invisible. Pair it with a
[MeshRenderer3D](component-meshrenderer3d.md) to see it.

## Example

::: tabs
== Luau

```luau
-- A visible, solid floor: the mesh draws it, the collider makes it solid.
local floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
local floorMesh = floor:AddComponent(core.MeshRenderer3D)
floorMesh.primitive = "cube"
floorMesh.primitive_size_x = 20
floorMesh.primitive_size_z = 20
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.size_x = 20
floorCollider.size_z = 20
floorCollider.friction = 0.8

-- A glass pane on layer 2 (bit value 2), 2 units above the floor.
local glass = ecs.newEntity("Glass", ecs.root)
glass.y = 2
local glassCollider = glass:AddComponent(core.Collider3D)
glassCollider.size_x = 4
glassCollider.size_y = 0.1
glassCollider.size_z = 4
glassCollider.layer = 2

-- The ball's mask contains only layer 1, so it falls through the glass.
local ball = ecs.newEntity("Ball", ecs.root)
ball.y = 5
local ballCollider = ball:AddComponent(core.Collider3D)
ballCollider.shape = "sphere"
ballCollider.radius = 0.5
ballCollider.mask = 1
local body = ball:AddComponent(core.Rigidbody3D)
```

== Python

```python
from neolove import core, ecs

# A visible, solid floor: the mesh draws it, the collider makes it solid.
floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
floor_mesh = floor.AddComponent(core.MeshRenderer3D)
floor_mesh.primitive = "cube"
floor_mesh.primitive_size_x = 20
floor_mesh.primitive_size_z = 20
floor_collider = floor.AddComponent(core.Collider3D)
floor_collider.size_x = 20
floor_collider.size_z = 20
floor_collider.friction = 0.8

# A glass pane on layer 2 (bit value 2), 2 units above the floor.
glass = ecs.newEntity("Glass", ecs.root)
glass.y = 2
glass_collider = glass.AddComponent(core.Collider3D)
glass_collider.size_x = 4
glass_collider.size_y = 0.1
glass_collider.size_z = 4
glass_collider.layer = 2

# The ball's mask contains only layer 1, so it falls through the glass.
ball = ecs.newEntity("Ball", ecs.root)
ball.y = 5
ball_collider = ball.AddComponent(core.Collider3D)
ball_collider.shape = "sphere"
ball_collider.radius = 0.5
ball_collider.mask = 1
body = ball.AddComponent(core.Rigidbody3D)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        // A visible, solid floor: the mesh draws it, the collider makes it solid.
        Entity floor = game.Ecs.NewEntity("Floor", game.Ecs.Root);
        floor.Y = -0.5;
        MeshRenderer3D floorMesh = floor.AddComponent(game.Core.MeshRenderer3D);
        floorMesh.Primitive = "cube";
        floorMesh.PrimitiveSizeX = 20;
        floorMesh.PrimitiveSizeZ = 20;
        Collider3D floorCollider = floor.AddComponent(game.Core.Collider3D);
        floorCollider.SizeX = 20;
        floorCollider.SizeZ = 20;
        floorCollider.Friction = 0.8;

        // A glass pane on layer 2 (bit value 2), 2 units above the floor.
        Entity glass = game.Ecs.NewEntity("Glass", game.Ecs.Root);
        glass.Y = 2;
        Collider3D glassCollider = glass.AddComponent(game.Core.Collider3D);
        glassCollider.SizeX = 4;
        glassCollider.SizeY = 0.1;
        glassCollider.SizeZ = 4;
        glassCollider.Layer = 2;

        // The ball's mask contains only layer 1, so it falls through the glass.
        Entity ball = game.Ecs.NewEntity("Ball", game.Ecs.Root);
        ball.Y = 5;
        Collider3D ballCollider = ball.AddComponent(game.Core.Collider3D);
        ballCollider.Shape = "sphere";
        ballCollider.Radius = 0.5;
        ballCollider.Mask = 1;
        Rigidbody3D body = ball.AddComponent(game.Core.Rigidbody3D);
    }
}
```

== JavaScript

```javascript
// A visible, solid floor: the mesh draws it, the collider makes it solid.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorMesh = floor.AddComponent(core.MeshRenderer3D);
floorMesh.primitive = "cube";
floorMesh.primitive_size_x = 20;
floorMesh.primitive_size_z = 20;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;
floorCollider.friction = 0.8;

// A glass pane on layer 2 (bit value 2), 2 units above the floor.
const glass = ecs.newEntity("Glass", ecs.root);
glass.y = 2;
const glassCollider = glass.AddComponent(core.Collider3D);
glassCollider.size_x = 4;
glassCollider.size_y = 0.1;
glassCollider.size_z = 4;
glassCollider.layer = 2;

// The ball's mask contains only layer 1, so it falls through the glass.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 5;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
ballCollider.mask = 1;
const body = ball.AddComponent(core.Rigidbody3D);
```

== TypeScript

```typescript
// A visible, solid floor: the mesh draws it, the collider makes it solid.
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorMesh = floor.AddComponent(core.MeshRenderer3D);
floorMesh.primitive = "cube";
floorMesh.primitive_size_x = 20;
floorMesh.primitive_size_z = 20;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;
floorCollider.friction = 0.8;

// A glass pane on layer 2 (bit value 2), 2 units above the floor.
const glass = ecs.newEntity("Glass", ecs.root);
glass.y = 2;
const glassCollider = glass.AddComponent(core.Collider3D);
glassCollider.size_x = 4;
glassCollider.size_y = 0.1;
glassCollider.size_z = 4;
glassCollider.layer = 2;

// The ball's mask contains only layer 1, so it falls through the glass.
const ball = ecs.newEntity("Ball", ecs.root);
ball.y = 5;
const ballCollider = ball.AddComponent(core.Collider3D);
ballCollider.shape = "sphere";
ballCollider.radius = 0.5;
ballCollider.mask = 1;
const body = ball.AddComponent(core.Rigidbody3D);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    // A visible, solid floor: the mesh draws it, the collider makes it solid.
    let floor = ecs.new_entity("Floor", Some(&ecs.root()?), None, None)?;
    floor.set_y(-0.5)?;
    let floor_mesh = floor.add_component(&core()?.mesh_renderer_3d()?)?;
    floor_mesh.set_primitive("cube")?;
    floor_mesh.set_primitive_size_x(20.0)?;
    floor_mesh.set_primitive_size_z(20.0)?;
    let floor_collider = floor.add_component(&core()?.collider_3d()?)?;
    floor_collider.set_size_x(20.0)?;
    floor_collider.set_size_z(20.0)?;
    floor_collider.set_friction(0.8)?;

    // A glass pane on layer 2 (bit value 2), 2 units above the floor.
    let glass = ecs.new_entity("Glass", Some(&ecs.root()?), None, None)?;
    glass.set_y(2.0)?;
    let glass_collider = glass.add_component(&core()?.collider_3d()?)?;
    glass_collider.set_size_x(4.0)?;
    glass_collider.set_size_y(0.1)?;
    glass_collider.set_size_z(4.0)?;
    glass_collider.set_layer(2.0)?;

    // The ball's mask contains only layer 1, so it falls through the glass.
    let ball = ecs.new_entity("Ball", Some(&ecs.root()?), None, None)?;
    ball.set_y(5.0)?;
    let ball_collider = ball.add_component(&core()?.collider_3d()?)?;
    ball_collider.set_shape("sphere")?;
    ball_collider.set_radius(0.5)?;
    ball_collider.set_mask(1.0)?;
    let body = ball.add_component(&core()?.rigidbody_3d()?)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    /* A visible, solid floor: the mesh draws it, the collider makes it solid. */
    NeoApiEntity floor = neo_api_ecs_module_new_entity(ecs, "Floor", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(floor, -0.5);
    NeoApiMeshRenderer3D floor_mesh = neo_api_entity_add_mesh_renderer_3d(floor);
    neo_api_mesh_renderer_3d_set_primitive(floor_mesh, "cube");
    neo_api_mesh_renderer_3d_set_primitive_size_x(floor_mesh, 20);
    neo_api_mesh_renderer_3d_set_primitive_size_z(floor_mesh, 20);
    NeoApiCollider3D floor_collider = neo_api_entity_add_collider_3d(floor);
    neo_api_collider_3d_set_size_x(floor_collider, 20);
    neo_api_collider_3d_set_size_z(floor_collider, 20);
    neo_api_collider_3d_set_friction(floor_collider, 0.8);

    /* A glass pane on layer 2 (bit value 2), 2 units above the floor. */
    NeoApiEntity glass = neo_api_ecs_module_new_entity(ecs, "Glass", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(glass, 2);
    NeoApiCollider3D glass_collider = neo_api_entity_add_collider_3d(glass);
    neo_api_collider_3d_set_size_x(glass_collider, 4);
    neo_api_collider_3d_set_size_y(glass_collider, 0.1);
    neo_api_collider_3d_set_size_z(glass_collider, 4);
    neo_api_collider_3d_set_layer(glass_collider, 2);

    /* The ball's mask contains only layer 1, so it falls through the glass. */
    NeoApiEntity ball = neo_api_ecs_module_new_entity(ecs, "Ball", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(ball, 5);
    NeoApiCollider3D ball_collider = neo_api_entity_add_collider_3d(ball);
    neo_api_collider_3d_set_shape(ball_collider, NEO_API_COLLIDER_3D_SHAPE_SPHERE);
    neo_api_collider_3d_set_radius(ball_collider, 0.5);
    neo_api_collider_3d_set_mask(ball_collider, 1);
    NeoApiRigidbody3D body = neo_api_entity_add_rigidbody_3d(ball);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    // A visible, solid floor: the mesh draws it, the collider makes it solid.
    Entity floor = world.new_entity("Floor", world.root());
    floor.set_y(-0.5);
    auto floor_mesh = floor.add_component(core().mesh_renderer_3d());
    floor_mesh.set_primitive("cube");
    floor_mesh.set_primitive_size_x(20);
    floor_mesh.set_primitive_size_z(20);
    auto floor_collider = floor.add_component(core().collider_3d());
    floor_collider.set_size_x(20);
    floor_collider.set_size_z(20);
    floor_collider.set_friction(0.8);

    // A glass pane on layer 2 (bit value 2), 2 units above the floor.
    Entity glass = world.new_entity("Glass", world.root());
    glass.set_y(2);
    auto glass_collider = glass.add_component(core().collider_3d());
    glass_collider.set_size_x(4);
    glass_collider.set_size_y(0.1);
    glass_collider.set_size_z(4);
    glass_collider.set_layer(2);

    // The ball's mask contains only layer 1, so it falls through the glass.
    Entity ball = world.new_entity("Ball", world.root());
    ball.set_y(5);
    auto ball_collider = ball.add_component(core().collider_3d());
    ball_collider.set_shape("sphere");
    ball_collider.set_radius(0.5);
    ball_collider.set_mask(1);
    auto body = ball.add_component(core().rigidbody_3d());
}
```

:::

## Fields

### Shape

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `shape` | `"box"` \| `"sphere"` \| `"capsule"` \| `"mesh"` | `"box"` | Any other value means box. |
| `size_x`, `size_y`, `size_z` | `number` | `1` | Box: full width, height and depth. Values below `0.0001` become `0.0001`. |
| `radius` | `number` | `0.5` | Sphere and capsule radius. |
| `height` | `number` | `1` | Capsule only: length of the **straight middle part**, between the centres of the two rounded ends. Total height is `height + 2 × radius`. |
| `mesh` | `MeshHandle?` | `nil` | `"mesh"` shape: exact triangles of this mesh. |
| `mesh_path` | `string` | `""` | `"mesh"` shape: mesh file, used when `mesh` is `nil`. |
| `convex` | `boolean` | `false` | Bodies collide with the convex hull of a mesh instead of its triangles. Meshes of dynamic bodies always do. Raycasts and character controllers use the triangles. |
| `offset_x`, `offset_y`, `offset_z` | `number` | `0` | Moves the shape from the entity's origin, in the entity's local units. |
| `fit_to_mesh` | `boolean` | `true` in the editor | Editor only: keeps the size fields matched to the entity's MeshRenderer3D primitive while you edit. Ignored at runtime. |

The capsule stands along the entity's local Y axis. Every shape follows the
entity's position, rotation and scale, including those of its parents.

### Surface and filtering

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `enabled` | `boolean` | `true` | `false` removes the shape from the world until re-enabled. |
| `is_trigger` | `boolean` | `false` | Detect overlaps without blocking. A body touching it gets `onTrigger`, not `onContact`. For a dedicated volume with enter/exit events use [Trigger3D](component-trigger3d.md). |
| `non_physics` | `boolean` | `false` | Still reports contacts, but never pushes or blocks anything. |
| `friction` | `number` | `0.5` | `0..1`. The two surfaces combine as `sqrt(a × b)`. |
| `restitution` | `number` | `0` | Bounciness, `0..1`. The two surfaces combine as `max(a, b)`. |
| `physics_material` | `PhysicsMaterial3DHandle?` | `nil` | Shared friction/restitution; replaces the two fields above while set. |
| `layer` | `number` | `1` | Bit flags saying which layers this collider is on. |
| `mask` | `number` | `4294967295` (all bits) | Bit flags saying which layers it collides with. |

### Layers and masks

Two colliders interact only if **each** accepts the other:

```text
(a.mask & b.layer) ~= 0  and  (b.mask & a.layer) ~= 0
```

Use one bit per layer: `1`, `2`, `4`, `8`, ... up to `2^31`. Combine with `+` or
bitwise OR: `mask = 1 + 4` collides with layers 1 and 3. In the Inspector, a
mask of `-1` means all layers.

## Physics materials

A `PhysicsMaterial3DHandle` shares one friction/restitution pair between many
colliders. Changing it affects every collider using it on their next update.

::: tabs
== Luau

```luau
local floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.size_x = 20
floorCollider.size_z = 20

-- One shared material. Every collider using it changes when it changes.
local ice = assets.newPhysicsMaterial3D({ name = "Ice", friction = 0.02, restitution = 0 })
floorCollider.physics_material = ice
ice:setFriction(0.05)
```

== Python

```python
from neolove import assets, core, ecs

floor = ecs.newEntity("Floor", ecs.root)
floor.y = -0.5
floor_collider = floor.AddComponent(core.Collider3D)
floor_collider.size_x = 20
floor_collider.size_z = 20

# One shared material. Every collider using it changes when it changes.
ice = assets.newPhysicsMaterial3D({"name": "Ice", "friction": 0.02, "restitution": 0})
floor_collider.physics_material = ice
ice.setFriction(0.05)
```

== C#

```csharp
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        Entity floor = game.Ecs.NewEntity("Floor", game.Ecs.Root);
        floor.Y = -0.5;
        Collider3D floorCollider = floor.AddComponent(game.Core.Collider3D);
        floorCollider.SizeX = 20;
        floorCollider.SizeZ = 20;

        // One shared material. Every collider using it changes when it changes.
        PhysicsMaterial3DHandle ice = game.Assets.NewPhysicsMaterial3D(
            new PhysicsMaterial3DOptions { Name = "Ice", Friction = 0.02, Restitution = 0 });
        floorCollider.PhysicsMaterial = ice;
        ice.SetFriction(0.05);
    }
}
```

== JavaScript

```javascript
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// One shared material. Every collider using it changes when it changes.
const ice = assets.newPhysicsMaterial3D({ name: "Ice", friction: 0.02, restitution: 0 });
floorCollider.physics_material = ice;
ice.setFriction(0.05);
```

== TypeScript

```typescript
const floor = ecs.newEntity("Floor", ecs.root);
floor.y = -0.5;
const floorCollider = floor.AddComponent(core.Collider3D);
floorCollider.size_x = 20;
floorCollider.size_z = 20;

// One shared material. Every collider using it changes when it changes.
const ice = assets.newPhysicsMaterial3D({ name: "Ice", friction: 0.02, restitution: 0 });
floorCollider.physics_material = ice;
ice.setFriction(0.05);
```

== Rust

```rust
use neolove::api::*;
use neolove::Result;

pub fn start() -> Result<()> {
    let ecs = ecs()?;
    let floor = ecs.new_entity("Floor", Some(&ecs.root()?), None, None)?;
    floor.set_y(-0.5)?;
    let floor_collider = floor.add_component(&core()?.collider_3d()?)?;
    floor_collider.set_size_x(20.0)?;
    floor_collider.set_size_z(20.0)?;

    // One shared material. Every collider using it changes when it changes.
    let ice = assets()?.new_physics_material_3d(Some(&PhysicsMaterial3DOptions {
        name: Some("Ice".into()),
        friction: Some(0.02),
        restitution: Some(0.0),
    }))?;
    floor_collider.set_physics_material(Some(&ice))?;
    ice.set_friction(0.05)?;
    Ok(())
}
```

== C

```c
#include "neolove_api.h"

void game_start(void *user) {
    (void)user;
    NeoApiEcsModule ecs = neo_api_ecs();
    NeoApiOptionalNumber none = neo_api_optional_number_none();
    NeoApiEntity floor = neo_api_ecs_module_new_entity(ecs, "Floor", neo_api_ecs_module_get_root(ecs), none, none);
    neo_api_entity_set_y(floor, -0.5);
    NeoApiCollider3D floor_collider = neo_api_entity_add_collider_3d(floor);
    neo_api_collider_3d_set_size_x(floor_collider, 20);
    neo_api_collider_3d_set_size_z(floor_collider, 20);

    /* One shared material. Every collider using it changes when it changes. */
    NeoApiPhysicsMaterial3DOptions options = {
        .name = "Ice",
        .friction = neo_api_optional_number_some(0.02),
        .restitution = neo_api_optional_number_some(0),
    };
    NeoApiPhysicsMaterial3DHandle ice = neo_api_assets_module_new_physics_material_3d(
        neo_api_assets(), neo_api_optional_physics_material_3d_options_some(options));
    neo_api_collider_3d_set_physics_material(floor_collider, ice);
    neo_api_physics_material_3d_handle_set_friction(ice, 0.05);
}
```

== C++

```cpp
#include "neolove_api.hpp"
using namespace neo::api;

extern "C" void game_start(void *) {
    EcsModule world = ecs();
    Entity floor = world.new_entity("Floor", world.root());
    floor.set_y(-0.5);
    auto floor_collider = floor.add_component(core().collider_3d());
    floor_collider.set_size_x(20);
    floor_collider.set_size_z(20);

    // One shared material. Every collider using it changes when it changes.
    PhysicsMaterial3DOptions options;
    options.name = "Ice";
    options.friction = 0.02;
    options.restitution = 0.0;
    PhysicsMaterial3DHandle ice = assets().new_physics_material_3d(options);
    floor_collider.set_physics_material(ice);
    ice.set_friction(0.05);
}
```

:::

`assets.loadPhysicsMaterial3D(path)` loads a `.neophysicsmaterial` file and
`assets.savePhysicsMaterial3D(handle, path)` writes one. Both factors must be
finite and in `0..1`, and the name must not be empty, or the edit is rejected.

## Edge cases

- **Capsule height differs from other components.** `Collider3D.height` is the
  straight part only. A MeshRenderer3D capsule with `primitive_height = 2` and
  `primitive_radius = 0.5` matches a Collider3D capsule with `height = 1`,
  `radius = 0.5`.
- **A child collider is part of its parent's body.** Give an entity a
  Rigidbody3D and its children a Collider3D each to build a body from several
  shapes. A child with a Rigidbody3D of its own stays separate.
- **A collider on the same entity as a CharacterController3D, or on its
  children, blocks that controller.** The controller does not need one.
- **Moving a collider without a Rigidbody3D** (setting `x`/`y`/`position_z` each
  frame) teleports it. Nothing is pushed out of the way with momentum. Use a
  Rigidbody3D with `is_kinematic = true` for moving platforms.
- **`"mesh"` without `mesh` or `mesh_path`** raises
  `mesh collider requires a mesh or mesh_path`.
- **Thin colliders and fast bodies.** A fast body can pass through a thin
  collider between frames unless its Rigidbody3D has
  `continuous_collision = true`.

## Related pages

- [Rigidbody3D](component-rigidbody3d.md), [Trigger3D](component-trigger3d.md),
  [CharacterController3D](component-charactercontroller3d.md), [Raycast3D](component-raycast3d.md).
