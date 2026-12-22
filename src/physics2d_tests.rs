// Included in window::tests so these exercise the real runtime and Rapier step.
#[test]
fn physics2d_static_child_preserves_local_pose_when_parent_moves() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("static_child_motion")?;
    runtime
        .lua
        .load(
            r#"
        parent = ecs.newEntity("parent", ecs.root, 100, 100)
        local rb = parent:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        rb.velocity_x = 120
        child = ecs.newEntity("child", parent, 20, 30)
        child.size_x, child.size_y = 100, 20
        child:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    for _ in 0..60 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime
        .lua
        .load(
            r#"
        assert(math.abs(child.x - 20) < 0.01 and math.abs(child.y - 30) < 0.01)
        assert(math.abs(parent.x - 220) < 0.1)
    "#,
        )
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_kinematic_platform_carries_dynamic_object_at_multiple_frame_rates() -> mlua::Result<()>
{
    for fps in [30, 60, 120] {
        let (mut runtime, root) = start_test_runtime(&format!("kinematic_platform_{fps}"))?;
        runtime
            .lua
            .load(
                r#"
            parent = ecs.newEntity("parent", ecs.root, 100, 300)
            platform = ecs.newEntity("platform", parent, 0, 0)
            platform.size_x, platform.size_y = 300, 30
            platformBody = platform:AddComponent(core.Rigidbody2D)
            platformBody.is_kinematic = true
            local collider = platform:AddComponent(core.Collider2D)
            collider.friction, collider.restitution = 1, 0
            box = ecs.newEntity("box", ecs.root, 160, 260)
            box.size_x, box.size_y = 40, 40
            local rb = box:AddComponent(core.Rigidbody2D)
            rb.restitution = 0
            local collider = box:AddComponent(core.Collider2D)
            collider.friction, collider.restitution = 1, 0
        "#,
            )
            .exec()?;
        for _ in 0..fps {
            runtime
                .update(1.0 / fps as f32)
                .map_err(mlua::Error::external)?;
        }
        for _ in 0..fps {
            runtime
                .lua
                .load(format!("parent.x += {}", 120.0 / fps as f32))
                .exec()?;
            runtime
                .update(1.0 / fps as f32)
                .map_err(mlua::Error::external)?;
        }
        runtime
            .lua
            .load(
                r#"
            assert(math.abs(platform.x) < 0.001, "local collider position drifted")
            assert(box.x > 240 and box.x < 300, "platform failed to carry box: " .. box.x)
            assert(math.abs(box.y - 260) < 3, "box fell through platform")
            assert(math.abs(platformBody.velocity_x - 120) < 0.1)
        "#,
            )
            .exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    Ok(())
}

#[test]
fn physics2d_kinematic_pose_ignores_forces_and_can_switch_to_dynamic() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("kinematic_modes")?;
    runtime
        .lua
        .load(
            r#"
        parent = ecs.newEntity("parent", ecs.root, 100, 100)
        bodyEntity = ecs.newEntity("body", parent, 20, 30)
        bodyEntity.size_x, bodyEntity.size_y = 20, 20
        rb = bodyEntity:AddComponent(core.Rigidbody2D)
        rb.is_kinematic = true
        rb.velocity_x, rb.velocity_y = 9999, 9999
        rb.force_x = 1e8
        bodyEntity:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load("parent.rotation = 0.2; bodyEntity.rotation = 0.3")
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load(
            r#"
        assert(math.abs(bodyEntity.x - 20) < 0.001)
        assert(math.abs(bodyEntity.y - 30) < 0.001)
        assert(math.abs(bodyEntity.rotation - 0.3) < 0.001)
        assert(math.abs(rb.angular_velocity - 30) < 0.01)
        assert(rb.force_x == 0)
        rb.is_kinematic = false
        rb.velocity_x, rb.velocity_y, rb.angular_velocity = 0, 0, 0
    "#,
        )
        .exec()?;
    for _ in 0..30 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime
        .lua
        .load("assert(rb.velocity_y > 400, 'dynamic gravity did not resume')")
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_bolt_pins_rotation_pivots_for_different_sized_bodies() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("bolt_pivots")?;
    runtime
        .lua
        .load(
            r#"
        target = ecs.newEntity("target", ecs.root, 100, 100)
        target.size_x, target.size_y = 200, 80
        local rb = target:AddComponent(core.Rigidbody2D)
        rb.is_kinematic = true
        owner = ecs.newEntity("owner", ecs.root, 125, 140)
        owner.size_x, owner.size_y = 30, 20
        owner.rotation_pivot = "center"
        owner.rotation = 0.6
        local rb = owner:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        owner:AddComponent(core.Collider2D)
        local bolt = owner:AddComponent(core.LegacyBolt2D)
        bolt.offset_x, bolt.offset_y = 40, 50
        bolt.strength = 1
        bolt:attach(target)
    "#,
        )
        .exec()?;
    for _ in 0..60 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime
        .lua
        .load(
            r#"
        assert(math.abs(owner.x - 125) < 0.1, "bolt shifted to rectangle center")
        assert(math.abs(owner.y - 140) < 0.1)
    "#,
        )
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_fast_kinematic_hitbox_pushes_small_dynamic_body() -> mlua::Result<()> {
    for dt in [1.0 / 120.0, 1.0 / 60.0, 1.0 / 30.0, 0.25] {
        let (mut runtime, root) = start_test_runtime("kinematic_sweep")?;
        runtime
            .lua
            .load(
                r#"
            hand = ecs.newEntity("hand", ecs.root, 0, 100)
            hand.size_x, hand.size_y = 20, 100
            local rb = hand:AddComponent(core.Rigidbody2D)
            rb.is_kinematic = true
            local c = hand:AddComponent(core.Collider2D)
            c.restitution = 0
            box = ecs.newEntity("box", ecs.root, 50, 125)
            box.size_x, box.size_y = 20, 20
            local rb = box:AddComponent(core.Rigidbody2D)
            rb.gravity_scale = 0
            local c = box:AddComponent(core.Collider2D)
            c.restitution = 0
        "#,
            )
            .exec()?;
        runtime.update(dt).map_err(mlua::Error::external)?;
        for _ in 0..(0.5_f32 / dt).ceil() as usize {
            runtime
                .lua
                .load(format!("hand.x += {}", 650.0 * dt))
                .exec()?;
            runtime.update(dt).map_err(mlua::Error::external)?;
        }
        runtime
            .lua
            .load(
                r#"
            assert(box.x > 100, "moving hitbox passed through box: " .. box.x)
            assert(box.x >= hand.x, "box was left behind the moving hand")
        "#,
            )
            .exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    Ok(())
}

#[test]
fn physics2d_velocity_parent_carries_box_on_nested_collider_without_rigidbody() -> mlua::Result<()>
{
    for direction in [-1.0_f32, 1.0] {
        let (mut runtime, root) = start_test_runtime("inherited_surface_velocity")?;
        runtime
            .lua
            .load(
                r#"
            parent = ecs.newEntity("parent", ecs.root, 300, 300)
            parentBody = parent:AddComponent(core.Rigidbody2D)
            parentBody.gravity_scale = 0
            -- A massive guided dynamic platform can carry a light passenger;
            -- unlike a kinematic platform it also receives contact impulses.
            parentBody.mass = 1000
            parentBody.freeze_y, parentBody.freeze_rotation = true, true
            local group = ecs.newEntity("visual group", parent, 0, 0)
            platform = ecs.newEntity("child hitbox", group, 0, 0)
            platform.size_x, platform.size_y = 300, 30
            local c = platform:AddComponent(core.Collider2D)
            c.friction, c.restitution = 1, 0
            box = ecs.newEntity("box", ecs.root, 420, 260)
            box.size_x, box.size_y = 40, 40
            boxBody = box:AddComponent(core.Rigidbody2D)
            local c = box:AddComponent(core.Collider2D)
            c.friction, c.restitution = 1, 0
        "#,
            )
            .exec()?;
        for _ in 0..60 {
            runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        }
        runtime
            .lua
            .load(format!("parentBody.velocity_x = {}", direction * 120.0))
            .exec()?;
        for _ in 0..60 {
            runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        }
        let box_entity: Table = runtime.lua.globals().get("box")?;
        let x = box_entity.get::<f32>("x")?;
        assert!(
            (x - 420.0) * direction > 85.0,
            "child surface did not carry box: direction={direction}, x={x}"
        );
        runtime
            .lua
            .load("assert(math.abs(platform.x) < 0.01 and math.abs(platform.y) < 0.01)")
            .exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    Ok(())
}

#[test]
fn physics2d_free_fall_is_consistent_across_frame_rates() -> mlua::Result<()> {
    let mut positions = Vec::new();
    for fps in [30, 60, 120] {
        let (mut runtime, root) = start_test_runtime(&format!("free_fall_{fps}"))?;
        runtime
            .lua
            .load(
                r#"
            ball = ecs.newEntity("ball", ecs.root, 0, 0)
            ball.size_x, ball.size_y = 20, 20
            rb = ball:AddComponent(core.Rigidbody2D)
            rb.angular_damping = 0
            ball:AddComponent(core.Collider2D)
        "#,
            )
            .exec()?;
        for _ in 0..fps {
            runtime
                .update(1.0 / fps as f32)
                .map_err(mlua::Error::external)?;
        }
        let ball: Table = runtime.lua.globals().get("ball")?;
        positions.push(ball.get::<f32>("y")?);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    assert!(
        positions.iter().all(|y| (y - positions[0]).abs() < 1.0),
        "free fall depends on render rate: {positions:?}"
    );
    Ok(())
}

#[test]
fn physics2d_resting_body_sleeps_and_impulse_wakes_it() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("sleep_wake")?;
    runtime
        .lua
        .load(
            r#"
        floor = ecs.newEntity("floor", ecs.root, -500, 100)
        floor.size_x, floor.size_y = 1000, 30
        local c = floor:AddComponent(core.Collider2D)
        c.restitution = 0
        box = ecs.newEntity("box", ecs.root, 0, 80)
        box.size_x, box.size_y = 20, 20
        rb = box:AddComponent(core.Rigidbody2D)
        rb.restitution = 0
        box:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    for _ in 0..360 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    let box_entity: Table = runtime.lua.globals().get("box")?;
    let id: usize = box_entity.get("id")?;
    let world = runtime.physics_world.as_ref().unwrap();
    let handle = world.body_by_entity_id[&id];
    assert!(
        world.bodies[handle].is_sleeping(),
        "resting body is kept awake"
    );
    runtime.lua.load("rb:addImpulse(30, -150)").exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    let world = runtime.physics_world.as_ref().unwrap();
    assert!(!world.bodies[handle].is_sleeping());
    assert!(
        box_entity.get::<f32>("y")? < 79.0,
        "impulse failed to wake and move body"
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_child_collider_stops_parent_body_and_keeps_local_pose() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("compound_body")?;
    runtime
        .lua
        .load(
            r#"
        floor = ecs.newEntity("floor", ecs.root, -500, 200)
        floor.size_x, floor.size_y = 1000, 30
        local c = floor:AddComponent(core.Collider2D)
        c.restitution = 0
        parent = ecs.newEntity("body", ecs.root, 0, 20)
        rb = parent:AddComponent(core.Rigidbody2D)
        rb.freeze_rotation = true
        rb.restitution = 0
        local group = ecs.newEntity("group", parent, 5, 10)
        child = ecs.newEntity("hitbox", group, 10, 20)
        child.size_x, child.size_y = 40, 30
        local c = child:AddComponent(core.Collider2D)
        c.restitution = 0
    "#,
        )
        .exec()?;
    for _ in 0..240 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime
        .lua
        .load(
            r#"
        assert(math.abs(parent.y - 140) < 2, "child collider did not stop parent: " .. parent.y)
        assert(math.abs(child.x - 10) < 0.001 and math.abs(child.y - 20) < 0.001)
        assert(rb.grounded, "child contact did not ground its owning body")
    "#,
        )
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_substeps_keep_transient_trigger_enter_and_exit() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("transient_trigger")?;
    runtime
        .lua
        .load(
            r#"
        sensor = ecs.newEntity("sensor", ecs.root, 50, 0)
        sensor.size_x, sensor.size_y = 10, 30
        trigger = sensor:AddComponent(core.Collider2D)
        trigger.is_trigger = true
        enters, exits = 0, 0
        trigger:setOnTriggerEnter(function() enters += 1 end)
        trigger:setOnTriggerExit(function() exits += 1 end)
        bullet = ecs.newEntity("bullet", ecs.root, 0, 5)
        bullet.size_x, bullet.size_y = 4, 4
        local rb = bullet:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.velocity_x = 0, 1200
        bullet:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    runtime.update(0.1).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load("assert(enters == 1 and trigger.touching, 'crossed trigger was lost')")
        .exec()?;
    runtime.update(0.1).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load("assert(exits == 1 and not trigger.touching)")
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_ccd_stops_fast_body_at_thin_wall_during_long_frame() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("dynamic_ccd")?;
    runtime
        .lua
        .load(
            r#"
        wall = ecs.newEntity("wall", ecs.root, 100, -100)
        wall.size_x, wall.size_y = 2, 200
        local c = wall:AddComponent(core.Collider2D)
        c.restitution = 0
        bullet = ecs.newEntity("bullet", ecs.root, 0, 0)
        bullet.size_x, bullet.size_y = 4, 4
        local rb = bullet:AddComponent(core.Rigidbody2D)
        rb.velocity_x, rb.gravity_scale, rb.restitution = 20000, 0, 0
        bullet:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    runtime.update(0.25).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load(
            "assert(bullet.x < 101 and bullet.x > 90, 'fast body crossed thin wall: ' .. bullet.x)",
        )
        .exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_live_filter_and_material_edits_apply_without_rebuild() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("live_filters")?;
    runtime
        .lua
        .load(
            r#"
        sensor = ecs.newEntity("sensor", ecs.root, 0, 0)
        sensor.size_x, sensor.size_y = 50, 50
        sensorCollider = sensor:AddComponent(core.Collider2D)
        sensorCollider.is_trigger = true
        sensorCollider.collision_mask = 0
        box = ecs.newEntity("box", ecs.root, 10, 10)
        box.size_x, box.size_y = 10, 10
        rb = box:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        collider = box:AddComponent(core.Collider2D)
        enters = 0
        sensorCollider:setOnTriggerEnter(function() enters += 1 end)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    let signature = runtime.physics_signature;
    runtime.lua.load("assert(enters == 0); sensorCollider.collision_mask = 1; collider.friction = 0.9; collider.restitution = 0.7").exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    assert_eq!(runtime.physics_signature, signature);
    runtime.lua.load("assert(enters == 1)").exec()?;
    let collider: Table = runtime.lua.globals().get("collider")?;
    let world = runtime.physics_world.as_ref().unwrap();
    let sync = world
        .collider_sync
        .iter()
        .find(|sync| sync.collider == collider)
        .unwrap();
    assert!((world.colliders[sync.handle].friction() - 0.9).abs() < 1e-5);
    assert!((world.colliders[sync.handle].restitution() - 0.7).abs() < 1e-5);
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_compound_collision_conserves_momentum_and_live_mass() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("compound_momentum")?;
    runtime
        .lua
        .load(
            r#"
        a = ecs.newEntity("a", ecs.root, 0, 0)
        ar = a:AddComponent(core.Rigidbody2D)
        ar.gravity_scale, ar.velocity_x, ar.restitution = 0, 100, 0
        ar.freeze_rotation = true
        child = ecs.newEntity("hitbox", a, 0, 0)
        child.size_x, child.size_y = 20, 20
        local c = child:AddComponent(core.Collider2D)
        c.restitution, c.friction = 0, 0
        b = ecs.newEntity("b", ecs.root, 40, 0)
        b.size_x, b.size_y = 20, 20
        br = b:AddComponent(core.Rigidbody2D)
        br.gravity_scale, br.restitution = 0, 0
        br.freeze_rotation = true
        local c = b:AddComponent(core.Collider2D)
        c.restitution, c.friction = 0, 0
    "#,
        )
        .exec()?;
    for _ in 0..60 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime.lua.load("assert(math.abs(ar.velocity_x - 50) < 2 and math.abs(br.velocity_x - 50) < 2, 'child shape did not exchange momentum')").exec()?;
    runtime.lua.load("ar.mass = 4; ar.inertia = 200").exec()?;
    let signature = runtime.physics_signature;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    assert_eq!(runtime.physics_signature, signature);
    let entity: Table = runtime.lua.globals().get("a")?;
    let world = runtime.physics_world.as_ref().unwrap();
    let body = &world.bodies[world.body_by_entity_id[&entity.get::<usize>("id")?]];
    assert!((body.mass() - 4.0).abs() < 1e-4);
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_stacks_settle_without_sinking_at_multiple_frame_rates() -> mlua::Result<()> {
    for fps in [30, 60, 120] {
        let (mut runtime, root) = start_test_runtime(&format!("stack_{fps}"))?;
        runtime
            .lua
            .load(
                r#"
            floor = ecs.newEntity("floor", ecs.root, -100, 200)
            floor.size_x, floor.size_y = 500, 30
            local c = floor:AddComponent(core.Collider2D)
            c.restitution = 0
            boxes = {}
            for i = 1, 6 do
                local box = ecs.newEntity("box", ecs.root, 0, 200 - i * 20)
                box.size_x, box.size_y = 20, 20
                local rb = box:AddComponent(core.Rigidbody2D)
                rb.restitution = 0
                local c = box:AddComponent(core.Collider2D)
                c.restitution = 0
                boxes[i] = box
            end
        "#,
            )
            .exec()?;
        for _ in 0..fps * 5 {
            runtime
                .update(1.0 / fps as f32)
                .map_err(mlua::Error::external)?;
        }
        runtime
            .lua
            .load(
                r#"
            for i, box in boxes do
                assert(math.abs(box.y - (200 - i * 20)) < 2, "stack sank: " .. box.y)
                assert(math.abs(box.x) < 2, "stack drifted")
            end
        "#,
            )
            .exec()?;
        let world = runtime.physics_world.as_ref().unwrap();
        assert!(
            world
                .bodies
                .iter()
                .filter(|(_, body)| body.is_dynamic())
                .all(|(_, body)| body.is_sleeping())
        );
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    Ok(())
}

#[test]
fn physics2d_collision_callbacks_observe_completed_step_pose() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("callback_pose")?;
    runtime
        .lua
        .load(
            r#"
        floor = ecs.newEntity("floor", ecs.root, -100, 100)
        floor.size_x, floor.size_y = 300, 30
        floor:AddComponent(core.Collider2D)
        box = ecs.newEntity("box", ecs.root, 0, 0)
        box.size_x, box.size_y = 20, 20
        box:AddComponent(core.Rigidbody2D)
        local c = box:AddComponent(core.Collider2D)
        hitY = nil
        c:setOnCollisionEnter(function() hitY = box.y end)
    "#,
        )
        .exec()?;
    for _ in 0..120 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let hit = runtime.lua.globals().get::<Option<f32>>("hitY")?;
        if let Some(hit) = hit {
            let entity: Table = runtime.lua.globals().get("box")?;
            assert!((entity.get::<f32>("y")? - hit).abs() < 1e-5);
            std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
            return Ok(());
        }
    }
    panic!("collision callback never fired")
}

#[test]
fn physics2d_capsule_and_live_child_pose_keep_body_mass() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("capsule_child")?;
    runtime
        .lua
        .load(
            r#"
        parent = ecs.newEntity("body", ecs.root, 0, 0)
        rb = parent:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.mass = 0, 3
        child = ecs.newEntity("hitbox", parent, 10, 20)
        child.size_x, child.size_y = 20, 60
        local c = child:AddComponent(core.Collider2D)
        c.shape = "capsule"
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    let signature = runtime.physics_signature;
    runtime
        .lua
        .load("child.x = 40; child.rotation = 0.3")
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    assert_eq!(runtime.physics_signature, signature);
    let world = runtime.physics_world.as_ref().unwrap();
    let attachment = &world.attached_colliders[0];
    let collider = &world.colliders[attachment.handle];
    assert!(collider.shape().as_capsule().is_some());
    assert!((collider.position_wrt_parent().unwrap().rotation.angle() - 0.3).abs() < 1e-5);
    let owner: Table = runtime.lua.globals().get("parent")?;
    assert!(
        (world.bodies[world.body_by_entity_id[&owner.get::<usize>("id")?]].mass() - 3.0).abs()
            < 1e-4
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics3d_gravity_and_damping_are_frame_rate_independent() -> mlua::Result<()> {
    let mut positions = Vec::new();
    for fps in [30, 60, 120] {
        let (mut runtime, root) = start_test_runtime(&format!("3d_integrate_{fps}"))?;
        runtime
            .lua
            .load(
                r#"
            ball = ecs.newEntity("ball", ecs.root, 0, 0)
            rb = ball:AddComponent(core.Rigidbody3D)
            rb.auto_resolve = false
            rb.velocity_x = 10
            rb.linear_damping = 2
            rb.angular_damping = 3
            rb.angular_velocity_z = 100
        "#,
            )
            .exec()?;
        for _ in 0..fps {
            runtime
                .update(1.0 / fps as f32)
                .map_err(mlua::Error::external)?;
        }
        let ball: Table = runtime.lua.globals().get("ball")?;
        positions.push((
            ball.get::<f32>("x")?,
            ball.get::<f32>("y")?,
            ball.get::<f32>("rotation_z")?,
        ));
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    for p in &positions {
        assert!(
            (p.0 - positions[0].0).abs() < 1e-4
                && (p.1 - positions[0].1).abs() < 1e-4
                && (p.2 - positions[0].2).abs() < 1e-3,
            "3D integration depends on frame rate: {positions:?}"
        );
    }
    Ok(())
}

#[test]
fn physics2d_joint_keeps_sleep_state_and_removes_when_disabled() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("joint_sleep")?;
    runtime
        .lua
        .load(
            r#"
        anchor = ecs.newEntity("anchor", ecs.root, 0, 0)
        local rb = anchor:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        body = ecs.newEntity("body", ecs.root, 0, 0)
        body.size_x, body.size_y = 20, 20
        rb = body:AddComponent(core.Rigidbody2D)
        body:AddComponent(core.Collider2D)
        bolt = body:AddComponent(core.Bolt2D)
        bolt.contacts_enabled = false
        bolt:attach(anchor)
    "#,
        )
        .exec()?;
    for _ in 0..360 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    let entity: Table = runtime.lua.globals().get("body")?;
    let world = runtime.physics_world.as_ref().unwrap();
    assert_eq!(world.impulse_joints.len(), 1);
    assert!(
        world.bodies[world.body_by_entity_id[&entity.get::<usize>("id")?]].is_sleeping(),
        "joint woke body every frame"
    );
    runtime.lua.load("bolt.enabled = false").exec()?;
    for _ in 0..30 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    assert_eq!(
        runtime.physics_world.as_ref().unwrap().impulse_joints.len(),
        0
    );
    assert!(
        entity.get::<f32>("y")? > 100.0,
        "disabled joint did not release body: y={}",
        entity.get::<f32>("y")?
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_parent_collision_disable_applies_to_descendant_shapes() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("compound_disable")?;
    runtime
        .lua
        .load(
            r#"
        sensor = ecs.newEntity("sensor", ecs.root, 0, 0)
        sensor.size_x, sensor.size_y = 100, 100
        local c = sensor:AddComponent(core.Collider2D)
        c.is_trigger = true
        parent = ecs.newEntity("parent", ecs.root, 0, 0)
        rb = parent:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.collision_enabled = 0, false
        child = ecs.newEntity("child", parent, 10, 10)
        child:AddComponent(core.Collider2D)
        enters = 0
        c:setOnTriggerEnter(function() enters += 1 end)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load("assert(enters == 0); rb.collision_enabled = true")
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime.lua.load("assert(enters == 1)").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_behaviour_can_read_contacts_and_jump_after_core_updates() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("contact_state_update_order")?;
    runtime
        .lua
        .load(
            r#"
        local floor = ecs.newEntity("floor", ecs.root, -100, 100)
        floor.size_x, floor.size_y = 500, 30
        local fc = floor:AddComponent(core.Collider2D)
        fc.restitution = 0
        player = ecs.newEntity("player", ecs.root, 0, 80)
        player.size_x, player.size_y = 20, 20
        rb = player:AddComponent(core.Rigidbody2D)
        rb.restitution, rb.freeze_rotation = 0, true
        collider = player:AddComponent(core.Collider2D)
        collider.restitution = 0
        wantJump, jumped, sawContact = false, false, false
        player:AddComponent({update = function(entity, self, dt)
            if wantJump then
                sawContact = collider.touching and collider.last_hit_id ~= 0
                if rb.grounded then
                    rb:addImpulse(0, -350)
                    jumped, wantJump = true, false
                end
            end
        end})
    "#,
        )
        .exec()?;
    for _ in 0..120 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime
        .lua
        .load("assert(rb.grounded and collider.touching); wantJump = true")
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime.lua.load("assert(jumped and sawContact, 'core updates erased contacts before gameplay'); assert(player.y < 78)").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_authored_parent_motion_keeps_dynamic_child_local_pose() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("dynamic_child_parent_teleport")?;
    runtime
        .lua
        .load(
            r#"
        parent = ecs.newEntity("parent", ecs.root, 100, 100)
        child = ecs.newEntity("child", parent, 20, 0)
        child.size_x, child.size_y = 20, 20
        local rb = child:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        child:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime
        .lua
        .load("parent.x += 100; parent.rotation = math.pi / 2")
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime.lua.load("assert(math.abs(child.x - 20) < 0.01 and math.abs(child.y) < 0.01 and math.abs(child.rotation) < 0.001, 'physics cancelled parent transform')").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_reparented_older_child_uses_completed_parent_pose() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("dynamic_child_order")?;
    runtime
        .lua
        .load(
            r#"
        child = ecs.newEntity("older child", ecs.root, 20, 0)
        local rb = child:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        parent = ecs.newEntity("newer parent", ecs.root, 0, 0)
        local rb = parent:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.velocity_x = 0, 120
        child.parent = parent
    "#,
        )
        .exec()?;
    for _ in 0..4 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let child: Table = runtime.lua.globals().get("child")?;
        let (x, y, _, _, _) = physics_body_pose_from_entity(&child, 32.0, 32.0)?;
        let world = runtime.physics_world.as_ref().unwrap();
        let body = &world.bodies[world.body_by_entity_id[&child.get::<usize>("id")?]];
        assert!(
            (x - body.translation().x).abs() < 0.001 && (y - body.translation().y).abs() < 0.001,
            "child visual/physics poses diverged: visual=({x},{y}), body={:?}",
            body.translation()
        );
    }
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_speed_limits_bound_motion_under_large_forces() -> mlua::Result<()> {
    for freeze_x in [false, true] {
        let (mut runtime, root) = start_test_runtime("force_speed_limits")?;
        runtime
            .lua
            .load(format!(
                r#"
            linear = ecs.newEntity("linear", ecs.root, 0, 0)
            local rb = linear:AddComponent(core.Rigidbody2D)
            rb.gravity_scale, rb.max_speed, rb.freeze_rotation = 0, 120, true
            rb.freeze_x = {freeze_x}
            rb.acceleration_x, rb.acceleration_y = 100000, 100000
            angular = ecs.newEntity("angular", ecs.root, 0, 0)
            angular.rotation_pivot = "center"
            local rb = angular:AddComponent(core.Rigidbody2D)
            rb.gravity_scale, rb.angular_damping = 0, 0
            rb.max_angular_speed, rb.inertia, rb.torque = 3, 1, 100000
        "#
            ))
            .exec()?;
        runtime.update(0.25).map_err(mlua::Error::external)?;
        runtime.lua.load(r#"
            assert(math.sqrt(linear.x * linear.x + linear.y * linear.y) <= 30.01, 'linear cap only changed reported velocity')
            assert(math.abs(angular.rotation) <= 0.751, 'angular cap only changed reported velocity')
        "#).exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
    }
    Ok(())
}

#[test]
fn physics2d_partial_custom_pivot_does_not_drift_under_nested_transforms() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("partial_pivot_nested")?;
    runtime
        .lua
        .load(
            r#"
        local grand = ecs.newEntity("grand", ecs.root, 100, 50)
        grand.scale, grand.rotation = 1.5, 0.6
        local parent = ecs.newEntity("parent", grand, 30, 10)
        parent.size_x, parent.size_y = 200, 100
        parent.scale, parent.rotation = 0.8, -0.4
        parent.rotation_pivot = "center"
        actor = ecs.newEntity("actor", parent, 25, 35)
        actor.size_x, actor.size_y = 80, 50
        actor.rotation, actor.scale = 0.7, 0.75
        actor.rotation_pivot, actor.rotation_pivot_x = "center", 0.2
        actor.anchor_x, actor.anchor_y = 0.1, 0.2
        actor.position_pivot = "center"
        local rb = actor:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        actor:AddComponent(core.Collider2D)
    "#,
        )
        .exec()?;
    for _ in 0..5 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime.lua.load("assert(math.abs(actor.x - 25) < 0.002 and math.abs(actor.y - 35) < 0.002, 'custom pivot drifted'); assert(math.abs(actor.rotation - 0.7) < 0.001)").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_scaled_rotated_collider_matches_rendered_child_quad() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("collider_render_quad")?;
    runtime
        .lua
        .load(
            r#"
        local grand = ecs.newEntity("grand", ecs.root, 100, 50)
        grand.scale, grand.rotation = 2, 0.6
        local parent = ecs.newEntity("parent", grand, 30, 10)
        parent.scale, parent.rotation = 1.5, -0.4
        actor = ecs.newEntity("actor", parent, 25, 35)
        actor.size_x, actor.size_y = 80, 50
        actor.scale, actor.rotation = 0.75, 0.7
        actor.rotation_pivot_x, actor.rotation_pivot_y = 0.2, 0.8
        local rb = actor:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        local c = actor:AddComponent(core.Collider2D)
        c.offset_x, c.offset_y, c.size_x, c.size_y = 7, 11, 30, 20
        local visual = ecs.newEntity("collider visual", actor, 7, 11)
        visual.size_x, visual.size_y = 30, 20
        visual:AddComponent(core.Rect2D)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    let commands =
        crate::renderer::drain_commands(&runtime.render_state()).map_err(mlua::Error::external)?;
    let (x, y, w, h, angle, offset) = commands
        .iter()
        .find_map(|command| match command {
            crate::renderer::DrawCommand::Rect {
                x,
                y,
                w,
                h,
                rotation,
                offset,
                ..
            } => Some((*x, *y, *w, *h, *rotation, *offset)),
            _ => None,
        })
        .unwrap();
    let expected: Vec<_> = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]
        .into_iter()
        .map(|(cx, cy)| {
            let (rx, ry) = rotate_point(cx - w * offset.x, cy - h * offset.y, angle);
            point![x + w * offset.x + rx, y + h * offset.y + ry]
        })
        .collect();
    let actor: Table = runtime.lua.globals().get("actor")?;
    let world = runtime.physics_world.as_ref().unwrap();
    let sync = world
        .collider_sync
        .iter()
        .find(|sync| sync.entity_id == actor.get::<usize>("id").unwrap())
        .unwrap();
    let collider = &world.colliders[sync.handle];
    let half = collider.shape().as_cuboid().unwrap().half_extents;
    for corner in [
        point![-half.x, -half.y],
        point![half.x, -half.y],
        point![half.x, half.y],
        point![-half.x, half.y],
    ] {
        let actual = collider.position() * corner;
        assert!(
            expected.iter().any(|p| (p - actual).norm() < 0.003),
            "collider/render mismatch: actual={actual:?}, rendered={expected:?}"
        );
    }
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_parent_and_child_rotation_stay_continuous_across_full_turns() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("continuous_nested_rotation")?;
    runtime
        .lua
        .load(
            r#"
        parent = ecs.newEntity("parent", ecs.root, 100, 100)
        parent.rotation_pivot = "center"
        local rb = parent:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.angular_damping, rb.angular_velocity = 0, 0, 2
        child = ecs.newEntity("child", parent, 60, 0)
        child.rotation_pivot = "center"
        local rb = child:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.angular_damping, rb.angular_velocity = 0, 0, -1
    "#,
        )
        .exec()?;
    let parent: Table = runtime.lua.globals().get("parent")?;
    let child: Table = runtime.lua.globals().get("child")?;
    for frame in 1..=300 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let t = frame as f32 / 60.0;
        assert!(
            (parent.get::<f32>("rotation")? - 2.0 * t).abs() < 0.002,
            "parent angle wrapped at frame {frame}"
        );
        assert!(
            (child.get::<f32>("rotation")? + 3.0 * t).abs() < 0.003,
            "child angle wrapped at frame {frame}"
        );
    }
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_bolt_offsets_follow_target_scale_and_rotation() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("scaled_bolt_anchor")?;
    runtime
        .lua
        .load(
            r#"
        local group = ecs.newEntity("group", ecs.root, 100, 100)
        group.scale, group.rotation = 1.5, 0.3
        target = ecs.newEntity("target", group, 30, 20)
        target.size_x, target.size_y = 100, 50
        target.scale, target.rotation, target.rotation_pivot = 2, 0.4, "center"
        local rb = target:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        owner = ecs.newEntity("owner", ecs.root, 0, 0)
        owner.rotation_pivot = "center"
        local rb = owner:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        local bolt = owner:AddComponent(core.LegacyBolt2D)
        bolt.offset_x, bolt.offset_y = 20, -10
        bolt:attach(target)
    "#,
        )
        .exec()?;
    for _ in 0..120 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    let target: Table = runtime.lua.globals().get("target")?;
    let owner: Table = runtime.lua.globals().get("owner")?;
    let (x, y, r) = get_global_transform(&target)?;
    let (w, h) = get_global_size(&target)?;
    let scale = get_global_scale(&target)?;
    let (dx, dy) = rotate_point(w * 0.5 + 20.0 * scale, h * 0.5 - 10.0 * scale, r);
    let world = runtime.physics_world.as_ref().unwrap();
    let body = &world.bodies[world.body_by_entity_id[&owner.get::<usize>("id")?]];
    assert!(
        (body.translation() - vector![x + dx, y + dy]).norm() < 0.1,
        "bolt ignored target scale/rotation"
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_bolt_can_join_nested_empty_sockets_on_rigidbody_ancestors() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("socket_bolt")?;
    runtime
        .lua
        .load(
            r#"
        local targetBody = ecs.newEntity("target body", ecs.root, 200, 100)
        targetBody.scale, targetBody.rotation = 1.5, 0.3
        local rb = targetBody:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        target = ecs.newEntity("target socket", targetBody, 30, 20)
        target.rotation_pivot = "center"
        target.size_x, target.size_y = 10, 10
        ownerBody = ecs.newEntity("owner body", ecs.root, 0, 0)
        local rb = ownerBody:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        owner = ecs.newEntity("owner socket", ownerBody, 20, 10)
        owner.rotation_pivot = "center"
        owner.size_x, owner.size_y = 10, 10
        local bolt = owner:AddComponent(core.LegacyBolt2D)
        bolt:attach(target)
    "#,
        )
        .exec()?;
    for _ in 0..120 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    let target: Table = runtime.lua.globals().get("target")?;
    let owner: Table = runtime.lua.globals().get("owner")?;
    let pivot = |entity: &Table| -> mlua::Result<_> {
        let (x, y, r) = get_global_transform(entity)?;
        let (w, h) = get_global_size(entity)?;
        let (dx, dy) = rotate_point(w * 0.5, h * 0.5, r);
        Ok(vector![x + dx, y + dy])
    };
    assert!(
        (pivot(&target)? - pivot(&owner)?).norm() < 0.2,
        "socket joint did not reach its target"
    );
    assert_eq!(
        runtime.physics_world.as_ref().unwrap().impulse_joints.len(),
        1
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_rope_measures_nested_socket_anchors() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("socket_rope")?;
    runtime
        .lua
        .load(
            r#"
        local a = ecs.newEntity("body a", ecs.root, 0, 0)
        local rb = a:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        local b = ecs.newEntity("body b", ecs.root, 100, 0)
        local rb = b:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        local sa = ecs.newEntity("socket a", a, 30, 10)
        local sb = ecs.newEntity("socket b", b, -20, -5)
        rope = a:AddComponent(core.Rope2D)
        rope.max_length = 1000
        rope:link(sa, sb)
    "#,
        )
        .exec()?;
    runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    runtime.lua.load("assert(math.abs(rope.current_length - math.sqrt(50*50 + 15*15)) < 0.01, 'rope measured body origins instead of sockets')").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_fixed_socket_joint_aligns_socket_rotation_and_sleeps() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("fixed_socket_rotation")?;
    runtime
        .lua
        .load(
            r#"
        targetBody = ecs.newEntity("target body", ecs.root, 200, 100)
        targetBody.rotation = 0.4
        local rb = targetBody:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        target = ecs.newEntity("target socket", targetBody, 30, 20)
        target.rotation = 0.3
        ownerBody = ecs.newEntity("owner body", ecs.root, 0, 0)
        local rb = ownerBody:AddComponent(core.Rigidbody2D)
        rb.gravity_scale = 0
        owner = ecs.newEntity("owner socket", ownerBody, 20, 10)
        owner.rotation = -0.7
        local bolt = owner:AddComponent(core.Bolt2D)
        bolt:attach(target)
    "#,
        )
        .exec()?;
    for _ in 0..360 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    let target: Table = runtime.lua.globals().get("target")?;
    let owner: Table = runtime.lua.globals().get("owner")?;
    let delta = get_global_rotation(&target)? - get_global_rotation(&owner)?;
    assert!(
        delta.sin().atan2(delta.cos()).abs() < 0.002,
        "joint ignored socket rotations: delta={delta}"
    );
    let (tx, ty) = get_global_position(&target)?;
    let (ox, oy) = get_global_position(&owner)?;
    assert!((tx - ox).hypot(ty - oy) < 0.1);
    let entity: Table = runtime.lua.globals().get("ownerBody")?;
    let world = runtime.physics_world.as_ref().unwrap();
    assert!(
        world.bodies[world.body_by_entity_id[&entity.get::<usize>("id")?]].is_sleeping(),
        "unchanged socket joint kept waking body"
    );
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}

#[test]
fn physics2d_socket_rope_constraint_limits_actual_anchor_distance() -> mlua::Result<()> {
    let (mut runtime, root) = start_test_runtime("socket_rope_constraint")?;
    runtime
        .lua
        .load(
            r#"
        local a = ecs.newEntity("body a", ecs.root, 0, 0)
        local rb = a:AddComponent(core.Rigidbody2D)
        rb.is_static = true
        b = ecs.newEntity("body b", ecs.root, 100, 0)
        local rb = b:AddComponent(core.Rigidbody2D)
        rb.gravity_scale, rb.freeze_rotation = 0, true
        sa = ecs.newEntity("socket a", a, 30, 0)
        sb = ecs.newEntity("socket b", b, -20, 0)
        rope = a:AddComponent(core.Rope2D)
        rope.max_length = 20
        rope:link(sa, sb)
    "#,
        )
        .exec()?;
    for _ in 0..120 {
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
    }
    runtime.lua.load("assert(math.abs(b.x - 50) <= 20.2, 'rope constrained body origins instead of sockets'); assert(rope.current_length <= 20.2)").exec()?;
    std::fs::remove_dir_all(root).map_err(mlua::Error::external)
}
