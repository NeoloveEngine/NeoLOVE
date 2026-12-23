//! Full-frame benchmarks: script update, CPU recording and GPU time.
//!
//! ```sh
//! cargo test --release --bin neolove benchmark_3d_frames -- --ignored --nocapture
//! cargo test --release --bin neolove benchmark_2d_frames -- --ignored --nocapture
//! cargo test --release --bin neolove benchmark_system_frames -- --ignored --nocapture
//! ```
//!
//! `NEOLOVE_BENCH_CAPTURES=/some/dir` also saves the last frame of every scene
//! as a PNG, to compare images before and after a renderer change, and where
//! every entity ended up as text.
//! `NEOLOVE_BENCH_SCENES=rects,pile` runs only the named scenes, and
//! `NEOLOVE_BENCH_INTERPRET=1` interprets Luau, as web and Android builds do.

use super::VulkanPresenter;
use crate::platform::Color;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event_loop::EventLoopBuilder;
use winit::window::WindowBuilder;

const SETUP: &str = r#"
app.bg = Color4(40, 50, 70, 255)
local function add(name, x, y, z)
    local entity = ecs.newEntity(name, ecs.root, x, y)
    entity.position_z = z
    return entity
end
local cameraEntity = add("Camera", 0, 14, 34)
cameraEntity.rotation_x = -24
local camera = cameraEntity:AddComponent(core.Camera3D)
camera.fov = 60
local sunEntity = add("Sun", 0, 20, 0)
sunEntity.rotation_x = -55
sunEntity.rotation_y = 35
local sun = sunEntity:AddComponent(core.Light3D)
sun.kind = "directional"
sun.intensity = 2
sun.casts_shadows = SHADOWS
local floor = add("Floor", 0, -0.5, 0)
floor.scale_x, floor.scale_z = 200, 200
local floorMesh = floor:AddComponent(core.MeshRenderer3D)
floorMesh.primitive = "cube"
if AO then
    local environment = add("Environment", 0, 0, 0):AddComponent(core.Environment3D)
    environment.ao_enabled = true
end
local shapes = { "cube", "sphere", "cylinder", "capsule" }
local side = math.ceil(math.sqrt(COUNT))
local parts = {}
for index = 0, COUNT - 1 do
    local x = (index % side - side / 2) * 1.6
    local z = (index // side - side / 2) * 1.6
    local part = add("Part", x, 0.5, z)
    part.rotation_y = index * 7 % 360
    local mesh = part:AddComponent(core.MeshRenderer3D)
    mesh.primitive = if MIXED then shapes[index % 4 + 1] else "cube"
    mesh.color = Color4(90 + index * 37 % 160, 90 + index * 59 % 160, 90 + index * 83 % 160, 255)
    if MIXED then
        mesh.roughness = 0.2 + (index % 5) * 0.2
        mesh.metallic = (index % 3) * 0.5
    end
    if UNIQUE then
        mesh.roughness = 0.2 + index * 0.0001
    end
    parts[index + 1] = part
end
if MOVING then
    local time = 0
    ecs.addSystem({ update = function(_, dt)
        time += dt
        for index, part in parts do
            part.y = 0.8 + math.sin(time * 2 + index) * 0.3
        end
    end })
end
"#;

const SETUP_2D: &str = r#"
app.bg = Color4(30, 34, 44, 255)
local side = math.ceil(math.sqrt(COUNT))
local parts = {}
local image
if KIND == "sprites" then
    image = assets.newImage(16, 16)
end
local mover = {}
function mover.update(entity, self, dt)
    entity.x += dt * self.speed
end
for index = 0, COUNT - 1 do
    local entity = ecs.newEntity("Part", ecs.root, index % side * 1280 / side, index // side * 720 / side)
    entity.size_x, entity.size_y = 10, 10
    if KIND == "sprites" then
        entity:AddComponent(core.Sprite2D).image = image
    elseif KIND == "text" then
        entity:AddComponent(core.TextLabel).text = "Label " .. index
    elseif KIND == "scripts" then
        entity:AddComponent(mover).speed = index % 7 * 0.01
    elseif KIND == "bodies" then
        entity:AddComponent(core.Collider2D)
        entity:AddComponent(core.Rigidbody2D)
        entity:AddComponent(core.Rect2D)
    else
        entity:AddComponent(core.Rect2D).color = Color4(90 + index * 37 % 160, 120, 200, 255)
    end
    parts[index + 1] = entity
end
if MOVING then
    local time = 0
    ecs.addSystem({ update = function(_, dt)
        time += dt
        for index, part in parts do
            part.rotation = time + index
        end
    end })
end
"#;

#[test]
#[ignore = "full-frame 3D benchmark; needs a Vulkan GPU and a display"]
fn benchmark_3d_frames() {
    // name, parts, shadows, ambient occlusion, moving, mixed shapes/materials
    let scenes = [
        ("static", 2_500, true, false, false, false),
        ("static_ao", 2_500, true, true, false, false),
        ("moving", 2_500, true, false, true, false),
        ("mixed_ao", 2_500, true, true, false, true),
        ("unique_materials", 2_500, true, false, false, true),
        ("static_10k", 10_000, true, false, false, false),
        ("no_shadows_10k", 10_000, false, false, false, false),
    ];
    run_scenes(scenes.map(|(name, count, shadows, ao, moving, mixed)| {
        let unique = name == "unique_materials";
        let source = format!(
            "local COUNT, SHADOWS, AO, MOVING, MIXED = {count}, {shadows}, {ao}, {moving}, {mixed}\nlocal UNIQUE = {unique}\n{SETUP}"
        );
        (name, "3d", source)
    }));
}

#[test]
#[ignore = "full-frame 2D benchmark; needs a Vulkan GPU and a display"]
fn benchmark_2d_frames() {
    let scenes = [
        ("rects", 5_000, "rects", false),
        ("rects_moving", 5_000, "rects", true),
        ("sprites", 5_000, "sprites", false),
        ("sprites_moving", 5_000, "sprites", true),
        ("text", 1_000, "text", false),
        ("scripts", 5_000, "scripts", false),
        ("bodies", 1_000, "bodies", false),
    ];
    run_scenes(scenes.map(|(name, count, kind, moving)| {
        (
            name,
            "2d",
            format!("local COUNT, KIND, MOVING = {count}, \"{kind}\", {moving}\n{SETUP_2D}"),
        )
    }));
}

/// Scenes that lean on one engine system each: name, project kind and script.
const SYSTEM_SCENES: [(&str, &str, &str); 16] = [
    ("bodies_3d", "3d", r#"
local function add(x, y, z) local e = ecs.newEntity("Part", ecs.root, x, y) e.position_z = z return e end
local camera = add(0, 12, 30)
camera.rotation_x = -18
camera:AddComponent(core.Camera3D)
local sun = add(0, 20, 0)
sun.rotation_x = -55
sun:AddComponent(core.Light3D).kind = "directional"
local floor = add(0, -0.5, 0)
floor.scale_x, floor.scale_z = 60, 60
floor:AddComponent(core.MeshRenderer3D).primitive = "cube"
floor:AddComponent(core.Collider3D)
for index = 0, 499 do
    local part = add((index % 10 - 5) * 1.3, 0.6 + index // 100 * 1.2, (index // 10 % 10 - 5) * 1.3)
    part:AddComponent(core.MeshRenderer3D).primitive = "cube"
    part:AddComponent(core.Collider3D)
    part:AddComponent(core.Rigidbody3D)
end
"#),
    ("particles_3d", "3d", r#"
local camera = ecs.newEntity("Camera", ecs.root, 0, 3)
camera.position_z = 16
camera:AddComponent(core.Camera3D)
for index = 0, 9 do
    local entity = ecs.newEntity("Particles", ecs.root, (index - 4.5) * 2, 0)
    local system = entity:AddComponent(core.ParticleSystem3D)
    system.shape = "cone"
    system.emission_rate = 2000
    system.max_particles = 2000
end
"#),
    ("particles_2d", "2d", r#"
for index = 0, 9 do
    local entity = ecs.newEntity("Particles", ecs.root, 60 + index * 120, 360)
    local system = entity:AddComponent(core.ParticleSystem2D)
    system.emission_rate = 2000
    system.max_particles = 2000
end
"#),
    ("lights_2d", "2d", r#"
app.bg = Color4(60, 60, 70, 255)
lighting.setEnabled(true)
lighting.setAmbient(Color4(90, 100, 140), 0.35)
lighting.setShadows(true, 3)
for index = 0, 199 do
    local block = ecs.newEntity("Block", ecs.root, index % 20 * 64, index // 20 * 72)
    block.size_x, block.size_y = 20, 20
    block:AddComponent(core.Rect2D)
    block:AddComponent(core.LightOccluder2D)
end
local lights = {}
for index = 0, 15 do
    local light = ecs.newEntity("Light", ecs.root, index % 4 * 320 + 100, index // 4 * 180 + 60)
    light:AddComponent(core.Light2D).radius = 260
    lights[index + 1] = light
end
local time = 0
ecs.addSystem({ update = function(_, dt)
    time += dt
    for index, light in lights do light.x += math.sin(time * 3 + index) end
end })
"#),
    ("lights_3d", "3d", r#"
local function add(x, y, z) local e = ecs.newEntity("Part", ecs.root, x, y) e.position_z = z return e end
local camera = add(0, 12, 30)
camera.rotation_x = -18
camera:AddComponent(core.Camera3D)
local floor = add(0, -0.5, 0)
floor.scale_x, floor.scale_z = 60, 60
floor:AddComponent(core.MeshRenderer3D).primitive = "cube"
for index = 0, 399 do
    local part = add((index % 20 - 10) * 1.6, 0.5, (index // 20 - 10) * 1.6)
    part:AddComponent(core.MeshRenderer3D).primitive = "cube"
end
for index = 0, 7 do
    local light = add((index % 4 - 1.5) * 8, 4, (index // 4 - 0.5) * 10):AddComponent(core.Light3D)
    light.kind = "point"
    light.casts_shadows = true
end
"#),
    ("buttons", "2d", r#"
for index = 0, 499 do
    local entity = ecs.newEntity("Button", ecs.root, index % 20 * 64, index // 20 * 28)
    entity.size_x, entity.size_y = 60, 24
    entity:AddComponent(core.Button).text = "Go " .. index
end
"#),
    ("hierarchy", "2d", r#"
app.bg = Color4(60, 60, 70, 255)
for index = 0, 199 do
    local parent = ecs.newEntity("Root", ecs.root, index % 20 * 64, index // 20 * 70)
    for depth = 1, 10 do
        parent = ecs.newEntity("Child", parent, 3, 3)
        parent.size_x, parent.size_y = 10, 10
        parent:AddComponent(core.Rect2D)
    end
end
"#),
    ("offscreen", "2d", r#"
local image = assets.newImage(16, 16)
for index = 0, 19999 do
    local entity = ecs.newEntity("Part", ecs.root, index % 200 * 64, index // 200 * 72)
    entity.size_x, entity.size_y = 32, 32
    entity:AddComponent(core.Sprite2D).image = image
end
"#),
    ("containers", "2d", r#"
for index = 0, 9999 do
    ecs.newEntity("Empty", ecs.root, index, 0)
end
"#),
    ("sprite_sheets", "2d", r#"
local image = assets.newImage(128, 128)
for index = 0, 1999 do
    local entity = ecs.newEntity("Sheet", ecs.root, index % 50 * 25, index // 50 * 18)
    entity.size_x, entity.size_y = 16, 16
    entity:AddComponent(core.SpriteSheet2D).image = image
end
"#),
    ("tilemap", "2d", r#"
local image = assets.newImage(128, 128)
local tiles = {}
for index = 1, 40000 do tiles[index] = index * 7 % 17 - 1 end
for layer = 1, 2 do
    local entity = ecs.newEntity("Map", ecs.root, 0, 0)
    entity.size_x, entity.size_y = 6400, 6400
    local map = entity:AddComponent(core.Tilemap2D)
    map.image, map.map_width, map.map_height = image, 200, 200
    map.tiles = if layer == 1 then tiles else table.concat(tiles, ",")
end
"#),
    ("shapes", "2d", r#"
local kinds = { "circle", "triangle", "rect" }
for index = 0, 1999 do
    local entity = ecs.newEntity("Shape", ecs.root, index % 50 * 25, index // 50 * 18)
    entity.size_x, entity.size_y = 16, 16
    entity:AddComponent(core.Shape2D).shape = kinds[index % 3 + 1]
end
"#),
    ("tweens", "2d", r#"
for index = 0, 4999 do
    local entity = ecs.newEntity("Tweened", ecs.root, index % 100 * 12, index // 100 * 14)
    tweening.to(entity, "x", 600, 1000, "sine", "inout")
end
"#),
    ("platforms", "2d", r#"
for index = 0, 2999 do
    local entity = ecs.newEntity("Platform", ecs.root, index % 100 * 40, index // 100 * 48)
    entity.size_x, entity.size_y = 38, 8
    entity:AddComponent(core.Collider2D)
    entity:AddComponent(core.Rect2D)
end
for index = 0, 49 do
    local entity = ecs.newEntity("Crate", ecs.root, index * 24, 20)
    entity.size_x, entity.size_y = 10, 10
    entity:AddComponent(core.Collider2D)
    entity:AddComponent(core.Rigidbody2D)
    entity:AddComponent(core.Rect2D)
end
"#),
    ("pile", "2d", r#"
local function wall(x, y, w, h)
    local entity = ecs.newEntity("Wall", ecs.root, x, y)
    entity.size_x, entity.size_y = w, h
    entity:AddComponent(core.Collider2D)
end
wall(0, 700, 1280, 20)
wall(0, 0, 20, 700)
wall(1260, 0, 20, 700)
for index = 0, 999 do
    local entity = ecs.newEntity("Crate", ecs.root, 40 + index % 50 * 24, 680 - index // 50 * 18)
    entity.size_x, entity.size_y = 16, 16
    entity:AddComponent(core.Collider2D)
    entity:AddComponent(core.Rigidbody2D)
    entity:AddComponent(core.Rect2D)
end
"#),
    ("triggers", "2d", r#"
for index = 0, 799 do
    local entity = ecs.newEntity("Zone", ecs.root, index % 40 * 20, index // 40 * 20)
    entity.size_x, entity.size_y = 24, 24
    entity:AddComponent(core.Collider2D).is_trigger = true
    entity:AddComponent(core.Rigidbody2D).gravity_scale = 0
end
"#),
];

#[test]
#[ignore = "full-frame benchmark of single systems; needs a Vulkan GPU and a display"]
fn benchmark_system_frames() {
    run_scenes(SYSTEM_SCENES.map(|(name, kind, source)| (name, kind, source.to_string())));
}

/// Lists every entity with the numbers of its components.
const PLACES: &str = r#"
local lines = {}
local function visit(entity)
    local line = { string.format("%d %.9g %.9g %.9g", entity.id, entity.x, entity.y, entity.rotation) }
    for _, component in entity.components do
        local numbers = {}
        for name, value in component do
            if type(value) == "number" and name ~= "__neolove_template" and name ~= "id" then
                table.insert(numbers, string.format("%s=%.9g", name, value))
            end
        end
        table.sort(numbers)
        table.insert(line, table.concat(numbers, " "))
    end
    table.insert(lines, table.concat(line, " | "))
    for _, child in entity.children do
        visit(child)
    end
end
visit(ecs.root)
return table.concat(lines, "\n")
"#;

/// Time the frames of each scene: its name, project kind and main script.
pub(super) fn run_scenes(scenes: impl IntoIterator<Item = (&'static str, &'static str, String)>) {
    let mut builder = EventLoopBuilder::new();
    winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
    let event_loop = builder.build();
    let captures = std::env::var_os("NEOLOVE_BENCH_CAPTURES").map(std::path::PathBuf::from);
    let only = std::env::var("NEOLOVE_BENCH_SCENES").ok();
    let interpret = std::env::var_os("NEOLOVE_BENCH_INTERPRET").is_some();
    for (name, kind, source) in scenes {
        if let Some(only) = &only
            && !only.split(',').any(|wanted| wanted == name)
        {
            continue;
        }
        let window = Arc::new(
            WindowBuilder::new()
                .with_visible(false)
                .with_inner_size(winit::dpi::PhysicalSize::new(1280, 720))
                .build(&event_loop)
                .expect("benchmark window"),
        );
        let root =
            std::env::temp_dir().join(format!("neolove-bench-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("benchmark project");
        std::fs::write(
            root.join("neolove.toml"),
            format!("[project]\nkind = \"{kind}\"\n"),
        )
        .expect("project config");
        std::fs::write(root.join("main.luau"), source).expect("project script");
        let mut runtime = crate::window::Runtime::new(root.clone());
        runtime.lua().enable_jit(!interpret);
        runtime.start().expect("start benchmark project");
        runtime.set_platform_window_state(1280.0, 720.0);
        let (mut presenter, _surface) =
            VulkanPresenter::new(&event_loop, window).expect("Vulkan presenter");
        presenter.set_headless(true);
        let platform = runtime.platform_state();
        let render_state = runtime.render_state();
        let frame = |runtime: &mut crate::window::Runtime, presenter: &mut VulkanPresenter| {
            let start = Instant::now();
            runtime.update(1.0 / 60.0).expect("update");
            let updated = Instant::now();
            presenter
                .render(&platform, &render_state, 1280, 720, 1280, 720)
                .expect("render");
            let recorded = Instant::now();
            presenter.finish_presenting().expect("GPU frame");
            [updated - start, recorded - updated, recorded.elapsed()]
        };
        for _ in 0..3 {
            frame(&mut runtime, &mut presenter);
        }
        let mut samples = Vec::new();
        let started = Instant::now();
        while samples.len() < 5
            || (samples.len() < 120 && started.elapsed() < Duration::from_secs(3))
        {
            samples.push(frame(&mut runtime, &mut presenter));
        }
        let median = |stage: usize| {
            let mut times: Vec<Duration> = samples.iter().map(|sample| sample[stage]).collect();
            times.sort();
            times[times.len() / 2].as_secs_f64() * 1000.0
        };
        let (update, record, gpu) = (median(0), median(1), median(2));
        println!(
            "{name:>15}: update {update:7.2} ms, record {record:7.2} ms, gpu wait {gpu:6.2} ms, total {:7.2} ms ({:.0} fps, {} frames)",
            update + record + gpu,
            1000.0 / (update + record + gpu),
            samples.len(),
        );
        if let Some(directory) = &captures {
            std::fs::create_dir_all(directory).expect("capture directory");
            // As many frames as were timed depends on how fast they were.
            for _ in samples.len()..120 {
                frame(&mut runtime, &mut presenter);
            }
            presenter.set_frame_capture_enabled(true);
            frame(&mut runtime, &mut presenter);
            let places: String = runtime
                .lua()
                .load(PLACES)
                .eval()
                .expect("where the entities are");
            std::fs::write(directory.join(format!("{name}.txt")), places).expect("save places");
            let (width, height, pixels) = presenter.captured_pixels().expect("captured frame");
            image::RgbaImage::from_raw(width, height, pixels.to_vec())
                .expect("capture size")
                .save(directory.join(format!("{name}.png")))
                .expect("save capture");
        }
        drop(presenter);
        std::fs::remove_dir_all(root).expect("remove benchmark project");
    }
}

const EFFECT_SCENE: &str = r#"
local function add(x, y, z)
    local entity = ecs.newEntity("Thing", ecs.root, x, y)
    entity.position_z = z
    return entity
end
local function part(x, y, z, primitive, color, sx, sy, sz)
    local entity = add(x, y, z)
    entity.scale_x, entity.scale_y, entity.scale_z = sx or 1, sy or 1, sz or 1
    local mesh = entity:AddComponent(core.MeshRenderer3D)
    mesh.primitive = primitive
    mesh.color = color
end
local camera = add(0, 3, 9)
camera.rotation_x = -12
camera:AddComponent(core.Camera3D)
part(0, -0.1, -20, "cube", Color4(120, 160, 90), 80, 0.2, 80)
for i = 0, 6 do
    part(i * 2.4 - 7, 1, -i * 4, i % 2 == 0 and "cube" or "sphere",
        Color4(230 - i * 28, 80 + i * 20, 60 + i * 25), 2, 2, 2)
end
local sun = add(0, 10, 0)
sun.rotation_x, sun.rotation_y = -35, 30
local light = sun:AddComponent(core.Light3D)
light.kind, light.intensity = "directional", 2
local sky = add(0, 0, 0):AddComponent(core.Environment3D)
sky.top_color, sky.bottom_color = Color4(70, 120, 200), Color4(250, 235, 215)
sky.ambient_intensity = 0.4
"#;

/// Renders `source` off screen and hands over the means to change and
/// capture it.
pub(super) fn with_captures(
    source: &str,
    test: impl FnOnce(
        &mut crate::window::Runtime,
        &mut dyn FnMut(&mut crate::window::Runtime) -> image::RgbaImage,
    ),
) {
    let mut builder = EventLoopBuilder::new();
    winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
    let event_loop = builder.build();
    let window = Arc::new(
        WindowBuilder::new()
            .with_visible(false)
            .with_inner_size(winit::dpi::PhysicalSize::new(960, 540))
            .build(&event_loop)
            .expect("test window"),
    );
    let root = std::env::temp_dir().join(format!("neolove-effects-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("test project");
    std::fs::write(root.join("neolove.toml"), "[project]\nkind = \"3d\"\n").expect("config");
    std::fs::write(root.join("main.luau"), source).expect("script");
    let mut runtime = crate::window::Runtime::new(root.clone());
    runtime.start().expect("start project");
    runtime.set_platform_window_state(960.0, 540.0);
    let (mut presenter, _surface) =
        VulkanPresenter::new(&event_loop, window).expect("Vulkan presenter");
    presenter.set_headless(true);
    presenter.set_frame_capture_enabled(true);
    let mut capture = |runtime: &mut crate::window::Runtime| {
        runtime.update(0.0).expect("update");
        presenter
            .render(&runtime.platform_state(), &runtime.render_state(), 960, 540, 960, 540)
            .expect("render");
        presenter.finish_presenting().expect("GPU frame");
        let (width, height, pixels) = presenter.captured_pixels().expect("captured frame");
        image::RgbaImage::from_raw(width, height, pixels.to_vec()).expect("capture size")
    };
    runtime.update(1.5).expect("first update");
    test(&mut runtime, &mut capture);
    std::fs::remove_dir_all(root).expect("remove test project");
}

/// Every effect must look alike on the GPU and in the CPU stack that software
/// and web builds use. `NEOLOVE_BENCH_CAPTURES` saves what the GPU drew.
#[test]
#[ignore = "needs a Vulkan GPU and a display"]
fn effect_chain_matches_the_cpu_stack() {
    use crate::post_process::{Effect, EffectPass, PRESETS, PostProcessStack, preset};
    let captures = std::env::var_os("NEOLOVE_BENCH_CAPTURES").map(std::path::PathBuf::from);
    if let Some(directory) = &captures {
        std::fs::create_dir_all(directory).expect("capture directory");
    }
    with_captures(EFFECT_SCENE, |runtime, capture| {
        let state = runtime.render_state();
        let set = |effects: &[Effect]| {
            state.lock().expect("state").edit_post_process(|stack| {
                stack.effects = effects.iter().copied().map(EffectPass::new).collect();
            });
        };
        // The first capture still holds what an earlier update queued.
        capture(runtime);
        let plain = capture(runtime);
        let time = state.lock().expect("state").post_process().time();
        let mut cases: Vec<(String, Vec<Effect>)> = Effect::all()
            .into_iter()
            // Forced through the chain by an effect that changes nothing.
            .map(|effect| {
                let nothing = Effect::Fxaa(crate::post_process::FxaaConfig { strength: 0.0 });
                (effect.name().to_string(), vec![effect, nothing])
            })
            .collect();
        for (name, ..) in PRESETS {
            cases.push((format!("preset-{name}"), preset(name).expect("preset")));
        }
        let drawn: Vec<_> = cases
            .iter()
            .map(|(name, effects)| {
                set(effects);
                let drawn = capture(runtime);
                // A second frame blends with the first, which is the same.
                if name == "motion_blur" { capture(runtime) } else { drawn }
            })
            .collect();
        // The reference is slow in a debug build, so share it between threads.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let wrong = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..std::thread::available_parallelism().map_or(1, |count| count.get().min(8)) {
                scope.spawn(|| {
                    loop {
                        let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some((name, effects)) = cases.get(index) else { break };
                        let drawn = &drawn[index];
                        if let Some(directory) = &captures {
                            drawn.save(directory.join(format!("{name}.png"))).expect("save capture");
                        }
                        let mut expected = plain.clone();
                        let mut stack = PostProcessStack::with_effects(effects.iter().copied());
                        stack.advance(time);
                        stack.apply_in_place(960, 540, &mut expected).expect("CPU stack");
                        let difference = drawn
                            .iter()
                            .zip(expected.iter())
                            .map(|(a, b)| u64::from(a.abs_diff(*b)))
                            .sum::<u64>() as f64
                            / drawn.len() as f64;
                        println!("{name:>24}: mean difference {difference:.2}");
                        // The GPU blooms and tone-maps in linear light before the
                        // other effects, and the reference has no depth.
                        let comparable = !effects.iter().any(|effect| {
                            matches!(
                                effect,
                                Effect::Bloom(_) | Effect::ExposureTonemap(_) | Effect::DepthOfField(_)
                            )
                        });
                        if comparable && difference > 2.0 {
                            wrong.lock().expect("results").push(name.clone());
                        }
                    }
                });
            }
        });
        let wrong = wrong.into_inner().expect("results");
        if let Some(directory) = &captures {
            plain.save(directory.join("plain.png")).expect("save capture");
        }
        assert!(wrong.is_empty(), "GPU and CPU differ: {wrong:?}");
    });
}

const SKY_SCENE: &str = r#"
local function add(x, y, z)
    local entity = ecs.newEntity("Thing", ecs.root, x, y)
    entity.position_z = z
    return entity
end
local function part(x, y, z, primitive, color, sx, sy, sz, metallic, roughness)
    local entity = add(x, y, z)
    entity.scale_x, entity.scale_y, entity.scale_z = sx, sy, sz
    local mesh = entity:AddComponent(core.MeshRenderer3D)
    mesh.primitive, mesh.color = primitive, color
    mesh.metallic, mesh.roughness = metallic or 0, roughness or 0.9
end
local camera = add(0, 3.5, 12)
camera.rotation_x = 6
camera:AddComponent(core.Camera3D).fov = 70
part(0, -0.1, -40, "cube", Color4(116, 128, 96), 200, 0.2, 200)
for i = 0, 11 do
    local x, z = (i * 37 % 23) - 11, -(i * 53 % 41)
    part(x * 2, 1.5 + i % 4, z, "cube", Color4(170 + i * 5, 160, 150 - i * 4), 2, 3 + (i % 4) * 2, 2)
end
part(-2.4, 1.2, 4, "sphere", Color4(240, 240, 240), 2.4, 2.4, 2.4, 1, 0.12)
part(2.4, 1.2, 4, "sphere", Color4(210, 70, 50), 2.4, 2.4, 2.4, 0, 0.45)
skybox.setSky()
"#;

/// Saves the generated sky at several times of day, and height fog.
#[test]
#[ignore = "needs a Vulkan GPU and a display; set NEOLOVE_BENCH_CAPTURES"]
fn capture_skies() {
    let Some(directory) = std::env::var_os("NEOLOVE_BENCH_CAPTURES").map(std::path::PathBuf::from)
    else {
        return;
    };
    std::fs::create_dir_all(&directory).expect("capture directory");
    with_captures(SKY_SCENE, |runtime, capture| {
        let state = runtime.render_state();
        for (name, elevation, clouds, fog) in [
            ("sky-noon", 55.0, 0.35, false),
            ("sky-overcast", 40.0, 0.95, false),
            ("sky-sunset", 5.0, 0.35, false),
            ("sky-dusk", -5.0, 0.2, false),
            ("sky-night", -40.0, 0.1, false),
            ("sky-ground-fog", 25.0, 0.2, true),
        ] {
            {
                let mut state = state.lock().expect("state");
                let mut environment = state.environment_3d();
                let mut sky = environment.sky.expect("a sky");
                (sky.sun_elevation, sky.sun_azimuth, sky.clouds) = (elevation, 15.0, clouds);
                environment.sky = Some(sky);
                environment.fog.enabled = fog;
                environment.fog.color = Color::rgba(205, 214, 224, 255);
                environment.fog.mode = crate::environment3d::FogMode3D::Exponential;
                environment.fog.density = 0.12;
                environment.fog.height = 0.5;
                environment.fog.height_falloff = 0.6;
                state.set_environment_3d(None, environment);
            }
            capture(runtime);
            capture(runtime).save(directory.join(format!("{name}.png"))).expect("save capture");
        }
    });
}
