//! Full-frame benchmarks of how 2D frames are drawn: effects, a HUD over a lit
//! scene, many textures and changing texts. `benchmark.rs` explains the output.
//!
//! ```sh
//! cargo test --release --features vulkan --bin neolove benchmark_drawing_2d -- --ignored --nocapture
//! ```

/// Name and script. Each starts with `SCENE`, which `COUNT` things fill.
const SCENES: [(&str, &str); 15] = [
    ("empty", "scene(1)"),
    ("textures", "scene(2000, 64)"),
    ("changing_text", r#"
local labels = {}
for index = 0, 199 do
    local entity = ecs.newEntity("Label", ecs.root, index % 10 * 128, index // 10 * 36)
    labels[index + 1] = entity:AddComponent(core.TextLabel)
end
local frame = 0
ecs.addSystem({ update = function()
    frame += 1
    for index, label in labels do label.text = "Score " .. frame * 7 + index * 1000 end
end })
"#),
    ("changing_image", r#"
local image = assets.newImage(512, 512)
local entity = ecs.newEntity("Picture", ecs.root, 100, 100)
entity.size_x, entity.size_y = 512, 512
entity:AddComponent(core.Sprite2D).image = image
local frame = 0
ecs.addSystem({ update = function()
    frame += 1
    image:fill(Color4(frame % 200, 90, 160))
    image:setPixel(frame % 512, 5, Color4(255, 255, 255))
    image:upload()
end })
"#),
    ("circles", r#"
for index = 0, 1999 do
    local entity = ecs.newEntity("Circle", ecs.root, index % 50 * 25, index // 50 * 18)
    entity.size_x, entity.size_y = 24, 24
    local shape = entity:AddComponent(core.Shape2D)
    shape.shape = "circle"
    shape.color = Color4(90 + index * 37 % 160, 120, 200, 200)
end
"#),
    ("overdraw", r#"
for index = 0, 39 do
    local entity = ecs.newEntity("Layer", ecs.root, index, index)
    entity.size_x, entity.size_y = 1280, 720
    entity:AddComponent(core.Rect2D).color = Color4(90 + index * 4, 120, 200, 20)
end
"#),
    ("vignette", "scene(1000) postprocess.add('vignette', { strength = 0.6 })"),
    ("bloom", "scene(1000) postprocess.add('bloom', {})"),
    ("soft_bloom", "scene(1000) postprocess.add('bloom', { soft = true, radius = 24, threshold = 0.4 })"),
    ("tonemap", "scene(1000) postprocess.add('exposure_tonemap', { exposure = 0.5, operator = 'aces' })"),
    ("retro", "scene(1000) postprocess.add('pixelate', { block_size = 3 }) postprocess.add('crt', {})"),
    ("motion_blur", "scene(1000) postprocess.add('motion_blur', { strength = 0.5 })"),
    ("bloom_hud", "scene(1000) postprocess.add('bloom', {}) hud()"),
    ("lights_hud", "scene(1000) lights() hud()"),
    ("lights_bloom", "scene(1000) lights() postprocess.add('bloom', {})"),
];

const SCENE: &str = r#"
app.bg = Color4(30, 34, 44, 255)
local function scene(COUNT, IMAGES)
    local images = {}
    for index = 1, IMAGES or 1 do
        local image = assets.newImage(16, 16)
        for y = 0, 15 do for x = 0, 15 do
            local lit = (x // 4 + y // 4) % 2 == 0
            image:setPixel(x, y, if lit then Color4(250, 240, 90 + index % 160) else Color4(60, 90, 200, 160))
        end end
        images[index] = image
    end
    local side = math.ceil(math.sqrt(COUNT))
    for index = 0, COUNT - 1 do
        local entity = ecs.newEntity("Part", ecs.root, index % side * 1280 / side, index // side * 720 / side)
        entity.size_x, entity.size_y = 24, 24
        if index % 2 == 0 then
            entity:AddComponent(core.Sprite2D).image = images[index // 2 % #images + 1]
        else
            entity.rotation = index * 0.1
            entity:AddComponent(core.Rect2D).color = Color4(90 + index * 37 % 160, 120, 200, 255 - index % 5 * 40)
        end
    end
end
local function hud()
    local screen = ecs.newEntity("HUD", ecs.root, 0, 0)
    screen:AddComponent(core.ScreenSpace)
    for index = 0, 19 do
        local panel = ecs.newEntity("Panel", screen, 20 + index % 5 * 240, 20 + index // 5 * 60)
        panel.size_x, panel.size_y = 200, 40
        panel:AddComponent(core.Rect2D).color = Color4(20, 24, 40, 150)
        local label = ecs.newEntity("Label", panel, 8, 8)
        label:AddComponent(core.TextLabel).text = "Item " .. index
    end
end
local function lights()
    lighting.setEnabled(true)
    lighting.setAmbient(Color4(90, 100, 140), 0.35)
    for index = 0, 7 do
        local light = ecs.newEntity("Light", ecs.root, index % 4 * 320 + 100, index // 4 * 360 + 160)
        light:AddComponent(core.Light2D).radius = 260
    end
end
"#;

#[test]
#[ignore = "full-frame 2D drawing benchmark; needs a Vulkan GPU and a display"]
fn benchmark_drawing_2d() {
    super::benchmark::run_scenes(SCENES.map(|(name, script)| (name, "2d", format!("{SCENE}\n{script}"))));
}

/// 2D scenes are drawn in display colours and then run every effect on the
/// GPU, which must look like the CPU stack of software and web builds.
#[test]
#[ignore = "needs a Vulkan GPU and a display"]
fn effects_of_2d_scenes_match_the_cpu_stack() {
    use crate::post_process::{BloomConfig, Effect, EffectPass, FxaaConfig, PostProcessStack};
    super::benchmark::with_captures(&format!("{SCENE}\nscene(300)"), |runtime, capture| {
        let state = runtime.render_state();
        let mut draw = |effects: &[Effect]| {
            state.lock().expect("state").edit_post_process(|stack| {
                stack.effects = effects.iter().copied().map(EffectPass::new).collect();
            });
            capture(runtime);
            // Motion blur blends with the first frame, which is the same.
            capture(runtime)
        };
        let plain = draw(&[Effect::Fxaa(FxaaConfig { strength: 0.0 })]);
        let soft = Effect::Bloom(BloomConfig { soft: true, threshold: 0.3, intensity: 1.2, radius: 21 });
        for effect in Effect::all().into_iter().chain([soft]) {
            // Every order counts, so something has to follow the effect.
            let effects = [effect, Effect::Invert(Default::default())];
            let drawn = draw(&effects);
            let mut expected = plain.clone();
            let mut stack = PostProcessStack::with_effects(effects);
            stack.advance(state.lock().expect("state").post_process().time());
            stack.apply_in_place(960, 540, &mut expected).expect("CPU stack");
            let difference = drawn.iter().zip(expected.iter()).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>()
                as f64 / drawn.len() as f64;
            println!("{:>24}: mean difference {difference:.3}", effect.name());
            assert!(difference < 2.0, "{} differs by {difference}", effect.name());
        }
    });
}
