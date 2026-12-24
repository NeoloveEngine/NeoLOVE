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
            component.destroy(entity, component)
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
            table.clear(entities)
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
            table.clear(entities)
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
