# Physics runtime improvements

2D uses Rapier in pixel units (`length_unit = 100`). Every world now advances in
steps of at most 1/120 second, including worlds containing only dynamic bodies.
A render frame consumes at most 0.25 seconds; remaining stall time is discarded.
This bounds solver work and keeps ordinary 30/60/120 FPS simulation consistent.

Gravity, acceleration, force and torque are integrated by the solver on each
substep. Forces reset after the frame. `addImpulse` changes velocity immediately;
`addAngularImpulse` uses the body's computed inertia after its first physics step
and an entity-size estimate before then. Set `inertia` above zero to override the
automatic shape-based inertia. Live mass/inertia edits apply on the next update.

A Collider2D without its own Rigidbody2D attaches to the nearest ancestor
Rigidbody2D, including through intermediate grouping entities. Child local motion
and rotation update its shape relative to that body. Contacts transmit impulses
to the owner, and supporting child contacts set the owner's `grounded` field.
`collision_enabled = false` on the owner also disables child shapes. A child with
its own Rigidbody2D remains an independent body.

Dynamic platforms now exchange momentum with passengers. Use a
kinematic Rigidbody2D for a powered platform that should ignore contact forces;
a dynamic platform needs suitable mass and constraints or driving forces.

Resting bodies can sleep. `can_sleep` defaults to true, `is_sleeping` reports the
current state, and `sleep_epsilon` is a speed threshold in pixels/second. Impulses,
authored velocity/pose changes, changed acceleration, contacts and released joints
wake bodies. Constant gravity does not repeatedly wake them. `can_sleep = false`
is useful for bodies that must keep integrating very slow movement.

`continuous_collision` defaults to true. Dynamic CCD prevents fast bodies crossing
thin solid obstacles. Kinematic targets interpolate through the
same bounded steps. Trigger contacts observed during any substep are retained for
that render frame, with one enter/stay callback and a later exit when absent.
Narrow sensors crossed entirely within one substep still require appropriate
speed/size choices; sensors do not have a continuous sweep guarantee.

Collider shapes are `box`, `circle`, `capsule`, and `triangle`. A capsule fits its
width and height and points along the longer dimension. Collider `collision_layer`
and `collision_mask` are bit masks. Both shapes must accept the other's layer.
The default layer is 1; the default mask accepts every layer. In the Inspector,
-1 means all layers. Filters, friction and restitution update without rebuilding
the world. A negative restitution or friction inherits the owner Rigidbody value.

Rope and bolt joints retain solver state across frames. Editing an endpoint or
constraint updates that joint; disabling/removing it releases its bodies. Joint
force diagnostics use the actual substep duration. Collision callbacks run after
entity transforms and velocities are synchronized, so they see the completed step.

3D uses Rapier, too. It advances in fixed steps of 1/60 second at every frame
rate. A frame that ends between two steps shows the place in between, so motion
stays even at 144 or 90 FPS. Contacts push and spin bodies, stacks stand still,
and resting bodies sleep. Whatever a script changes on a Rigidbody3D, its
Collider3D or its entity takes effect in the next frame.

Mass is spread over the shape of the collider unless `angular_inertia` is above
zero. Dynamic bodies with a mesh collide as its convex hull; static meshes keep
their triangles. Damping takes away `1 - e^(-damping × seconds)` of the speed.
Bodies with `auto_resolve = false` stay outside of the simulation, for scripts
that call `physics3d.resolveBody`.

Colliders of child entities are parts of the nearest parent's body that is
simulated, unless the child has a Rigidbody3D of its own. Contacts name the
body in `other_id` and the child in `collider_id`. Joint3D joins bodies as a
ball, hinge, slider, fixed joint, rope or spring. CharacterController3D pushes
bodies with up to `push_force`.

Rigidbody3D exposes `addForce`, `addImpulse`, `addTorque`, and
`addAngularImpulse`, each accepting a Vec3 record. Forces and torques
accumulate until the next nonzero update and impulses update velocity
immediately. Angular inputs are in radians-based physical units, angular
velocities and entity Euler rotations remain degrees. `mass` and
the shape, or `angular_inertia` if it is above zero, determine the response. `gravity_x/y/z` default to
(0, -9.81, 0), scaled by `gravity_scale`. `max_linear_speed` and
`max_angular_speed` default to 0 (unlimited). `is_kinematic` follows
authored velocity without gravity, damping, or contact impulses.

```luau
body.mass = 2
body.continuous_collision = true
body.max_linear_speed = 20
body:addImpulse({x = 0, y = 10, z = 0})
body:addTorque({x = 0, y = 0.3, z = 0})
```

Edits change the 2D world in place: spawning, resizing or disabling something
leaves the velocity, contacts and sleep of all other bodies alone. `physics2d`
asks where shapes are. There is no dedicated 2D character controller. See
`src/physics2d_tests.rs` for runtime regression coverage.

Gameplay behaviour updates can read `grounded`, `touching`, and `last_hit_id` from
the last completed physics step. Core component updates keep those outputs intact
until the solver publishes the next result, so jump/contact logic is independent
of component order.

Authored ancestor translation/rotation now moves dynamic descendants. Physics
writes parent poses before child poses, including reparented entities created
before their new parent, keeping visuals and colliders aligned. Linear/angular
speed caps now limit force integration on each substep; large forces can no longer
move a body far beyond its speed cap while only clamping the reported velocity.

Collider offsets and bolt offsets use their entity/socket's local units and inherit
all ancestor scales and rotations. Physics and render transforms now share the
same numeric-pivot defaults, including when only one pivot axis is specified.
Dynamic local angles stay continuous across full rotations instead of wrapping
at +/- pi.

Bolt and rope endpoints may be empty nested socket entities: the constraint uses
the nearest ancestor body and the socket's actual pivot. Fixed bolts align socket
orientations, and rope length reports the distance between its actual anchors.
Unchanged anchors preserve joint solver state and sleep despite floating-point
noise in rotated hierarchy conversions.
