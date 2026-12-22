//! Full-frame benchmarks: script update, CPU recording and GPU time.
//!
//! ```sh
//! cargo test --release --bin neolove benchmark_3d_frames -- --ignored --nocapture
//! cargo test --release --bin neolove benchmark_2d_frames -- --ignored --nocapture
//! cargo test --release --bin neolove benchmark_system_frames -- --ignored --nocapture
//! ```
//!
//! `NEOLOVE_BENCH_CAPTURES=/some/dir` also saves the last frame of every scene
//! as a PNG, to compare images before and after a renderer change.

use super::VulkanPresenter;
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
const SYSTEM_SCENES: [(&str, &str, &str); 7] = [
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
];

#[test]
#[ignore = "full-frame benchmark of single systems; needs a Vulkan GPU and a display"]
fn benchmark_system_frames() {
    run_scenes(SYSTEM_SCENES.map(|(name, kind, source)| (name, kind, source.to_string())));
}

/// Time the frames of each scene: its name, project kind and main script.
fn run_scenes(scenes: impl IntoIterator<Item = (&'static str, &'static str, String)>) {
    let mut builder = EventLoopBuilder::new();
    winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
    winit::platform::wayland::EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
    let event_loop = builder.build();
    let captures = std::env::var_os("NEOLOVE_BENCH_CAPTURES").map(std::path::PathBuf::from);
    for (name, kind, source) in scenes {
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
            presenter.set_frame_capture_enabled(true);
            frame(&mut runtime, &mut presenter);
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
