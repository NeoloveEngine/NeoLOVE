use mlua::Lua;
use std::path::PathBuf;

/// `None` where there is no Vulkan at all.
fn game() -> Option<Lua> {
    let lua = Lua::new();
    super::add_gpu_module(&lua, PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .expect("a working GPU script");
    crate::assets::add_assets_module_with_data_root(
        &lua,
        PathBuf::from("."),
        PathBuf::from("."),
        crate::platform::new_shared_platform_state(),
        crate::renderer::new_shared_render_state(),
    )
    .expect("a working GPU script");
    if !lua
        .load("return gpu.isAvailable()")
        .eval::<bool>()
        .expect("a working GPU script")
    {
        eprintln!("skipped: no Vulkan device");
        return None;
    }
    Some(lua)
}

#[test]
fn programs_calculate_and_results_come_back() {
    let Some(lua) = game() else { return };
    lua.load(
        r#"
        assert(#gpu.deviceName() > 0)
        local program = gpu.fromSource([[
            // buffer NotThis { float a[]; };
            uniform float Scale;
            uniform int Offset;
            uniform vec3 Add;
            uniform bool Negate;
            readonly buffer Source { float source[]; };
            layout(std430, binding = 7) buffer Result { float result[]; };
            void main() {
                uint i = gl_GlobalInvocationID.x;
                float value = source[i] * Scale + float(Offset) + Add.x + Add.y * 10.0 + Add.z * 100.0;
                result[i] = Negate ? -value : value;
            }
        ]])
        local values = table.create(1000)
        for i = 1, 1000 do values[i] = i end
        local source, result = gpu.newBuffer(values), gpu.newBuffer(1003)
        assert(result:count() == 1003 and result:read(5, 1)[1] == 0)
        result:write({ 7, 8, 9 }, 1001)
        local inputs = { Source = source, Result = result, Scale = 0.5, Offset = -3, Add = { 1, 2, 3 }, Negate = false }
        program:run(inputs, 1000)
        local read = result:read()
        assert(#read == 1003)
        for i = 1, 1000 do assert(read[i] == i * 0.5 - 3 + 321, i) end
        -- 1000 is no multiple of the group size. The rest is left alone.
        assert(read[1001] == 7 and read[1003] == 9)
        inputs.Negate = true
        for _ = 1, 20 do program:run(inputs, 1000) end
        assert(result:read(2, 1)[1] == -(1 - 3 + 321))
        for _ = 1, 10000 do if result:isReady() then break end end
        assert(result:isReady())
        program:run(inputs, 0)

        -- Each run sees what the ones before it wrote.
        local step = gpu.fromSource("buffer V { uint v[]; }; void main() { v[gl_GlobalInvocationID.x] = v[gl_GlobalInvocationID.x] * 2u + 1u; }")
        local v = gpu.newBuffer({ 0, 1, 4294967295 }, "uint")
        for _ = 1, 31 do step:run({ V = v }, 3) end
        local out = v:read()
        assert(out[1] == 2147483647 and out[2] == 4294967295 and out[3] == 4294967295)

        -- Indices outside of a buffer do no harm.
        local wild = gpu.fromSource("buffer V { uint v[]; }; void main() { v[gl_GlobalInvocationID.x * 100000000u + 5000000u] = v[4000000000u]; }")
        wild:run({ V = v }, 640)
        assert(v:read()[1] == 2147483647)
        "#,
    )
    .exec()
    .expect("a working GPU script");
}

#[test]
fn work_can_have_two_directions_and_end_up_in_an_image() {
    let Some(lua) = game() else { return };
    lua.load(
        r#"
        local program = gpu.fromSource([[
            uniform uvec2 Size;
            buffer Pixels { uint pixels[]; };
            void main() {
                uvec2 at = gl_GlobalInvocationID.xy;
                pixels[at.y * Size.x + at.x] = at.x | at.y << 8 | 255u << 24;
            }
        ]])
        local image = assets.newImage(30, 13)
        local pixels = gpu.newBuffer(30 * 13, "uint")
        program:run({ Pixels = pixels, Size = { 30, 13 } }, 30, 13)
        pixels:copyToImage(image)
        local color = image:getPixel(29, 12)
        assert(color.r == 29 and color.g == 12 and color.b == 0 and color.a == 255)
        assert(image:getPixel(0, 5).g == 5)

        local shared = gpu.fromSource([[
            layout(local_size_x = 4) in;
            shared float total[4];
            buffer V { float v[]; };
            void main() {
                total[gl_LocalInvocationID.x] = v[gl_GlobalInvocationID.x];
                barrier();
                v[gl_GlobalInvocationID.x] = total[0] + total[1] + total[2] + total[3];
            }
        ]])
        local v = gpu.newBuffer({ 1, 2, 3, 4, 10, 20, 30, 40 })
        shared:run({ V = v }, 8)
        local out = v:read()
        assert(out[1] == 10 and out[4] == 10 and out[8] == 100)

        local space = gpu.fromSource("buffer V { int v[]; }; void main() { uvec3 p = gl_GlobalInvocationID; v[p.z * 6u + p.y * 2u + p.x] = -int(p.x + p.y * 10u + p.z * 100u); }")
        local cube = gpu.newBuffer(24, "int")
        space:run({ V = cube }, 2, 3, 4)
        assert(cube:read()[24] == -321)
        "#,
    )
    .exec()
    .expect("a working GPU script");
}

#[test]
fn mistakes_are_explained() {
    let Some(lua) = game() else { return };
    lua.load(
        r#"
        local function fails(text, f, ...)
            local ok, message = pcall(f, ...)
            assert(not ok, "no error for " .. text)
            assert(string.find(tostring(message), text, 1, true), tostring(message))
        end
        fails("line 3: ", gpu.fromSource, "buffer V { float v[]; };\nvoid main() {\n    v[0] = nothing;\n}")
        fails("needs a buffer", gpu.fromSource, "void main() {}")
        fails("uniform is one", gpu.fromSource, "uniform mat4 M; buffer V { float v[]; }; void main() {}")
        fails("two buffers", gpu.fromSource, "buffer V { float a[]; }; buffer V { float b[]; }; void main() {}")
        fails("missing.comp", gpu.load, "missing.comp")
        local program = gpu.fromSource("uniform float Speed; uniform vec2 Wind; buffer V { float v[]; }; void main() { v[0] = Speed + Wind.x; }")
        local v = gpu.newBuffer({ 1 })
        fails("'V' needs a buffer", program.run, program, { Speed = 1, Wind = { 1, 2 } }, 1)
        fails("'Speed' needs a number", program.run, program, { V = v, Wind = { 1, 2 } }, 1)
        fails("a list of 2", program.run, program, { V = v, Speed = 1, Wind = 3 }, 1)
        fails("no buffer or uniform 'Sped'", program.run, program, { V = v, Speed = 1, Wind = { 1, 2 }, Sped = 1 }, 1)
        fails("too much for one run", program.run, program, { V = v, Speed = 1, Wind = { 1, 2 } }, 4294967295)
        fails("value 2 of a gpu buffer is a string", gpu.newBuffer, { 1, "two" })
        fails("a whole number", gpu.newBuffer, { 1.5 }, "uint")
        fails("not a kind", gpu.newBuffer, 4, "double")
        fails("from 1 to", gpu.newBuffer, 0)
        fails("don't fit", v.write, v, { 1, 2 })
        fails("don't fit", v.read, v, 2, 1)
        fails("don't fit", v.read, v, 0)
        fails("kind \"uint\"", v.copyToImage, v, assets.newImage(1, 1))
        v:unload()
        fails("was unloaded", v.read, v)
        fails("was unloaded", program.run, program, { V = v, Speed = 1, Wind = { 1, 2 } }, 1)
        "#,
    )
    .exec()
    .expect("a working GPU script");
}
