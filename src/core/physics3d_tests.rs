use crate::core::tests::lua_with_core_components;

/// Runs a script after helpers that build a scene and play it.
fn play(script: &str) {
    let (lua, render_state) = lua_with_core_components();
    crate::assets::add_assets_module_with_data_root(
        &lua,
        std::env::temp_dir(),
        std::env::temp_dir(),
        crate::platform::new_shared_platform_state(),
        render_state,
    )
    .expect("assets install");
    lua.load(
        r##"
        root = { id = 0, components = {} }
        entities = {}
        local nextId = 1
        function add(x, y, z, parent)
            local entity = { id = nextId, x = x, y = y, position_z = z, rotation_x = 0, rotation_y = 0, rotation_z = 0, parent = parent or root, components = {} }
            nextId += 1
            table.insert(entities, entity)
            return entity
        end
        function attach(entity, kind, fields)
            local component = table.clone(core[kind])
            core[kind].awake(entity, component)
            for name, value in fields or {} do component[name] = value end
            table.insert(entity.components, component)
            return component
        end
        function detach(entity, component)
            table.remove(entity.components, table.find(entity.components, component))
            if component.destroy then component.destroy(entity, component) end
        end
        function clear()
            for _, entity in entities do
                for _, component in table.clone(entity.components) do
                    detach(entity, component)
                end
            end
            table.clear(entities)
        end
        function frame(dt)
            for _, entity in entities do
                for _, component in table.clone(entity.components) do
                    if component.enabled ~= false or component.__neolove_component == "Collider3D" then
                        component.update(entity, component, dt)
                    end
                end
            end
            stepPhysics3D(dt)
        end
        function run(seconds, dt, each)
            dt = dt or 1 / 60
            for number = 1, math.round(seconds / dt) do
                if each then each(number) end
                frame(dt)
            end
        end
        function near(value, expected, tolerance, what)
            if not (math.abs(value - expected) <= tolerance) then
                error(`{what or "value"} is {value}, not {expected}`, 2)
            end
        end
        function ground()
            local floor = add(0, -0.5, 0)
            return floor, attach(floor, "Collider3D", { size_x = 100, size_z = 100 })
        end
        function box(x, y, z, fields)
            local entity = add(x, y, z)
            local collider = attach(entity, "Collider3D")
            return entity, attach(entity, "Rigidbody3D", fields), collider
        end
        "##,
    )
    .exec()
    .expect("helpers load");
    lua.load(script).exec().expect("the script passes");
}

#[test]
fn falling_is_the_same_at_every_frame_rate() {
    play(
        r#"
        local expected
        for _, rate in { 60, 30, 144, 240, 75, 20 } do
            clear()
            local ball, body, collider = box(0, 100, 0, { velocity_x = 3 })
            run(1, 1 / rate)
            expected = expected or ball.y
            near(ball.y, expected, 0.002, "height at " .. rate)
            near(ball.x, 3, 0.002, "distance at " .. rate)
            near(ball.y, 100 - 9.81 / 2, 0.06, "height")
            run(0.1)
            detach(ball, body)
            detach(ball, collider)
            frame(1 / 60)
        end
        "#,
    );
}

#[test]
fn every_frame_moves_a_body_evenly() {
    play(
        r#"
        local ball = box(0, 0, 0, { gravity_scale = 0, velocity_x = 6 })
        local last = 0
        for index = 1, 300 do
            local dt = ({ 1 / 144, 1 / 90, 1 / 250 })[index % 3 + 1]
            frame(dt)
            near(ball.x - last, 6 * dt, 1e-4, "step")
            last = ball.x
        end
        "#,
    );
}

#[test]
fn balls_roll_and_boxes_tip_over() {
    play(
        r#"
        ground()
        local ball, body, collider = box(0, 0.5, 0)
        collider.shape = "sphere"
        body.velocity_x = 4
        run(1)
        -- Rolling to the right turns a ball clockwise about Z.
        assert(body.angular_velocity_z < -200, body.angular_velocity_z)
        near(body.velocity_x, -math.rad(body.angular_velocity_z) * 0.5, 0.05, "rolling speed")

        local crate, crateBody, crateCollider = box(20, 2, 0)
        crateCollider.size_y = 4
        crateBody.angular_velocity_z = -200
        run(4)
        near(crate.y, 0.5, 0.02, "height of a crate on its side")
        near(math.abs(crate.rotation_z), 90, 1, "angle")
        "#,
    );
}

#[test]
fn stacks_stand_still_and_sleep() {
    play(
        r#"
        ground()
        local crates = {}
        for index = 0, 9 do
            crates[index] = box(0, 0.5 + index, 0)
        end
        run(6)
        for index = 0, 9 do
            near(crates[index].x, 0, 0.01, "x")
            near(crates[index].y, 0.5 + index, 0.03, "y")
        end
        local before = crates[9].y
        frame(1 / 60)
        assert(crates[9].y == before, "the stack should sleep")
        -- Taking the lowest one out wakes the others.
        crates[0].x = 30
        run(2)
        assert(crates[9].y < 9, "the others should fall")
        "#,
    );
}

#[test]
fn a_resting_body_falls_when_its_floor_goes_away() {
    for change in [
        "floor.y = -5",
        "collider.enabled = false",
        "detach(floor, collider)",
        "collider.size_x = 0.1; floor.x = 20",
        "collider.is_trigger = true",
        "collider.non_physics = true",
        "collider.mask = 2",
        "body.gravity_y = 5",
        "body:addImpulse({ x = 0, y = 5, z = 0 })",
        "body.velocity_y = 5",
    ] {
        play(&format!(
            r#"
            local floor, collider = ground()
            local crate, body = box(0, 0.5, 0)
            run(4)
            local rested = crate.y
            near(rested, 0.5, 0.01, "rest")
            {change}
            run(0.3)
            assert(math.abs(crate.y - rested) > 0.1, "nothing happened")
            "#
        ));
    }
}

#[test]
fn every_property_takes_effect_while_the_game_runs() {
    play(
        r#"
        ground()
        -- Mass: the same push moves a heavier body less.
        local crate, body, collider = box(0, 0.5, 0, { gravity_scale = 0 })
        frame(1 / 60)
        body.mass = 10
        body:addForce({ x = 600, y = 0, z = 0 })
        frame(1 / 60)
        near(body.velocity_x, 1, 1e-3, "velocity of 10 kg")
        frame(1 / 60)
        near(body.velocity_x, 1, 1e-3, "forces last one frame")

        body.freeze_x = true
        local x = crate.x
        run(0.2)
        assert(crate.x == x and body.velocity_x == 0)
        body.freeze_x = false
        body.max_linear_speed = 2
        body.velocity_x = 10
        frame(1 / 60)
        near(body.velocity_x, 2, 1e-3, "speed limit")
        body.max_linear_speed = 0
        body.linear_damping = 1
        run(1)
        near(body.velocity_x, 2 * math.exp(-1), 0.01, "damping")

        -- Size and shape.
        body.linear_damping, body.gravity_scale = 0, 1
        body.velocity_x = 0
        crate.y = 3
        collider.size_y = 2
        run(3)
        near(crate.y, 1, 0.02, "taller")
        collider.shape = "sphere"
        collider.radius = 0.25
        run(2)
        near(crate.y, 0.25, 0.02, "sphere")
        crate.scale_x, crate.scale_y, crate.scale_z = 4, 4, 4
        crate.y = 2
        run(2)
        near(crate.y, 1, 0.02, "scaled")

        -- Bounciness.
        collider.restitution = 1
        crate.y = 4
        run(2)
        local top = 0
        run(3, nil, function() top = math.max(top, crate.y) end)
        assert(top > 2.5, "bounced to " .. top)

        body.is_static = true
        body.velocity_x = 5
        local place = crate.x
        run(0.5)
        assert(crate.x == place)
        body.is_static = false
        body.is_kinematic = true
        run(0.5)
        near(crate.x, place + 2.5, 0.01, "kinematic")
        "#,
    );
}

#[test]
fn friction_and_layers_follow_edits() {
    play(
        r#"
        local floor, floorCollider = ground()
        local crate, body, collider = box(0, 0.5, 0)
        floorCollider.friction, collider.friction = 0, 0
        body.velocity_x = 5
        run(1)
        near(crate.x, 5, 0.05, "ice")
        floorCollider.friction, collider.friction = 1, 1
        run(2)
        near(body.velocity_x, 0, 0.01, "grip")
        collider.layer = 2
        floorCollider.mask = 1
        run(1)
        assert(crate.y < -1, "layers")
        "#,
    );
}

#[test]
fn kinematic_bodies_carry_and_push_others() {
    play(
        r#"
        local lift, liftBody, liftCollider = box(0, 0, 0, { is_kinematic = true })
        liftCollider.size_x, liftCollider.size_z = 6, 6
        local crate = box(0, 1, 0)
        run(0.5)
        liftBody.velocity_y = 2
        liftBody.velocity_x = 1
        run(2)
        near(lift.y, 4, 0.01, "lift")
        near(crate.y - lift.y, 1, 0.02, "crate on the lift")
        near(crate.x - lift.x, 0, 0.1, "crate moves along")

        -- A script can move it instead.
        liftBody.velocity_x, liftBody.velocity_y = 0, 0
        local height = lift.y
        run(1, nil, function() lift.y += 1 / 60 end)
        near(lift.y, height + 1, 1e-3, "scripted lift")
        near(crate.y - lift.y, 1, 0.03, "crate on a scripted lift")
        "#,
    );
}

#[test]
fn bodies_turn_in_the_world_under_a_turned_parent() {
    play(
        r#"
        ground()
        local group = add(5, 0, 0)
        group.rotation_y, group.rotation_x = 90, 0
        group.scale_x, group.scale_y, group.scale_z = 2, 2, 2
        local crate = add(0, 3, 0, group)
        local collider = attach(crate, "Collider3D")
        local body = attach(crate, "Rigidbody3D", { velocity_x = 1, angular_velocity_y = 45 })
        run(0.5)
        near(crate.rotation_y, 22.5, 0.01, "turn")
        -- World +X is local -Z times two, seen from a parent turned by 90 degrees.
        near(math.abs(crate.position_z), 0.25, 0.01, "side")
        run(3)
        near(crate.y, 0.5, 0.02, "height in the group")
        local hit = physics3d.raycast(5 + 2 * crate.position_z, 10, -2 * crate.x, 0, -1, 0, 20)
        assert(hit and hit.entity_id == crate.id, "queries find it there")
        "#,
    );
}

#[test]
fn a_child_body_moves_on_its_own() {
    play(
        r#"
        local outer = box(0, 10, 0, { gravity_scale = 0, velocity_x = 2 })
        local inner = add(0, 5, 0, outer)
        attach(inner, "Collider3D")
        local body = attach(inner, "Rigidbody3D", { gravity_scale = 0 })
        run(1)
        near(outer.x, 2, 0.01, "outer")
        near(inner.x, -2, 0.01, "inner stays in the world")
        near(body.velocity_x, 0, 1e-4, "velocity")
        "#,
    );
}

#[test]
fn spinning_past_half_a_turn_stays_continuous() {
    play(
        r#"
        local top, body = box(0, 0, 0, { gravity_scale = 0, angular_velocity_y = 200 })
        local last = 0
        run(5, nil, function()
            assert(math.abs(top.rotation_y - last) < 5, "jumped")
            last = top.rotation_y
        end)
        near(top.rotation_y, 1000, 0.5, "angle")
        near(top.rotation_x or 0, 0, 0.01, "x")
        near(top.rotation_z or 0, 0, 0.01, "z")
        "#,
    );
}

#[test]
fn angular_impulses_follow_the_shape() {
    play(
        r#"
        -- 1 kg, 1 m: inertia of 1/6.
        local crate, body = box(0, 0, 0, { gravity_scale = 0 })
        body:addAngularImpulse({ x = 0, y = 1, z = 0 })
        frame(1 / 60)
        near(body.angular_velocity_y, math.deg(6), 0.5, "before the first step")
        body:addAngularImpulse({ x = 0, y = 1, z = 0 })
        near(body.angular_velocity_y, math.deg(12), 0.5, "at once")
        body.angular_velocity_y = 0
        body.angular_inertia = 2
        frame(1 / 60)
        body:addTorque({ x = 120, y = 0, z = 0 })
        frame(1 / 60)
        near(body.angular_velocity_x, math.deg(1), 0.1, "torque")
        "#,
    );
}

#[test]
fn mesh_bodies_land_on_mesh_ground() {
    play(
        r#"
        local terrain = add(0, 0, 0)
        attach(terrain, "Collider3D", {
            shape = "mesh", mesh = assets.primitiveMesh("plane"),
        })
        terrain.scale_x, terrain.scale_z = 40, 40
        for index, name in { "cube", "sphere", "cylinder" } do
            local entity = add(index * 3 - 6, 3, 0)
            attach(entity, "Collider3D", { shape = "mesh", mesh = assets.primitiveMesh(name) })
            local body = attach(entity, "Rigidbody3D")
            run(3)
            assert(entity.y > 0.2 and entity.y < 1.1, `{name} rests at {entity.y}`)
            near(body.velocity_y, 0, 0.1, name)
        end
        -- Sliding over the inner edges of a mesh doesn't trip.
        local slider, body, collider = box(-15, 0.5, 5)
        collider.friction = 0
        body.velocity_x = 8
        run(2.5, nil, function() near(slider.y, 0.5, 0.03, "height of the slider") end)
        near(slider.x, 5, 0.1, "distance")
        "#,
    );
}

#[test]
fn contacts_report_touching_and_resting_bodies() {
    play(
        r#"
        local floor = ground()
        local crate, body = box(0, 0.5, 0)
        local contacts, triggers = 0, 0
        body:setOnContact(function(contact)
            contacts += 1
            assert(contact.other_id == floor.id and contact.self_id == crate.id)
            near(contact.normal_y, -1, 0.01, "normal")
            near(contact.y, 0, 0.01, "contact height")
            -- Physics can be used in here.
            body:addAngularImpulse({ x = 0, y = 0.001, z = 0 })
            assert(physics3d.raycast(0, 5, 0, 0, -1, 0, 20))
        end)
        body:setOnTrigger(function(contact)
            triggers += 1
            assert(contact.is_trigger and not contact.can_resolve)
        end)
        run(0.5)
        assert(contacts >= 29, contacts)
        local zone = add(0, 0.5, 0)
        attach(zone, "Collider3D", { is_trigger = true, size_x = 3 })
        run(0.5)
        assert(triggers >= 29, triggers)
        near(crate.y, 0.5, 0.01, "triggers don't push")
        "#,
    );
}

#[test]
fn a_character_rides_a_lift() {
    play(
        r#"
        local lift, liftBody, liftCollider = box(0, 0, 0, { is_kinematic = true })
        liftCollider.size_x, liftCollider.size_z = 6, 6
        local person = add(0, 1.6, 0)
        local controller = attach(person, "CharacterController3D")
        run(0.5)
        assert(controller.grounded)
        local gap = person.y - lift.y
        liftBody.velocity_x, liftBody.velocity_y = 2, 3
        run(1)
        near(person.y - lift.y, gap, 0.03, "gap")
        near(person.x, 2, 0.06, "x")
        "#,
    );
}

#[test]
fn slow_bodies_never_stop_in_the_air() {
    play(
        r#"
        local pickup, body = box(0, 0, 0, { gravity_scale = 0, velocity_x = 0.05, angular_velocity_y = 3 })
        run(10)
        near(pickup.x, 0.5, 0.01, "distance")
        near(pickup.rotation_y, 30, 0.1, "turn")
        "#,
    );
}

/// `cargo test --release --bin neolove -- --ignored --nocapture body_step_time`
#[test]
#[ignore = "measures time"]
fn body_step_time() {
    play(
        r#"
        for _, kind in { "falling", "touching", "heaped", "asleep" } do
            clear()
            ground()
            for index = 0, 499 do
                local height = if kind == "falling" then 1000 else 0.5
                local gap = if kind == "touching" then 1 else 1.5
                if kind == "heaped" then gap = 1.1 + index // 100 * 0.07 end
                box(index % 10 * gap, height + index // 100 * 1.02, index // 10 % 10 * gap)
            end
            run(if kind == "asleep" then 5 else 0.5)
            local start = os.clock()
            run(2)
            print(kind, (os.clock() - start) / 120 * 1000 .. " ms per frame of 500 bodies")
            for _, entity in entities do
                for _, component in table.clone(entity.components) do detach(entity, component) end
            end
            frame(1 / 60)
        end
        "#,
    );
}

#[test]
fn colliders_of_children_are_parts_of_their_body() {
    play(
        r#"
        ground()
        -- A table: its top and legs are children of the body.
        local entity = add(0, 3, 0)
        entity.rotation_y = 30
        local touched = {}
        local body = attach(entity, "Rigidbody3D", { mass = 10 })
        body.onContact = function(contact) touched[contact.other_id] = contact.collider_id end
        local top = add(0, 1, 0, entity)
        attach(top, "Collider3D", { size_x = 4, size_y = 0.2, size_z = 4 })
        for _, place in { { -1.8, -1.8 }, { 1.8, -1.8 }, { -1.8, 1.8 }, { 1.8, 1.8 } } do
            local leg = add(place[1], 0, place[2], entity)
            attach(leg, "Collider3D", { size_x = 0.2, size_y = 2, size_z = 0.2 })
        end
        local ball = add(0, 6, 0)
        attach(ball, "Collider3D", { shape = "sphere" })
        attach(ball, "Rigidbody3D")
        run(4)
        near(entity.y, 1, 0.03, "table height")
        near(entity.rotation_x, 0, 0.5, "tilt")
        near(entity.rotation_y, 30, 0.5, "turn")
        near(ball.y, 2.6, 0.05, "ball on the table")
        assert(touched[1] == 1, "the floor was touched")
        assert(touched[ball.id] == ball.id, "the ball was touched")
        for id in touched do assert(id == 1 or id == ball.id, "touched itself") end
        -- Queries find the child where the body took it.
        local hit = physics3d.raycast(1, 5, 0, 0, -1, 0)
        assert(hit and hit.entity_id == top.id, "the ray hits the top")
        near(hit.distance, 2.9, 0.03, "distance to the top")

        -- A child that moves takes its shape along, and one that leaves is no part.
        top.y, ball.y = 2, 5
        run(2)
        near(ball.y, 3.6, 0.1, "ball on the raised top")
        body.velocity_y = 5
        run(2)
        near(entity.y, 1, 0.05, "landed")
        top.parent = root
        top.x, top.y, top.position_z = 20, 5, 0
        run(1)
        near(top.y, 5, 0, "a collider alone stays")
        assert(entity.y > 0.9, "the legs still stand")
        "#,
    );
}

#[test]
fn a_heavy_side_tips_a_body_over() {
    play(
        r#"
        ground()
        local entity = add(0, 0.5, 0)
        attach(entity, "Collider3D")
        attach(entity, "Rigidbody3D")
        local side = add(3, 2, 0, entity)
        side.rotation_z = 20
        side.scale_x = 2
        attach(side, "Collider3D")
        run(3)
        assert(math.abs(entity.rotation_z) > 20, "it fell over: " .. entity.rotation_z)
        "#,
    );
}

#[test]
fn joints_hold_swing_slide_and_turn() {
    play(
        r#"
        -- Ball: a pendulum keeps its distance.
        local ball = box(2, 0, 0)
        attach(ball, "Joint3D", { anchor_x = -2 })
        local lowest = 0
        run(3, nil, function()
            near(math.sqrt(ball.x ^ 2 + ball.y ^ 2 + ball.position_z ^ 2), 2, 0.03, "arm")
            lowest = math.min(lowest, ball.y)
        end)
        near(lowest, -2, 0.05, "lowest")

        -- Hinge with limits, then a motor.
        clear()
        local door, body = box(1, 0, 0, { gravity_scale = 0 })
        local hinge = attach(door, "Joint3D", { kind = "hinge", anchor_x = -1, use_limits = true, lower_limit = -10, upper_limit = 90 })
        body.angular_velocity_y = 200
        run(4)
        near(hinge.position, 90, 3, "open door")
        near(door.position_z, -1, 0.05, "door z")
        near(door.y, 0, 0.01, "door y")
        hinge.use_limits = false
        hinge.motor_speed = 90
        hinge.max_motor_force = 100
        run(1)
        near(body.angular_velocity_y, 90, 1, "motor")

        -- A spring brings it back.
        hinge.max_motor_force = 0
        hinge.use_spring = true
        hinge.target = 45
        body.angular_velocity_y = 0
        run(6)
        near(hinge.position, 45, 1, "sprung door")

        -- Slider.
        clear()
        local cart, cartBody = box(0, 0, 0, { velocity_x = 5, velocity_y = 3 })
        local slider = attach(cart, "Joint3D", { kind = "slider", axis_x = 1, axis_y = 0, use_limits = true, lower_limit = -1, upper_limit = 2 })
        run(2)
        near(cart.y, 0, 0.02, "rail")
        near(cart.x, 2, 0.05, "end of the rail")
        near(slider.position, 2, 0.05, "slider position")

        -- Fixed to another body: they fall and turn as one.
        clear()
        local a, bodyA = box(0, 0, 0, { angular_velocity_z = 50 })
        local b = box(1.5, 0, 0)
        attach(b, "Joint3D", { kind = "fixed", connected_entity = a })
        run(1)
        near(math.sqrt((a.x - b.x) ^ 2 + (a.y - b.y) ^ 2), 1.5, 0.02, "distance")
        near(a.rotation_z, b.rotation_z, 1, "rotation")
        assert(a.y < -4, "they fall")

        -- Cone of a ball joint.
        clear()
        local rod, rodBody = box(0, -1, 0, { gravity_scale = 0, angular_velocity_x = 300 })
        attach(rod, "Joint3D", { anchor_y = 1, use_limits = true, upper_limit = 30 })
        local most = 0
        run(2, nil, function() most = math.max(most, math.deg(math.atan2(math.abs(rod.position_z), -rod.y))) end)
        assert(most > 25 and most < 34, "cone: " .. most)
        "#,
    );
}

#[test]
fn ropes_springs_and_breaking_joints() {
    play(
        r#"
        local weight = box(0, 0, 0, { mass = 3 })
        local rope = attach(weight, "Joint3D", { kind = "rope", connected_anchor_y = 4, length = 5 })
        run(4)
        near(weight.y, -1, 0.05, "rope")
        near(rope.position, 5, 0.05, "rope length")
        near(rope.force, 3 * 9.81, 1, "rope force")

        clear()
        weight = box(0, 0, 0, { mass = 2 })
        local spring = attach(weight, "Joint3D", { kind = "spring", connected_anchor_y = 3, stiffness = 100, damping = 10 })
        run(6)
        near(weight.y, -2 * 9.81 / 100, 0.02, "spring stretch")
        near(spring.force, 2 * 9.81, 1, "spring force")

        clear()
        weight = box(0, 0, 0)
        local broke = 0
        local joint = attach(weight, "Joint3D", { kind = "fixed", break_force = 30, onBreak = function() broke += 1 end })
        run(1)
        near(weight.y, 0, 0.01, "held")
        near(joint.force, 9.81, 0.5, "force")
        assert(not joint.broken)
        weight.components[2].gravity_y = -40
        run(1)
        assert(joint.broken and broke == 1, "broke once")
        assert(weight.y < -5, "falls")
        joint:connect(nil)
        weight.components[2].gravity_y = -5
        weight.components[2].velocity_y = 0
        run(0.5)
        assert(not joint.broken)
        detach(weight, joint)
        local before = weight.y
        run(1)
        assert(weight.y < before - 1, "a removed joint lets go")
        "#,
    );
}

#[test]
fn chains_hang_together_and_find_their_parts_by_name() {
    play(
        r#"
        local links = {}
        for index = 1, 8 do
            local link = add(index, 0, 0)
            link.name = "Link " .. index
            attach(link, "Collider3D", { size_x = 0.9, size_y = 0.2, size_z = 0.2 })
            attach(link, "Rigidbody3D", { linear_damping = 2 })
            attach(link, "Joint3D", { anchor_x = -0.5, connected_name = if index > 1 then "Link " .. index - 1 else "" })
            links[index] = link
        end
        root.children = links
        run(15)
        for index, link in links do
            near(link.x, 0.5, 0.35, "link x " .. index)
        end
        near(links[8].y, -7.5, 0.4, "chain length")
        assert(links[8].components[3].connected_entity == nil, "the name stays in charge")
        -- A deleted link lets go of what hung on it.
        links[4].__neolove_deleting = true
        for _, component in table.clone(links[4].components) do detach(links[4], component) end
        run(1)
        near(links[3].y, -2.5, 0.2, "above the gap")
        assert(links[5].y < -7, "the rest falls")
        local ok, problem = pcall(function()
            links[8].components[3].connected_name = "Nobody"
            run(0.1)
        end)
        assert(not ok and tostring(problem):find("Nobody"), "a wrong name is reported")
        "#,
    );
}

#[test]
fn characters_push_what_they_walk_into() {
    play(
        r#"
        ground()
        local function walk(mass, force)
            local actor = add(0, 1.02, 0)
            local controller = attach(actor, "CharacterController3D", { velocity_x = 3, push_force = force })
            local crate, body = box(2, 0.5, 0, { mass = mass })
            run(2)
            local x, turn = crate.x, crate.rotation_y
            assert(actor.x < crate.x - 0.9, "not inside it")
            clear()
            ground()
            return x, turn
        end
        local light = walk(5, 100)
        assert(light > 5.5 and light < 7.6, "light crate went to " .. light)
        near((walk(500, 100)), 2, 0.02, "a heavy crate stays")
        near((walk(5, 0)), 2, 0.02, "without force it stays")
        assert(walk(5, 400) >= light - 0.3)

        -- Off the middle, it turns.
        local actor = add(0, 1.02, 0.7)
        attach(actor, "CharacterController3D", { velocity_x = 3 })
        local crate = box(2, 0.5, 0, { mass = 5 })
        run(1.2)
        assert(crate.rotation_y > 5, "turned " .. crate.rotation_y)

        -- Standing on a crate doesn't push it.
        clear()
        ground()
        local below = box(0, 0.5, 0)
        actor = add(0, 2.02, 0)
        attach(actor, "CharacterController3D")
        run(1)
        near(below.x, 0, 0.01, "crate below")
        near(actor.y, 2.02, 0.03, "stands")
        "#,
    );
}
