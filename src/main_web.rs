mod project_language;
mod assets;
mod android_module;
mod animation;
mod audio_system;
mod commands;
mod discord;
mod core;
mod pathfinding;
mod environment3d;
mod fs_module;
mod entity_placement;
mod physics2d_fields;
mod generation_cache;
pub mod hierarchy;
mod http;
mod websocket;
mod lighting;
mod lua_error;
mod rng;
mod raw_table;
mod mobile_emulation;
mod mobile_module;
mod media;
mod mesh;
mod native_module;
mod native_runtime;
mod particles2d;
mod particles3d;
mod physics3d;
#[cfg(not(neolove_2d))]
mod physics3d_fields;
mod platform;
mod post_process;
mod prefabs;
mod render3d;
mod renderer;
#[allow(dead_code)]
#[path = "editor/scene.rs"]
mod scene;
mod script_handles;
mod script_values;
mod servers;
mod shader;
mod tweening;
mod user_input;
mod widget_interaction;
pub mod window;

use std::env;
use std::ffi::{c_char, c_void, CString};
use std::path::PathBuf;
use std::sync::Once;

use crate::platform::{lock_platform_state, SharedPlatformState};
use crate::renderer::{
    DrawCommand, FontHandle, SoftwareRenderer, TextAlignX, TextAlignY, TextRenderRequest,
    TextScaleMode, TextWrapMode,
};

unsafe extern "C" {
    fn emscripten_set_main_loop_arg(
        func: extern "C" fn(*mut c_void),
        arg: *mut c_void,
        fps: i32,
        simulate_infinite_loop: i32,
    );
    fn emscripten_cancel_main_loop();

    fn neolove_web_bootstrap();
    fn neolove_web_now_seconds() -> f64;
    fn neolove_web_canvas_width() -> i32;
    fn neolove_web_canvas_height() -> i32;
    fn neolove_web_mouse_x() -> f64;
    fn neolove_web_mouse_y() -> f64;
    fn neolove_web_wheel_x() -> f64;
    fn neolove_web_wheel_y() -> f64;
    fn neolove_web_read_buttons(key_names: *const c_char, states: *mut u8);
    fn neolove_web_take_last_key(buffer: *mut c_char, capacity: i32) -> i32;
    fn neolove_web_take_char(buffer: *mut c_char, capacity: i32) -> i32;
    fn neolove_web_begin_frame();
    fn neolove_web_clear_canvas(r: i32, g: i32, b: i32, a: i32);
    fn neolove_web_capture_rgba(pixels: *mut u8, width: i32, height: i32) -> i32;
    fn neolove_web_present_rgba(pixels: *const u8, width: i32, height: i32);
    fn neolove_web_composite_rgba(pixels: *const u8, width: i32, height: i32, x: i32, y: i32);
    fn neolove_web_draw_shapes(shapes: *const WebShape, count: usize);
    fn neolove_web_draw_image(
        image_id: usize,
        revision: f64,
        pixels: *const u8,
        image_width: i32,
        image_height: i32,
        source_x: f32,
        source_y: f32,
        source_w: f32,
        source_h: f32,
        dest_x: f32,
        dest_y: f32,
        dest_w: f32,
        dest_h: f32,
        rotation: f32,
        pivot_x: f32,
        pivot_y: f32,
        tint: u32,
        linear_filter: i32,
    );
    fn neolove_web_draw_shader(
        program_id: u32,
        fragment_source: *const c_char,
        bindings_json: *const c_char,
        uniforms: *const f32,
        vertices: *const f32,
        vertex_count: i32,
        textures: *const WebShaderTexture,
        antialiasing_mode: i32,
        depth_test: i32,
        half_resolution: i32,
    ) -> i32;
    fn neolove_web_queue_shader(
        program_id: u32,
        fragment_source: *const c_char,
        antialiasing_mode: i32,
        depth_test: i32,
        half_resolution: i32,
    );
    fn neolove_web_can_draw_opaque_meshes(antialiasing_mode: i32) -> i32;
    fn neolove_web_flush_shaders();
    fn neolove_web_set_clip(clipped: i32, x: f32, y: f32, w: f32, h: f32);
    fn neolove_web_draw_text(
        text: *const c_char,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rotation: f32,
        pivot_x: f32,
        pivot_y: f32,
        r: i32,
        g: i32,
        b: i32,
        a: i32,
        scale: f32,
        min_scale: f32,
        align_x: i32,
        align_y: i32,
        text_scale: i32,
        wrap: i32,
        padding_x: f32,
        padding_y: f32,
        line_spacing: f32,
        letter_spacing: f32,
        font_kind: i32,
        font_path: *const c_char,
    );
    fn neolove_web_report_status(message: *const c_char);
    fn neolove_web_report_error(message: *const c_char);
    fn neolove_web_debug_log(message: *const c_char);
    fn neolove_web_mark_ready();
}

macro_rules! web_keys {
    ($($name:literal),+ $(,)?) => {
        const WEB_KEYS: &[&str] = &[$($name),+];
        const WEB_KEY_NAMES: &str = concat!($($name, " ",)+ "\0");
    };
}

web_keys![
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m",
    "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z",
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "space", "escape", "enter", "tab", "backspace", "left", "right", "up", "down",
    "leftshift", "rightshift", "leftcontrol", "rightcontrol", "leftalt", "rightalt",
    "leftsuper", "rightsuper", "f1", "f2", "f3", "f4", "f5", "f6", "f7",
    "f8", "f9", "f10", "f11", "f12",
];

const WEB_MOUSE_BUTTONS: &[&str] = &["left", "middle", "right", "other"];
const WEB_BUTTON_COUNT: usize = WEB_KEYS.len() + WEB_MOUSE_BUTTONS.len();

// Rust-side `format!` logging is useful during early startup, but leaving it on for
// hundreds of frames in the wasm build is expensive and can destabilize the debug path.
const WEB_DEBUG_TICK_LIMIT: u32 = 0;
const WEB_DEBUG_PIXEL_SAMPLE_LIMIT: u32 = 0;

struct WebApp {
    runtime: window::Runtime,
    platform_state: SharedPlatformState,
    render_state: crate::renderer::SharedRenderState,
    renderer: SoftwareRenderer,
    chunk_renderer: SoftwareRenderer,
    shapes: Vec<WebShape>,
    shader_vertices: Vec<f32>,
    last_frame_time: f64,
    frame_deadline: Option<f64>,
    target_interval: f64,
    ready_sent: bool,
    debug_frames_logged: u32,
    debug_stage_logs: u32,
}

impl WebApp {
    fn new() -> Result<Self, String> {
        unsafe { neolove_web_bootstrap() };

        let width = unsafe { neolove_web_canvas_width() }.max(1) as u32;
        let height = unsafe { neolove_web_canvas_height() }.max(1) as u32;
        let project_root = PathBuf::from("/project");
        env::set_current_dir(&project_root).map_err(|error| {
            format!(
                "failed to set current directory to {}: {error}",
                project_root.display()
            )
        })?;

        let mut runtime = window::Runtime::new(project_root.clone());
        runtime.set_platform_window_state(width as f32, height as f32);

        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime.start()))
            .map_err(|payload| {
                format!(
                    "runtime panicked during startup: {}",
                    lua_error::describe_panic(payload.as_ref())
                )
            })?
            .map_err(|error| {
                format!(
                    "failed to start runtime:\n{}",
                    lua_error::describe_lua_error(&error)
                )
            })?;

        let platform_state = runtime.platform_state();
        let render_state = runtime.render_state();

        Ok(Self {
            runtime,
            platform_state,
            render_state,
            renderer: SoftwareRenderer::new(1, 1),
            chunk_renderer: SoftwareRenderer::new(1, 1),
            shapes: Vec::new(),
            shader_vertices: Vec::new(),
            last_frame_time: unsafe { neolove_web_now_seconds() },
            frame_deadline: None,
            target_interval: 0.0,
            ready_sent: false,
            debug_frames_logged: 0,
            debug_stage_logs: 0,
        })
    }

    fn tick(&mut self) -> Result<(), String> {
        let tick_index = self.debug_stage_logs + 1;
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: begin"));
        }
        let now = unsafe { neolove_web_now_seconds() };
        let target_interval = self
            .runtime
            .max_fps()
            .filter(|fps| fps.is_finite() && *fps > 0.0)
            .map(|fps| 1.0 / fps as f64)
            .unwrap_or(0.0);
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!(
                "tick stage {tick_index}: after max_fps target_interval={target_interval:.6} ready_sent={}",
                self.ready_sent
            ));
        }

        if target_interval != self.target_interval {
            self.target_interval = target_interval;
            self.frame_deadline = None;
        }
        if target_interval > 0.0 {
            let deadline = self.frame_deadline.unwrap_or(now);
            // Allow for timer jitter and preserve the cadence across refreshes.
            // Drop missed slots after a stall instead of rendering catch-up frames.
            let frame_time = now + (target_interval * 0.05).min(0.001);
            if frame_time < deadline {
                return Ok(());
            }
            let slots = ((frame_time - deadline) / target_interval).floor() + 1.0;
            self.frame_deadline = Some(deadline + slots * target_interval);
        }
        let mut dt = now - self.last_frame_time;
        self.last_frame_time = now;
        if !dt.is_finite() || dt <= 0.0 {
            dt = 1.0 / 60.0;
        }

        let width = unsafe { neolove_web_canvas_width() }.max(1) as u32;
        let height = unsafe { neolove_web_canvas_height() }.max(1) as u32;
        self.runtime
            .set_platform_window_state(width as f32, height as f32);
        self.runtime.set_platform_mouse_state(
            unsafe { neolove_web_mouse_x() } as f32,
            unsafe { neolove_web_mouse_y() } as f32,
        );

        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!(
                "tick stage {tick_index}: before sync_input {width}x{height}"
            ));
        }
        self.sync_input()?;
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: after sync_input"));
        }

        let clamped_dt = dt.clamp(0.0, 0.25) as f32;

        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!(
                "tick stage {tick_index}: before runtime.update dt={clamped_dt:.6}"
            ));
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.runtime.update(clamped_dt)))
            .map_err(|payload| {
                format!(
                    "runtime panicked during frame update: {}",
                    lua_error::describe_panic(payload.as_ref())
                )
            })?
            .map_err(|error| format!("runtime update failed: {error}"))?;
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: after runtime.update returned"));
        }

        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: before renderer.render"));
            let clear = lock_platform_state(&self.platform_state).clear_color();
            debug_log(&format!(
                "tick stage {tick_index}: pre-render exit_requested={} clear=[{},{},{},{}]",
                self.runtime.exit_requested(),
                clear.r,
                clear.g,
                clear.b,
                clear.a
            ));
        }
        let commands = crate::renderer::drain_commands_and_remember(&self.render_state)
            .map_err(|error| format!("failed to drain render commands: {error}"))?;
        let (
            lighting,
            lights,
            occluders,
            lights_3d,
            reflection_probes_3d,
            environment_3d,
            camera_3d,
            postprocess_active,
            hud_start,
        ) = {
            let mut state = self
                .render_state
                .lock()
                .map_err(|_| "render state lock poisoned".to_string())?;
            let (lighting, lights, occluders) = state.take_lighting();
            let lights_3d = state.take_lights_3d();
            let reflection_probes_3d = state.take_reflection_probes_3d();
            let environment_3d = state.environment_3d();
            let camera_3d = state.camera_3d();
            let postprocess = state.post_process();
            let postprocess_active = postprocess.enabled
                && postprocess.effects.iter().any(|effect| effect.enabled);
            (
                lighting,
                lights,
                occluders,
                lights_3d,
                reflection_probes_3d,
                environment_3d,
                camera_3d,
                postprocess_active,
                state.hud_start(),
            )
        };
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            let (rects, triangles, circles, images) = summarize_pixel_commands(commands.as_ref());
            let text = commands.iter().filter(|command| matches!(command, DrawCommand::Text(_))).count();
            debug_log(&format!(
                "tick stage {tick_index}: drained commands text={text} rect={rects} triangle={triangles} circle={circles} image={images}"
            ));
        }
        let full_frame_pass = lighting.enabled || postprocess_active;
        let (scene, hud) = crate::renderer::split_hud_commands(
            commands.as_ref(), if full_frame_pass { hud_start } else { None });
        render_web_commands_in_order(
            &mut self.renderer,
            &mut self.chunk_renderer,
            &mut self.shapes,
            &mut self.shader_vertices,
            (width, height),
            &self.platform_state,
            scene,
            &lights_3d,
            &reflection_probes_3d,
            &environment_3d,
            camera_3d,
            true,
        )
        .map_err(|error| format!("web renderer failed: {error}"))?;

        // Browser-native images, custom WebGL shaders, software chunks, and
        // text all meet on the visible canvas. Only read that canvas back when
        // a full-frame pass is actually enabled; ordinary frames retain the
        // direct GPU/Canvas path with no synchronization cost.
        if full_frame_pass {
            self.renderer.resize(width, height);
            let captured = unsafe {
                neolove_web_capture_rgba(
                    self.renderer.pixels_mut().as_mut_ptr(),
                    width as i32,
                    height as i32,
                )
            };
            if captured != 0 {
                self.renderer
                    .apply_lighting_pass(&lighting, &lights, &occluders);
                if postprocess_active {
                    self.renderer
                        .apply_post_process_pass(&self.render_state)
                        .map_err(|error| format!("web post-process failed: {error}"))?;
                }
                unsafe {
                    neolove_web_present_rgba(
                        self.renderer.pixels().as_ptr(),
                        width as i32,
                        height as i32,
                    );
                }
            } else {
                debug_log(
                    "full-frame canvas capture failed; keeping the directly rendered web frame",
                );
            }
        }
        if !hud.is_empty() {
            render_web_commands_in_order(
                &mut self.renderer, &mut self.chunk_renderer, &mut self.shapes,
                &mut self.shader_vertices, (width, height), &self.platform_state,
                hud, &[], &[], &Default::default(), Default::default(), false,
            ).map_err(|error| format!("web HUD renderer failed: {error}"))?;
        }
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            let clear = lock_platform_state(&self.platform_state).clear_color();
            debug_log(&format!(
                "tick stage {tick_index}: post-render exit_requested={} clear=[{},{},{},{}]",
                self.runtime.exit_requested(),
                clear.r,
                clear.g,
                clear.b,
                clear.a
            ));
        }

        if self.debug_frames_logged < WEB_DEBUG_PIXEL_SAMPLE_LIMIT {
            let pixels = self.renderer.pixels();
            let clear = lock_platform_state(&self.platform_state).clear_color();
            let non_clear = pixels
                .chunks_exact(4)
                .filter(|rgba| {
                    rgba[0] != clear.r
                        || rgba[1] != clear.g
                        || rgba[2] != clear.b
                        || rgba[3] != clear.a
                })
                .count();
            let center = ((height as usize / 2) * width as usize + (width as usize / 2)) * 4;
            let center_rgba = pixels
                .get(center..center.saturating_add(4))
                .unwrap_or(&[0, 0, 0, 0]);
            debug_log(&format!(
                "rust frame {}: {}x{} non_clear={} clear=[{},{},{},{}] center=[{},{},{},{}]",
                self.debug_frames_logged + 1,
                width,
                height,
                non_clear,
                clear.r,
                clear.g,
                clear.b,
                clear.a,
                center_rgba[0],
                center_rgba[1],
                center_rgba[2],
                center_rgba[3]
            ));
            self.debug_frames_logged += 1;
        }

        if !self.ready_sent && width > 1 && height > 1 {
            unsafe { neolove_web_mark_ready() };
            self.ready_sent = true;
        }

        self.finish_frame(tick_index);

        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: end"));
        }
        self.debug_stage_logs += 1;
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: returning ok"));
        }

        Ok(())
    }

    fn finish_frame(&mut self, tick_index: u32) {
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: before begin_frame"));
        }
        {
            let mut platform = lock_platform_state(&self.platform_state);
            platform.begin_frame();
        }
        unsafe { neolove_web_begin_frame() };
        if tick_index <= WEB_DEBUG_TICK_LIMIT {
            debug_log(&format!("tick stage {tick_index}: after begin_frame"));
        }
    }

    fn should_exit(&self) -> bool {
        self.runtime.exit_requested()
    }

    fn sync_input(&self) -> Result<(), String> {
        let wheel_x = unsafe { neolove_web_wheel_x() } as f32;
        let wheel_y = unsafe { neolove_web_wheel_y() } as f32;
        let last_key = take_bridge_string(neolove_web_take_last_key)?;
        let char_pressed = take_bridge_string(neolove_web_take_char)?;

        let mut buttons = [0u8; WEB_BUTTON_COUNT];
        unsafe { neolove_web_read_buttons(WEB_KEY_NAMES.as_ptr().cast(), buttons.as_mut_ptr()) };

        let mut platform = lock_platform_state(&self.platform_state);
        let input = platform.input_mut();
        let (keys, mouse) = buttons.split_at(WEB_KEYS.len());
        sync_web_buttons(
            WEB_KEYS,
            keys,
            &mut input.keys_down,
            &mut input.keys_pressed,
            &mut input.keys_released,
        );
        sync_web_buttons(
            WEB_MOUSE_BUTTONS,
            mouse,
            &mut input.mouse_down,
            &mut input.mouse_pressed,
            &mut input.mouse_released,
        );

        input.wheel_x += wheel_x;
        input.wheel_y += wheel_y;
        if let Some(last_key) = last_key {
            input.last_key_pressed = Some(last_key);
        }
        if let Some(ch) = char_pressed {
            input.char_pressed = Some(ch);
        }

        Ok(())
    }
}

fn sync_web_buttons(
    names: &[&str],
    states: &[u8],
    down: &mut std::collections::BTreeSet<String>,
    pressed: &mut std::collections::BTreeSet<String>,
    released: &mut std::collections::BTreeSet<String>,
) {
    pressed.clear();
    released.clear();
    for (&name, &state) in names.iter().zip(states) {
        if state & 1 != 0 {
            if !down.contains(name) {
                down.insert(name.to_owned());
            }
        } else if !down.is_empty() {
            down.remove(name);
        }
        if state & 2 != 0 {
            pressed.insert(name.to_owned());
        }
        if state & 4 != 0 {
            released.insert(name.to_owned());
        }
    }
}

fn render_web_commands_in_order(
    frame_renderer: &mut SoftwareRenderer,
    renderer: &mut SoftwareRenderer,
    shapes: &mut Vec<WebShape>,
    shader_vertices: &mut Vec<f32>,
    viewport: (u32, u32),
    platform: &SharedPlatformState,
    commands: &[DrawCommand],
    lights_3d: &[crate::render3d::Light3D],
    reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
    environment: &crate::environment3d::Environment3D,
    camera: crate::render3d::Camera3D,
    clear_background: bool,
) -> Result<(), String> {
    let (clear, antialiasing) = {
        let state = lock_platform_state(platform);
        (state.clear_color(), state.antialiasing())
    };
    renderer.set_antialiasing(antialiasing);
    if clear_background && environment.enabled {
        frame_renderer.resize(viewport.0, viewport.1);
        frame_renderer.draw_environment_background(environment, camera, clear);
        unsafe {
            neolove_web_present_rgba(
                frame_renderer.pixels().as_ptr(),
                viewport.0 as i32,
                viewport.1 as i32,
            );
        }
    } else if clear_background {
        unsafe {
            neolove_web_clear_canvas(
                clear.r as i32,
                clear.g as i32,
                clear.b as i32,
                clear.a as i32,
            );
        }
    }

    let ambient_occlusion = (environment.enabled && environment.ambient_occlusion.enabled)
        .then(|| environment.ambient_occlusion.sanitized());
    let ambient_occluders = ambient_occlusion
        .map(|_| crate::render3d::gather_ambient_occluders_3d(commands.iter()))
        .unwrap_or_default();
    // Leave mixed 3D software batches intact to keep their shared depth buffer.
    let native_shapes = !matches!(antialiasing, crate::platform::Antialiasing::Off)
        && !commands.iter().any(|command| matches!(command, DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)));
    let mut pending = Vec::new();
    let mut shader_pending = false;
    let mut queued_shader_links = false;
    set_web_clip(None);
    for (source_index, command) in commands.iter().enumerate() {
        if let DrawCommand::Clip(clip) = command {
            // Whatever is still queued belongs to the previous clip.
            flush_web_shapes(shapes);
            flush_web_shaders(&mut shader_pending);
            flush_software_chunk(
                renderer, viewport, &pending, lights_3d, reflection_probes_3d, environment, camera,
            )?;
            pending.clear();
            set_web_clip(*clip);
            continue;
        }
        if !crate::renderer::command_intersects_viewport(command, viewport.0, viewport.1) {
            continue;
        }
        if native_shapes && let Some(shape) = web_native_shape(command) {
            if shapes.is_empty() {
                flush_web_shaders(&mut shader_pending);
                flush_software_chunk(
                    renderer, viewport, &pending, lights_3d, reflection_probes_3d, environment, camera,
                )?;
                pending.clear();
            }
            shapes.push(shape);
            continue;
        }
        flush_web_shapes(shapes);
        if matches!(command, DrawCommand::Text(_)) || is_web_native_image(command) {
            flush_web_shaders(&mut shader_pending);
            flush_software_chunk(
                renderer, viewport, &pending, lights_3d, reflection_probes_3d, environment, camera,
            )?;
            pending.clear();
            match command {
                DrawCommand::Text(request) => draw_web_text(request),
                _ => draw_web_image(command)?,
            }
        } else if renderer::command_uses_custom_shader(command) {
            if !queued_shader_links {
                queue_web_shader_links(&commands[source_index..], viewport, antialiasing);
                queued_shader_links = true;
            }
            flush_software_chunk(
                renderer,
                viewport,
                &pending,
                lights_3d,
                reflection_probes_3d,
                environment,
                camera,
            )?;
            pending.clear();
            if let Some(shaded) = renderer::Shaded2D::from_command(command)? {
                let half_resolution = shaded.shader.web_half_resolution;
                if half_resolution {
                    flush_web_shaders(&mut shader_pending);
                }
                shaded.write_vertices(shader_vertices);
                if present_web_shader(shaded.shader, shader_vertices, shaded.texture, antialiasing, false)? {
                    shader_pending = true;
                    if half_resolution {
                        flush_web_shaders(&mut shader_pending);
                    }
                } else {
                    flush_web_shaders(&mut shader_pending);
                    draw_web_software_shader(renderer, command, viewport)?;
                }
            } else {
                flush_web_shaders(&mut shader_pending);
                draw_web_mesh_shader_command(
                    command,
                    lights_3d,
                    environment,
                    ambient_occlusion,
                    &ambient_occluders,
                    source_index,
                    viewport,
                    antialiasing,
                )?;
            }
        } else {
            flush_web_shaders(&mut shader_pending);
            pending.push(command);
        }
    }
    flush_web_shapes(shapes);
    flush_web_shaders(&mut shader_pending);
    flush_software_chunk(
        renderer,
        viewport,
        &pending,
        lights_3d,
        reflection_probes_3d,
        environment,
        camera,
    )
}

fn queue_web_shader_links(
    commands: &[DrawCommand],
    viewport: (u32, u32),
    antialiasing: crate::platform::Antialiasing,
) {
    // Give the driver the visible shaders together before waiting for the
    // first link. Cap speculative work when a scene has many distinct shaders.
    const MAX_QUEUED_LINKS: usize = 64;
    let mut queued = 0;
    let aa = web_antialiasing_code(antialiasing);
    for command in commands {
        let (shader, depth_test) = match command {
            DrawCommand::Rect { shader, .. }
            | DrawCommand::Triangle { shader, .. }
            | DrawCommand::Circle { shader, .. }
            | DrawCommand::Image { shader, .. } => (shader, false),
            DrawCommand::Mesh3D(command) => (&command.shader, true),
            _ => continue,
        };
        let Some(shader) = shader else { continue };
        let half_resolution = !depth_test && shader.web_half_resolution;
        if let Some(program) = shader.queue_web_program(aa, depth_test, || {
            renderer::command_intersects_viewport(command, viewport.0, viewport.1)
        }) {
            unsafe {
                neolove_web_queue_shader(
                    program.id,
                    program.source.as_ptr(),
                    aa,
                    i32::from(depth_test),
                    i32::from(half_resolution),
                );
            }
            queued += 1;
            if queued == MAX_QUEUED_LINKS {
                break;
            }
        }
    }
}

fn set_web_clip(clip: Option<renderer::Rect>) {
    let rect = clip.unwrap_or_default();
    unsafe {
        neolove_web_set_clip(clip.is_some() as i32, rect.x, rect.y, rect.w, rect.h);
    }
}

fn flush_web_shaders(pending: &mut bool) {
    if std::mem::take(pending) {
        unsafe { neolove_web_flush_shaders(); }
    }
}

// The Canvas bridge reads each record as ten consecutive 32-bit words.
#[repr(C)]
struct WebShape {
    kind: u32,
    color: u32,
    geometry: [f32; 8],
}

fn flush_web_shapes(shapes: &mut Vec<WebShape>) {
    if !shapes.is_empty() {
        unsafe { neolove_web_draw_shapes(shapes.as_ptr(), shapes.len()) };
        shapes.clear();
    }
}

fn web_native_shape(command: &DrawCommand) -> Option<WebShape> {
    let (kind, geometry, color) = match command {
        DrawCommand::Rect { x, y, w, h, rotation, offset, color, shader: None } =>
            (0, [*x, *y, *w, *h, 0.0, *rotation, x + w * offset.x, y + h * offset.y], color),
        DrawCommand::RoundedRect { bounds, pivot, rotation, color, radius } =>
            (0, [bounds.x, bounds.y, bounds.w, bounds.h, *radius, *rotation, pivot.x, pivot.y], color),
        DrawCommand::Triangle { a, b, c, color, shader: None } =>
            (1, [a.x, a.y, b.x, b.y, c.x, c.y, 0.0, 0.0], color),
        DrawCommand::Circle { center, radius, color, shader: None } =>
            (2, [center.x, center.y, *radius, 0.0, 0.0, 0.0, 0.0, 0.0], color),
        _ => return None,
    };
    Some(WebShape {
        kind,
        color: u32::from_le_bytes([color.r, color.g, color.b, color.a]),
        geometry,
    })
}

fn is_web_native_image(command: &DrawCommand) -> bool {
    matches!(
        command,
        DrawCommand::Image { shader: None, .. }
    )
}

fn draw_web_image(command: &DrawCommand) -> Result<(), String> {
    let DrawCommand::Image {
        image,
        dest,
        source,
        rotation,
        pivot,
        tint,
        filter,
        shader: None,
    } = command
    else {
        return Err("internal web renderer error: expected an unshaded image command".to_string());
    };

    let (image_id, revision, pixels) = image
        .snapshot()
        .map_err(|error| error.to_string())?
        .into_parts();
    let source = source.unwrap_or(crate::renderer::Rect {
        x: 0.0,
        y: 0.0,
        w: pixels.width() as f32,
        h: pixels.height() as f32,
    });
    unsafe {
        neolove_web_draw_image(
            image_id,
            revision as f64,
            pixels.as_raw().as_ptr(),
            pixels.width() as i32,
            pixels.height() as i32,
            source.x,
            source.y,
            source.w,
            source.h,
            dest.x,
            dest.y,
            dest.w,
            dest.h,
            *rotation,
            pivot.x,
            pivot.y,
            u32::from_le_bytes([tint.r, tint.g, tint.b, tint.a]),
            match filter {
                crate::renderer::TextureFilter::Nearest => 0,
                crate::renderer::TextureFilter::Linear => 1,
                crate::renderer::TextureFilter::Smooth => 2,
            },
        );
    }
    Ok(())
}

fn flush_software_chunk(
    renderer: &mut SoftwareRenderer,
    viewport: (u32, u32),
    commands: &[&DrawCommand],
    lights_3d: &[crate::render3d::Light3D],
    reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
    environment: &crate::environment3d::Environment3D,
    camera: crate::render3d::Camera3D,
) -> Result<(), String> {
    if commands.is_empty() {
        return Ok(());
    }
    if !environment.enabled
        && reflection_probes_3d.is_empty()
        && lights_3d.is_empty()
        && try_draw_opaque_web_meshes(commands, lights_3d, renderer.antialiasing())?
    {
        return Ok(());
    }
    let bounds = if commands.iter().any(|command| {
        matches!(
            command,
            DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
        )
    }) {
        crate::renderer::DirtyBounds {
            x: 0,
            y: 0,
            w: viewport.0,
            h: viewport.1,
        }
    } else {
        let Some(bounds) =
            crate::renderer::commands_dirty_bounds(commands.iter().copied(), viewport)
        else {
            return Ok(());
        };
        bounds
    };
    renderer.resize(bounds.w, bounds.h);
    renderer.clear_transparent();
    if bounds.x == 0 && bounds.y == 0 {
        renderer.draw_command_iter_with_lights(
            commands.iter().copied(),
            lights_3d,
            reflection_probes_3d,
            Some(environment),
            camera,
        )?;
    } else {
        let translated: Vec<_> = commands
            .iter()
            .map(|&command| {
                crate::renderer::translate_command(
                    command.clone(),
                    -(bounds.x as f32),
                    -(bounds.y as f32),
                )
            })
            .collect();
        renderer.draw_commands_with_3d_scene(
            &translated,
            lights_3d,
            reflection_probes_3d,
            Some(environment),
            camera,
        )?;
    }
    unsafe {
        neolove_web_composite_rgba(
            renderer.pixels().as_ptr(),
            bounds.w as i32,
            bounds.h as i32,
            bounds.x as i32,
            bounds.y as i32,
        );
    }
    Ok(())
}

// Keep the whole opaque batch in one depth buffer. Flat PBR triangles in
// headlight-only scenes can share a single evaluation of the software shader.
fn try_draw_opaque_web_meshes(
    commands: &[&DrawCommand],
    lights: &[crate::render3d::Light3D],
    antialiasing: crate::platform::Antialiasing,
) -> Result<bool, String> {
    let aa = web_antialiasing_code(antialiasing);
    if !commands.iter().all(|command| {
        matches!(command, DrawCommand::Mesh3D(mesh)
            if mesh.surface_shader == crate::render3d::SurfaceShader::Pbr
                && mesh.tint.a == 255 && mesh.texture.is_none() && mesh.shader.is_none())
    }) || unsafe { neolove_web_can_draw_opaque_meshes(aa) } == 0
    {
        return Ok(false);
    }

    let mut vertices = Vec::new();
    // LEQUAL includes the far clip plane. Reversing the submission order
    // preserves the first-wins ordering of equal depths in the software path.
    for command in commands.iter().rev() {
        let DrawCommand::Mesh3D(mesh) = command else { unreachable!() };
        let materials = mesh.resolved_materials()?;
        if materials.iter().flatten().any(|material| {
            !lights.is_empty()
                || material.alpha_mode != crate::mesh::AlphaMode::Opaque
                || material.base_color_texture.is_some()
                || material.normal_texture.is_some()
                || material.metallic_roughness_texture.is_some()
                || material.emissive_texture.is_some()
        }) {
            return Ok(false);
        }
        let tint = [mesh.tint.r, mesh.tint.g, mesh.tint.b, mesh.tint.a]
            .map(|channel| channel as f32 / 255.0);
        for triangle in crate::render3d::project_mesh(mesh, lights)?.into_iter().rev() {
            let material = triangle.material
                .and_then(|index| materials.get(index))
                .and_then(Option::as_deref);
            let flat_color = if let Some(material) = material {
                let Some(color) = crate::render3d::flat_headlight_color(&triangle, material, tint) else {
                    return Ok(false);
                };
                Some(color)
            } else {
                None
            };
            for vertex in triangle.vertices {
                let [x, y, z, w] = vertex.clip_position;
                vertices.extend_from_slice(&[x, y, z * 2.0 - w, w]);
                vertices.extend_from_slice(&flat_color.unwrap_or(vertex.color));
            }
        }
    }
    let result = unsafe {
        neolove_web_draw_shader(
            0,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            vertices.as_ptr(),
            (vertices.len() / 8) as i32,
            std::ptr::null(),
            aa,
            1,
            0,
        )
    };
    if result != 0 {
        unsafe { neolove_web_flush_shaders() };
    }
    Ok(result != 0)
}

fn draw_web_software_shader(
    renderer: &mut SoftwareRenderer,
    command: &DrawCommand,
    viewport: (u32, u32),
) -> Result<(), String> {
    let Some(bounds) = renderer::commands_dirty_bounds([command], viewport) else {
        return Ok(());
    };
    let translated = renderer::translate_command(command.clone(), -(bounds.x as f32), -(bounds.y as f32));
    let shaded = renderer::Shaded2D::from_command(&translated)?
        .ok_or("internal web renderer error: expected a 2D shader command")?;
    renderer.resize(bounds.w, bounds.h);
    renderer.clear_transparent();
    renderer.draw_shaded_2d(shaded, (bounds.x, bounds.y), viewport.1)?;
    unsafe {
        neolove_web_composite_rgba(
            renderer.pixels().as_ptr(),
            bounds.w as i32, bounds.h as i32,
            bounds.x as i32, bounds.y as i32,
        );
    }
    Ok(())
}

fn draw_web_mesh_shader_command(
    command: &DrawCommand,
    lights_3d: &[crate::render3d::Light3D],
    environment: &crate::environment3d::Environment3D,
    ambient_occlusion: Option<crate::environment3d::AmbientOcclusion3D>,
    ambient_occluders: &[crate::render3d::AmbientOccluder3D],
    source_index: usize,
    viewport: (u32, u32),
    antialiasing: crate::platform::Antialiasing,
) -> Result<(), String> {
    if let DrawCommand::Mesh3D(command) = command
        && let Some(shader) = command.shader.as_ref()
    {
            let mut triangles = crate::render3d::project_mesh(command, lights_3d)?;
            if command.receives_shadows
                && let Some(settings) = ambient_occlusion
                && let Ok(receiver) = crate::render3d::mesh_world_bounds_3d(command)
            {
                let selected = crate::render3d::select_ambient_occluders_3d(
                    source_index,
                    receiver,
                    ambient_occluders,
                    settings.radius,
                );
                crate::render3d::apply_ambient_occlusion_to_projected_triangles(
                    &mut triangles,
                    settings,
                    &selected,
                );
            }
            if environment.enabled && environment.fog.enabled {
                crate::render3d::apply_fog_to_projected_triangles(
                    &mut triangles,
                    command.camera_position,
                    environment.fog.sanitized(),
                );
            }
            triangles.sort_by(|left, right| right.depth.total_cmp(&left.depth));
            let mut vertices = Vec::with_capacity(triangles.len() * 3 * 9);
            for triangle in triangles {
                for vertex in triangle.vertices {
                    vertices.extend_from_slice(&[
                        (vertex.ndc[0] * 0.5 + 0.5) * viewport.0 as f32,
                        (0.5 - vertex.ndc[1] * 0.5) * viewport.1 as f32,
                        vertex.ndc[2],
                        vertex.uv[0],
                        vertex.uv[1],
                        vertex.color[0],
                        vertex.color[1],
                        vertex.color[2],
                        vertex.color[3],
                    ]);
                }
            }
        let texture = command.texture.as_ref()
            .map(|image| (image, crate::renderer::TextureFilter::Linear));
        if present_web_shader(shader, &vertices, texture, antialiasing, true)? {
            unsafe { neolove_web_flush_shaders(); }
            return Ok(());
        }
        return Err("3D fragment shaders require a working browser WebGL program".into());
    }
    Err("internal web renderer error: expected a shader command".into())
}

#[repr(C)]
struct WebShaderTexture {
    revision: f64,
    pixels: *const u8,
    identity: usize,
    width: u32,
    height: u32,
    linear_filter: i32,
}

fn present_web_shader(
    shader: &crate::shader::ShaderHandle,
    vertices: &[f32],
    base: Option<(&crate::assets::ImageHandle, crate::renderer::TextureFilter)>,
    antialiasing: crate::platform::Antialiasing,
    depth_test: bool,
) -> Result<bool, String> {
    let snapshot = shader.snapshot_for_web()?;
    let sources = std::iter::once(base)
        .chain(snapshot.textures.iter().map(|image| {
            image.as_ref().map(|image| (image, crate::renderer::TextureFilter::Linear))
        }));
    const TEXTURE_COUNT: usize = 1 + crate::shader::MAX_SHADER_TEXTURE_UNIFORMS;
    let mut descriptors: [WebShaderTexture; TEXTURE_COUNT] = std::array::from_fn(|_| WebShaderTexture {
        revision: 0.0, pixels: std::ptr::null(), identity: 0, width: 0, height: 0, linear_filter: 0,
    });
    let mut keep_alive: [_; TEXTURE_COUNT] = std::array::from_fn(|_| None);
    for ((descriptor, retained), binding) in descriptors.iter_mut().zip(&mut keep_alive).zip(sources) {
        if let Some((image, filter)) = binding {
            let (identity, revision, pixels) = image.snapshot().map_err(|err| err.to_string())?.into_parts();
            *descriptor = WebShaderTexture {
                revision: revision as f64,
                pixels: pixels.as_raw().as_ptr(),
                identity,
                width: pixels.width(),
                height: pixels.height(),
                linear_filter: i32::from(!matches!(filter, crate::renderer::TextureFilter::Nearest)),
            };
            *retained = Some(pixels);
        }
    }
    let result = unsafe {
        neolove_web_draw_shader(
            snapshot.program.id,
            snapshot.program.source.as_ptr(),
            snapshot.program.bindings.as_ptr(),
            snapshot.uniform_slots.as_flattened().as_ptr(),
            vertices.as_ptr(),
            (vertices.len() / 9) as i32,
            descriptors.as_ptr(),
            web_antialiasing_code(antialiasing),
            i32::from(depth_test),
            i32::from(!depth_test && shader.web_half_resolution),
        )
    };
    Ok(result != 0)
}

fn web_antialiasing_code(antialiasing: crate::platform::Antialiasing) -> i32 {
    match antialiasing {
        crate::platform::Antialiasing::Off => 0,
        crate::platform::Antialiasing::Standard => 1,
        crate::platform::Antialiasing::High | crate::platform::Antialiasing::Ultra => 2,
    }
}

fn summarize_pixel_commands(commands: &[DrawCommand]) -> (usize, usize, usize, usize) {
    let mut rects = 0usize;
    let mut triangles = 0usize;
    let mut circles = 0usize;
    let mut images = 0usize;
    for command in commands {
        match command {
            DrawCommand::Rect { .. } | DrawCommand::RoundedRect { .. } => rects += 1,
            DrawCommand::Triangle { .. } => triangles += 1,
            DrawCommand::Circle { .. } => circles += 1,
            DrawCommand::Image { .. } => images += 1,
            DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_) => triangles += 1,
            DrawCommand::Text(_) | DrawCommand::Clip(_) => {}
        }
    }
    (rects, triangles, circles, images)
}

fn text_align_x_code(value: TextAlignX) -> i32 {
    match value {
        TextAlignX::Left => 0,
        TextAlignX::Center => 1,
        TextAlignX::Right => 2,
    }
}

fn text_align_y_code(value: TextAlignY) -> i32 {
    match value {
        TextAlignY::Top => 0,
        TextAlignY::Center => 1,
        TextAlignY::Bottom => 2,
    }
}

fn text_scale_code(value: TextScaleMode) -> i32 {
    match value {
        TextScaleMode::None => 0,
        TextScaleMode::Fit => 1,
        TextScaleMode::FitWidth => 2,
        TextScaleMode::FitHeight => 3,
    }
}

fn text_wrap_code(value: TextWrapMode) -> i32 {
    match value {
        TextWrapMode::None => 0,
        TextWrapMode::Word => 1,
        TextWrapMode::Char => 2,
    }
}

fn font_kind_code(value: &FontHandle) -> i32 {
    match value {
        FontHandle::Default => 0,
        FontHandle::Path(_) => 1,
    }
}

fn font_path_cstring(value: &FontHandle) -> Option<CString> {
    match value {
        FontHandle::Default => None,
        FontHandle::Path(path) => CString::new(path.replace('\0', " ")).ok(),
    }
}

fn draw_web_text(request: &TextRenderRequest) {
    if request.text.is_empty() || request.color.a == 0 {
        return;
    }
    let sanitized = request.text.replace('\0', " ");
    let Ok(text) = CString::new(sanitized) else {
        return;
    };
    let font_path = font_path_cstring(&request.font);
    let font_path_ptr = font_path
        .as_ref()
        .map(|value| value.as_ptr())
        .unwrap_or(std::ptr::null());
    unsafe {
        neolove_web_draw_text(
            text.as_ptr(),
            request.bounds.x,
            request.bounds.y,
            request.bounds.w,
            request.bounds.h,
            request.rotation,
            request.pivot.x,
            request.pivot.y,
            request.color.r as i32,
            request.color.g as i32,
            request.color.b as i32,
            request.color.a as i32,
            request.scale,
            request.min_scale,
            text_align_x_code(request.align_x),
            text_align_y_code(request.align_y),
            text_scale_code(request.text_scale),
            text_wrap_code(request.wrap),
            request.padding_x,
            request.padding_y,
            request.line_spacing,
            request.letter_spacing,
            font_kind_code(&request.font),
            font_path_ptr,
        );
    }
}

fn take_bridge_string(
    reader: unsafe extern "C" fn(*mut c_char, i32) -> i32,
) -> Result<Option<String>, String> {
    let mut buffer = [0u8; 64];
    let written = unsafe { reader(buffer.as_mut_ptr() as *mut c_char, buffer.len() as i32) };
    if written == 0 {
        return Ok(None);
    }
    if written < 0 {
        return Err(format!(
            "web input bridge buffer too small: need {} bytes",
            written.unsigned_abs()
        ));
    }
    let bytes = &buffer[..written as usize];
    String::from_utf8(bytes.to_vec())
        .map(Some)
        .map_err(|error| format!("web input bridge returned invalid UTF-8: {error}"))
}

fn report_bridge_message(message: &str, is_error: bool) {
    let mut bytes = message
        .as_bytes()
        .iter()
        .copied()
        .filter(|byte| *byte != 0)
        .collect::<Vec<_>>();
    bytes.push(0);

    unsafe {
        if is_error {
            neolove_web_report_error(bytes.as_ptr() as *const c_char);
        } else {
            neolove_web_report_status(bytes.as_ptr() as *const c_char);
        }
    }
}

fn debug_log(message: &str) {
    let mut bytes = message
        .as_bytes()
        .iter()
        .copied()
        .filter(|byte| *byte != 0)
        .collect::<Vec<_>>();
    bytes.push(0);
    unsafe {
        neolove_web_debug_log(bytes.as_ptr() as *const c_char);
    }
}

fn install_panic_hook() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        std::panic::set_hook(Box::new(|info| {
            let location = info
                .location()
                .map(|location| format!("{}:{}", location.file(), location.line()))
                .unwrap_or_else(|| "unknown location".to_string());
            let payload = if let Some(text) = info.payload().downcast_ref::<&str>() {
                (*text).to_string()
            } else if let Some(text) = info.payload().downcast_ref::<String>() {
                text.clone()
            } else {
                "non-string panic payload".to_string()
            };
            let message = format!("panic at {location}: {payload}");
            eprintln!("{message}");
        }));
    });
}

extern "C" fn web_main_loop(app_ptr: *mut c_void) {
    let app = unsafe { &mut *(app_ptr as *mut WebApp) };
    let callback_index = app.debug_stage_logs + 1;

    if callback_index <= WEB_DEBUG_TICK_LIMIT {
        debug_log(&format!("web loop {}: enter", callback_index));
    }

    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.tick())) {
        Ok(Ok(())) => {
            if callback_index <= WEB_DEBUG_TICK_LIMIT {
                debug_log(&format!("web loop {}: tick ok", callback_index));
            }
        }
        Ok(Err(error)) => {
            report_bridge_message(&error, true);
            unsafe { emscripten_cancel_main_loop() };
            return;
        }
        Err(payload) => {
            report_bridge_message(
                &format!(
                    "web main loop panicked before frame presentation: {}",
                    lua_error::describe_panic(payload.as_ref())
                ),
                true,
            );
            unsafe { emscripten_cancel_main_loop() };
            return;
        }
    }

    if callback_index <= WEB_DEBUG_TICK_LIMIT {
        debug_log(&format!("web loop {}: before should_exit", callback_index));
    }
    let should_exit = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.should_exit()))
    {
        Ok(should_exit) => should_exit,
        Err(payload) => {
            report_bridge_message(
                &format!(
                    "web main loop panicked during exit check: {}",
                    lua_error::describe_panic(payload.as_ref())
                ),
                true,
            );
            unsafe { emscripten_cancel_main_loop() };
            return;
        }
    };
    if callback_index <= WEB_DEBUG_TICK_LIMIT {
        debug_log(&format!(
            "web loop {}: after should_exit={should_exit}",
            callback_index
        ));
    }

    if should_exit {
        let reason = app
            .runtime
            .exit_reason()
            .unwrap_or_else(|| "exit_requested set without a recorded reason".to_string());
        debug_log(&format!(
            "web loop {}: cancelling main loop because should_exit=true reason={reason}",
            callback_index
        ));
        report_bridge_message(&format!("Game exited: {reason}"), true);
        unsafe { emscripten_cancel_main_loop() };
        return;
    }

    if callback_index <= WEB_DEBUG_TICK_LIMIT {
        debug_log(&format!("web loop {}: return", callback_index));
    }
}

fn main() {
    install_panic_hook();

    let app = match WebApp::new() {
        Ok(app) => app,
        Err(error) => {
            report_bridge_message(&error, true);
            return;
        }
    };

    let app = Box::into_raw(Box::new(app));
    // The last argument must stay 0. With 1, Emscripten leaves `main` by throwing a
    // JavaScript exception through it. The compiler doesn't expect that from a C
    // function, and `main` could then free memory that the loop still uses.
    unsafe {
        emscripten_set_main_loop_arg(web_main_loop, app.cast::<c_void>(), 0, 0);
    }
}
