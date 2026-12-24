//! `Vec3` and `Pose`: places, directions and rotations without trigonometry.
//! They are Luau, which is faster there than calls into the engine.
use mlua::{Lua, Table};

/// Finishes a new entity: adds the methods and lists them for other languages.
struct FinishEntity(mlua::Function);

/// `Vec3` as the engine makes it, whatever a script does to the global.
struct NewVec3(mlua::Function);

/// A `Vec3` that can calculate.
pub(crate) fn vec3(lua: &Lua, x: f32, y: f32, z: f32) -> mlua::Result<Table> {
    let new = lua.app_data_ref::<NewVec3>().map(|new| new.0.clone());
    new.ok_or_else(|| mlua::Error::external("Vec3 is unavailable"))?
        .call((x, y, z))
}

/// Adds `Vec3` and `Pose` to a table of globals.
pub(crate) fn install(lua: &Lua, globals: &Table) -> mlua::Result<()> {
    let finish = lua
        .load(include_str!("pose.luau"))
        .set_name("=pose")
        .call::<mlua::Function>(globals)?;
    lua.set_app_data(FinishEntity(finish));
    lua.set_app_data(NewVec3(globals.raw_get("Vec3")?));
    Ok(())
}

/// Adds the methods and lists every method in `__neolove_bound_methods`.
/// `false` without a runtime.
pub(crate) fn finish_entity(lua: &Lua, entity: &Table) -> mlua::Result<bool> {
    let finish = lua
        .app_data_ref::<FinishEntity>()
        .map(|finish| finish.0.clone());
    let Some(finish) = finish else {
        return Ok(false);
    };
    finish.call::<()>(entity)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{create_entity_table, get_global_transform_3d};

    fn runtime() -> mlua::Result<Lua> {
        let lua = Lua::new();
        install(&lua, &lua.globals())?;
        lua.load(
            r#"
            function near(a, b, slack)
                slack = slack or 1e-9
                for _, key in { "x", "y", "z" } do
                    if math.abs(a[key] - b[key]) > slack then
                        error(`expected {b}, got {a}`, 2)
                    end
                end
            end
            function same(a, b, slack)
                near(a, b, slack)
                near(a.lookVector, b.lookVector, slack)
                near(a.upVector, b.upVector, slack)
                near(a.rightVector, b.rightVector, slack)
            end
            "#,
        )
        .exec()?;
        Ok(lua)
    }

    #[test]
    fn vectors_calculate() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
                local a, b = Vec3(1, 2, 3), Vec3(4, 5, 6)
                assert(a + b == Vec3(5, 7, 9) and b - a == Vec3(3, 3, 3) and -a == Vec3(-1, -2, -3))
                assert(a * 2 == Vec3(2, 4, 6) and 2 * a == a * 2 and a * b == Vec3(4, 10, 18) and b / 2 == Vec3(2, 2.5, 3))
                assert(a + { x = 1, y = 1, z = 1 } == Vec3(2, 3, 4))
                assert(a:add(b) == a + b and a:sub(b) == a - b and a:mul(2) == a * 2 and a:div(2) == a / 2)
                assert(a:dot(b) == 32 and a:cross(b) == Vec3(-3, 6, -3))
                assert(Vec3(3, 4, 0).magnitude == 5 and Vec3(3, 4, 0).Magnitude == 5)
                near(Vec3(0, 0, 1e-200).unit, Vec3(0, 0, 1))
                near(Vec3(0, 1e200, 0).unit, Vec3(0, 1, 0))
                assert(Vec3().unit == Vec3())
                assert(a:lerp(b, 0.5) == Vec3(2.5, 3.5, 4.5) and a:distanceTo(b) == math.sqrt(27))
                assert(math.abs(Vec3(1, 0, 0):angleTo(Vec3(0, 5, 0)) - 90) < 1e-9)
                assert(tostring(a) == "1, 2, 3" and a.missing == nil and a.X == 1)
                assert(not pcall(function() return a + 1 end) and not pcall(function() return a / b end))
                assert(not pcall(a.add, a, { x = 0 / 0, y = 0, z = 0 }))
                "#,
            )
            .exec()
    }

    #[test]
    fn poses_look_turn_and_combine() -> mlua::Result<()> {
        runtime()?
            .load(
                r#"
                near(Pose.identity.lookVector, Vec3(0, 0, -1))
                near(Pose.identity.rightVector, Vec3(1, 0, 0))
                near(Pose.identity.upVector, Vec3(0, 1, 0))
                near(Pose.fromRotation(0, 90, 0).lookVector, Vec3(-1, 0, 0))
                near(Pose.fromRotation(90, 0, 0).lookVector, Vec3(0, 1, 0))
                near(Pose.new(1, 2, 3).LookVector, Vec3(0, 0, -1))
                near(Pose.new(1, 2, 3):turn(0, 90, 0):offset(0, 0, -5), Vec3(-4, 2, 3))
                same(Pose.fromAxisAngle(Vec3(0, 3, 0), 30), Pose.fromRotation(0, 30, 0))
                same(Pose.at(Vec3(1, 2, 3), Vec3(10, 20, 30)), Pose.new(1, 2, 3):turn(10, 20, 30))

                -- Every direction, straight up and down too, gives three axes at right angles.
                for _, target in { Vec3(3, 0, 0), Vec3(0, 7, 0), Vec3(0, -7, 0), Vec3(0, 0, 9), Vec3(-1, 2, 5), Vec3(0, 1e-9, 0) } do
                    for _, up in { Vec3(0, 1, 0), Vec3(0, 0, 1), Vec3(1e-9, 0, 0), Vec3() } do
                        local pose = Pose.lookAt(Vec3(), target, up)
                        near(pose.lookVector, target.unit)
                        near(pose.lookVector:cross(pose.upVector), pose.rightVector)
                        assert(math.abs(pose.upVector.magnitude - 1) < 1e-9)
                    end
                end
                assert(Pose.lookAt(Vec3(1, 1, 1), Vec3(1, 1, 1)).lookVector == Vec3(0, 0, -1))
                near(Pose.lookAt(Vec3(1, 0, 1), Vec3(5, 0, -2)).upVector, Vec3(0, 1, 0))
                near(Pose.lookAlong(Vec3(1e12, 0, 0), Vec3(1e-6, 0, 0)).lookVector, Vec3(1, 0, 0))

                math.randomseed(5)
                local function any()
                    return Pose.at(Vec3(math.random() * 9, math.random() * 9, math.random() * 9),
                        Vec3(math.random(-360, 360), math.random(-360, 360), math.random(-360, 360)))
                end
                for _ = 1, 500 do
                    local a, b, v = any(), any(), Vec3(math.random(), math.random(), math.random())
                    same(a * a:inverse(), Pose.identity)
                    same(a * a:toLocal(b), b)
                    near((a * b) * v, a * (b * v))
                    near(a:pointToLocal(a:pointToWorld(v)), v)
                    near(a:directionToLocal(a:directionToWorld(v)), v)
                    same(Pose.at(a.position, a.rotation), a)
                    same(a:lerp(b, 0), a)
                    same(a:lerp(b, 1), b, 1e-6)
                    local half = a:lerp(b, 0.5)
                    assert(math.abs(a:angleTo(half) - a:angleTo(b) / 2) < 1e-5)
                    assert(math.abs(half:angleTo(b) - a:angleTo(b) / 2) < 1e-5)
                    near(a + v, a.position + v)
                    near(a - v, a.position - v)
                end
                -- Half a turn has two short ways and must take one of them.
                for _, turn in { Vec3(180, 0, 0), Vec3(0, 180, 0), Vec3(0, 0, 180), Vec3(180, 90, 0) } do
                    local goal = Pose.at(Vec3(), turn)
                    same(Pose.identity:lerp(goal, 1), goal, 1e-6)
                    assert(math.abs(Pose.identity:lerp(goal, 0.5):angleTo(goal) - 90) < 1e-5)
                end
                assert(not pcall(function() Pose.identity.x = 5 end))
                assert(not pcall(function() return Pose.identity * 5 end))
                "#,
            )
            .exec()
    }

    #[test]
    fn entities_agree_with_the_renderer() -> mlua::Result<()> {
        let lua = runtime()?;
        let mut rng = crate::rng::Rng::from_seed(3);
        let mut number = move |low: f64, high: f64| {
            low + (high - low) * (rng.next_u64() % 100_000) as f64 / 100_000.0
        };
        for round in 0..300 {
            let mut entity: Option<Table> = None;
            for _ in 0..1 + round % 4 {
                let level = lua.create_table()?;
                level.set("children", lua.create_table()?)?;
                level.set("components", lua.create_table()?)?;
                for name in ["x", "y", "position_z"] {
                    level.set(name, number(-20.0, 20.0))?;
                }
                for name in ["rotation_x", "rotation_y", "rotation_z"] {
                    level.set(name, number(-400.0, 400.0))?;
                }
                for name in ["scale_x", "scale_y", "scale_z"] {
                    level.set(name, number(0.5, 2.0))?;
                }
                level.set("parent", entity)?;
                assert!(finish_entity(&lua, &level)?);
                entity = Some(level);
            }
            let entity = entity.expect("there is a level");
            let expected = get_global_transform_3d(&entity)?;
            lua.globals().set("entity", &entity)?;
            let near = |a: f64, b: f32| {
                assert!((a - f64::from(b)).abs() < 1e-2, "{a} is not {b}");
            };
            let (x, y, z): (f64, f64, f64) = lua
                .load("local pose = entity:getPose() return pose.x, pose.y, pose.z")
                .eval()?;
            near(x, expected.position.x);
            near(y, expected.position.y);
            near(z, expected.position.z);
            // What a script sets is where the entity then is.
            lua.load(
                r#"
                local before = entity:getPose()
                local angles = { entity.rotation_x, entity.rotation_y, entity.rotation_z }
                entity:setPose(before)
                same(entity:getPose(), before, 1e-6)
                near(Vec3(entity.rotation_x, entity.rotation_y, entity.rotation_z), Vec3(table.unpack(angles)), 1e-3)
                local goal = Pose.at(Vec3(4, 5, 6), Vec3(20, 130, 40))
                entity:setPose(goal)
                same(entity:getPose(), goal, 1e-6)
                near(entity:getLookVector(), goal.lookVector, 1e-6)
                near(entity:getUpVector(), goal.upVector, 1e-6)
                near(entity:getRightVector(), goal.rightVector, 1e-6)
                entity:setLocalPose(goal)
                same(entity:getLocalPose(), goal, 1e-6)
                entity:lookAt(Vec3(100, 50, 25))
                near(entity:getLookVector(), (Vec3(100, 50, 25) - entity:getPose().position).unit, 1e-6)
                near(entity:GetLookVector(), entity:getLookVector())
                "#,
            )
            .exec()?;
            // The camera looks where the look vector points.
            let look: Table = lua.load("return entity:getLookVector()").eval()?;
            let matrix = get_global_transform_3d(&entity)?;
            let turned = crate::render3d::Mat4::rotation_euler_degrees(matrix.euler);
            near(look.get("x")?, -turned.values[0][2]);
            near(look.get("y")?, -turned.values[1][2]);
            near(look.get("z")?, -turned.values[2][2]);
            let up: Table = lua.load("return entity:getUpVector()").eval()?;
            near(up.get("x")?, turned.values[0][1]);
            near(up.get("y")?, turned.values[1][1]);
            near(up.get("z")?, turned.values[2][1]);
        }
        Ok(())
    }

    #[test]
    fn angles_stay_near_and_survive_straight_up() -> mlua::Result<()> {
        let lua = runtime()?;
        let entity = create_entity_table(&lua, "entity", 0.0, 0.0, None)?;
        let other = create_entity_table(&lua, "other", 3.0, 4.0, Some(entity.clone()))?;
        lua.globals().set("entity", entity)?;
        lua.globals().set("other", other)?;
        lua.load(
            r#"
            -- Turning on and on does not jump back to -180.
            for degrees = 0, 1000, 10 do
                entity:setPose(Pose.fromRotation(0, degrees, 0))
                assert(math.abs(entity.rotation_y - degrees) < 1e-6 and math.abs(entity.rotation_x) < 1e-6)
            end
            for _, y in { 90, -90 } do
                for x = -180, 180, 45 do
                    local pose = Pose.fromRotation(x, y, 30)
                    entity.rotation_x, entity.rotation_y, entity.rotation_z = 0, 0, 0
                    entity:setPose(pose)
                    same(entity:getPose(), pose, 1e-6)
                end
            end
            entity:setPose(Pose.identity)
            entity:lookAt(Vec3(0, 10, 0))
            near(entity:getLookVector(), Vec3(0, 1, 0))
            -- Entities stand for their place in the world, not for their local x and y.
            entity:setPose(Pose.new(10, 0, 0))
            near(other:getPose(), Vec3(13, 4, 0))
            local watcher = Pose.lookAt(Vec3(13, 0, 0), other)
            near(watcher.lookVector, Vec3(0, 1, 0))
            other:lookAt(entity)
            near(other:getLookVector(), Vec3(-3, -4, 0) / 5)
            assert(not pcall(entity.setPose, entity, Vec3()))
            -- A flat parent has no inside.
            entity.scale_x = 0
            other:setPose(Pose.new(1, 2, 3))
            assert(other.x == 0 and other.y == 2)
            "#,
        )
        .exec()
    }
}
