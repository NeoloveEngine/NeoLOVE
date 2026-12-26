#![allow(dead_code)]

mod opaque_cache;
mod raster_3d;
mod shaded_2d;
mod spans;
mod texture_mips;
pub(crate) use shaded_2d::Shaded2D;

use crate::assets::ImageHandle;
use crate::platform::{Antialiasing, Color, SharedPlatformState, lock_platform_state};
use fontdue::Font;
use image::{Rgba, RgbaImage};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Vec2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextureFilter {
    /// Crisp pixel-art scaling.
    Nearest,
    /// Bilinear filtering of the full-size image.
    Linear,
    /// High-quality scaling: alpha-correct bilinear filtering plus mipmaps
    /// (trilinear, anisotropic where available) so sprites drawn smaller than
    /// their source stay smooth instead of shimmering or turning jagged.
    Smooth,
}

impl TextureFilter {
    /// Parses a user-facing filter name. Returns `None` for "inherit" and
    /// unknown values so callers can fall back to the app-wide setting.
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "nearest" | "pixel" | "point" | "crisp" => Some(Self::Nearest),
            "linear" | "bilinear" => Some(Self::Linear),
            "smooth" | "trilinear" | "mipmap" | "mipmaps" | "high" | "best" => Some(Self::Smooth),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Linear => "linear",
            Self::Smooth => "smooth",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) enum TextAntialiasing {
    Off,
    Standard,
    #[default]
    High,
}

const DEFAULT_FONT_CACHE_KEY: &str = "__neolove_default_font__";
const DEFAULT_FONT_BYTES: &[u8] = include_bytes!("editor/assets/OpenSans-Regular.ttf");

#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub(crate) enum FontHandle {
    #[default]
    Default,
    Path(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextScaleMode {
    None,
    Fit,
    FitWidth,
    FitHeight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextAlignX {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextAlignY {
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextWrapMode {
    None,
    Word,
    Char,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct TextStyleRange {
    pub start: usize,
    pub end: usize,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub color: Option<[u8; 4]>,
    pub size: Option<u32>,
    pub font: Option<FontHandle>,
    pub offset_x: Option<u32>,
    pub offset_y: Option<u32>,
}

#[derive(Clone, Debug)]
pub(crate) struct TextRenderRequest {
    pub text: String,
    pub bounds: Rect,
    pub rotation: f32,
    pub pivot: Vec2,
    pub color: Color,
    pub font: FontHandle,
    pub scale: f32,
    pub min_scale: f32,
    pub text_scale: TextScaleMode,
    pub align_x: TextAlignX,
    pub align_y: TextAlignY,
    pub wrap: TextWrapMode,
    pub padding_x: f32,
    pub padding_y: f32,
    pub line_spacing: f32,
    pub letter_spacing: f32,
    pub tab_size: f32,
    pub stretch_width: f32,
    pub stretch_height: f32,
    pub rich_text: Vec<TextStyleRange>,
    pub antialiasing: TextAntialiasing,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TextMetrics {
    pub width: f32,
    pub height: f32,
    pub used_scale: f32,
    pub line_count: usize,
    pub letter_bounds: Vec<Rect>,
}

#[derive(Clone, Debug)]
pub(crate) struct CanvasDraw {
    pub image: ImageHandle,
    pub vertices: Vec<CanvasVertex>,
}

/// Batched screen-space drawing through the engine. Parameters and clipping
/// travel with vertices, so different widgets/gizmos share one GPU draw.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct CanvasVertex {
    pub position: [f32; 4],
    pub color: [f32; 4],
    pub uv: [f32; 2],
    pub clip: [f32; 4],
    pub shape: [f32; 4],
    pub line: [f32; 4],
}

#[derive(Clone, Debug)]
pub(crate) enum DrawCommand {
    #[cfg(not(target_os = "emscripten"))]
    Canvas(CanvasDraw),
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rotation: f32,
        offset: Vec2,
        color: Color,
        shader: Option<crate::shader::ShaderHandle>,
    },
    RoundedRect {
        bounds: Rect,
        pivot: Vec2,
        rotation: f32,
        color: Color,
        radius: f32,
    },
    Triangle {
        a: Vec2,
        b: Vec2,
        c: Vec2,
        color: Color,
        shader: Option<crate::shader::ShaderHandle>,
    },
    Circle {
        center: Vec2,
        radius: f32,
        color: Color,
        shader: Option<crate::shader::ShaderHandle>,
    },
    Image {
        image: ImageHandle,
        dest: Rect,
        source: Option<Rect>,
        rotation: f32,
        pivot: Vec2,
        tint: Color,
        filter: TextureFilter,
        shader: Option<crate::shader::ShaderHandle>,
    },
    Mesh3D(crate::render3d::Mesh3DCommand),
    Particles3D(crate::particles3d::ParticleSystem3DCommand),
    Text(TextRenderRequest),
    /// Limits the 2D commands after it to a rectangle, until the next `Clip`.
    Clip(Option<Rect>),
}

impl Rect {
    pub(crate) fn intersection(self, other: Rect) -> Rect {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Rect {
            x,
            y,
            w: ((self.x + self.w).min(other.x + other.w) - x).max(0.0),
            h: ((self.y + self.h).min(other.y + other.h) - y).max(0.0),
        }
    }
}

struct InteractionSurfaceId(usize);

impl Default for InteractionSurfaceId {
    fn default() -> Self {
        static NEXT_SURFACE_ID: AtomicUsize = AtomicUsize::new(1);
        Self(NEXT_SURFACE_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl Drop for InteractionSurfaceId {
    fn drop(&mut self) {
        crate::widget_interaction::remove_surface(self.0);
    }
}

#[derive(Default)]
pub(crate) struct RenderState {
    interaction_surface: InteractionSurfaceId,
    commands: Vec<DrawCommand>,
    overlay_commands: Vec<DrawCommand>,
    hud_commands: Vec<DrawCommand>,
    hud_start: Option<usize>,
    screen_space: bool,
    last_frame_commands: Option<Arc<Vec<DrawCommand>>>,
    /// The emptied commands of the frame before that, whose memory is used again.
    spare_commands: Vec<DrawCommand>,
    // Lighting: `config` persists across frames; lights and occluders are
    // re-queued every frame by their components and drained with the commands.
    lighting: crate::lighting::LightConfig,
    lights: Vec<crate::lighting::Light>,
    occluders: Vec<crate::lighting::Occluder>,
    // The last frame's lights/occluders, kept so `snapPhoto` can reproduce the
    // lit image (it re-renders from `last_frame_commands`).
    last_frame_lights: Vec<crate::lighting::Light>,
    last_frame_occluders: Vec<crate::lighting::Occluder>,
    lights_3d: Vec<crate::render3d::Light3D>,
    last_frame_lights_3d: Vec<crate::render3d::Light3D>,
    reflection_probes_3d: Vec<crate::render3d::ReflectionProbe3D>,
    last_frame_reflection_probes_3d: Vec<crate::render3d::ReflectionProbe3D>,
    // Camera selection persists across frames, while the offset is resolved
    // afresh by the camera pre-pass. Scene commands stay in world space until
    // they are drained; editor/debug overlays are intentionally screen-space.
    active_camera: Option<usize>,
    camera_seen_this_frame: bool,
    fallback_camera: Option<(usize, Vec2)>,
    camera_offset: Vec2,
    active_camera_3d: Option<usize>,
    camera_3d_seen_this_frame: bool,
    fallback_camera_3d: Option<(usize, crate::render3d::Camera3D)>,
    camera_3d: crate::render3d::Camera3D,
    environment_3d: crate::environment3d::Environment3D,
    environment_3d_owner: Option<usize>,
    sky: crate::environment3d::SkyCache,
    post_process: crate::post_process::PostProcessStack,
}

pub(crate) type SharedRenderState = Arc<Mutex<RenderState>>;

pub(crate) fn split_hud_commands(
    commands: &[DrawCommand],
    start: Option<usize>,
) -> (&[DrawCommand], &[DrawCommand]) {
    commands.split_at(start.unwrap_or(commands.len()).min(commands.len()))
}

pub(crate) fn new_shared_render_state() -> SharedRenderState {
    Arc::new(Mutex::new(RenderState::default()))
}

/// Stable widget-interaction identity owned for the render state's lifetime.
pub(crate) fn interaction_surface_id(render_state: &SharedRenderState) -> usize {
    match render_state.lock() {
        Ok(state) => state.interaction_surface.0,
        // The immutable id remains valid even if unrelated render work poisoned
        // the mutex, so cleanup and widget routing can still agree on the key.
        Err(poisoned) => poisoned.into_inner().interaction_surface.0,
    }
}

#[derive(Clone)]
pub(crate) struct RasterizedTextSprite {
    pub image: Arc<RgbaImage>,
    pub dest: Rect,
    pub pivot: Vec2,
    pub rotation: f32,
    pub filter: TextureFilter,
}

#[derive(Clone)]
struct CachedRasterizedTextSprite {
    image: Arc<RgbaImage>,
    dest: Rect,
    pivot: Vec2,
    rotation: f32,
    filter: TextureFilter,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct TextSpriteCacheKey {
    text: String,
    bounds: [u32; 4],
    rotation: u32,
    pivot: [u32; 2],
    color: [u8; 4],
    font: FontHandle,
    scale: u32,
    min_scale: u32,
    text_scale: TextScaleMode,
    align_x: TextAlignX,
    align_y: TextAlignY,
    wrap: TextWrapMode,
    padding_x: u32,
    padding_y: u32,
    line_spacing: u32,
    letter_spacing: u32,
    tab_size: u32,
    stretch_width: u32,
    stretch_height: u32,
    rich_text: Vec<TextStyleRange>,
    antialiasing: TextAntialiasing,
}

/// Bytes of rasterized text kept for reuse. Enough for a screen full of
/// labels: one missing from the cache is rasterized again every frame.
const TEXT_SPRITE_CACHE_BYTES: usize = 48 * 1024 * 1024;
/// Bytes of glyphs kept to rasterize other texts with.
const GLYPH_MASK_CACHE_BYTES: usize = 2 * 1024 * 1024;
/// Laid out letters kept for reuse.
const TEXT_LAYOUT_CACHE_LETTERS: usize = 256 * 1024;

impl RenderState {
    pub(crate) fn queue(&mut self, mut command: DrawCommand) {
        Self::prepare_command(&mut command);
        if self.screen_space
            && !matches!(
                command,
                DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
            )
        {
            self.hud_commands.push(command);
        } else {
            self.commands.push(command);
        }
    }

    /// How many commands [`Self::queue`] has added to so far.
    pub(crate) fn queued(&self) -> usize {
        if self.screen_space {
            self.hud_commands.len()
        } else {
            self.commands.len()
        }
    }

    /// The commands queued since there were `count`.
    pub(crate) fn queued_since(&self, count: usize) -> &[DrawCommand] {
        let commands = if self.screen_space {
            &self.hud_commands
        } else {
            &self.commands
        };
        commands.get(count..).unwrap_or_default()
    }

    pub(crate) fn queue_all(&mut self, commands: impl IntoIterator<Item = DrawCommand>) {
        self.commands
            .extend(commands.into_iter().map(|mut command| {
                Self::prepare_command(&mut command);
                command
            }));
    }

    /// Backend-independent preparation shared by every queued draw.
    fn prepare_command(command: &mut DrawCommand) {
        #[cfg(not(neolove_2d))]
        if let DrawCommand::Mesh3D(mesh) = command {
            crate::render3d::box_mapping::apply_box_mapping(mesh);
        }
        #[cfg(neolove_2d)]
        let _ = command;
    }

    pub(crate) fn set_screen_space(&mut self, enabled: bool) {
        self.screen_space = enabled;
    }

    /// Start of the screen-space UI in the last drained frame.
    pub(crate) fn hud_start(&self) -> Option<usize> {
        self.hud_start
    }

    pub(crate) fn draw_camera_offset(&self) -> Vec2 {
        if self.screen_space {
            Vec2::default()
        } else {
            self.camera_offset
        }
    }

    pub(crate) fn extend_overlay(&mut self, commands: Vec<DrawCommand>) {
        self.overlay_commands.extend(commands);
    }

    pub(crate) fn drain(&mut self) -> Vec<DrawCommand> {
        let out = self.drain_without_remembering();
        self.remember_last_frame(Arc::new(out.clone()));
        out
    }

    fn drain_and_remember_shared(&mut self) -> Arc<Vec<DrawCommand>> {
        let out = Arc::new(self.drain_without_remembering());
        self.remember_last_frame(Arc::clone(&out));
        out
    }

    fn drain_without_remembering(&mut self) -> Vec<DrawCommand> {
        let mut out = std::mem::take(&mut self.spare_commands);
        let Vec2 { x, y } = self.camera_offset;
        if x == 0.0 && y == 0.0 {
            std::mem::swap(&mut out, &mut self.commands);
        } else {
            out.extend(
                self.commands
                    .drain(..)
                    .map(|command| translate_command(command, x, y)),
            );
        }
        self.hud_start = (!self.hud_commands.is_empty()).then_some(out.len());
        if self.hud_start.is_some() {
            out.push(DrawCommand::Clip(None));
            out.append(&mut self.hud_commands);
        }
        out.append(&mut self.overlay_commands);
        out
    }

    fn remember_last_frame(&mut self, commands: Arc<Vec<DrawCommand>>) {
        let last = self.last_frame_commands.replace(commands);
        if let Some(mut last) = last.and_then(Arc::into_inner) {
            last.clear();
            self.spare_commands = last;
        }
    }

    pub(crate) fn queue_light(&mut self, light: crate::lighting::Light) {
        self.lights.push(light);
    }

    pub(crate) fn queue_occluder(&mut self, occluder: crate::lighting::Occluder) {
        self.occluders.push(occluder);
    }

    pub(crate) fn queue_light_3d(&mut self, light: crate::render3d::Light3D) {
        self.lights_3d.push(light);
    }

    pub(crate) fn queued_lights_3d(&self) -> &[crate::render3d::Light3D] {
        &self.lights_3d
    }

    pub(crate) fn queue_reflection_probe_3d(&mut self, probe: crate::render3d::ReflectionProbe3D) {
        self.reflection_probes_3d.push(probe.sanitized());
    }

    /// Start resolving the camera for a new rendered frame. The last resolved
    /// offset remains available until this point so input dispatched earlier in
    /// the frame still matches the image the player can currently see.
    pub(crate) fn begin_camera_frame(&mut self) {
        self.camera_seen_this_frame = false;
        self.fallback_camera = None;
        self.screen_space = false;
        self.camera_offset = Vec2::default();
        self.camera_3d_seen_this_frame = false;
        self.fallback_camera_3d = None;
    }

    /// Offer an enabled Camera component to the camera pre-pass. The explicitly
    /// active camera wins; the first available camera is retained as a safe
    /// fallback when a scene unload removed the previously active component.
    pub(crate) fn submit_camera(&mut self, id: usize, offset: Vec2) {
        if self.fallback_camera.is_none() {
            self.fallback_camera = Some((id, offset));
        }
        if self.active_camera == Some(id) {
            self.camera_offset = offset;
            self.camera_seen_this_frame = true;
        }
    }

    /// Make a camera active immediately. This also resolves its transform for
    /// the current frame, which makes SetActive reliable from any update order.
    pub(crate) fn activate_camera(&mut self, id: usize, offset: Vec2) {
        self.active_camera = Some(id);
        self.camera_offset = offset;
        self.camera_seen_this_frame = true;
    }

    pub(crate) fn submit_camera_3d(&mut self, id: usize, camera: crate::render3d::Camera3D) {
        if self.fallback_camera_3d.is_none() {
            self.fallback_camera_3d = Some((id, camera));
        }
        if self.active_camera_3d == Some(id) {
            self.camera_3d = camera;
            self.camera_3d_seen_this_frame = true;
        }
    }

    pub(crate) fn activate_camera_3d(&mut self, id: usize, camera: crate::render3d::Camera3D) {
        self.active_camera_3d = Some(id);
        self.camera_3d = camera;
        self.camera_3d_seen_this_frame = true;
    }

    pub(crate) fn clear_camera(&mut self, id: usize) {
        if self.active_camera == Some(id) {
            self.active_camera = None;
            self.camera_offset = Vec2::default();
            self.camera_seen_this_frame = false;
        }
        if self
            .fallback_camera
            .is_some_and(|(candidate, _)| candidate == id)
        {
            self.fallback_camera = None;
        }
        if self.active_camera_3d == Some(id) {
            self.active_camera_3d = None;
            self.camera_3d = crate::render3d::Camera3D::default();
            self.camera_3d_seen_this_frame = false;
        }
        if self
            .fallback_camera_3d
            .is_some_and(|(candidate, _)| candidate == id)
        {
            self.fallback_camera_3d = None;
        }
    }

    pub(crate) fn is_camera_active(&self, id: usize) -> bool {
        self.active_camera == Some(id) || self.active_camera_3d == Some(id)
    }

    /// Complete camera selection. With no enabled Camera component, the offset
    /// is exactly (0, 0), preserving NeoLOVE's original screen-space rendering.
    pub(crate) fn finish_camera_frame(&mut self) {
        if !self.camera_seen_this_frame {
            if let Some((id, offset)) = self.fallback_camera {
                self.active_camera = Some(id);
                self.camera_offset = offset;
                self.camera_seen_this_frame = true;
            } else {
                self.active_camera = None;
                self.camera_offset = Vec2::default();
            }
        }
        if !self.camera_3d_seen_this_frame {
            if let Some((id, camera)) = self.fallback_camera_3d {
                self.active_camera_3d = Some(id);
                self.camera_3d = camera;
                self.camera_3d_seen_this_frame = true;
            } else {
                self.active_camera_3d = None;
                self.camera_3d = crate::render3d::Camera3D::default();
            }
        }
    }

    pub(crate) fn camera_offset(&self) -> Vec2 {
        self.camera_offset
    }

    pub(crate) fn camera_3d(&self) -> crate::render3d::Camera3D {
        self.camera_3d
    }

    pub(crate) fn override_editor_camera(
        &mut self,
        camera: Option<crate::render3d::Camera3D>,
        offset: Option<Vec2>,
    ) {
        if let Some(camera) = camera {
            self.camera_3d = camera;
        }
        if let Some(offset) = offset {
            self.camera_offset = offset;
        }
    }

    pub(crate) fn set_environment_3d(
        &mut self,
        owner: Option<usize>,
        environment: crate::environment3d::Environment3D,
    ) {
        self.environment_3d = environment;
        self.environment_3d_owner = owner;
    }

    pub(crate) fn clear_environment_3d(&mut self, owner: Option<usize>) {
        if owner.is_none() || self.environment_3d_owner == owner {
            self.environment_3d = crate::environment3d::Environment3D::default();
            self.environment_3d_owner = None;
        }
    }

    /// Draw the environment's generated sky, if it has one that changed. The
    /// sun follows the scene's first directional light, so its lights must be
    /// queued already.
    pub(crate) fn draw_sky(&mut self) {
        let environment = &mut self.environment_3d;
        if let Some(sky) = environment.sky.filter(|_| environment.enabled) {
            let light = self
                .lights_3d
                .iter()
                .find(|light| light.kind == crate::render3d::LightKind3D::Directional);
            environment.equirectangular =
                Some(self.sky.image(sky, light.map(|light| light.direction)));
        }
    }

    pub(crate) fn environment_3d(&self) -> crate::environment3d::Environment3D {
        self.environment_3d.clone()
    }

    pub(crate) fn edit_post_process(
        &mut self,
        edit: impl FnOnce(&mut crate::post_process::PostProcessStack),
    ) {
        edit(&mut self.post_process);
    }

    pub(crate) fn post_process(&self) -> &crate::post_process::PostProcessStack {
        &self.post_process
    }

    pub(crate) fn apply_post_process(
        &mut self,
        width: usize,
        height: usize,
        pixels: &mut [u8],
        depth: &[f32],
    ) -> Result<(), crate::post_process::PostProcessError> {
        let depth = (depth.len() == width * height).then(|| crate::post_process::DepthFrame {
            values: depth,
            lens: self.depth_lens(),
        });
        self.post_process
            .apply_with_depth(width, height, pixels, depth.as_ref())
    }

    /// How this frame's stored depth relates to distance.
    pub(crate) fn depth_lens(&self) -> crate::post_process::DepthLens {
        crate::post_process::DepthLens {
            orthographic: self.camera_3d.projection == crate::render3d::Projection3D::Orthographic,
            near: self.camera_3d.near_clip,
            far: self.camera_3d.far_clip,
        }
    }

    pub(crate) fn lighting_config(&self) -> crate::lighting::LightConfig {
        self.lighting
    }

    pub(crate) fn set_lighting_config(&mut self, config: crate::lighting::LightConfig) {
        self.lighting = config;
    }

    pub(crate) fn update_lighting_config(
        &mut self,
        edit: impl FnOnce(&mut crate::lighting::LightConfig),
    ) {
        edit(&mut self.lighting);
    }

    /// Take the persistent config plus this frame's queued lights/occluders,
    /// clearing the per-frame lists for the next frame.
    pub(crate) fn take_lighting(
        &mut self,
    ) -> (
        crate::lighting::LightConfig,
        Vec<crate::lighting::Light>,
        Vec<crate::lighting::Occluder>,
    ) {
        let mut lights = std::mem::take(&mut self.lights);
        let mut occluders = std::mem::take(&mut self.occluders);
        if self.camera_offset.x != 0.0 || self.camera_offset.y != 0.0 {
            for light in &mut lights {
                light.x += self.camera_offset.x;
                light.y += self.camera_offset.y;
            }
            for occluder in &mut occluders {
                occluder.cx += self.camera_offset.x;
                occluder.cy += self.camera_offset.y;
            }
        }
        self.last_frame_lights = lights.clone();
        self.last_frame_occluders = occluders.clone();
        (self.lighting, lights, occluders)
    }

    pub(crate) fn take_lights_3d(&mut self) -> Vec<crate::render3d::Light3D> {
        let lights = std::mem::take(&mut self.lights_3d);
        self.last_frame_lights_3d = lights.clone();
        lights
    }

    pub(crate) fn take_reflection_probes_3d(&mut self) -> Vec<crate::render3d::ReflectionProbe3D> {
        let probes = std::mem::take(&mut self.reflection_probes_3d);
        self.last_frame_reflection_probes_3d = probes.clone();
        probes
    }

    pub(crate) fn last_frame_reflection_probes_3d(
        &self,
    ) -> Vec<crate::render3d::ReflectionProbe3D> {
        self.last_frame_reflection_probes_3d.clone()
    }

    pub(crate) fn last_frame_lights_3d(&self) -> Vec<crate::render3d::Light3D> {
        self.last_frame_lights_3d.clone()
    }

    /// The persistent config plus the previous frame's lights/occluders, for
    /// reproducing the lit image outside the main render loop (e.g. snapPhoto).
    pub(crate) fn last_frame_lighting(
        &self,
    ) -> (
        crate::lighting::LightConfig,
        Vec<crate::lighting::Light>,
        Vec<crate::lighting::Occluder>,
    ) {
        (
            self.lighting,
            self.last_frame_lights.clone(),
            self.last_frame_occluders.clone(),
        )
    }
}

fn font_cache() -> &'static Mutex<HashMap<String, Arc<Font>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Font>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn font_warning_cache() -> &'static Mutex<HashSet<String>> {
    static CACHE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashSet::new()))
}

type TextCache<V> = Mutex<crate::generation_cache::GenerationCache<TextSpriteCacheKey, V>>;

fn text_sprite_cache() -> &'static TextCache<CachedRasterizedTextSprite> {
    static CACHE: OnceLock<TextCache<CachedRasterizedTextSprite>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(crate::generation_cache::GenerationCache::new(
            TEXT_SPRITE_CACHE_BYTES,
        ))
    })
}

fn text_layout_cache() -> &'static TextCache<Arc<PreparedTextLayout>> {
    static CACHE: OnceLock<TextCache<Arc<PreparedTextLayout>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        Mutex::new(crate::generation_cache::GenerationCache::new(
            TEXT_LAYOUT_CACHE_LETTERS,
        ))
    })
}

fn f32_cache_key(value: f32) -> u32 {
    if value == 0.0 { 0 } else { value.to_bits() }
}

fn text_sprite_cache_key(request: &TextRenderRequest) -> TextSpriteCacheKey {
    TextSpriteCacheKey {
        text: request.text.clone(),
        bounds: [
            f32_cache_key(request.bounds.x),
            f32_cache_key(request.bounds.y),
            f32_cache_key(request.bounds.w),
            f32_cache_key(request.bounds.h),
        ],
        rotation: f32_cache_key(request.rotation),
        pivot: [
            f32_cache_key(request.pivot.x),
            f32_cache_key(request.pivot.y),
        ],
        color: [
            request.color.r,
            request.color.g,
            request.color.b,
            request.color.a,
        ],
        font: request.font.clone(),
        scale: f32_cache_key(request.scale),
        min_scale: f32_cache_key(request.min_scale),
        text_scale: request.text_scale,
        align_x: request.align_x,
        align_y: request.align_y,
        wrap: request.wrap,
        padding_x: f32_cache_key(request.padding_x),
        padding_y: f32_cache_key(request.padding_y),
        line_spacing: f32_cache_key(request.line_spacing),
        letter_spacing: f32_cache_key(request.letter_spacing),
        tab_size: f32_cache_key(normalize_tab_size(request.tab_size)),
        stretch_width: f32_cache_key(request.stretch_width),
        stretch_height: f32_cache_key(request.stretch_height),
        rich_text: request.rich_text.clone(),
        antialiasing: request.antialiasing,
    }
}

pub(crate) fn text_render_request_cache_id(request: &TextRenderRequest) -> u64 {
    let mut hasher = DefaultHasher::new();
    request.text.hash(&mut hasher);
    [
        f32_cache_key(request.bounds.x),
        f32_cache_key(request.bounds.y),
        f32_cache_key(request.bounds.w),
        f32_cache_key(request.bounds.h),
    ]
    .hash(&mut hasher);
    f32_cache_key(request.rotation).hash(&mut hasher);
    [
        f32_cache_key(request.pivot.x),
        f32_cache_key(request.pivot.y),
    ]
    .hash(&mut hasher);
    [
        request.color.r,
        request.color.g,
        request.color.b,
        request.color.a,
    ]
    .hash(&mut hasher);
    request.font.hash(&mut hasher);
    f32_cache_key(request.scale).hash(&mut hasher);
    f32_cache_key(request.min_scale).hash(&mut hasher);
    request.text_scale.hash(&mut hasher);
    request.align_x.hash(&mut hasher);
    request.align_y.hash(&mut hasher);
    request.wrap.hash(&mut hasher);
    f32_cache_key(request.padding_x).hash(&mut hasher);
    f32_cache_key(request.padding_y).hash(&mut hasher);
    f32_cache_key(request.line_spacing).hash(&mut hasher);
    f32_cache_key(request.letter_spacing).hash(&mut hasher);
    f32_cache_key(normalize_tab_size(request.tab_size)).hash(&mut hasher);
    f32_cache_key(request.stretch_width).hash(&mut hasher);
    f32_cache_key(request.stretch_height).hash(&mut hasher);
    request.rich_text.hash(&mut hasher);
    request.antialiasing.hash(&mut hasher);
    hasher.finish()
}

// Camera translation changes placement, not glyph pixels. Keep the public
// layout cache position-aware (caret/letter bounds are world coordinates),
// while raster images and their GPU textures share a local-space identity.
fn local_text_sprite_request(request: &TextRenderRequest) -> TextRenderRequest {
    let mut local = request.clone();
    local.bounds.x = 0.0;
    local.bounds.y = 0.0;
    local.pivot = Vec2::default();
    // The raster only needs to know if it must leave room for rotation.
    local.rotation = if text_is_rotated(request) { 1.0 } else { 0.0 };
    local
}

fn text_is_rotated(request: &TextRenderRequest) -> bool {
    request.rotation.abs() > 0.0001
}

pub(crate) fn text_sprite_cache_id(request: &TextRenderRequest) -> u64 {
    text_render_request_cache_id(&local_text_sprite_request(request))
}

fn warn_font_once(key: &str, message: impl FnOnce() -> String) {
    if let Ok(mut warned) = font_warning_cache().lock() {
        if warned.insert(key.to_string()) {
            eprintln!("{}", message());
        }
    }
}

fn load_font(source: &FontHandle) -> Option<Arc<Font>> {
    let cache_key = match source {
        FontHandle::Default => DEFAULT_FONT_CACHE_KEY,
        FontHandle::Path(path) if !path.trim().is_empty() => path.as_str(),
        FontHandle::Path(_) => DEFAULT_FONT_CACHE_KEY,
    };

    if let Ok(cache) = font_cache().lock() {
        if let Some(font) = cache.get(cache_key) {
            return Some(font.clone());
        }
    }

    let font = match source {
        FontHandle::Default => {
            Arc::new(Font::from_bytes(DEFAULT_FONT_BYTES, fontdue::FontSettings::default()).ok()?)
        }
        FontHandle::Path(path) if !path.trim().is_empty() => {
            let bytes = match std::fs::read(path) {
                Ok(bytes) => bytes,
                Err(error) => {
                    warn_font_once(cache_key, || {
                        format!(
                            "font warning: failed to read '{}': {}. Falling back to the built-in default font.",
                            path, error
                        )
                    });
                    DEFAULT_FONT_BYTES.to_vec()
                }
            };

            match Font::from_bytes(bytes, fontdue::FontSettings::default()) {
                Ok(font) => Arc::new(font),
                Err(error) => {
                    warn_font_once(cache_key, || {
                        format!(
                            "font warning: failed to parse '{}': {}. Falling back to the built-in default font.",
                            path, error
                        )
                    });
                    Arc::new(
                        Font::from_bytes(DEFAULT_FONT_BYTES, fontdue::FontSettings::default())
                            .ok()?,
                    )
                }
            }
        }
        FontHandle::Path(_) => {
            Arc::new(Font::from_bytes(DEFAULT_FONT_BYTES, fontdue::FontSettings::default()).ok()?)
        }
    };
    if let Ok(mut cache) = font_cache().lock() {
        cache.insert(cache_key.to_owned(), font.clone());
    }
    Some(font)
}

pub(crate) fn drain_commands(render_state: &SharedRenderState) -> Result<Vec<DrawCommand>, String> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|mut state| state.drain())
}

pub(crate) fn drain_commands_without_remembering(
    render_state: &SharedRenderState,
) -> Result<Vec<DrawCommand>, String> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|mut state| state.drain_without_remembering())
}

pub(crate) fn drain_commands_and_remember(
    render_state: &SharedRenderState,
) -> Result<Arc<Vec<DrawCommand>>, String> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|mut state| state.drain_and_remember_shared())
}

pub(crate) fn remember_last_frame_commands(
    render_state: &SharedRenderState,
    commands: Vec<DrawCommand>,
) -> Result<(), String> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|mut state| state.remember_last_frame(Arc::new(commands)))
}

pub(crate) fn last_frame_commands(
    render_state: &SharedRenderState,
) -> Result<Option<Arc<Vec<DrawCommand>>>, String> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|state| state.last_frame_commands.clone())
}

pub(crate) fn last_frame_lighting(
    render_state: &SharedRenderState,
) -> Result<
    (
        crate::lighting::LightConfig,
        Vec<crate::lighting::Light>,
        Vec<crate::lighting::Occluder>,
    ),
    String,
> {
    render_state
        .lock()
        .map_err(|_| "render state lock poisoned".to_string())
        .map(|state| state.last_frame_lighting())
}

pub(crate) fn command_uses_custom_shader(command: &DrawCommand) -> bool {
    match command {
        #[cfg(not(target_os = "emscripten"))]
        DrawCommand::Canvas(_) => true,
        DrawCommand::Rect { shader, .. }
        | DrawCommand::Triangle { shader, .. }
        | DrawCommand::Circle { shader, .. }
        | DrawCommand::Image { shader, .. } => shader.is_some(),
        DrawCommand::Mesh3D(command) => command.shader.is_some(),
        DrawCommand::Particles3D(_) => false,
        DrawCommand::Text(_) | DrawCommand::RoundedRect { .. } | DrawCommand::Clip(_) => false,
    }
}

#[derive(Clone, Debug)]
struct PreparedTextLine {
    text: String,
    width: f32,
}

#[derive(Clone, Debug)]
struct PreparedGlyph {
    ch: char,
    x: f32,
    y: f32,
    style: ResolvedTextStyle,
    bounds: Rect,
}

#[derive(Clone, Debug)]
struct ResolvedTextStyle {
    bold: bool,
    italic: bool,
    underline: bool,
    color: Color,
    scale: f32,
    font: FontHandle,
    offset_x: f32,
    offset_y: f32,
}

#[derive(Clone, Debug)]
struct PreparedTextLayout {
    glyphs: Vec<PreparedGlyph>,
    metrics: TextMetrics,
    pixel_bounds: Option<(f32, f32, f32, f32)>,
}

fn line_metrics_for(font: &Font, px: f32) -> fontdue::LineMetrics {
    font.horizontal_line_metrics(px)
        .unwrap_or(fontdue::LineMetrics {
            ascent: px,
            descent: 0.0,
            line_gap: 0.0,
            new_line_size: px,
        })
}

fn normalize_tab_size(tab_size: f32) -> f32 {
    if tab_size.is_finite() {
        tab_size.clamp(1.0, 32.0)
    } else {
        4.0
    }
}

fn glyph_advance_width(font: &Font, ch: char, px: f32, tab_size: f32) -> f32 {
    if ch == '\t' {
        font.metrics(' ', px).advance_width * normalize_tab_size(tab_size)
    } else {
        font.metrics(ch, px).advance_width
    }
}

fn horizontal_kern(font: &Font, previous: char, ch: char, px: f32) -> f32 {
    if previous == '\t' || ch == '\t' {
        0.0
    } else {
        font.horizontal_kern(previous, ch, px).unwrap_or(0.0)
    }
}

#[derive(Clone, Copy, Default)]
struct TextWidthAccumulator {
    width: f32,
    previous: Option<char>,
}

impl TextWidthAccumulator {
    fn extend(&mut self, font: &Font, text: &str, px: f32, letter_spacing: f32, tab_size: f32) {
        for ch in text.chars() {
            if let Some(previous) = self.previous {
                self.width += letter_spacing;
                self.width += horizontal_kern(font, previous, ch, px);
            }
            self.width += glyph_advance_width(font, ch, px, tab_size);
            self.previous = Some(ch);
        }
    }
}

fn measure_line_width(font: &Font, text: &str, px: f32, letter_spacing: f32, tab_size: f32) -> f32 {
    let mut measured = TextWidthAccumulator::default();
    measured.extend(font, text, px, letter_spacing, tab_size);
    measured.width.max(0.0)
}

fn wrap_paragraph_char(
    font: &Font,
    text: &str,
    px: f32,
    limit: f32,
    letter_spacing: f32,
    tab_size: f32,
) -> Vec<String> {
    if limit <= 0.0 || !limit.is_finite() {
        return vec![text.to_string()];
    }

    let spacing = letter_spacing;
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut current_width = 0.0f32;
    let mut previous = None;

    for ch in text.chars() {
        let kern = previous
            .map(|prev| horizontal_kern(font, prev, ch, px))
            .unwrap_or(0.0);
        let char_width = glyph_advance_width(font, ch, px, tab_size);
        let next_width = if current.is_empty() {
            char_width
        } else {
            current_width + spacing + kern + char_width
        };

        if !current.is_empty() && next_width > limit {
            lines.push(current);
            current = ch.to_string();
            current_width = char_width;
            previous = Some(ch);
            continue;
        }

        if !current.is_empty() {
            current_width += spacing + kern + char_width;
        } else {
            current_width = char_width;
        }
        current.push(ch);
        previous = Some(ch);
    }

    if current.is_empty() {
        lines.push(String::new());
    } else {
        lines.push(current);
    }

    lines
}

fn whitespace_preserving_tokens(mut text: &str) -> impl Iterator<Item = &str> {
    std::iter::from_fn(move || {
        let whitespace = text.chars().next()?.is_whitespace();
        let end = text
            .find(|ch: char| ch.is_whitespace() != whitespace)
            .unwrap_or(text.len());
        let (token, rest) = text.split_at(end);
        text = rest;
        Some(token)
    })
}

fn wrap_paragraph_word(
    font: &Font,
    text: &str,
    px: f32,
    limit: f32,
    letter_spacing: f32,
    tab_size: f32,
) -> Vec<String> {
    if limit <= 0.0 || !limit.is_finite() {
        return vec![text.to_string()];
    }

    let tokens = whitespace_preserving_tokens(text);
    if text.is_empty() {
        return vec![String::new()];
    }

    let mut lines = Vec::new();
    let mut current = String::new();
    let mut measured = TextWidthAccumulator::default();

    for token in tokens {
        // Extend the running measurement in the same floating-point order as
        // measuring the concatenated string, without rescanning the whole line.
        let mut candidate = measured;
        candidate.extend(font, token, px, letter_spacing, tab_size);
        if !current.is_empty() && candidate.width.max(0.0) > limit {
            lines.push(std::mem::take(&mut current));
            candidate = TextWidthAccumulator::default();
            candidate.extend(font, token, px, letter_spacing, tab_size);
        }

        measured = candidate;
        if current.is_empty() {
            let token_is_word = !token.starts_with(char::is_whitespace);
            if token_is_word && measured.width.max(0.0) > limit {
                let mut wrapped =
                    wrap_paragraph_char(font, token, px, limit, letter_spacing, tab_size);
                current = wrapped.pop().unwrap_or_default();
                lines.extend(wrapped);
                measured = TextWidthAccumulator::default();
                measured.extend(font, &current, px, letter_spacing, tab_size);
                continue;
            }
        }
        current.push_str(token);
    }

    if current.is_empty() {
        lines.push(String::new());
    } else {
        lines.push(current);
    }

    lines
}

fn layout_lines_for(
    font: &Font,
    text: &str,
    px: f32,
    wrap: TextWrapMode,
    width_limit: Option<f32>,
    letter_spacing: f32,
    tab_size: f32,
) -> Vec<PreparedTextLine> {
    if text.is_empty() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let wrapped = match (wrap, width_limit) {
            (TextWrapMode::None, _) | (_, None) => vec![paragraph.to_string()],
            (TextWrapMode::Word, Some(limit)) => {
                wrap_paragraph_word(font, paragraph, px, limit, letter_spacing, tab_size)
            }
            (TextWrapMode::Char, Some(limit)) => {
                wrap_paragraph_char(font, paragraph, px, limit, letter_spacing, tab_size)
            }
        };
        for line in wrapped {
            let width = measure_line_width(font, &line, px, letter_spacing, tab_size);
            lines.push(PreparedTextLine { text: line, width });
        }
    }
    lines
}

fn style_for_index(
    request: &TextRenderRequest,
    index: usize,
    base_scale: f32,
) -> ResolvedTextStyle {
    let mut style = ResolvedTextStyle {
        bold: false,
        italic: false,
        underline: false,
        color: request.color,
        scale: base_scale.max(1.0),
        font: request.font.clone(),
        offset_x: 0.0,
        offset_y: 0.0,
    };
    for range in &request.rich_text {
        if index >= range.start && index < range.end {
            style.bold |= range.bold;
            style.italic |= range.italic;
            style.underline |= range.underline;
            if let Some([r, g, b, a]) = range.color {
                style.color = Color::rgba(r, g, b, a);
            }
            if let Some(bits) = range.size {
                style.scale = (base_scale * f32::from_bits(bits)).max(1.0);
            }
            if let Some(font) = &range.font {
                style.font = font.clone();
            }
            if let Some(bits) = range.offset_x {
                style.offset_x = f32::from_bits(bits);
            }
            if let Some(bits) = range.offset_y {
                style.offset_y = f32::from_bits(bits);
            }
        }
    }
    style
}

fn prepare_text_layout_uncached(request: &TextRenderRequest) -> Option<PreparedTextLayout> {
    if request.text.is_empty() {
        return Some(PreparedTextLayout {
            glyphs: Vec::new(),
            metrics: TextMetrics::default(),
            pixel_bounds: None,
        });
    }

    let font = load_font(&request.font)?;
    let preferred_scale = request.scale.max(1.0);
    let minimum_scale = request.min_scale.max(1.0).min(preferred_scale);
    let available_width = if request.bounds.w > 0.0 {
        Some((request.bounds.w - request.padding_x * 2.0).max(0.0))
    } else {
        None
    };
    let available_height = if request.bounds.h > 0.0 {
        Some((request.bounds.h - request.padding_y * 2.0).max(0.0))
    } else {
        None
    };
    let wrap_limit = if matches!(request.wrap, TextWrapMode::None) {
        None
    } else {
        available_width
    };

    let measure_for_scale = |scale: f32| {
        let px = scale.max(1.0);
        let line_metrics = line_metrics_for(&font, px);
        let base_line_height = line_metrics
            .new_line_size
            .max((line_metrics.ascent - line_metrics.descent).abs())
            .max(px);
        let line_advance = (base_line_height * request.line_spacing.max(0.1)).max(1.0);
        let lines = layout_lines_for(
            &font,
            &request.text,
            px,
            request.wrap,
            wrap_limit,
            request.letter_spacing,
            request.tab_size,
        );
        let width = lines.iter().map(|line| line.width).fold(0.0f32, f32::max);
        let height = if lines.is_empty() {
            0.0
        } else {
            base_line_height + line_advance * (lines.len().saturating_sub(1) as f32)
        };
        (
            lines,
            width.max(0.0),
            height.max(0.0),
            line_metrics,
            base_line_height,
            line_advance,
        )
    };

    let fits = |width: f32, height: f32| -> bool {
        match request.text_scale {
            TextScaleMode::None => true,
            TextScaleMode::Fit => {
                available_width.is_none_or(|limit| width <= limit + 0.5)
                    && available_height.is_none_or(|limit| height <= limit + 0.5)
            }
            TextScaleMode::FitWidth => available_width.is_none_or(|limit| width <= limit + 0.5),
            TextScaleMode::FitHeight => available_height.is_none_or(|limit| height <= limit + 0.5),
        }
    };

    let mut measured = measure_for_scale(preferred_scale);
    let mut used_scale = preferred_scale;
    if !matches!(request.text_scale, TextScaleMode::None)
        && (available_width.is_some() || available_height.is_some())
        && !fits(measured.1, measured.2)
    {
        let mut low = minimum_scale;
        let mut high = preferred_scale;
        let mut best_scale = minimum_scale;
        let mut best_measured = measure_for_scale(minimum_scale);
        if fits(best_measured.1, best_measured.2) {
            best_scale = minimum_scale;
            for _ in 0..10 {
                let mid = (low + high) * 0.5;
                let candidate = measure_for_scale(mid);
                if fits(candidate.1, candidate.2) {
                    best_scale = mid;
                    best_measured = candidate;
                    low = mid;
                } else {
                    high = mid;
                }
            }
        }
        used_scale = best_scale;
        measured = best_measured;
    }

    let (lines, block_width, block_height, line_metrics, base_line_height, line_advance) = measured;
    let padded_origin_x = request.bounds.x + request.padding_x.max(0.0);
    let padded_origin_y = request.bounds.y + request.padding_y.max(0.0);
    let content_box_width = available_width.unwrap_or(block_width);
    let content_box_height = available_height.unwrap_or(block_height);
    let start_y = padded_origin_y
        + match request.align_y {
            TextAlignY::Top => 0.0,
            TextAlignY::Center => (content_box_height - block_height) * 0.5,
            TextAlignY::Bottom => content_box_height - block_height,
        }
        .max(0.0);

    let mut glyphs = Vec::new();
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut letter_bounds = Vec::new();
    let spacing = request.letter_spacing;
    let _px = used_scale.max(1.0);

    for (line_index, line) in lines.iter().enumerate() {
        let line_start_x = padded_origin_x
            + match request.align_x {
                TextAlignX::Left => 0.0,
                TextAlignX::Center => (content_box_width - line.width) * 0.5,
                TextAlignX::Right => content_box_width - line.width,
            }
            .max(0.0);
        let baseline_y = start_y + line_metrics.ascent + line_advance * line_index as f32;
        let mut pen_x = 0.0f32;
        let mut previous = None;

        for (char_index, ch) in line.text.chars().enumerate() {
            let global_index = glyphs.len();
            let style = style_for_index(request, global_index, used_scale);
            let override_font = if style.font == request.font {
                None
            } else {
                load_font(&style.font)
            };
            let glyph_font = override_font.as_deref().unwrap_or(&font);
            let glyph_px = style.scale.max(1.0);
            if char_index > 0 {
                pen_x += spacing;
            }
            if let Some(prev) = previous {
                pen_x += horizontal_kern(glyph_font, prev, ch, glyph_px);
            }
            let render_ch = if ch == '\t' { ' ' } else { ch };
            let metrics = glyph_font.metrics(render_ch, glyph_px);
            let advance_width = if ch == '\t' {
                metrics.advance_width * normalize_tab_size(request.tab_size)
            } else {
                metrics.advance_width
            };
            let italic_slant = if style.italic { glyph_px * 0.18 } else { 0.0 };
            let cell_x = line_start_x + pen_x + style.offset_x;
            let cell_y = start_y + line_advance * line_index as f32 + style.offset_y;
            let cell_w = advance_width.max(0.0);
            let glyph_x = line_start_x + pen_x + metrics.xmin as f32 + style.offset_x;
            let glyph_y = baseline_y - metrics.height as f32 - metrics.ymin as f32 + style.offset_y;
            let bounds = Rect {
                x: glyph_x,
                y: glyph_y,
                w: metrics.width as f32 + italic_slant + if style.bold { 1.0 } else { 0.0 },
                h: metrics.height as f32,
            };
            letter_bounds.push(Rect {
                x: cell_x,
                y: cell_y,
                w: cell_w,
                h: base_line_height.max(1.0),
            });
            min_x = min_x.min(bounds.x.floor());
            min_y = min_y.min(bounds.y.floor());
            max_x = max_x.max((bounds.x + bounds.w).ceil());
            max_y = max_y.max((bounds.y + bounds.h).ceil());
            glyphs.push(PreparedGlyph {
                ch: render_ch,
                x: glyph_x,
                y: glyph_y,
                style,
                bounds,
            });
            pen_x += advance_width;
            previous = Some(ch);
        }
    }

    let pixel_bounds = if glyphs.is_empty() || !min_x.is_finite() || !min_y.is_finite() {
        None
    } else {
        Some((min_x, min_y, max_x.max(min_x + 1.0), max_y.max(min_y + 1.0)))
    };

    let mut metrics = TextMetrics {
        width: pixel_bounds
            .map(|(min_x, _, max_x, _)| (max_x - min_x).max(0.0))
            .unwrap_or(block_width),
        height: pixel_bounds
            .map(|(_, min_y, _, max_y)| (max_y - min_y).max(0.0))
            .unwrap_or(block_height),
        used_scale,
        line_count: lines.len(),
        letter_bounds,
    };
    if request.stretch_width > 0.0 && request.stretch_height > 0.0 {
        metrics.width = request.stretch_width;
        metrics.height = request.stretch_height;
    }

    Some(PreparedTextLayout {
        glyphs,
        metrics,
        pixel_bounds,
    })
}

fn prepare_text_layout(request: &TextRenderRequest) -> Option<Arc<PreparedTextLayout>> {
    let cache_key = text_sprite_cache_key(request);
    if let Ok(mut cache) = text_layout_cache().lock()
        && let Some(layout) = cache.get(&cache_key)
    {
        return Some(layout);
    }

    let layout = Arc::new(prepare_text_layout_uncached(request)?);
    if let Ok(mut cache) = text_layout_cache().lock() {
        // Even an empty layout takes some space.
        let letters = layout.glyphs.len() + 16;
        cache.insert(cache_key, layout.clone(), letters);
    }
    Some(layout)
}

pub(crate) fn measure_text(request: &TextRenderRequest) -> Option<TextMetrics> {
    if cfg!(target_os = "emscripten") {
        let line_count = request.text.lines().count().max(1);
        let widest_line = request
            .text
            .lines()
            .map(|line| {
                line.chars()
                    .map(|ch| {
                        if ch == '\t' {
                            normalize_tab_size(request.tab_size)
                        } else {
                            1.0
                        }
                    })
                    .sum::<f32>()
            })
            .fold(0.0f32, f32::max);
        let used_scale = request.scale.max(1.0);
        Some(TextMetrics {
            width: widest_line * used_scale * 0.6,
            height: line_count as f32 * used_scale * request.line_spacing.max(0.1),
            used_scale,
            line_count,
            letter_bounds: Vec::new(),
        })
    } else {
        Some(prepare_text_layout(request)?.metrics.clone())
    }
}

pub(crate) fn text_letter_bounds(request: &TextRenderRequest) -> Vec<Rect> {
    if cfg!(target_os = "emscripten") {
        return Vec::new();
    }
    prepare_text_layout(request)
        .map(|layout| layout.metrics.letter_bounds.clone())
        .unwrap_or_default()
}

fn blend_text_alpha(source: f32, destination: f32) -> f32 {
    source + destination * (1.0 - source)
}

fn blend_text_pixel(image: &mut RgbaImage, x: u32, y: u32, source: [u8; 4]) {
    let destination = image.get_pixel(x, y).0;
    if destination[3] == 0 || source[3] == 255 {
        // Letters rarely overlap, so this is nearly every pixel.
        image.put_pixel(x, y, Rgba(source));
        return;
    }
    let source_alpha = source[3] as f32 / 255.0;
    let destination_alpha = destination[3] as f32 / 255.0;
    let output_alpha = blend_text_alpha(source_alpha, destination_alpha);
    if output_alpha <= f32::EPSILON {
        return;
    }
    let channel = |index: usize| {
        ((source[index] as f32 * source_alpha
            + destination[index] as f32 * destination_alpha * (1.0 - source_alpha))
            / output_alpha)
            .round() as u8
    };
    image.put_pixel(
        x,
        y,
        Rgba([
            channel(0),
            channel(1),
            channel(2),
            (output_alpha * 255.0).round() as u8,
        ]),
    );
}

/// Averages blocks of 2×2 pixels, weighing colors by their alpha.
fn halve_text_image(source: &RgbaImage) -> RgbaImage {
    let (width, height) = (source.width() / 2, source.height() / 2);
    let mut output = RgbaImage::new(width, height);
    if output.is_empty() {
        return output;
    }
    let row_bytes = width as usize * 4;
    let rows = source.as_raw().chunks_exact(row_bytes * 4);
    for (output, rows) in output.chunks_exact_mut(row_bytes).zip(rows) {
        let (top, bottom) = rows.split_at(row_bytes * 2);
        let blocks = top.as_chunks::<8>().0.iter().zip(bottom.as_chunks::<8>().0);
        for (output, (top, bottom)) in output.as_chunks_mut::<4>().0.iter_mut().zip(blocks) {
            // Most blocks are outside the letters or well within them.
            let (upper, lower) = (u64::from_ne_bytes(*top), u64::from_ne_bytes(*bottom));
            if upper | lower == 0 {
                continue;
            }
            if upper == lower && upper == upper.rotate_left(32) {
                output.copy_from_slice(&top[..4]);
                continue;
            }
            *output = average_text_pixels(
                [
                    [top[0], top[1], top[2]],
                    [top[4], top[5], top[6]],
                    [bottom[0], bottom[1], bottom[2]],
                    [bottom[4], bottom[5], bottom[6]],
                ],
                [top[3], top[7], bottom[3], bottom[7]],
            );
        }
    }
    output
}

fn average_text_pixels(colors: [[u8; 3]; 4], alphas: [u8; 4]) -> [u8; 4] {
    let total: u32 = alphas.iter().map(|alpha| u32::from(*alpha)).sum();
    let alpha = ((total + 2) / 4) as u8;
    if total == 0 {
        return [0; 4];
    }
    let mut visible = colors.iter().zip(alphas).filter(|(_, alpha)| *alpha != 0);
    // Text usually has one color, which is then the average too.
    let first = visible.next().map_or([0; 3], |(color, _)| *color);
    let [r, g, b] = if visible.all(|(color, _)| *color == first) {
        first
    } else {
        let weights = alphas.map(|alpha| f32::from(alpha) / 255.0);
        let total: f32 = weights.iter().sum();
        std::array::from_fn(|channel| {
            let sum: f32 = colors
                .iter()
                .zip(weights)
                .map(|(c, w)| f32::from(c[channel]) * w)
                .sum();
            (sum / total).round() as u8
        })
    };
    [r, g, b, alpha]
}

/// How a glyph covers pixels: its metrics at the size it is laid out with and
/// at the size of the mask, and the mask.
struct GlyphMask {
    layout: fontdue::Metrics,
    metrics: fontdue::Metrics,
    coverage: Vec<u8>,
}

/// Font, character, size and samples per pixel along an axis.
type GlyphMaskKey = (FontHandle, char, u32, u32);

/// The mask of a glyph, from the glyphs drawn recently if it is one of them,
/// as texts that change mostly use the same few.
fn glyph_mask(font: &Font, source: &FontHandle, ch: char, px: f32, samples: u32) -> Arc<GlyphMask> {
    static CACHE: OnceLock<
        Mutex<crate::generation_cache::GenerationCache<GlyphMaskKey, Arc<GlyphMask>>>,
    > = OnceLock::new();
    let cache = CACHE.get_or_init(|| {
        Mutex::new(crate::generation_cache::GenerationCache::new(
            GLYPH_MASK_CACHE_BYTES,
        ))
    });
    let key = (source.clone(), ch, px.to_bits(), samples);
    if let Ok(mut cache) = cache.lock()
        && let Some(mask) = cache.get(&key)
    {
        return mask;
    }
    let (metrics, coverage) = font.rasterize(ch, px * samples as f32);
    let layout = if samples == 1 {
        metrics
    } else {
        font.metrics(ch, px)
    };
    let bytes = coverage.len() + 256;
    let mask = Arc::new(GlyphMask {
        layout,
        metrics,
        coverage,
    });
    if let Ok(mut cache) = cache.lock() {
        cache.insert(key, mask.clone(), bytes);
    }
    mask
}

/// What the letters of a text are drawn on, some samples per pixel.
struct TextCanvas<'a> {
    request: &'a TextRenderRequest,
    layout: &'a PreparedTextLayout,
    font: &'a Font,
    left: f32,
    top: f32,
    border: u32,
    supersample: u32,
    width: u32,
    height: u32,
    /// Whether two samples along each axis become one pixel.
    halve: bool,
}

impl TextCanvas<'_> {
    fn has_one_color(&self) -> bool {
        self.request.color.a != 0
            && self
                .request
                .rich_text
                .iter()
                .all(|range| range.color.is_none())
    }

    /// The same image as [`Self::draw_in_colors`]. Only alpha differs between
    /// the pixels, so this works out just that.
    fn draw_in_one_color(&self) -> RgbaImage {
        let width = self.width as usize;
        let mut alphas = vec![0u8; width * self.height as usize];
        self.draw_glyphs(|x, y, [.., source]| {
            let alpha = &mut alphas[y as usize * width + x as usize];
            *alpha = if *alpha == 0 || source == 255 {
                source
            } else {
                let [source, destination] = [source, *alpha].map(|alpha| f32::from(alpha) / 255.0);
                (blend_text_alpha(source, destination) * 255.0).round() as u8
            };
        });
        let (mut width, mut height) = (self.width, self.height);
        if self.halve {
            (width, height) = (width / 2, height / 2);
            alphas = halve_alphas(&alphas, width as usize);
        }
        let Color { r, g, b, .. } = self.request.color;
        let extend = !matches!(self.request.antialiasing, TextAntialiasing::Off);
        let mut image = RgbaImage::new(width, height);
        for (pixel, alpha) in image.as_chunks_mut::<4>().0.iter_mut().zip(alphas) {
            if extend || alpha != 0 {
                *pixel = [r, g, b, alpha];
            }
        }
        image
    }

    fn draw_in_colors(&self) -> RgbaImage {
        let mut image = RgbaImage::new(self.width, self.height);
        self.draw_glyphs(|x, y, color| blend_text_pixel(&mut image, x, y, color));
        if self.halve {
            image = halve_text_image(&image);
        }
        if !matches!(self.request.antialiasing, TextAntialiasing::Off) {
            extend_glyph_colors(&mut image, self.request);
        }
        image
    }

    /// Call `blend` for the samples that letters and underlines cover.
    fn draw_glyphs(&self, mut blend: impl FnMut(u32, u32, [u8; 4])) {
        for glyph in &self.layout.glyphs {
            let px = glyph.style.scale.max(1.0);
            let override_font = if glyph.style.font == self.request.font {
                None
            } else {
                load_font(&glyph.style.font)
            };
            let glyph_font = override_font.as_deref().unwrap_or(self.font);
            let mask = glyph_mask(
                glyph_font,
                &glyph.style.font,
                glyph.ch,
                px,
                self.supersample,
            );
            let GlyphMask {
                layout: layout_metrics,
                metrics,
                coverage: bitmap,
            } = &*mask;
            let glyph_origin_x = glyph.x - layout_metrics.xmin as f32;
            let glyph_baseline_y =
                glyph.y + layout_metrics.height as f32 + layout_metrics.ymin as f32;
            let base_x = ((glyph_origin_x - self.left) * self.supersample as f32
                + metrics.xmin as f32)
                .round() as i32
                + (self.border * self.supersample) as i32;
            let top_y = ((glyph_baseline_y - self.top) * self.supersample as f32
                - metrics.height as f32
                - metrics.ymin as f32)
                .round() as i32
                + (self.border * self.supersample) as i32;
            let passes = if glyph.style.bold { 2 } else { 1 };
            let color = glyph.style.color;
            for pass in 0..passes {
                for gy in 0..metrics.height {
                    let ty = top_y + gy as i32;
                    if ty < 0 || ty >= self.height as i32 {
                        continue;
                    }
                    let slant = if glyph.style.italic {
                        ((metrics.height - gy) as f32 * 0.18).round() as i32
                    } else {
                        0
                    };
                    let left = base_x + pass * self.supersample as i32 + slant;
                    // The part of the row that is inside the image.
                    let columns = (-left).clamp(0, metrics.width as i32) as usize
                        ..(self.width as i32 - left).clamp(0, metrics.width as i32) as usize;
                    let row = &bitmap[gy * metrics.width..][..metrics.width];
                    for gx in columns {
                        let coverage = if matches!(self.request.antialiasing, TextAntialiasing::Off)
                        {
                            if row[gx] >= 128 { 255 } else { 0 }
                        } else {
                            row[gx]
                        };
                        let alpha = modulate_alpha(coverage, color.a);
                        if alpha != 0 {
                            blend(
                                (left + gx as i32) as u32,
                                ty as u32,
                                [color.r, color.g, color.b, alpha],
                            );
                        }
                    }
                }
            }
            if glyph.style.underline {
                let y = (top_y + metrics.height as i32 + self.supersample as i32)
                    .clamp(0, self.height as i32 - 1);
                let end_x = (base_x + (glyph.bounds.w * self.supersample as f32).ceil() as i32)
                    .min(self.width as i32);
                for underline_y in y..(y + self.supersample as i32).min(self.height as i32) {
                    for x in base_x.max(0)..end_x {
                        blend(
                            x as u32,
                            underline_y as u32,
                            [
                                glyph.style.color.r,
                                glyph.style.color.g,
                                glyph.style.color.b,
                                glyph.style.color.a,
                            ],
                        );
                    }
                }
            }
        }
    }
}

/// Averages blocks of 2×2, for rows of `width` averages.
fn halve_alphas(alphas: &[u8], width: usize) -> Vec<u8> {
    let mut output = Vec::with_capacity(alphas.len() / 4);
    for rows in alphas.chunks_exact(width * 4) {
        let (top, bottom) = rows.split_at(width * 2);
        let pairs = top.as_chunks::<2>().0.iter().zip(bottom.as_chunks::<2>().0);
        output.extend(pairs.map(|(top, bottom)| {
            let sum =
                u16::from(top[0]) + u16::from(top[1]) + u16::from(bottom[0]) + u16::from(bottom[1]);
            ((sum + 2) / 4) as u8
        }));
    }
    output
}

pub(crate) fn rasterize_text_sprite(request: &TextRenderRequest) -> Option<RasterizedTextSprite> {
    let local = local_text_sprite_request(request);
    let mut sprite = rasterize_local_text_sprite(&local)?;
    sprite.dest.x += request.bounds.x;
    sprite.dest.y += request.bounds.y;
    if sprite.filter == TextureFilter::Nearest || !text_is_rotated(request) {
        sprite.dest.x = sprite.dest.x.round();
        sprite.dest.y = sprite.dest.y.round();
    }
    sprite.pivot = request.pivot;
    sprite.rotation = request.rotation;
    Some(sprite)
}

fn rasterize_local_text_sprite(request: &TextRenderRequest) -> Option<RasterizedTextSprite> {
    if cfg!(target_os = "emscripten") {
        return None;
    }

    let cache_key = text_sprite_cache_key(request);
    if let Ok(mut cache) = text_sprite_cache().lock() {
        if let Some(sprite) = cache.get(&cache_key) {
            return Some(RasterizedTextSprite {
                image: sprite.image.clone(),
                dest: sprite.dest,
                pivot: sprite.pivot,
                rotation: sprite.rotation,
                filter: sprite.filter,
            });
        }
    }

    let layout = prepare_text_layout(request)?;
    let (min_x, min_y, max_x, max_y) = layout.pixel_bounds?;
    let font = load_font(&request.font)?;
    let stretched = request.stretch_width > 0.0 && request.stretch_height > 0.0;
    let rotated = text_is_rotated(request);
    let border = u32::from(rotated && !stretched);
    let width = (max_x - min_x).ceil().max(1.0) as u32 + border * 2;
    let height = (max_y - min_y).ceil().max(1.0) as u32 + border * 2;
    let supersample = match request.antialiasing {
        TextAntialiasing::High => 2u32,
        TextAntialiasing::Off | TextAntialiasing::Standard => 1u32,
    };
    let canvas = TextCanvas {
        request,
        layout: &layout,
        font: &font,
        left: min_x,
        top: min_y,
        border,
        supersample,
        width: width * supersample,
        height: height * supersample,
        halve: supersample > 1 && !rotated && !stretched,
    };
    let text_image = if canvas.has_one_color() {
        canvas.draw_in_one_color()
    } else {
        canvas.draw_in_colors()
    };
    let filter = if matches!(request.antialiasing, TextAntialiasing::Off) {
        TextureFilter::Nearest
    } else {
        TextureFilter::Linear
    };

    let sprite = RasterizedTextSprite {
        image: Arc::new(text_image),
        dest: Rect {
            x: min_x - border as f32,
            y: min_y - border as f32,
            w: if stretched {
                request.stretch_width.max(1.0)
            } else {
                width as f32
            },
            h: if stretched {
                request.stretch_height.max(1.0)
            } else {
                height as f32
            },
        },
        pivot: request.pivot,
        rotation: request.rotation,
        filter,
    };

    if let Ok(mut cache) = text_sprite_cache().lock() {
        let bytes = sprite.image.as_raw().len() + 512;
        cache.insert(
            cache_key,
            CachedRasterizedTextSprite {
                image: sprite.image.clone(),
                dest: sprite.dest,
                pivot: sprite.pivot,
                rotation: sprite.rotation,
                filter: sprite.filter,
            },
            bytes,
        );
    }

    Some(sprite)
}

// Linear samplers interpolate straight RGBA. Give transparent texels beside
// a glyph its RGB so that interpolation doesn't darken the outline.
fn extend_glyph_colors(image: &mut RgbaImage, request: &TextRenderRequest) {
    if request.rich_text.iter().all(|range| range.color.is_none()) {
        for pixel in image.pixels_mut().filter(|pixel| pixel[3] == 0) {
            pixel.0 = [request.color.r, request.color.g, request.color.b, 0];
        }
        return;
    }
    for y in 0..image.height() {
        for x in 0..image.width() {
            if image.get_pixel(x, y)[3] != 0 {
                continue;
            }
            let mut closest = [0; 4];
            for ny in y.saturating_sub(1)..=(y + 1).min(image.height() - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(image.width() - 1) {
                    let neighbor = image.get_pixel(nx, ny).0;
                    if neighbor[3] > closest[3] {
                        closest = neighbor;
                    }
                }
            }
            if closest[3] != 0 {
                closest[3] = 0;
                image.put_pixel(x, y, Rgba(closest));
            }
        }
    }
}

fn blend(dest: &mut [u8], src: Color) {
    if src.a == 255 {
        dest.copy_from_slice(&[src.r, src.g, src.b, 255]);
        return;
    }
    if src.a == 0 {
        return;
    }
    // Integer source-over. The weights sum to 255, so the rounded
    // numerator fits in u16 even for two full-intensity channels.
    let alpha = src.a as u16;
    let inverse = 255 - alpha;
    let mix = |from: u8, to: u8| ((from as u16 * alpha + to as u16 * inverse + 127) / 255) as u8;
    dest[0] = mix(src.r, dest[0]);
    dest[1] = mix(src.g, dest[1]);
    dest[2] = mix(src.b, dest[2]);
    dest[3] = mix(255, dest[3]);
}

fn modulate_alpha(mask: u8, alpha: u8) -> u8 {
    ((mask as u16 * alpha as u16 + 127) / 255) as u8
}

fn rotate_local(x: f32, y: f32, rotation: f32) -> (f32, f32) {
    let cos_r = rotation.cos();
    let sin_r = rotation.sin();
    (x * cos_r - y * sin_r, x * sin_r + y * cos_r)
}

/// The left, top, right and bottom of the pixels in `screen` whose center is in `rect`.
pub(crate) fn covered_pixels(rect: Rect, screen: [i32; 4]) -> [i32; 4] {
    let along = |start: f32, end: f32, first: i32, last: i32| {
        let from = spans::first_inside(first, last, start, |px| px as f32 + 0.5 >= start);
        let to = spans::first_inside(from, last, end, |px| px as f32 + 0.5 > end);
        (from, to)
    };
    let (left, right) = along(rect.x, rect.x + rect.w, screen[0], screen[2]);
    let (top, bottom) = along(rect.y, rect.y + rect.h, screen[1], screen[3]);
    [left, top, right, bottom]
}

fn world_point(x: f32, y: f32, pivot_x: f32, pivot_y: f32, rotation: f32) -> Vec2 {
    let local_x = x - pivot_x;
    let local_y = y - pivot_y;
    let (rx, ry) = rotate_local(local_x, local_y, rotation);
    Vec2 {
        x: pivot_x + rx,
        y: pivot_y + ry,
    }
}

pub(crate) fn rotated_rect_corners(bounds: Rect, pivot: Vec2, rotation: f32) -> [Vec2; 4] {
    let Rect { x, y, w, h } = bounds;
    if rotation.abs() <= 0.0001 {
        return [
            Vec2 { x, y },
            Vec2 { x: x + w, y },
            Vec2 { x: x + w, y: y + h },
            Vec2 { x, y: y + h },
        ];
    }
    let (sin, cos) = rotation.sin_cos();
    let rotate = |x, y| {
        let dx = x - pivot.x;
        let dy = y - pivot.y;
        Vec2 {
            x: pivot.x + dx * cos - dy * sin,
            y: pivot.y + dx * sin + dy * cos,
        }
    };
    [
        rotate(x, y),
        rotate(x + w, y),
        rotate(x + w, y + h),
        rotate(x, y + h),
    ]
}

fn bounds_from_points(points: &[Vec2]) -> Rect {
    let min_x = points
        .iter()
        .map(|point| point.x)
        .fold(f32::INFINITY, f32::min);
    let max_x = points
        .iter()
        .map(|point| point.x)
        .fold(f32::NEG_INFINITY, f32::max);
    let min_y = points
        .iter()
        .map(|point| point.y)
        .fold(f32::INFINITY, f32::min);
    let max_y = points
        .iter()
        .map(|point| point.y)
        .fold(f32::NEG_INFINITY, f32::max);
    Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

fn rect_intersects_viewport(bounds: Rect, width: u32, height: u32) -> bool {
    bounds.x < width as f32
        && bounds.x + bounds.w > 0.0
        && bounds.y < height as f32
        && bounds.y + bounds.h > 0.0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DirtyBounds {
    pub(crate) x: u32,
    pub(crate) y: u32,
    pub(crate) w: u32,
    pub(crate) h: u32,
}

fn command_bounds(command: &DrawCommand) -> Option<Rect> {
    match command {
        #[cfg(not(target_os = "emscripten"))]
        DrawCommand::Canvas(canvas) => {
            let first = canvas.vertices.first()?;
            let (mut left, mut top, mut right, mut bottom) = (
                first.position[0],
                first.position[1],
                first.position[0],
                first.position[1],
            );
            for vertex in &canvas.vertices[1..] {
                left = left.min(vertex.position[0]);
                top = top.min(vertex.position[1]);
                right = right.max(vertex.position[0]);
                bottom = bottom.max(vertex.position[1]);
            }
            Some(Rect {
                x: left,
                y: top,
                w: right - left,
                h: bottom - top,
            })
        }
        DrawCommand::Rect {
            x,
            y,
            w,
            h,
            rotation,
            offset,
            ..
        } => {
            if *w <= 0.0 || *h <= 0.0 {
                return None;
            }
            let pivot = Vec2 {
                x: *x + *w * offset.x,
                y: *y + *h * offset.y,
            };
            Some(bounds_from_points(&rotated_rect_corners(
                Rect {
                    x: *x,
                    y: *y,
                    w: *w,
                    h: *h,
                },
                pivot,
                *rotation,
            )))
        }
        DrawCommand::RoundedRect {
            bounds,
            pivot,
            rotation,
            ..
        } => Some(bounds_from_points(&rotated_rect_corners(
            *bounds, *pivot, *rotation,
        ))),
        DrawCommand::Triangle { a, b, c, .. } => Some(bounds_from_points(&[*a, *b, *c])),
        DrawCommand::Circle { center, radius, .. } => {
            if *radius <= 0.0 {
                return None;
            }
            Some(Rect {
                x: center.x - *radius,
                y: center.y - *radius,
                w: radius * 2.0,
                h: radius * 2.0,
            })
        }
        DrawCommand::Image {
            dest,
            rotation,
            pivot,
            ..
        } => {
            if dest.w <= 0.0 || dest.h <= 0.0 {
                return None;
            }
            Some(bounds_from_points(&rotated_rect_corners(
                *dest, *pivot, *rotation,
            )))
        }
        DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_) | DrawCommand::Clip(_) => None,
        DrawCommand::Text(request) => {
            if request.bounds.w <= 0.0 || request.bounds.h <= 0.0 {
                return Some(request.bounds);
            }
            Some(bounds_from_points(&rotated_rect_corners(
                request.bounds,
                request.pivot,
                request.rotation,
            )))
        }
    }
}

pub(crate) fn commands_dirty_bounds<'a>(
    commands: impl IntoIterator<Item = &'a DrawCommand>,
    viewport: (u32, u32),
) -> Option<DirtyBounds> {
    let (width, height) = viewport;
    if width == 0 || height == 0 {
        return None;
    }

    let mut min_x = width as i32;
    let mut min_y = height as i32;
    let mut max_x = 0i32;
    let mut max_y = 0i32;
    let mut found = false;

    for command in commands {
        let Some(bounds) = command_bounds(command) else {
            continue;
        };
        if !rect_intersects_viewport(bounds, width, height) {
            continue;
        }
        let left = bounds.x.floor().max(0.0) as i32;
        let top = bounds.y.floor().max(0.0) as i32;
        let right = (bounds.x + bounds.w).ceil().min(width as f32) as i32;
        let bottom = (bounds.y + bounds.h).ceil().min(height as f32) as i32;
        if right <= left || bottom <= top {
            continue;
        }
        min_x = min_x.min(left);
        min_y = min_y.min(top);
        max_x = max_x.max(right);
        max_y = max_y.max(bottom);
        found = true;
    }

    found.then_some(DirtyBounds {
        x: min_x as u32,
        y: min_y as u32,
        w: (max_x - min_x) as u32,
        h: (max_y - min_y) as u32,
    })
}

pub(crate) fn translate_command(command: DrawCommand, dx: f32, dy: f32) -> DrawCommand {
    match command {
        DrawCommand::Clip(clip) => DrawCommand::Clip(clip.map(|clip| Rect {
            x: clip.x + dx,
            y: clip.y + dy,
            ..clip
        })),
        #[cfg(not(target_os = "emscripten"))]
        DrawCommand::Canvas(mut canvas) => {
            for vertex in &mut canvas.vertices {
                vertex.position[0] += dx;
                vertex.position[1] += dy;
                vertex.position[2] += dx;
                vertex.position[3] += dy;
            }
            DrawCommand::Canvas(canvas)
        }
        DrawCommand::Rect {
            x,
            y,
            w,
            h,
            rotation,
            offset,
            color,
            shader,
        } => DrawCommand::Rect {
            x: x + dx,
            y: y + dy,
            w,
            h,
            rotation,
            offset,
            color,
            shader,
        },
        DrawCommand::RoundedRect {
            bounds,
            pivot,
            rotation,
            color,
            radius,
        } => DrawCommand::RoundedRect {
            bounds: Rect {
                x: bounds.x + dx,
                y: bounds.y + dy,
                ..bounds
            },
            pivot: Vec2 {
                x: pivot.x + dx,
                y: pivot.y + dy,
            },
            rotation,
            color,
            radius,
        },
        DrawCommand::Triangle {
            a,
            b,
            c,
            color,
            shader,
        } => DrawCommand::Triangle {
            a: Vec2 {
                x: a.x + dx,
                y: a.y + dy,
            },
            b: Vec2 {
                x: b.x + dx,
                y: b.y + dy,
            },
            c: Vec2 {
                x: c.x + dx,
                y: c.y + dy,
            },
            color,
            shader,
        },
        DrawCommand::Circle {
            center,
            radius,
            color,
            shader,
        } => DrawCommand::Circle {
            center: Vec2 {
                x: center.x + dx,
                y: center.y + dy,
            },
            radius,
            color,
            shader,
        },
        DrawCommand::Image {
            image,
            dest,
            source,
            rotation,
            pivot,
            tint,
            filter,
            shader,
        } => DrawCommand::Image {
            image,
            dest: Rect {
                x: dest.x + dx,
                y: dest.y + dy,
                ..dest
            },
            source,
            rotation,
            pivot: Vec2 {
                x: pivot.x + dx,
                y: pivot.y + dy,
            },
            tint,
            filter,
            shader,
        },
        DrawCommand::Mesh3D(command) => DrawCommand::Mesh3D(command),
        DrawCommand::Particles3D(command) => DrawCommand::Particles3D(command),
        DrawCommand::Text(mut request) => {
            request.bounds.x += dx;
            request.bounds.y += dy;
            request.pivot.x += dx;
            request.pivot.y += dy;
            DrawCommand::Text(request)
        }
    }
}

pub(crate) fn command_intersects_viewport(command: &DrawCommand, width: u32, height: u32) -> bool {
    if width == 0 || height == 0 {
        return false;
    }
    if matches!(
        command,
        DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
    ) {
        // Mesh bounds are projected in the backend preparation pass. Frustum
        // rejection there is both tighter and cheaper than fabricating a 2D
        // world-space rectangle here.
        return true;
    }

    let Some(bounds) = command_bounds(command) else {
        return false;
    };
    if matches!(command, DrawCommand::Text(request) if request.bounds.w <= 0.0 || request.bounds.h <= 0.0)
    {
        // Content-sized text computes its real sprite bounds during layout/rasterization,
        // so pre-layout culling cannot safely reject it here.
        return true;
    }

    rect_intersects_viewport(bounds, width, height)
}

fn perspective_correct_weights(
    vertices: &[crate::render3d::ProjectedVertex; 3],
    barycentric: [f32; 3],
) -> Option<[f32; 3]> {
    let mut weights = [0.0; 3];
    let mut denominator = 0.0;
    for corner in 0..3 {
        let clip_w = vertices[corner].clip_position[3];
        if clip_w.abs() <= f32::EPSILON || !clip_w.is_finite() {
            return None;
        }
        weights[corner] = barycentric[corner] / clip_w;
        denominator += weights[corner];
    }
    if denominator.abs() <= f32::EPSILON || !denominator.is_finite() {
        return None;
    }
    for weight in &mut weights {
        *weight /= denominator;
    }
    Some(weights)
}

pub(crate) struct SoftwareRenderer {
    opaque_cache: opaque_cache::Cache,
    /// Environment3D shadow colour, linear RGB (black: plain shadows).
    shadow_tint_3d: [f32; 3],
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Pixels 2D drawing may touch: left, top, right, bottom.
    clip: [i32; 4],
    shader_registers: Vec<u32>,
    depth: Vec<f32>,
    /// Whether `depth` belongs to the frame being drawn.
    depth_is_current: bool,
    three_d_aa_scratch: Vec<u8>,
    three_d_aa_bounds: Option<(u32, u32, u32, u32)>,
    antialiasing: Antialiasing,
    light_cache: crate::lighting::LightMapCache,
    environment_cache_key: Option<crate::environment3d::SoftwareEnvironmentCacheKey>,
    environment_cache_pixels: Vec<u8>,
    texture_alpha_cache: HashMap<usize, (std::sync::Weak<RgbaImage>, bool)>,
}

struct MeshFragment {
    shader: crate::shader::ShaderHandle,
    texture: Option<ImageHandle>,
    filter: TextureFilter,
}

struct PreparedTriangle {
    receives_shadows: bool,
    fragment: Option<Arc<MeshFragment>>,
    surface: crate::render3d::SurfaceShader,
    triangle: crate::render3d::ProjectedTriangle,
    texture: Option<Arc<RgbaImage>>,
    material: Option<Arc<SoftwarePbrMaterial>>,
    tint: [f32; 4],
    camera: crate::render3d::Vec3,
    environment: Option<Arc<crate::render3d::PbrEnvironment>>,
    ambient_occlusion: Option<crate::environment3d::AmbientOcclusion3D>,
    occluders: Arc<Vec<crate::render3d::AmbientOccluder3D>>,
    lit: bool,
    grid_frame: Option<crate::render3d::GridFrame3D>,
}

struct SoftwarePbrMaterial {
    material: Arc<crate::mesh::MeshMaterial>,
    base_color: Option<Arc<RgbaImage>>,
    normal: Option<SoftwarePbrTexture>,
    metallic_roughness: Option<SoftwarePbrTexture>,
    emissive: Option<SoftwarePbrTexture>,
}

struct SoftwarePbrTexture {
    image: Arc<RgbaImage>,
    solid: Option<[f32; 4]>,
}

impl SoftwarePbrTexture {
    fn new(image: Arc<RgbaImage>) -> Self {
        let solid = if image.width().saturating_mul(image.height()) <= 16 {
            let first = image.pixels().next().map(|pixel| pixel.0);
            first
                .filter(|first| image.pixels().all(|pixel| pixel.0 == *first))
                .map(|pixel| pixel.map(|value| value as f32 / 255.0))
        } else {
            None
        };
        Self { image, solid }
    }

    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        self.solid
            .unwrap_or_else(|| sample_software_texture(&self.image, uv))
    }

    fn is_flat_normal(&self) -> bool {
        self.solid.is_some_and(|sample| {
            (sample[0] - 128.0 / 255.0).abs() <= f32::EPSILON
                && (sample[1] - 128.0 / 255.0).abs() <= f32::EPSILON
                && (sample[2] - 1.0).abs() <= f32::EPSILON
        })
    }

    fn is_neutral_orm(&self) -> bool {
        self.solid
            .is_some_and(|sample| sample[1] == 1.0 && sample[2] == 1.0)
    }

    fn is_white_emissive(&self) -> bool {
        self.solid.is_some_and(|sample| sample[..3] == [1.0; 3])
    }
}

pub(crate) fn software_image_pixels(
    image: Option<&ImageHandle>,
) -> Result<Option<Arc<RgbaImage>>, String> {
    image
        .map(|image| {
            image
                .snapshot()
                .map(|snapshot| snapshot.into_parts().2)
                .map_err(|error| error.to_string())
        })
        .transpose()
}

pub(crate) fn sample_software_texture(texture: &RgbaImage, uv: [f32; 2]) -> [f32; 4] {
    if texture.width() == 0 || texture.height() == 0 {
        return [1.0; 4];
    }
    let x = (uv[0].rem_euclid(1.0) * texture.width().saturating_sub(1) as f32).round() as u32;
    // V repeats like U outside [0, 1] (tiled and box-mapped materials);
    // inside that range the long-standing edge mapping is kept.
    let v = if (0.0..=1.0).contains(&uv[1]) {
        uv[1]
    } else {
        uv[1].rem_euclid(1.0)
    };
    let y = ((1.0 - v) * texture.height().saturating_sub(1) as f32).round() as u32;
    texture.get_pixel(x, y).0.map(|value| value as f32 / 255.0)
}

struct TriangleEdge {
    origin: Vec2,
    dx: f32,
    dy: f32,
    max_corner_x: f32,
    max_corner_y: f32,
}

impl TriangleEdge {
    fn new(a: Vec2, b: Vec2, winding: f32) -> Self {
        let dx = (b.x - a.x) * winding;
        let dy = (b.y - a.y) * winding;
        Self {
            origin: a,
            dx,
            dy,
            max_corner_x: if dy > 0.0 { 1.0 } else { 0.0 },
            max_corner_y: if dx < 0.0 { 1.0 } else { 0.0 },
        }
    }

    fn distance(&self, x: f32, y: f32) -> f32 {
        (x - self.origin.x) * self.dy - (y - self.origin.y) * self.dx
    }

    fn minimum(&self, x: f32, y: f32) -> f32 {
        self.distance(x + (1.0 - self.max_corner_x), y + (1.0 - self.max_corner_y))
    }

    fn maximum(&self, x: f32, y: f32) -> f32 {
        self.distance(x + self.max_corner_x, y + self.max_corner_y)
    }

    /// About where the edge passes through a row.
    fn crossing(&self, y: f32) -> f32 {
        self.origin.x + (y - self.origin.y) * self.dx / self.dy
    }
}

/// The pixels of a row, out of `start..end`, that pass a test for all three edges.
/// The test also guesses where its result changes. Along a row the distance to an
/// edge only grows or only shrinks, so each edge cuts off one side.
fn triangle_span(
    edges: &[TriangleEdge; 3],
    start: i32,
    end: i32,
    test: impl Fn(&TriangleEdge, i32) -> (f32, bool),
) -> (i32, i32) {
    let (mut left, mut right) = (start, end);
    for edge in edges {
        let guess = test(edge, start).0;
        if edge.dy > 0.0 {
            left = spans::first_inside(left, right, guess, |px| test(edge, px).1);
        } else if edge.dy < 0.0 {
            right = spans::first_inside(left, right, guess, |px| !test(edge, px).1);
        } else if !test(edge, start).1 {
            return (start, start);
        }
    }
    (left, right.max(left))
}

impl SoftwareRenderer {
    pub(crate) fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            pixels: vec![0; width.max(1) as usize * height.max(1) as usize * 4],
            clip: [0, 0, i32::MAX, i32::MAX],
            shader_registers: Vec::new(),
            // Most NeoLOVE projects and editor panels only submit 2D commands.
            // Allocate the four-byte-per-pixel depth surface on the first 3D
            // frame instead of making every high-resolution renderer pay for it.
            depth: Vec::new(),
            depth_is_current: false,
            // The software 3D edge filter needs an immutable copy of the
            // framebuffer. Keep it lazy so established 2D-only projects do
            // not pay another four bytes per logical pixel.
            three_d_aa_scratch: Vec::new(),
            three_d_aa_bounds: None,
            antialiasing: Antialiasing::High,
            light_cache: crate::lighting::LightMapCache::default(),
            environment_cache_key: None,
            environment_cache_pixels: Vec::new(),
            texture_alpha_cache: HashMap::new(),
            opaque_cache: Default::default(),
            shadow_tint_3d: [0.0; 3],
        }
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixels
            .resize(self.width as usize * self.height as usize * 4, 0);
        // A future 3D frame recreates this at the new dimensions. Dropping it
        // here also releases an old high-resolution allocation when a project
        // switches back to a resized 2D viewport.
        self.opaque_cache = Default::default();
        self.depth = Vec::new();
        self.three_d_aa_scratch = Vec::new();
        self.three_d_aa_bounds = None;
        self.light_cache = crate::lighting::LightMapCache::default();
        self.environment_cache_key = None;
        self.environment_cache_pixels.clear();
    }

    pub(crate) fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Turn the premultiplied colors that drawing over transparency leaves into the
    /// straight ones that browsers expect.
    #[cfg(any(test, target_os = "emscripten"))]
    pub(crate) fn unpremultiply(&mut self) {
        spans::unpremultiply(self.pixels.as_chunks_mut::<4>().0);
    }

    #[cfg(not(target_os = "android"))]
    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        &mut self.pixels
    }

    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub(crate) fn set_antialiasing(&mut self, antialiasing: Antialiasing) {
        self.antialiasing = antialiasing;
        if matches!(antialiasing, Antialiasing::Off) {
            self.three_d_aa_scratch = Vec::new();
        }
    }

    #[cfg(target_os = "emscripten")]
    pub(crate) fn antialiasing(&self) -> Antialiasing {
        self.antialiasing
    }

    pub(crate) fn render(
        &mut self,
        platform: &SharedPlatformState,
        render_state: &SharedRenderState,
    ) -> Result<(), String> {
        let (
            commands,
            hud_start,
            lighting,
            lights,
            occluders,
            lights_3d,
            reflection_probes_3d,
            environment,
            camera_3d,
        ) = {
            let mut state = render_state
                .lock()
                .map_err(|_| "render state lock poisoned".to_string())?;
            let commands = state.drain_without_remembering();
            let (lighting, lights, occluders) = state.take_lighting();
            let lights_3d = state.take_lights_3d();
            let reflection_probes_3d = state.take_reflection_probes_3d();
            let environment = state.environment_3d();
            let camera_3d = state.camera_3d();
            (
                commands,
                state.hud_start(),
                lighting,
                lights,
                occluders,
                lights_3d,
                reflection_probes_3d,
                environment,
                camera_3d,
            )
        };
        let (scene, hud) = split_hud_commands(&commands, hud_start);
        self.render_command_slice(
            platform,
            scene,
            &lights_3d,
            &reflection_probes_3d,
            Some((&environment, camera_3d)),
        )?;
        self.apply_lighting_pass(&lighting, &lights, &occluders);
        render_state
            .lock()
            .map_err(|_| "render state lock poisoned".to_string())?
            .apply_post_process(
                self.width as usize,
                self.height as usize,
                &mut self.pixels,
                if self.depth_is_current {
                    &self.depth
                } else {
                    &[]
                },
            )
            .map_err(|error| error.to_string())?;
        self.draw_2d_overlay(hud.iter())?;
        render_state
            .lock()
            .map_err(|_| "render state lock poisoned".to_string())?
            .remember_last_frame(Arc::new(commands));
        Ok(())
    }

    /// Composite the 2D light map over the current framebuffer. A no-op when
    /// lighting is disabled or has nothing to contribute.
    pub(crate) fn apply_lighting_pass(
        &mut self,
        config: &crate::lighting::LightConfig,
        lights: &[crate::lighting::Light],
        occluders: &[crate::lighting::Occluder],
    ) {
        crate::lighting::apply_lighting_cached(
            &mut self.pixels,
            self.width,
            self.height,
            config,
            lights,
            occluders,
            &mut self.light_cache,
        );
    }

    pub(crate) fn apply_post_process_pass(
        &mut self,
        render_state: &SharedRenderState,
    ) -> Result<(), String> {
        render_state
            .lock()
            .map_err(|_| "render state lock poisoned".to_string())?
            .apply_post_process(
                self.width as usize,
                self.height as usize,
                &mut self.pixels,
                if self.depth_is_current {
                    &self.depth
                } else {
                    &[]
                },
            )
            .map_err(|error| error.to_string())
    }

    /// Shared full-stack path used when presenting post-processed 2D frames.
    pub(crate) fn render_post_processed_2d(
        &mut self,
        platform: &SharedPlatformState,
        render_state: &SharedRenderState,
        commands: &[DrawCommand],
        lighting: &crate::lighting::LightConfig,
        lights: &[crate::lighting::Light],
        occluders: &[crate::lighting::Occluder],
    ) -> Result<(), String> {
        self.render_commands(platform, commands)?;
        self.apply_lighting_pass(lighting, lights, occluders);
        self.apply_post_process_pass(render_state)
    }

    pub(crate) fn render_commands(
        &mut self,
        platform: &SharedPlatformState,
        commands: &[DrawCommand],
    ) -> Result<(), String> {
        self.render_command_slice(platform, commands, &[], &[], None)
    }

    fn render_command_slice(
        &mut self,
        platform: &SharedPlatformState,
        commands: &[DrawCommand],
        lights_3d: &[crate::render3d::Light3D],
        reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
        environment: Option<(
            &crate::environment3d::Environment3D,
            crate::render3d::Camera3D,
        )>,
    ) -> Result<(), String> {
        let state = lock_platform_state(platform);
        let clear = state.clear_color();
        self.set_antialiasing(state.antialiasing());
        drop(state);
        self.depth_is_current = false;
        if let Some((environment, camera)) = environment {
            self.draw_environment_background(environment, camera, clear);
        } else {
            self.clear_to_color(clear);
        }
        self.draw_commands_with_lights(
            commands,
            lights_3d,
            reflection_probes_3d,
            environment.map(|(environment, _)| environment),
            environment.map(|(_, camera)| camera).unwrap_or_default(),
        )
    }

    pub(crate) fn clear_to_color(&mut self, clear: Color) {
        self.pixels
            .as_chunks_mut::<4>()
            .0
            .fill([clear.r, clear.g, clear.b, clear.a]);
    }

    pub(crate) fn clear_transparent(&mut self) {
        self.pixels.fill(0);
    }

    pub(crate) fn draw_environment_background(
        &mut self,
        environment: &crate::environment3d::Environment3D,
        camera: crate::render3d::Camera3D,
        fallback: Color,
    ) {
        let cacheable_image_environment = environment.enabled
            && match environment.mode {
                crate::environment3d::EnvironmentMode3D::Equirectangular => environment
                    .equirectangular
                    .as_ref()
                    .is_some_and(|image| image.revision().is_ok()),
                crate::environment3d::EnvironmentMode3D::Cubemap => environment
                    .cubemap
                    .as_ref()
                    .is_some_and(|cubemap| cubemap.snapshot().is_ok()),
                _ => false,
            };
        if !cacheable_image_environment {
            crate::environment3d::render_software_background(
                environment,
                camera,
                self.width as usize,
                self.height as usize,
                &mut self.pixels,
                fallback,
            );
            // Do not make ordinary 2D/solid/gradient games retain a second
            // full-resolution framebuffer. Leaving panorama mode releases its
            // cache allocation immediately.
            self.environment_cache_key = None;
            self.environment_cache_pixels = Vec::new();
            return;
        }
        let key = crate::environment3d::software_cache_key(
            environment,
            camera,
            self.width as usize,
            self.height as usize,
            fallback,
        );
        if self.environment_cache_key.as_ref() == Some(&key)
            && self.environment_cache_pixels.len() == self.pixels.len()
        {
            self.pixels.copy_from_slice(&self.environment_cache_pixels);
        } else {
            crate::environment3d::render_software_background(
                environment,
                camera,
                self.width as usize,
                self.height as usize,
                &mut self.pixels,
                fallback,
            );
            self.environment_cache_pixels.resize(self.pixels.len(), 0);
            self.environment_cache_pixels.copy_from_slice(&self.pixels);
            self.environment_cache_key = Some(key);
        }
    }

    pub(crate) fn draw_commands_with_3d_lights(
        &mut self,
        commands: &[DrawCommand],
        lights_3d: &[crate::render3d::Light3D],
        environment: Option<&crate::environment3d::Environment3D>,
    ) -> Result<(), String> {
        self.draw_commands_with_lights(commands, lights_3d, &[], environment, Default::default())
    }

    pub(crate) fn draw_commands_with_3d_scene(
        &mut self,
        commands: &[DrawCommand],
        lights_3d: &[crate::render3d::Light3D],
        reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
        environment: Option<&crate::environment3d::Environment3D>,
        camera: crate::render3d::Camera3D,
    ) -> Result<(), String> {
        self.draw_commands_with_lights(
            commands,
            lights_3d,
            reflection_probes_3d,
            environment,
            camera,
        )
    }

    fn draw_commands_with_lights(
        &mut self,
        commands: &[DrawCommand],
        lights_3d: &[crate::render3d::Light3D],
        reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
        environment: Option<&crate::environment3d::Environment3D>,
        camera: crate::render3d::Camera3D,
    ) -> Result<(), String> {
        self.draw_command_iter_with_lights(
            commands.iter(),
            lights_3d,
            reflection_probes_3d,
            environment,
            camera,
        )
    }

    pub(crate) fn draw_command_iter_with_lights<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a DrawCommand> + Clone,
        lights_3d: &[crate::render3d::Light3D],
        reflection_probes_3d: &[crate::render3d::ReflectionProbe3D],
        environment: Option<&crate::environment3d::Environment3D>,
        camera: crate::render3d::Camera3D,
    ) -> Result<(), String> {
        let has_3d = commands.clone().any(|command| {
            matches!(
                command,
                DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
            )
        });
        if !has_3d {
            self.three_d_aa_scratch = Vec::new();
            self.opaque_cache = Default::default();
            return self.draw_2d_overlay(commands);
        }
        let pbr_environment = if let Some(environment) = environment.filter(|value| value.enabled) {
            match environment.mode {
                crate::environment3d::EnvironmentMode3D::Equirectangular => environment
                    .equirectangular
                    .as_ref()
                    .map(|image| {
                        image
                            .snapshot()
                            .map(|snapshot| {
                                crate::render3d::PbrEnvironment::new(
                                    snapshot.into_parts().2,
                                    environment.intensity,
                                    environment.rotation_degrees,
                                )
                            })
                            .map_err(|error| error.to_string())
                    })
                    .transpose()?,
                crate::environment3d::EnvironmentMode3D::Cubemap => environment
                    .cubemap
                    .as_ref()
                    .map(|cubemap| {
                        cubemap
                            .snapshot()
                            .map(|snapshot| {
                                crate::render3d::PbrEnvironment::new_cubemap(
                                    snapshot.faces,
                                    environment.intensity,
                                    environment.rotation_degrees,
                                )
                            })
                            .map_err(|error| error.to_string())
                    })
                    .transpose()?,
                _ => None,
            }
        } else {
            None
        };
        let pbr_environment = if let Some(environment) = environment.filter(|value| value.enabled) {
            crate::render3d::PbrEnvironment::with_ambient(pbr_environment, environment.ambient)
        } else {
            pbr_environment
        };
        let prepared_probe_environments = reflection_probes_3d
            .iter()
            .map(|probe| {
                probe
                    .cubemap
                    .snapshot()
                    .map(|snapshot| {
                        crate::render3d::PbrEnvironment::new_cubemap(
                            snapshot.faces,
                            probe.intensity,
                            probe.rotation_degrees,
                        )
                    })
                    .map_err(|error| error.to_string())
            })
            .collect::<Result<Vec<_>, String>>()?;
        let fog = environment
            .filter(|value| value.enabled && value.fog.enabled)
            .map(|value| value.fog.sanitized());
        let ambient_occlusion = environment
            .filter(|value| value.enabled && value.ambient_occlusion.enabled)
            .map(|value| value.ambient_occlusion.sanitized());
        let shadow_tint = environment
            .filter(|value| value.enabled)
            .map_or([0.0; 3], |value| {
                crate::environment3d::linear_rgb(value.shadow_color)
            });
        if shadow_tint != self.shadow_tint_3d {
            // Cached opaque pixels were shaded with the old shadow colour.
            self.opaque_cache = Default::default();
            self.shadow_tint_3d = shadow_tint;
        }
        // Populate only after a second identical frame. Camera motion and
        // animated geometry should not pay for repeated framebuffer copies.
        let key = if pbr_environment.is_none()
            && reflection_probes_3d.is_empty()
            && (65_536..=4_194_304).contains(&(self.pixels.len() / 4))
        {
            opaque_cache::Key::capture(commands.clone(), lights_3d, fog, ambient_occlusion)
        } else {
            None
        };
        let stable = key.is_some() && key == self.opaque_cache.key;
        if !stable {
            self.opaque_cache = Default::default();
            self.opaque_cache.key = key;
        }
        let reused = stable && self.restore_opaque();
        self.depth_is_current = true;
        let shadow = if reused {
            None
        } else {
            self.prepare_depth_buffer();
            crate::render3d::SoftwareShadow::build(
                commands.clone(),
                lights_3d,
                camera,
                self.width.max(1) as f32 / self.height.max(1) as f32,
            )?
        };
        let ambient_occluders = ambient_occlusion
            .map(|_| crate::render3d::gather_ambient_occluders_3d(commands.clone()))
            .unwrap_or_default();
        let mut opaque = Vec::new();
        let mut transparent = Vec::new();
        // Opaque 3D geometry owns the depth buffer and is rendered before the
        // existing 2D command stream. This makes canvas/UI components natural
        // overlays without changing their long-standing z/order behavior.
        for (source_index, command) in commands.clone().enumerate() {
            let DrawCommand::Mesh3D(mesh) = command else {
                continue;
            };
            if reused && mesh.shader.is_none() {
                continue;
            }
            let selected_probe = if reflection_probes_3d.is_empty() {
                None
            } else {
                crate::render3d::mesh_world_bounds_3d(mesh)
                    .ok()
                    .and_then(|receiver| {
                        crate::render3d::select_reflection_probe_3d(
                            receiver.center,
                            reflection_probes_3d,
                        )
                    })
            };
            let blended_environment = selected_probe.map(|selection| {
                crate::render3d::PbrEnvironment::blended(
                    prepared_probe_environments[selection.index].clone(),
                    pbr_environment.clone(),
                    selection.weight,
                )
            });
            self.prepare_mesh_3d(
                mesh,
                lights_3d,
                blended_environment.as_ref().or(pbr_environment.as_ref()),
                fog,
                ambient_occlusion,
                &ambient_occluders,
                source_index,
                &mut opaque,
                &mut transparent,
            )?;
        }
        // Vertex alpha can still put an untextured mesh in the blended queue.
        // Only custom fragments are replayed on a cache hit.
        let can_save = stable
            && !reused
            && !opaque.is_empty()
            && transparent.iter().all(|draw| draw.fragment.is_some());
        // Include billboards in the same ordering as translucent meshes.
        for command in commands.clone() {
            if let DrawCommand::Particles3D(particles) = command {
                self.prepare_particles_3d(particles, &mut transparent)?;
            }
        }
        transparent.sort_by(|a, b| b.triangle.depth.total_cmp(&a.triangle.depth));
        if can_save {
            self.rasterize_3d(&opaque, &[], lights_3d, fog, shadow.as_ref())?;
            self.save_opaque();
            opaque.clear();
        }
        if !opaque.is_empty() || !transparent.is_empty() {
            self.rasterize_3d(&opaque, &transparent, lights_3d, fog, shadow.as_ref())?;
        }
        self.apply_3d_antialiasing();
        self.draw_2d_overlay(commands)
    }

    pub(crate) fn draw_2d_overlay<'a>(
        &mut self,
        commands: impl Iterator<Item = &'a DrawCommand>,
    ) -> Result<(), String> {
        self.set_clip(None);
        for command in commands {
            if let DrawCommand::Clip(clip) = command {
                self.set_clip(*clip);
                continue;
            }
            if matches!(
                command,
                DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_)
            ) {
                continue;
            }
            if !command_intersects_viewport(&command, self.width, self.height) {
                continue;
            }
            self.draw_command(command)?;
        }
        self.set_clip(None);
        Ok(())
    }

    fn set_clip(&mut self, clip: Option<Rect>) {
        self.clip = clip.map_or([0, 0, i32::MAX, i32::MAX], |clip| {
            [
                clip.x.round().max(0.0) as i32,
                clip.y.round().max(0.0) as i32,
                (clip.x + clip.w).round().max(0.0) as i32,
                (clip.y + clip.h).round().max(0.0) as i32,
            ]
        });
    }

    fn prepare_depth_buffer(&mut self) {
        let pixel_count = self.width as usize * self.height as usize;
        if self.depth.len() == pixel_count {
            self.depth.fill(f32::INFINITY);
        } else {
            self.depth = vec![f32::INFINITY; pixel_count];
        }
        self.three_d_aa_bounds = None;
    }

    /// Smooth software-rendered 3D silhouette and high-contrast material
    /// edges. The pass is deliberately placed before the 2D command stream so
    /// canvas/UI overlays retain their existing pixel and ordering behavior.
    /// Native Vulkan uses multisampling instead of this framebuffer filter.
    fn apply_3d_antialiasing(&mut self) {
        let base_strength = match self.antialiasing {
            Antialiasing::Off => {
                self.three_d_aa_scratch = Vec::new();
                return;
            }
            Antialiasing::Standard => 0.38,
            Antialiasing::High => 0.62,
            Antialiasing::Ultra => 0.75,
        };
        let high_quality = matches!(self.antialiasing, Antialiasing::High | Antialiasing::Ultra);
        let width = self.width as usize;
        let height = self.height as usize;
        if width < 3 || height < 3 || self.depth.len() != width * height {
            return;
        }

        let Some((min_x, min_y, max_x, max_y)) = self.three_d_aa_bounds else {
            self.three_d_aa_scratch = Vec::new();
            return;
        };
        let start_x = min_x.saturating_sub(1).max(1) as usize;
        let start_y = min_y.saturating_sub(1).max(1) as usize;
        let end_x = max_x.saturating_add(1).min(self.width.saturating_sub(2)) as usize;
        let end_y = max_y.saturating_add(1).min(self.height.saturating_sub(2)) as usize;
        if start_x > end_x || start_y > end_y {
            return;
        }

        self.three_d_aa_scratch.resize(self.pixels.len(), 0);
        // Only copy the geometry union plus the one-pixel neighborhood read by
        // the filter. Large mostly-empty 3D viewports avoid a full-frame memory
        // copy while the scratch allocation remains reusable.
        let copy_start_x = start_x.saturating_sub(1);
        let copy_end_x = (end_x + 1).min(width - 1);
        for y in start_y.saturating_sub(1)..=(end_y + 1).min(height - 1) {
            let start = (y * width + copy_start_x) * 4;
            let end = (y * width + copy_end_x + 1) * 4;
            self.three_d_aa_scratch[start..end].copy_from_slice(&self.pixels[start..end]);
        }

        let source = &self.three_d_aa_scratch;
        let depth = &self.depth;
        let pixels = &mut self.pixels;
        let luma = |pixel_index: usize| -> f32 {
            let offset = pixel_index * 4;
            // Integer-friendly Rec. 709 weights, normalized only when the
            // edge strength is calculated below.
            (source[offset] as f32 * 54.0
                + source[offset + 1] as f32 * 183.0
                + source[offset + 2] as f32 * 19.0)
                / 256.0
        };

        crate::post_process::frame_bands(pixels, width, |first, band| {
            for y in start_y.max(first)..(end_y + 1).min(first + band.len() / (width * 4)) {
                for x in start_x..=end_x {
                    let center = y * width + x;
                    let west = center - 1;
                    let east = center + 1;
                    let north = center - width;
                    let south = center + width;
                    let neighbors = [west, east, north, south];

                    // Ignore sky/environment-only pixels. At least one sample in
                    // the cross must belong to rasterized 3D geometry.
                    if !depth[center].is_finite()
                        && neighbors.iter().all(|index| !depth[*index].is_finite())
                    {
                        continue;
                    }

                    let center_luma = luma(center);
                    let west_luma = luma(west);
                    let east_luma = luma(east);
                    let north_luma = luma(north);
                    let south_luma = luma(south);
                    let minimum_luma = center_luma
                        .min(west_luma)
                        .min(east_luma)
                        .min(north_luma)
                        .min(south_luma);
                    let maximum_luma = center_luma
                        .max(west_luma)
                        .max(east_luma)
                        .max(north_luma)
                        .max(south_luma);
                    let luma_range = maximum_luma - minimum_luma;

                    let center_is_geometry = depth[center].is_finite();
                    let depth_edge = neighbors.iter().any(|index| {
                        let neighbor_is_geometry = depth[*index].is_finite();
                        center_is_geometry != neighbor_is_geometry
                            || (center_is_geometry
                                && neighbor_is_geometry
                                && (depth[center] - depth[*index]).abs()
                                    > 0.002 * (1.0 + depth[center].abs()))
                    });
                    let threshold = (maximum_luma * 0.08).max(10.0);
                    if !depth_edge && luma_range <= threshold {
                        continue;
                    }

                    // Blend across the strongest luminance gradient. Standard is
                    // intentionally lighter; High also includes the perpendicular
                    // pair for a more stable diagonal silhouette.
                    let horizontal_gradient = (west_luma - east_luma).abs();
                    let vertical_gradient = (north_luma - south_luma).abs();
                    let primary = if horizontal_gradient >= vertical_gradient {
                        [west, east]
                    } else {
                        [north, south]
                    };
                    let secondary = if horizontal_gradient >= vertical_gradient {
                        [north, south]
                    } else {
                        [west, east]
                    };
                    let edge_factor = if depth_edge {
                        1.0
                    } else {
                        ((luma_range - threshold) / (255.0 - threshold).max(1.0)).clamp(0.2, 1.0)
                    };
                    let blend_strength = base_strength * edge_factor;
                    let destination_offset = center * 4;
                    for channel in 0..4 {
                        let primary_average = (source[primary[0] * 4 + channel] as f32
                            + source[primary[1] * 4 + channel] as f32)
                            * 0.5;
                        let target = if high_quality {
                            let secondary_average = (source[secondary[0] * 4 + channel] as f32
                                + source[secondary[1] * 4 + channel] as f32)
                                * 0.5;
                            primary_average * 0.75 + secondary_average * 0.25
                        } else {
                            primary_average
                        };
                        let current = source[destination_offset + channel] as f32;
                        band[destination_offset + channel - first * width * 4] =
                            (current + (target - current) * blend_strength)
                                .round()
                                .clamp(0.0, 255.0) as u8;
                    }
                }
            }
        });
    }

    fn draw_command(&mut self, command: &DrawCommand) -> Result<(), String> {
        if let Some(shaded) = Shaded2D::from_command(command)? {
            return self.draw_shaded_2d(shaded, (0, 0), self.height);
        }
        match command {
            #[cfg(not(target_os = "emscripten"))]
            DrawCommand::Canvas(_) => {
                return Err("GPU canvas requires the native game GPU renderer".into());
            }
            DrawCommand::Rect {
                x,
                y,
                w,
                h,
                rotation,
                offset,
                color,
                ..
            } => {
                let (x, y, w, h, rotation, offset, color) =
                    (*x, *y, *w, *h, *rotation, *offset, *color);
                if rotation.abs() <= 0.0001 {
                    self.fill_axis_aligned_rect(x, y, w, h, color);
                    return Ok(());
                }
                let pivot = Vec2 {
                    x: x + w * offset.x,
                    y: y + h * offset.y,
                };
                self.fill_rounded_rect(Rect { x, y, w, h }, pivot, rotation, color, 0.0);
            }
            DrawCommand::RoundedRect {
                bounds,
                pivot,
                rotation,
                color,
                radius,
            } => {
                self.fill_rounded_rect(*bounds, *pivot, *rotation, *color, *radius);
            }
            DrawCommand::Triangle { a, b, c, color, .. } => self.fill_triangle(*a, *b, *c, *color),
            DrawCommand::Circle {
                center,
                radius,
                color,
                ..
            } => self.fill_circle(*center, *radius, *color),
            DrawCommand::Image {
                image,
                dest,
                source,
                rotation,
                pivot,
                tint,
                filter,
                ..
            } => self.draw_image(
                image.clone(),
                *dest,
                *source,
                *rotation,
                *pivot,
                *tint,
                *filter,
            )?,
            DrawCommand::Mesh3D(_) | DrawCommand::Particles3D(_) | DrawCommand::Clip(_) => {}
            DrawCommand::Text(request) => self.draw_text(&request)?,
        }
        Ok(())
    }

    fn texture_has_alpha(&mut self, image: &Arc<RgbaImage>) -> bool {
        let key = Arc::as_ptr(image) as usize;
        if let Some((owner, alpha)) = self.texture_alpha_cache.get(&key)
            && owner
                .upgrade()
                .is_some_and(|owner| Arc::ptr_eq(&owner, image))
        {
            return *alpha;
        }
        if self.texture_alpha_cache.len() >= 1024 {
            self.texture_alpha_cache
                .retain(|_, (owner, _)| owner.strong_count() > 0);
            if self.texture_alpha_cache.len() >= 1024 {
                self.texture_alpha_cache.clear();
            }
        }
        let alpha = image.pixels().any(|pixel| pixel[3] < 255);
        self.texture_alpha_cache
            .insert(key, (Arc::downgrade(image), alpha));
        alpha
    }

    fn prepare_mesh_3d(
        &mut self,
        command: &crate::render3d::Mesh3DCommand,
        lights: &[crate::render3d::Light3D],
        environment: Option<&crate::render3d::PbrEnvironment>,
        fog: Option<crate::environment3d::Fog3D>,
        ambient_occlusion: Option<crate::environment3d::AmbientOcclusion3D>,
        ambient_occluders: &[crate::render3d::AmbientOccluder3D],
        source_index: usize,
        opaque: &mut Vec<PreparedTriangle>,
        transparent: &mut Vec<PreparedTriangle>,
    ) -> Result<(), String> {
        let triangles = crate::render3d::project_mesh(command, lights)?;
        if triangles.is_empty() {
            return Ok(());
        }
        let selected_occluders = if command.receives_shadows {
            ambient_occlusion
                .and_then(|settings| {
                    let receiver = crate::render3d::mesh_world_bounds_3d(command).ok()?;
                    Some((receiver, settings.radius))
                })
                .map(|(receiver, radius)| {
                    crate::render3d::select_ambient_occluders_3d(
                        source_index,
                        receiver,
                        ambient_occluders,
                        radius,
                    )
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        if let Some(shader) = &command.shader {
            // Match the projected-vertex shader path on Vulkan. Custom fragments
            // receive lit vertex color and sample the base texture themselves.
            let mut triangles = triangles;
            if let Some(settings) = ambient_occlusion {
                crate::render3d::apply_ambient_occlusion_to_projected_triangles(
                    &mut triangles,
                    settings,
                    &selected_occluders,
                );
            }
            if let Some(fog) = fog {
                crate::render3d::apply_fog_to_projected_triangles(
                    &mut triangles,
                    command.camera_position,
                    fog,
                );
            }
            let binding = |texture| {
                Arc::new(MeshFragment {
                    shader: shader.clone(),
                    texture,
                    filter: command.filter.unwrap_or(TextureFilter::Linear),
                })
            };
            let fallback = binding(command.texture.clone());
            let slots: Vec<_> = if command.texture.is_none() {
                command
                    .material_base_color_textures()?
                    .into_iter()
                    .map(binding)
                    .collect()
            } else {
                Vec::new()
            };
            let empty = Arc::new(Vec::new());
            for triangle in triangles {
                let fragment = triangle
                    .material
                    .and_then(|i| slots.get(i))
                    .unwrap_or(&fallback);
                transparent.push(PreparedTriangle {
                    receives_shadows: false,
                    fragment: Some(fragment.clone()),
                    triangle,
                    surface: Default::default(),
                    texture: None,
                    material: None,
                    tint: [1.0; 4],
                    camera: command.camera_position,
                    environment: None,
                    ambient_occlusion: None,
                    occluders: empty.clone(),
                    lit: false,
                    grid_frame: None,
                });
            }
            return Ok(());
        }
        let texture = command
            .texture
            .as_ref()
            .map(|image| {
                image
                    .snapshot()
                    .map(|snapshot| snapshot.into_parts().2)
                    .map_err(|error| error.to_string())
            })
            .transpose()?;
        let materials = command
            .resolved_materials()?
            .into_iter()
            .map(|material| {
                material
                    .map(|material| {
                        Ok(Arc::new(SoftwarePbrMaterial {
                            base_color: software_image_pixels(
                                material
                                    .base_color_texture
                                    .as_ref()
                                    .and_then(|binding| binding.image.as_ref()),
                            )?,
                            normal: software_image_pixels(
                                material
                                    .normal_texture
                                    .as_ref()
                                    .and_then(|binding| binding.image.as_ref()),
                            )?
                            .map(SoftwarePbrTexture::new)
                            .filter(|texture| !texture.is_flat_normal()),
                            metallic_roughness: software_image_pixels(
                                material
                                    .metallic_roughness_texture
                                    .as_ref()
                                    .and_then(|binding| binding.image.as_ref()),
                            )?
                            .map(SoftwarePbrTexture::new)
                            .filter(|texture| !texture.is_neutral_orm()),
                            emissive: software_image_pixels(
                                material
                                    .emissive_texture
                                    .as_ref()
                                    .and_then(|binding| binding.image.as_ref()),
                            )?
                            .map(SoftwarePbrTexture::new)
                            .filter(|texture| !texture.is_white_emissive()),
                            material,
                        }))
                    })
                    .transpose()
            })
            .collect::<Result<Vec<_>, String>>()?;
        let selected_occluders = Arc::new(selected_occluders);
        let deferred_environment = environment.cloned().map(Arc::new);
        let texture_has_alpha = texture
            .as_ref()
            .is_some_and(|image| self.texture_has_alpha(image));
        let tint = [
            command.tint.r as f32 / 255.0,
            command.tint.g as f32 / 255.0,
            command.tint.b as f32 / 255.0,
            command.tint.a as f32 / 255.0,
        ];
        for triangle in triangles {
            let material = triangle
                .material
                .and_then(|index| materials.get(index))
                .and_then(Option::as_ref);
            let base_texture = texture
                .as_ref()
                .or_else(|| material.and_then(|material| material.base_color.as_ref()));
            let blended = if let Some(material) = material {
                material.material.alpha_mode == crate::mesh::AlphaMode::Blend
                    || command.tint.a < 255
            } else {
                texture_has_alpha || triangle.vertices.iter().any(|vertex| vertex.color[3] < 1.0)
            };
            let queue = if blended {
                &mut *transparent
            } else {
                &mut *opaque
            };
            queue.push(PreparedTriangle {
                receives_shadows: command.receives_shadows,
                fragment: None,
                surface: command.surface_shader,
                triangle,
                texture: base_texture.cloned(),
                material: material.cloned(),
                tint,
                camera: command.camera_position,
                environment: deferred_environment.clone(),
                ambient_occlusion,
                occluders: selected_occluders.clone(),
                lit: true,
                grid_frame: Some(crate::render3d::GridFrame3D::from_model(command.model)),
            });
        }
        Ok(())
    }

    fn prepare_particles_3d(
        &mut self,
        command: &crate::particles3d::ParticleSystem3DCommand,
        transparent: &mut Vec<PreparedTriangle>,
    ) -> Result<(), String> {
        let triangles = crate::render3d::project_particles(command)?;
        let texture = command
            .texture
            .as_ref()
            .map(|image| {
                image
                    .snapshot()
                    .map(|snapshot| snapshot.into_parts().2)
                    .map_err(|error| error.to_string())
            })
            .transpose()?;
        let occluders = Arc::new(Vec::new());
        for triangle in triangles {
            transparent.push(PreparedTriangle {
                receives_shadows: false,
                fragment: None,
                surface: Default::default(),
                triangle,
                texture: texture.clone(),
                material: None,
                tint: [1.0; 4],
                camera: command.camera_position,
                environment: None,
                ambient_occlusion: None,
                occluders: occluders.clone(),
                lit: false,
                grid_frame: None,
            });
        }
        Ok(())
    }

    fn to_world(&self, x: f32, y: f32, pivot_x: f32, pivot_y: f32, rotation: f32) -> Vec2 {
        let local_x = x - pivot_x;
        let local_y = y - pivot_y;
        let (rx, ry) = rotate_local(local_x, local_y, rotation);
        Vec2 {
            x: pivot_x + rx,
            y: pivot_y + ry,
        }
    }

    fn fill_axis_aligned_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if w <= 0.0 || h <= 0.0 || color.a == 0 {
            return;
        }

        let whole = [x, y, w, h].iter().all(|value| value.fract() == 0.0);
        let screen = [
            self.clip[0],
            self.clip[1],
            self.clip[2].min(self.width as i32),
            self.clip[3].min(self.height as i32),
        ];
        if whole || self.antialiasing == Antialiasing::Off {
            let [left, top, right, bottom] = covered_pixels(Rect { x, y, w, h }, screen);
            for py in top..bottom {
                spans::blend_color(self.row(py, left, right), color);
            }
            return;
        }

        let min_x = (x.floor().max(0.0) as i32).max(screen[0]);
        let max_x = ((x + w).ceil() as i32).min(screen[2]);
        let min_y = (y.floor().max(0.0) as i32).max(screen[1]);
        let max_y = ((y + h).ceil() as i32).min(screen[3]);
        if max_x <= min_x {
            return;
        }
        let overlap = |pixel: i32, start: f32, end: f32| {
            ((pixel as f32 + 1.0).min(end) - (pixel as f32).max(start)).clamp(0.0, 1.0)
        };
        // Columns that the left and right edges don't cut through.
        let left = spans::first_inside(min_x, max_x, x, |px| px as f32 >= x);
        let right = spans::first_inside(left, max_x, x + w, |px| px as f32 + 1.0 > x + w);
        for py in min_y..max_y {
            let overlap_y = overlap(py, y, y + h);
            let faded = |coverage: f32| Color {
                a: (color.a as f32 * coverage).round() as u8,
                ..color
            };
            for px in (min_x..left).chain(right..max_x) {
                let color = faded(overlap(px, x, x + w) * overlap_y);
                self.put_pixel(px as u32, py as u32, color);
            }
            spans::blend_color(self.row(py, left, right), faded(overlap_y));
        }
    }

    fn fill_rounded_rect(
        &mut self,
        bounds: Rect,
        pivot: Vec2,
        rotation: f32,
        color: Color,
        radius: f32,
    ) {
        if bounds.w <= 0.0 || bounds.h <= 0.0 || color.a == 0 {
            return;
        }
        let extent = bounds_from_points(&rotated_rect_corners(bounds, pivot, rotation));
        let left = extent.x.floor().max(0.0) as u32;
        let top = extent.y.floor().max(0.0) as u32;
        let right = (extent.x + extent.w).ceil().min(self.width as f32) as u32;
        let bottom = (extent.y + extent.h).ceil().min(self.height as f32) as u32;
        let (sin, cos) = rotation.sin_cos();
        let half_width = bounds.w * 0.5;
        let half_height = bounds.h * 0.5;
        let center = world_point(
            bounds.x + half_width,
            bounds.y + half_height,
            pivot.x,
            pivot.y,
            rotation,
        );
        let distance = |x: f32, y: f32| {
            let dx = x * cos + y * sin;
            let dy = y * cos - x * sin;
            let qx = dx.abs() - (half_width - radius);
            let qy = dy.abs() - (half_height - radius);
            if qx > 0.0 && qy > 0.0 {
                qx.hypot(qy) - radius
            } else {
                qx.max(qy) - radius
            }
        };
        let samples = match self.antialiasing {
            Antialiasing::Off => 1,
            Antialiasing::Standard => 2,
            Antialiasing::High => 4,
            Antialiasing::Ultra => 6,
        };
        let edge = if samples == 1 {
            0.0
        } else {
            std::f32::consts::FRAC_1_SQRT_2
        };
        let left = left.max(self.clip[0] as u32);
        let top = top.max(self.clip[1] as u32);
        let right = right.min(self.clip[2] as u32);
        let bottom = bottom.min(self.clip[3] as u32);
        // The distance is convex along a row, so pixels between two that are this
        // far inside are inside too, with room for rounding errors.
        let extent = center.x.abs() + center.y.abs() + bounds.w + bounds.h + radius;
        let well_inside = -edge - 0.01 - extent * 1e-5;
        for y in top..bottom {
            let dy = y as f32 + 0.5 - center.y;
            let distance_at = |x: u32| distance(x as f32 + 0.5 - center.x, dy);
            let solid_right = (left..right)
                .rev()
                .find(|&x| distance_at(x) <= well_inside)
                .unwrap_or(left);
            let mut x = left;
            while x < right {
                let dx = x as f32 + 0.5 - center.x;
                let center_distance = distance(dx, dy);
                if center_distance <= well_inside && x < solid_right {
                    spans::blend_color(self.row(y as i32, x as i32, solid_right as i32), color);
                    x = solid_right;
                    continue;
                }
                if center_distance <= -edge {
                    self.put_pixel(x, y, color);
                } else if center_distance < edge {
                    let mut covered = 0;
                    for sy in 0..samples {
                        for sx in 0..samples {
                            let ox = (sx as f32 + 0.5) / samples as f32 - 0.5;
                            let oy = (sy as f32 + 0.5) / samples as f32 - 0.5;
                            covered += u32::from(distance(dx + ox, dy + oy) <= 0.0);
                        }
                    }
                    let alpha = ((color.a as u32 * covered + samples * samples / 2)
                        / (samples * samples)) as u8;
                    if alpha > 0 {
                        self.put_pixel(x, y, Color { a: alpha, ..color });
                    }
                }
                x += 1;
            }
        }
    }

    fn fill_circle(&mut self, center: Vec2, radius: f32, color: Color) {
        if color.a == 0 {
            return;
        }
        let min_x = ((center.x - radius).floor().max(0.0) as i32).max(self.clip[0]);
        let max_x =
            ((center.x + radius).ceil().min(self.width as f32 - 1.0) as i32).min(self.clip[2] - 1);
        let min_y = ((center.y - radius).floor().max(0.0) as i32).max(self.clip[1]);
        let max_y =
            ((center.y + radius).ceil().min(self.height as f32 - 1.0) as i32).min(self.clip[3] - 1);
        if max_x < min_x {
            return;
        }
        let rr = radius * radius;
        if self.antialiasing == Antialiasing::Off && radius >= 0.0 && rr.is_finite() {
            for py in min_y..=max_y {
                let dy = py as f32 + 0.5 - center.y;
                let reach = (rr - dy * dy).max(0.0).sqrt();
                let (left, right) = spans::span_around(min_x, max_x + 1, center.x, reach, |px| {
                    let dx = px as f32 + 0.5 - center.x;
                    dx * dx + dy * dy <= rr
                });
                spans::blend_color(self.row(py, left, right), color);
            }
            return;
        }
        let samples = match self.antialiasing {
            Antialiasing::Off => 1,
            Antialiasing::Standard => 2,
            Antialiasing::High => 4,
            Antialiasing::Ultra => 6,
        };
        let total_samples = (samples * samples) as u32;
        let offsets = spans::sample_offsets(samples);
        for py in min_y..=max_y {
            let center_dy = py as f32 + 0.5 - center.y;
            let distance = |px: i32| {
                let center_dx = px as f32 + 0.5 - center.x;
                (center_dx * center_dx + center_dy * center_dy).sqrt()
            };
            let reach = |radius: f32| (radius * radius - center_dy * center_dy).max(0.0).sqrt();
            let inner = radius - std::f32::consts::FRAC_1_SQRT_2;
            let outer = radius + std::f32::consts::FRAC_1_SQRT_2;
            let (left, right) =
                spans::span_around(min_x, max_x + 1, center.x, reach(outer), |px| {
                    distance(px) < outer
                });
            let (solid_left, solid_right) =
                spans::span_around(left, right, center.x, reach(inner), |px| {
                    distance(px) <= inner
                });
            spans::blend_color(self.row(py, solid_left, solid_right), color);
            let squared = |pixel: i32, center: f32| {
                offsets.map(|offset| {
                    let distance = pixel as f32 + offset - center;
                    distance * distance
                })
            };
            let rows = squared(py, center.y);
            for px in (left..solid_left).chain(solid_right..right) {
                let columns = squared(px, center.x);
                let covered = spans::count_samples(samples, &columns, &rows, |x, y| x + y <= rr);
                if covered > 0 {
                    let a = ((color.a as u32 * covered) / total_samples) as u8;
                    self.put_pixel(px as u32, py as u32, Color { a, ..color });
                }
            }
        }
    }

    fn edge(a: Vec2, b: Vec2, p: Vec2) -> f32 {
        (p.x - a.x) * (b.y - a.y) - (p.y - a.y) * (b.x - a.x)
    }

    fn fill_triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        let area = Self::edge(a, b, c);
        if color.a == 0 || area.is_nan() || area.abs() < 0.0001 {
            return;
        }
        let min_x = (a.x.min(b.x).min(c.x).floor() as i32).max(self.clip[0]);
        let max_x = (a.x.max(b.x).max(c.x).ceil() as i32)
            .min(self.width as i32 - 1)
            .min(self.clip[2] - 1);
        let min_y = (a.y.min(b.y).min(c.y).floor() as i32).max(self.clip[1]);
        let max_y = (a.y.max(b.y).max(c.y).ceil() as i32)
            .min(self.height as i32 - 1)
            .min(self.clip[3] - 1);
        if max_x < min_x {
            return;
        }
        let winding = area.signum();
        let edges = [
            TriangleEdge::new(b, c, winding),
            TriangleEdge::new(c, a, winding),
            TriangleEdge::new(a, b, winding),
        ];
        let samples = match self.antialiasing {
            Antialiasing::Off => {
                for py in min_y..=max_y {
                    let y = py as f32 + 0.5;
                    let (left, right) = triangle_span(&edges, min_x, max_x + 1, |edge, px| {
                        let x = px as f32 + 0.5;
                        (edge.crossing(y) - 0.5, edge.distance(x, y) >= 0.0)
                    });
                    spans::blend_color(self.row(py, left, right), color);
                }
                return;
            }
            Antialiasing::Standard => 2,
            Antialiasing::High => 4,
            Antialiasing::Ultra => 6,
        };
        let total_samples = (samples * samples) as u32;
        let offsets = spans::sample_offsets(samples);
        for py in min_y..=max_y {
            let y = py as f32;
            // A linear edge function reaches its extrema at opposite pixel corners.
            let (left, right) = triangle_span(&edges, min_x, max_x + 1, |edge, px| {
                (edge.crossing(y), edge.maximum(px as f32, y) >= 0.0)
            });
            let (solid_left, solid_right) = triangle_span(&edges, left, right, |edge, px| {
                (edge.crossing(y), edge.minimum(px as f32, y) >= 0.0)
            });
            spans::blend_color(self.row(py, solid_left, solid_right), color);
            // The two products in `TriangleEdge::distance`, for the samples.
            let rows = offsets.map(|offset| {
                edges
                    .each_ref()
                    .map(|edge| (y + offset - edge.origin.y) * edge.dx)
            });
            for px in (left..solid_left).chain(solid_right..right) {
                let x = px as f32;
                let columns = offsets.map(|offset| {
                    edges
                        .each_ref()
                        .map(|edge| (x + offset - edge.origin.x) * edge.dy)
                });
                let covered = spans::count_samples(samples, &columns, &rows, |x, y| {
                    (x[0] >= y[0]) & (x[1] >= y[1]) & (x[2] >= y[2])
                });
                if covered > 0 {
                    let a = ((color.a as u32 * covered) / total_samples) as u8;
                    self.put_pixel(px as u32, py as u32, Color { a, ..color });
                }
            }
        }
    }

    fn draw_image(
        &mut self,
        image: ImageHandle,
        dest: Rect,
        source: Option<Rect>,
        rotation: f32,
        pivot: Vec2,
        tint: Color,
        filter: TextureFilter,
    ) -> Result<(), String> {
        let (img_w, img_h) = image.dimensions().map_err(|e| e.to_string())?;
        let source = source.unwrap_or(Rect {
            x: 0.0,
            y: 0.0,
            w: img_w as f32,
            h: img_h as f32,
        });
        image
            .with_image(|source_image| {
                self.draw_image_pixels(
                    source_image,
                    dest,
                    source,
                    rotation,
                    pivot,
                    tint,
                    filter,
                    true,
                )
            })
            .map_err(|e| e.to_string())?
    }

    fn draw_image_pixels(
        &mut self,
        source_image: &RgbaImage,
        dest: Rect,
        source: Rect,
        rotation: f32,
        pivot: Vec2,
        tint: Color,
        filter: TextureFilter,
        allow_smooth_edges: bool,
    ) -> Result<(), String> {
        if dest.w <= 0.0 || dest.h <= 0.0 || source.w <= 0.0 || source.h <= 0.0 || tint.a == 0 {
            return Ok(());
        }

        if rotation.abs() <= 0.0001 {
            self.draw_axis_aligned_image_pixels(source_image, dest, source, tint, filter);
            return Ok(());
        }

        let corners = [
            self.to_world(dest.x, dest.y, pivot.x, pivot.y, rotation),
            self.to_world(dest.x + dest.w, dest.y, pivot.x, pivot.y, rotation),
            self.to_world(dest.x + dest.w, dest.y + dest.h, pivot.x, pivot.y, rotation),
            self.to_world(dest.x, dest.y + dest.h, pivot.x, pivot.y, rotation),
        ];
        let min_x = corners
            .iter()
            .map(|v| v.x)
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as i32;
        let max_x = corners
            .iter()
            .map(|v| v.x)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(self.width as f32 - 1.0) as i32;
        let min_y = corners
            .iter()
            .map(|v| v.y)
            .fold(f32::INFINITY, f32::min)
            .floor()
            .max(0.0) as i32;
        let max_y = corners
            .iter()
            .map(|v| v.y)
            .fold(f32::NEG_INFINITY, f32::max)
            .ceil()
            .min(self.height as f32 - 1.0) as i32;

        // Source texels covered by one destination pixel, per axis. Rotation
        // does not change the scale, so the footprint is constant.
        let footprint_x = source.w / dest.w;
        let footprint_y = source.h / dest.h;
        // With anti-aliasing on, rotated edges get fractional coverage from
        // the distance to the quad's edge, and nearest-filtered textures
        // blend only across texel boundaries ("sharp bilinear"). Pixel art
        // then rotates without stair-stepped edges or crawling texels while
        // each texel stays crisp.
        let smooth_edges = allow_smooth_edges && !matches!(self.antialiasing, Antialiasing::Off);
        let (inverse_sin, inverse_cos) = ((-rotation).sin(), (-rotation).cos());
        let (sin, cos) = rotation.sin_cos();
        let spread = cos.abs() + sin.abs();
        let texel_width_x = (footprint_x * spread).max(1e-4);
        let texel_width_y = (footprint_y * spread).max(1e-4);
        let margin = if smooth_edges { 1 } else { 0 };
        let (min_x, min_y) = ((min_x - margin).max(0), (min_y - margin).max(0));
        let max_x = (max_x + margin).min(self.width as i32 - 1);
        let max_y = (max_y + margin).min(self.height as i32 - 1);
        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let local_x = px as f32 + 0.5 - pivot.x;
                let local_y = py as f32 + 0.5 - pivot.y;
                let image_x = local_x * inverse_cos - local_y * inverse_sin + pivot.x;
                let image_y = local_x * inverse_sin + local_y * inverse_cos + pivot.y;
                let coverage = if smooth_edges {
                    // Signed distance (in destination pixels) inside each
                    // pair of edges, turned into a one-pixel coverage ramp.
                    let inside_x = (image_x - dest.x).min(dest.x + dest.w - image_x);
                    let inside_y = (image_y - dest.y).min(dest.y + dest.h - image_y);
                    (inside_x + 0.5).clamp(0.0, 1.0) * (inside_y + 0.5).clamp(0.0, 1.0)
                } else {
                    let u = (image_x - dest.x) / dest.w;
                    let v = (image_y - dest.y) / dest.h;
                    if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                        1.0
                    } else {
                        0.0
                    }
                };
                if coverage <= 0.0 {
                    continue;
                }
                let u = ((image_x - dest.x) / dest.w).clamp(0.0, 1.0);
                let v = ((image_y - dest.y) / dest.h).clamp(0.0, 1.0);
                let src_x = source.x + source.w * u;
                let src_y = source.y + source.h * v;
                let sample = match filter {
                    TextureFilter::Smooth => {
                        sample_rgba_smooth(source_image, src_x, src_y, footprint_x, footprint_y)
                    }
                    TextureFilter::Nearest if smooth_edges => {
                        let sharpen = |x: f32, width: f32, min: f32, max: f32| {
                            let seam = (x + 0.5).floor();
                            let x = seam + ((x - seam) / width).clamp(-0.5, 0.5);
                            // Stay inside the source rect so sprite-sheet
                            // neighbours never bleed in.
                            x.clamp(min + 0.5, (max - 0.5).max(min + 0.5))
                        };
                        sample_rgba(
                            source_image,
                            sharpen(src_x, texel_width_x, source.x, source.x + source.w),
                            sharpen(src_y, texel_width_y, source.y, source.y + source.h),
                            TextureFilter::Linear,
                        )
                    }
                    _ => sample_rgba(source_image, src_x, src_y, filter),
                };
                let mut color = modulate(sample, tint);
                if coverage < 1.0 {
                    color.a = (color.a as f32 * coverage).round() as u8;
                    if color.a == 0 {
                        continue;
                    }
                }
                self.put_pixel(px as u32, py as u32, color);
            }
        }
        Ok(())
    }

    fn draw_axis_aligned_image_pixels(
        &mut self,
        source_image: &RgbaImage,
        dest: Rect,
        source: Rect,
        tint: Color,
        filter: TextureFilter,
    ) {
        let start_x = (dest.x.floor().max(0.0) as i32).max(self.clip[0]);
        let end_x = ((dest.x + dest.w).ceil().min(self.width as f32) as i32).min(self.clip[2]);
        let start_y = (dest.y.floor().max(0.0) as i32).max(self.clip[1]);
        let end_y = ((dest.y + dest.h).ceil().min(self.height as f32) as i32).min(self.clip[3]);
        if end_x <= start_x || end_y <= start_y {
            return;
        }

        // At 1:1 scale pixel centers coincide with texel centers for all
        // filters. Keep fractional positions and out-of-bounds UVs on the
        // sampler path so clamping and subpixel scrolling still work.
        if tint == Color::WHITE
            && source.w == dest.w
            && source.h == dest.h
            && [dest.x, dest.y, source.x, source.y, source.w, source.h]
                .iter()
                .all(|v| v.fract() == 0.0 && v.abs() <= 16384.0)
            && source.x >= 0.0
            && source.y >= 0.0
            && source.x + source.w <= source_image.width() as f32
            && source.y + source.h <= source_image.height() as f32
        {
            let src_stride = source_image.width() as usize * 4;
            let dst_stride = self.width as usize * 4;
            let sx = (start_x - dest.x as i32 + source.x as i32) as usize;
            let sy = (start_y - dest.y as i32 + source.y as i32) as usize;
            let bytes = (end_x - start_x) as usize * 4;
            let mut src = sy * src_stride + sx * 4;
            let mut dst = start_y as usize * dst_stride + start_x as usize * 4;
            for _ in start_y..end_y {
                let input = &source_image.as_raw()[src..src + bytes];
                let output = &mut self.pixels[dst..dst + bytes];
                let texels = input.as_chunks::<4>().0;
                if texels.iter().all(|pixel| pixel[3] == 255) {
                    output.copy_from_slice(input);
                } else {
                    spans::blend_pixels(output.as_chunks_mut::<4>().0, texels, Color::WHITE);
                }
                src += src_stride;
                dst += dst_stride;
            }
            return;
        }

        // Both axes are independent, so work out the source columns once and fetch
        // each row of texels before blending it.
        let [center_x, center_y] = [(dest.x, dest.w), (dest.y, dest.h)]
            .map(|(start, size)| move |pixel: i32| (pixel as f32 + 0.5 - start) / size);
        let inside = 0.0..=1.0;
        let start_x = (start_x..end_x)
            .find(|&px| inside.contains(&center_x(px)))
            .unwrap_or(end_x);
        let end_x = (start_x..end_x)
            .find(|&px| !inside.contains(&center_x(px)))
            .unwrap_or(end_x);
        let source_x = (start_x..end_x).map(|px| source.x + source.w * center_x(px));
        let rows = (start_y..end_y).filter(|&py| inside.contains(&center_y(py)));
        let source_y = |py: i32| source.y + source.h * center_y(py);
        let mut texels = vec![[0u8; 4]; source_x.len()];
        match filter {
            TextureFilter::Nearest => {
                let nearest = |at: f32, size: u32| {
                    at.floor().clamp(0.0, size.saturating_sub(1) as f32) as usize
                };
                let columns: Vec<usize> =
                    source_x.map(|x| nearest(x, source_image.width())).collect();
                let (image, _) = source_image.as_raw().as_chunks::<4>();
                let mut fetched = None;
                for py in rows {
                    let sy = nearest(source_y(py), source_image.height());
                    // An enlarged image repeats its rows.
                    if fetched.replace(sy) != Some(sy) {
                        let row = &image[sy * source_image.width() as usize..];
                        for (texel, &column) in texels.iter_mut().zip(&columns) {
                            *texel = row[column];
                        }
                    }
                    spans::blend_pixels(self.row(py, start_x, end_x), &texels, tint);
                }
            }
            TextureFilter::Linear => {
                let columns: Vec<LinearTexels> = source_x
                    .map(|x| LinearTexels::new(x, source_image.width()))
                    .collect();
                for py in rows {
                    let row = LinearTexels::new(source_y(py), source_image.height());
                    for (texel, &column) in texels.iter_mut().zip(&columns) {
                        *texel = sample_linear(source_image, column, row);
                    }
                    spans::blend_pixels(self.row(py, start_x, end_x), &texels, tint);
                }
            }
            TextureFilter::Smooth => {
                let footprint = (source.w / dest.w, source.h / dest.h);
                for py in rows {
                    let y = source_y(py);
                    for (texel, x) in texels.iter_mut().zip(source_x.clone()) {
                        let Color { r, g, b, a } =
                            sample_rgba_smooth(source_image, x, y, footprint.0, footprint.1);
                        *texel = [r, g, b, a];
                    }
                    spans::blend_pixels(self.row(py, start_x, end_x), &texels, tint);
                }
            }
        }
    }

    fn draw_text(&mut self, request: &TextRenderRequest) -> Result<(), String> {
        let Some(sprite) = rasterize_text_sprite(request) else {
            return Ok(());
        };
        self.draw_image_pixels(
            sprite.image.as_ref(),
            sprite.dest,
            Rect {
                x: 0.0,
                y: 0.0,
                w: sprite.image.width() as f32,
                h: sprite.image.height() as f32,
            },
            sprite.rotation,
            sprite.pivot,
            Color::WHITE,
            sprite.filter,
            !matches!(request.antialiasing, TextAntialiasing::Off),
        )
    }

    fn put_pixel(&mut self, x: u32, y: u32, color: Color) {
        let [left, top, right, bottom] = self.clip;
        if x >= self.width
            || y >= self.height
            || (x as i32) < left
            || (y as i32) < top
            || x as i32 >= right
            || y as i32 >= bottom
        {
            return;
        }
        let index = ((y * self.width + x) * 4) as usize;
        let dest = &mut self.pixels[index..index + 4];
        if color.a == 255 {
            dest[0] = color.r;
            dest[1] = color.g;
            dest[2] = color.b;
            dest[3] = 255;
        } else {
            blend(dest, color);
        }
    }
}

/// High-quality sample for `TextureFilter::Smooth`.
///
/// Colors are weighted by alpha, so transparent texels (often stored as black
/// or white) cannot bleed a dark or light halo into a sprite's edge. When the
/// image is drawn smaller than its source (`footprint` > 1 texel per pixel),
/// the whole footprint is box-averaged instead of point-sampled, which is the
/// software equivalent of mipmapping and keeps downscaled sprites from turning
/// jagged.
fn sample_rgba_smooth(
    image: &RgbaImage,
    x: f32,
    y: f32,
    footprint_x: f32,
    footprint_y: f32,
) -> Color {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Color::rgba(0, 0, 0, 0);
    }
    let max_x = (width - 1) as f32;
    let max_y = (height - 1) as f32;
    let footprint_x = footprint_x.abs().max(1.0);
    let footprint_y = footprint_y.abs().max(1.0);
    // Taps per axis: enough to cover every texel of the footprint, bounded so
    // tiny draws of huge images stay cheap.
    let taps_x = (footprint_x.ceil() as u32).clamp(1, 8);
    let taps_y = (footprint_y.ceil() as u32).clamp(1, 8);

    let mut premultiplied = [0.0f32; 3];
    let mut alpha = 0.0f32;
    let mut weight = 0.0f32;
    for ty in 0..taps_y {
        let sy = y + ((ty as f32 + 0.5) / taps_y as f32 - 0.5) * footprint_y;
        let sy = (sy - 0.5).clamp(0.0, max_y);
        let y0 = sy.floor();
        let y1 = (y0 + 1.0).min(max_y);
        let fy = sy - y0;
        for tx in 0..taps_x {
            let sx = x + ((tx as f32 + 0.5) / taps_x as f32 - 0.5) * footprint_x;
            let sx = (sx - 0.5).clamp(0.0, max_x);
            let x0 = sx.floor();
            let x1 = (x0 + 1.0).min(max_x);
            let fx = sx - x0;
            for (px, py, w) in [
                (x0, y0, (1.0 - fx) * (1.0 - fy)),
                (x1, y0, fx * (1.0 - fy)),
                (x0, y1, (1.0 - fx) * fy),
                (x1, y1, fx * fy),
            ] {
                if w <= 0.0 {
                    continue;
                }
                let [r, g, b, a] = image.get_pixel(px as u32, py as u32).0;
                let a = a as f32 * w;
                premultiplied[0] += r as f32 * a;
                premultiplied[1] += g as f32 * a;
                premultiplied[2] += b as f32 * a;
                alpha += a;
                weight += w;
            }
        }
    }
    if alpha <= 0.0 || weight <= 0.0 {
        return Color::rgba(0, 0, 0, 0);
    }
    let channel = |value: f32| (value / alpha).round().clamp(0.0, 255.0) as u8;
    Color::rgba(
        channel(premultiplied[0]),
        channel(premultiplied[1]),
        channel(premultiplied[2]),
        (alpha / weight).round().clamp(0.0, 255.0) as u8,
    )
}

fn sample_rgba(image: &RgbaImage, x: f32, y: f32, filter: TextureFilter) -> Color {
    match filter {
        TextureFilter::Nearest => {
            let sx = x.floor().clamp(0.0, image.width().saturating_sub(1) as f32) as u32;
            let sy = y
                .floor()
                .clamp(0.0, image.height().saturating_sub(1) as f32) as u32;
            let [r, g, b, a] = image.get_pixel(sx, sy).0;
            Color::rgba(r, g, b, a)
        }
        TextureFilter::Linear | TextureFilter::Smooth => {
            let [r, g, b, a] = sample_linear(
                image,
                LinearTexels::new(x, image.width()),
                LinearTexels::new(y, image.height()),
            );
            Color::rgba(r, g, b, a)
        }
    }
}

/// The two texels along one axis that a linear sample mixes, and how much of the
/// second it takes.
#[derive(Clone, Copy)]
struct LinearTexels {
    first: u32,
    second: u32,
    weight: f32,
}

impl LinearTexels {
    fn new(at: f32, size: u32) -> Self {
        // Source coordinates address texel boundaries, while linear
        // interpolation weights are measured from each texel's center.
        let last = size.saturating_sub(1) as f32;
        let at = (at - 0.5).clamp(0.0, last);
        let first = at.floor();
        Self {
            first: first as u32,
            second: (first + 1.0).min(last) as u32,
            weight: at - first,
        }
    }
}

fn sample_linear(image: &RgbaImage, column: LinearTexels, row: LinearTexels) -> [u8; 4] {
    let c00 = image.get_pixel(column.first, row.first).0;
    let c10 = image.get_pixel(column.second, row.first).0;
    let c01 = image.get_pixel(column.first, row.second).0;
    let c11 = image.get_pixel(column.second, row.second).0;
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    std::array::from_fn(|i| {
        let top = lerp(c00[i] as f32, c10[i] as f32, column.weight);
        let bottom = lerp(c01[i] as f32, c11[i] as f32, column.weight);
        lerp(top, bottom, row.weight).round() as u8
    })
}

fn modulate(sample: Color, tint: Color) -> Color {
    Color::rgba(
        ((sample.r as u16 * tint.r as u16) / 255) as u8,
        ((sample.g as u16 * tint.g as u16) / 255) as u8,
        ((sample.b as u16 * tint.b as u16) / 255) as u8,
        ((sample.a as u16 * tint.a as u16) / 255) as u8,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_rect(x: f32, y: f32) -> DrawCommand {
        DrawCommand::Rect {
            x,
            y,
            w: 10.0,
            h: 10.0,
            rotation: 0.0,
            offset: Vec2::default(),
            color: Color::WHITE,
            shader: None,
        }
    }

    #[test]
    #[ignore = "run with --release -- --ignored --nocapture"]
    fn benchmark_software_shapes() {
        let mut renderer = SoftwareRenderer::new(960, 540);
        renderer.clip = [3, 5, 934, 518];
        let workloads = [
            ("triangles", Antialiasing::Off),
            ("triangles", Antialiasing::Standard),
            ("triangles", Antialiasing::High),
            ("triangles", Antialiasing::Ultra),
            ("rectangles", Antialiasing::Off),
            ("circles", Antialiasing::Off),
            ("circles", Antialiasing::High),
        ];
        for (shape, aa) in workloads {
            renderer.set_antialiasing(aa);
            let mut samples = Vec::with_capacity(100);
            for frame in 0..125 {
                renderer.clear_transparent();
                let start = std::time::Instant::now();
                for i in 0..std::hint::black_box(250) {
                    let x = (i * 131 % 1060) as f32 - 50.0;
                    let y = (i * 179 % 600) as f32 - 30.0;
                    let color = Color::rgba((i * 17) as u8, (i * 71) as u8, (i * 31) as u8, 190);
                    match std::hint::black_box(shape) {
                        "triangles" => renderer.fill_triangle(
                            Vec2 { x, y },
                            Vec2 {
                                x: x + 72.0,
                                y: y + 53.0,
                            },
                            Vec2 {
                                x: x + 3.0,
                                y: y + 48.0,
                            },
                            color,
                        ),
                        "rectangles" => renderer.fill_axis_aligned_rect(x, y, 96.0, 81.0, color),
                        "circles" => renderer.fill_circle(Vec2 { x, y }, 36.0, color),
                        _ => unreachable!(),
                    }
                }
                std::hint::black_box(renderer.pixels());
                if frame >= 25 {
                    samples.push(start.elapsed().as_secs_f64() * 1_000.0);
                }
            }
            samples.sort_by(f64::total_cmp);
            let median = (samples[49] + samples[50]) / 2.0;
            let hash = renderer
                .pixels()
                .iter()
                .fold(2_166_136_261u32, |hash, &value| {
                    (hash ^ u32::from(value)).wrapping_mul(16_777_619)
                });
            eprintln!(
                "{shape} {aa:?}: {median:.4} ms median, {:.4} ms p95, {hash:08x}",
                samples[94]
            );
        }
    }

    #[test]
    fn software_triangle_coverage_matches_direct_sampling_in_both_windings() {
        let mut renderer = SoftwareRenderer::new(32, 24);
        let color = Color::rgba(83, 221, 37, 187);
        let background = Color::rgba(9, 11, 17, 73);
        let triangles = [
            [(-10.0, 1.0), (31.0, 16.0), (18.0, 28.0)],
            [(2.25, 14.5), (21.875, 3.5), (30.0, 14.5)],
            [(4.0, 3.0), (24.0, 22.0), (23.875, 22.0)],
        ];
        for (aa, samples) in [
            (Antialiasing::Off, 1),
            (Antialiasing::Standard, 2),
            (Antialiasing::High, 4),
            (Antialiasing::Ultra, 6),
        ] {
            renderer.set_antialiasing(aa);
            for vertices in triangles {
                let [a, b, c] = vertices.map(|(x, y)| Vec2 { x, y });
                for (b, c) in [(b, c), (c, b)] {
                    renderer.clear_to_color(background);
                    renderer.clip = [3, 4, 29, 20];
                    renderer.fill_triangle(a, b, c, color);
                    let winding = SoftwareRenderer::edge(a, b, c).signum();
                    for (i, pixel) in renderer.pixels.chunks_exact(4).enumerate() {
                        let x = i % 32;
                        let y = i / 32;
                        let mut expected = [background.r, background.g, background.b, background.a];
                        if (3..29).contains(&x) && (4..20).contains(&y) {
                            let mut covered = 0;
                            for sy in 0..samples {
                                for sx in 0..samples {
                                    let p = Vec2 {
                                        x: x as f32 + (sx as f32 + 0.5) / samples as f32,
                                        y: y as f32 + (sy as f32 + 0.5) / samples as f32,
                                    };
                                    covered += u32::from([(a, b), (b, c), (c, a)].into_iter().all(
                                        |(from, to)| {
                                            winding * SoftwareRenderer::edge(from, to, p) >= 0.0
                                        },
                                    ));
                                }
                            }
                            let a = (color.a as u32 * covered / (samples * samples)) as u8;
                            blend(&mut expected, Color { a, ..color });
                        }
                        assert_eq!(pixel, expected, "{aa:?} at ({x}, {y})");
                    }
                }
            }
        }
    }

    #[test]
    fn clipped_sprite_blit_matches_source_over() {
        let image = RgbaImage::from_fn(13, 9, |x, y| {
            Rgba([
                x as u8 * 19,
                y as u8 * 29,
                128,
                [0, 1, 127, 254, 255][x as usize % 5],
            ])
        });
        let source = Rect {
            x: 2.0,
            y: 1.0,
            w: 10.0,
            h: 8.0,
        };
        let dest = Rect {
            x: -1.0,
            y: -2.0,
            ..source
        };
        for filter in [
            TextureFilter::Nearest,
            TextureFilter::Linear,
            TextureFilter::Smooth,
        ] {
            let mut renderer = SoftwareRenderer::new(10, 8);
            renderer.clear_to_color(Color::rgba(7, 30, 120, 67));
            renderer.clip = [1, 1, 8, 6];
            renderer.draw_axis_aligned_image_pixels(&image, dest, source, Color::WHITE, filter);
            for (i, pixel) in renderer.pixels.chunks_exact(4).enumerate() {
                let (x, y) = (i as u32 % 10, i as u32 / 10);
                let mut expected = [7, 30, 120, 67];
                if (1..8).contains(&x) && (1..6).contains(&y) {
                    let [r, g, b, a] = image.get_pixel(x + 3, y + 3).0;
                    let alpha = a as f32 / 255.0;
                    for (out, src) in expected.iter_mut().zip([r, g, b, 255]) {
                        *out = (src as f32 * alpha + *out as f32 * (1.0 - alpha)).round() as u8;
                    }
                }
                assert_eq!(pixel, expected);
            }
        }
    }

    #[test]
    #[ignore = "render performance diagnostic"]
    fn benchmark_sprite_pixels() {
        let mut renderer = SoftwareRenderer::new(800, 600);
        let striped = RgbaImage::from_fn(800, 600, |x, y| {
            Rgba([x as u8, y as u8, 130, if x % 8 == 0 { 130 } else { 255 }])
        });
        // Opaque inside, transparent around it, and soft at the edge.
        let round = RgbaImage::from_fn(64, 64, |x, y| {
            let distance = (x as f32 - 31.5).hypot(y as f32 - 31.5);
            let alpha = ((31.0 - distance) * 128.0).clamp(0.0, 255.0);
            Rgba([x as u8 * 4, y as u8 * 4, 130, alpha as u8])
        });
        let screen = Rect {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        };
        let whole = Rect {
            w: 64.0,
            h: 64.0,
            ..screen
        };
        let orange = Color::rgba(255, 160, 40, 220);
        let mut measure = |name: &str, draw: &dyn Fn(&mut SoftwareRenderer)| {
            let mut times: Vec<_> = (0..60)
                .map(|_| {
                    renderer.pixels.fill(90);
                    let start = std::time::Instant::now();
                    draw(&mut renderer);
                    std::hint::black_box(&renderer.pixels);
                    start.elapsed()
                })
                .collect();
            times.sort_unstable();
            eprintln!("{name}: {:?} median", times[times.len() / 2]);
        };
        for filter in [
            TextureFilter::Nearest,
            TextureFilter::Linear,
            TextureFilter::Smooth,
        ] {
            measure(&format!("800x600 {filter:?}"), &|renderer| {
                renderer.draw_axis_aligned_image_pixels(
                    &striped,
                    screen,
                    screen,
                    Color::WHITE,
                    filter,
                );
            });
            for (name, size, tint) in [
                ("unscaled", 64.0, Color::WHITE),
                ("scaled", 90.5, Color::WHITE),
                ("tinted", 90.5, orange),
            ] {
                measure(&format!("100 {name} {filter:?}"), &|renderer| {
                    for index in 0..100 {
                        let dest = Rect {
                            x: (index * 7) as f32,
                            y: (index * 37 % 500) as f32,
                            w: size,
                            h: size,
                        };
                        renderer.draw_axis_aligned_image_pixels(&round, dest, whole, tint, filter);
                    }
                });
            }
        }
    }

    #[test]
    fn software_environment_cache_reuses_static_panorama_and_invalidates_for_camera() {
        let panorama = RgbaImage::from_fn(8, 4, |x, y| Rgba([x as u8 * 20, y as u8 * 30, 90, 255]));
        let environment = crate::environment3d::Environment3D {
            enabled: true,
            mode: crate::environment3d::EnvironmentMode3D::Equirectangular,
            equirectangular: Some(ImageHandle::from_rgba_image(panorama)),
            ..crate::environment3d::Environment3D::default()
        };
        let mut renderer = SoftwareRenderer::new(16, 8);
        let camera = crate::render3d::Camera3D::default();
        renderer.draw_environment_background(&environment, camera, Color::rgba(0, 0, 0, 255));
        let first = renderer.pixels.clone();
        let first_key = renderer.environment_cache_key.clone();
        renderer.pixels.fill(0);
        renderer.draw_environment_background(&environment, camera, Color::rgba(0, 0, 0, 255));
        assert_eq!(renderer.pixels, first);
        assert_eq!(renderer.environment_cache_key, first_key);

        let mut rotated = camera;
        rotated.euler.y = 45.0;
        renderer.draw_environment_background(&environment, rotated, Color::rgba(0, 0, 0, 255));
        assert_ne!(renderer.environment_cache_key, first_key);

        renderer.draw_environment_background(
            &crate::environment3d::Environment3D::default(),
            rotated,
            Color::rgba(1, 2, 3, 255),
        );
        assert!(renderer.environment_cache_key.is_none());
        assert!(
            renderer.environment_cache_pixels.is_empty(),
            "ordinary frames must not retain a second full-size framebuffer"
        );
    }

    #[test]
    fn camera_translates_scene_commands_but_not_overlays_and_falls_back_to_origin() {
        let mut state = RenderState::default();
        state.begin_camera_frame();
        state.submit_camera(41, Vec2 { x: 100.0, y: -25.0 });
        state.finish_camera_frame();
        assert!(state.is_camera_active(41));
        state.queue(test_rect(5.0, 9.0));
        state.extend_overlay(vec![test_rect(7.0, 11.0)]);

        let commands = state.drain_without_remembering();
        let DrawCommand::Rect { x, y, .. } = commands[0] else {
            panic!("scene rect missing");
        };
        assert_eq!((x, y), (105.0, -16.0));
        let DrawCommand::Rect { x, y, .. } = commands[1] else {
            panic!("overlay rect missing");
        };
        assert_eq!((x, y), (7.0, 11.0));

        state.queue_light(crate::lighting::Light {
            x: 5.0,
            y: 9.0,
            ..crate::lighting::Light::default()
        });
        state.queue_occluder(crate::lighting::Occluder {
            cx: 7.0,
            cy: 11.0,
            half_w: 2.0,
            half_h: 3.0,
            rotation: 0.0,
            shape: crate::lighting::OccluderShape::Box,
        });
        let (_, lights, occluders) = state.take_lighting();
        assert_eq!((lights[0].x, lights[0].y), (105.0, -16.0));
        assert_eq!((occluders[0].cx, occluders[0].cy), (107.0, -14.0));

        state.begin_camera_frame();
        state.finish_camera_frame();
        state.queue(test_rect(5.0, 9.0));
        let commands = state.drain_without_remembering();
        let DrawCommand::Rect { x, y, .. } = commands[0] else {
            panic!("fallback rect missing");
        };
        assert_eq!((x, y), (5.0, 9.0));
    }

    #[test]
    fn explicitly_activated_camera_wins_over_automatic_fallback() {
        let mut state = RenderState::default();
        state.activate_camera(2, Vec2 { x: 1.0, y: 2.0 });
        state.begin_camera_frame();
        state.submit_camera(1, Vec2 { x: 10.0, y: 20.0 });
        state.submit_camera(2, Vec2 { x: 30.0, y: 40.0 });
        state.finish_camera_frame();
        assert!(state.is_camera_active(2));
        assert_eq!(state.camera_offset().x, 30.0);
        assert_eq!(state.camera_offset().y, 40.0);
    }

    #[test]
    fn same_size_resize_preserves_cached_light_map() {
        let mut renderer = SoftwareRenderer::new(64, 48);
        let config = crate::lighting::LightConfig {
            enabled: true,
            ambient_intensity: 0.25,
            ..crate::lighting::LightConfig::default()
        };
        let (_, first) = crate::lighting::render_light_map_cached(
            64,
            48,
            &config,
            &[],
            &[],
            &mut renderer.light_cache,
        )
        .expect("enabled non-neutral lighting should produce a light map");

        renderer.resize(64, 48);

        let (_, second) = crate::lighting::render_light_map_cached(
            64,
            48,
            &config,
            &[],
            &[],
            &mut renderer.light_cache,
        )
        .expect("same-size resize should retain the cached light map");
        assert!(
            std::sync::Arc::ptr_eq(&first, &second),
            "same-size resize rebuilt an unchanged light map"
        );
    }

    #[test]
    fn changed_size_resize_updates_pixels_and_light_map() {
        let mut renderer = SoftwareRenderer::new(64, 48);
        let config = crate::lighting::LightConfig {
            enabled: true,
            ambient_intensity: 0.25,
            ..crate::lighting::LightConfig::default()
        };
        let (_, first) = crate::lighting::render_light_map_cached(
            64,
            48,
            &config,
            &[],
            &[],
            &mut renderer.light_cache,
        )
        .expect("enabled non-neutral lighting should produce a light map");

        renderer.resize(32, 24);

        assert_eq!(renderer.dimensions(), (32, 24));
        assert_eq!(renderer.pixels().len(), 32 * 24 * 4);
        let (_, resized) = crate::lighting::render_light_map_cached(
            32,
            24,
            &config,
            &[],
            &[],
            &mut renderer.light_cache,
        )
        .expect("resized renderer should build a light map for its new dimensions");
        assert!(!std::sync::Arc::ptr_eq(&first, &resized));
        assert_eq!((resized.width, resized.height), (16, 12));
    }

    #[test]
    fn content_sized_text_is_not_culled_before_layout() {
        let request = TextRenderRequest {
            text: "Hello".to_string(),
            bounds: Rect {
                x: 32.0,
                y: 48.0,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        assert!(command_intersects_viewport(
            &DrawCommand::Text(request),
            800,
            600
        ));
    }

    #[test]
    fn rasterizes_text_sprite_for_default_font() {
        let request = TextRenderRequest {
            text: "NeoLOVE".to_string(),
            bounds: Rect {
                x: 24.0,
                y: 32.0,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let sprite = rasterize_text_sprite(&request).expect("expected rasterized text sprite");
        assert!(sprite.dest.w > 0.0);
        assert!(sprite.dest.h > 0.0);
        assert!(sprite.image.width() > 0);
        assert!(sprite.image.height() > 0);
    }

    fn styled_text_request() -> TextRenderRequest {
        TextRenderRequest {
            text: "Score 1234 AV".to_string(),
            bounds: Rect::default(),
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::rgba(201, 77, 13, 255),
            font: FontHandle::Default,
            scale: 17.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        }
    }

    #[test]
    fn text_in_one_color_matches_drawing_every_channel() {
        let mut request = styled_text_request();
        // Letters overlap, also themselves.
        request.letter_spacing = -4.0;
        request.rich_text = vec![TextStyleRange {
            start: 2,
            end: 9,
            bold: true,
            italic: true,
            underline: true,
            ..Default::default()
        }];
        let layout = prepare_text_layout(&request).expect("layout");
        let font = load_font(&request.font).expect("font");
        let (left, top, right, bottom) = layout.pixel_bounds.expect("bounds");
        for antialiasing in [
            TextAntialiasing::Off,
            TextAntialiasing::Standard,
            TextAntialiasing::High,
        ] {
            for (alpha, border) in [(255, 0), (255, 1), (140, 0), (3, 1)] {
                request.color.a = alpha;
                request.antialiasing = antialiasing;
                let supersample = if matches!(antialiasing, TextAntialiasing::High) {
                    2
                } else {
                    1
                };
                // A clipped canvas too.
                for height in [bottom - top, (bottom - top) * 0.6] {
                    let canvas = TextCanvas {
                        request: &request,
                        layout: &layout,
                        font: &font,
                        left,
                        top,
                        border,
                        supersample,
                        width: ((right - left) as u32 + border * 2) * supersample,
                        height: (height as u32 + border * 2) * supersample,
                        halve: supersample > 1 && border == 0,
                    };
                    assert!(canvas.has_one_color());
                    let image = canvas.draw_in_one_color();
                    assert!(image.pixels().any(|pixel| pixel[3] != 0));
                    assert_eq!(image, canvas.draw_in_colors(), "{antialiasing:?} {alpha}");
                }
            }
        }
    }

    #[test]
    #[ignore = "performance benchmark; run in release mode with --ignored --nocapture"]
    fn benchmark_changing_text() {
        let mut request = styled_text_request();
        let mut times: Vec<_> = (0..100)
            .map(|frame| {
                let start = std::time::Instant::now();
                for label in 0..200 {
                    request.text = format!("Score {}", frame * 7 + label * 1000);
                    std::hint::black_box(rasterize_text_sprite(&request));
                }
                start.elapsed()
            })
            .collect();
        times.sort_unstable();
        eprintln!(
            "200 new labels: {:?} best, {:?} median",
            times[0], times[50]
        );
    }

    #[test]
    fn fitted_text_rasterizes_at_used_scale() {
        let request = TextRenderRequest {
            text: "Text".to_string(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                w: 120.0,
                h: 60.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 3500.0,
            min_scale: 1.0,
            text_scale: TextScaleMode::Fit,
            align_x: TextAlignX::Center,
            align_y: TextAlignY::Center,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let metrics = measure_text(&request).expect("metrics");
        assert!(metrics.used_scale < 3500.0);
        assert!(metrics.used_scale > 1.0);
        let sprite = rasterize_text_sprite(&request).expect("sprite");
        assert!(
            sprite.dest.w <= request.bounds.w + 2.0,
            "sprite width {} exceeded bounds {}",
            sprite.dest.w,
            request.bounds.w
        );
        assert!(
            sprite.dest.h <= request.bounds.h + 2.0,
            "sprite height {} exceeded bounds {}",
            sprite.dest.h,
            request.bounds.h
        );
    }

    #[test]
    fn letter_bounds_use_stable_line_box_for_punctuation() {
        let request = TextRenderRequest {
            text: "a,a".to_string(),
            bounds: Rect {
                x: 24.0,
                y: 32.0,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let metrics = measure_text(&request).expect("expected text metrics");
        assert_eq!(metrics.letter_bounds.len(), 3);
        assert_eq!(metrics.letter_bounds[0].y, metrics.letter_bounds[1].y);
        assert_eq!(metrics.letter_bounds[0].h, metrics.letter_bounds[1].h);
        assert_eq!(metrics.letter_bounds[1].y, metrics.letter_bounds[2].y);
        assert_eq!(metrics.letter_bounds[1].h, metrics.letter_bounds[2].h);
    }

    #[test]
    fn word_wrap_preserves_trailing_space_letter_bounds() {
        let request = TextRenderRequest {
            text: "abc ".to_string(),
            bounds: Rect {
                x: 24.0,
                y: 32.0,
                w: 180.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::Word,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let metrics = measure_text(&request).expect("expected text metrics");
        assert_eq!(metrics.letter_bounds.len(), 4);
        assert!(metrics.letter_bounds[3].w > 0.0);
    }

    #[test]
    fn tab_size_controls_tab_advance() {
        let mut narrow = TextRenderRequest {
            text: "\t".to_string(),
            bounds: Rect {
                x: 24.0,
                y: 32.0,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 2.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };
        let narrow_metrics = measure_text(&narrow).expect("expected text metrics");

        narrow.tab_size = 4.0;
        let wide_metrics = measure_text(&narrow).expect("expected text metrics");

        assert_eq!(narrow_metrics.letter_bounds.len(), 1);
        assert_eq!(wide_metrics.letter_bounds.len(), 1);
        assert!(wide_metrics.letter_bounds[0].w > narrow_metrics.letter_bounds[0].w * 1.9);
    }

    #[test]
    fn rasterized_text_sprite_applies_color_alpha_to_glyph_mask() {
        let request = TextRenderRequest {
            text: "NeoLOVE".to_string(),
            bounds: Rect {
                x: 24.0,
                y: 32.0,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::rgba(255, 255, 255, 96),
            font: FontHandle::Default,
            scale: 16.0,
            min_scale: 16.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let sprite = rasterize_text_sprite(&request).expect("expected rasterized text sprite");
        let max_alpha = sprite
            .image
            .pixels()
            .map(|pixel| pixel.0[3])
            .max()
            .unwrap_or(0);

        assert!(max_alpha > 0);
        assert!(max_alpha <= request.color.a);
    }

    #[test]
    fn high_quality_text_has_smooth_coverage_while_off_is_pixel_hard() {
        let mut request = TextRenderRequest {
            text: "Quality".to_string(),
            bounds: Rect::default(),
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 19.0,
            min_scale: 19.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::Off,
        };
        let hard = rasterize_text_sprite(&request).expect("hard text");
        assert!(
            hard.image
                .pixels()
                .all(|pixel| matches!(pixel.0[3], 0 | 255))
        );

        request.antialiasing = TextAntialiasing::High;
        let smooth = rasterize_text_sprite(&request).expect("smooth text");
        assert!(
            smooth
                .image
                .pixels()
                .any(|pixel| pixel.0[3] > 0 && pixel.0[3] < 255)
        );
    }

    #[test]
    fn averaged_text_pixels_weigh_colors_by_alpha() {
        let mut rng = crate::rng::Rng::from_seed(5);
        for round in 0..20_000 {
            let [a, b] = [rng.next_u64().to_le_bytes(), rng.next_u64().to_le_bytes()];
            let color = |index: usize| [b[index], b[index + 1], b[index + 2]];
            // One color, as in most texts, and then several.
            let colors = [0, 1, 2, 3].map(|index| color(if round % 2 == 0 { 0 } else { index }));
            let alphas = [a[0], a[1], a[2] & a[5], a[3] & a[6] & a[7]];
            if alphas == [0; 4] {
                continue;
            }
            let weights = alphas.map(|alpha| alpha as f32 / 255.0);
            let total: f32 = weights.iter().sum();
            let mean = |channel: usize| {
                let sum: f32 = colors
                    .iter()
                    .zip(weights)
                    .map(|(c, w)| c[channel] as f32 * w)
                    .sum();
                (sum / total).round() as u8
            };
            let expected = [
                mean(0),
                mean(1),
                mean(2),
                (total / 4.0 * 255.0).round() as u8,
            ];
            assert_eq!(average_text_pixels(colors, alphas), expected);
        }
    }

    #[test]
    fn rotating_high_quality_text_reuses_smoothed_glyphs() {
        let mut request = TextRenderRequest {
            text: "Schach".to_string(),
            bounds: Rect {
                x: 18.25,
                y: 12.75,
                w: 0.0,
                h: 0.0,
            },
            rotation: 0.02,
            pivot: Vec2 { x: 22.0, y: 20.0 },
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 38.0,
            min_scale: 38.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };

        let first = rasterize_text_sprite(&request).unwrap();
        assert_eq!(first.filter, TextureFilter::Linear);
        assert_eq!(first.image.width() as f32, first.dest.w * 2.0);
        assert_eq!(first.dest.x.fract(), 0.25);
        let key = text_sprite_cache_id(&request);
        request.rotation = -0.035;
        let rotated = rasterize_text_sprite(&request).unwrap();
        assert_eq!(rotated.rotation, request.rotation);
        assert_eq!(text_sprite_cache_id(&request), key);
        assert!(Arc::ptr_eq(&first.image, &rotated.image));

        let mut renderer = SoftwareRenderer::new(160, 80);
        renderer.draw_text(&request).unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .any(|pixel| (1..255).contains(&pixel[3]))
        );
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| pixel[0] == pixel[3])
        );

        request.antialiasing = TextAntialiasing::Off;
        renderer.pixels.fill(0);
        renderer.draw_text(&request).unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| matches!(pixel[3], 0 | 255))
        );
    }

    #[test]
    fn rotated_nearest_sprites_get_smooth_edges_and_crisp_texels() {
        // A 2x2 red/blue checker scaled to 40x40 and rotated 30 degrees.
        let mut image = RgbaImage::new(2, 2);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = if (x + y) % 2 == 0 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            };
        }
        let draw = |antialiasing| {
            let mut renderer = SoftwareRenderer::new(80, 80);
            renderer.antialiasing = antialiasing;
            renderer
                .draw_image_pixels(
                    &image,
                    Rect {
                        x: 20.0,
                        y: 20.0,
                        w: 40.0,
                        h: 40.0,
                    },
                    Rect {
                        x: 0.0,
                        y: 0.0,
                        w: 2.0,
                        h: 2.0,
                    },
                    30f32.to_radians(),
                    Vec2 { x: 40.0, y: 40.0 },
                    Color::WHITE,
                    TextureFilter::Nearest,
                    true,
                )
                .unwrap();
            renderer.pixels().to_vec()
        };

        let hard = draw(Antialiasing::Off);
        assert!(
            hard.chunks_exact(4)
                .all(|pixel| matches!(pixel[3], 0 | 255))
        );

        let smooth = draw(Antialiasing::High);
        let partial_edges = smooth
            .chunks_exact(4)
            .filter(|pixel| (1..255).contains(&pixel[3]))
            .count();
        assert!(
            partial_edges > 40,
            "edges should be anti-aliased: {partial_edges}"
        );
        // Texel interiors keep their exact colour; only a thin seam blends.
        let opaque: Vec<_> = smooth
            .chunks_exact(4)
            .filter(|pixel| pixel[3] == 255)
            .collect();
        let pure = opaque
            .iter()
            .filter(|pixel| matches!(pixel[..3], [255, 0, 0] | [0, 0, 255]))
            .count();
        assert!(pure * 10 >= opaque.len() * 8, "{pure} of {}", opaque.len());
    }

    #[test]
    fn software_rounded_rect_blends_coverage_once() {
        let mut renderer = SoftwareRenderer::new(64, 64);
        let bounds = Rect {
            x: 12.5,
            y: 12.5,
            w: 39.0,
            h: 39.0,
        };
        let pivot = Vec2 { x: 32.0, y: 32.0 };
        let color = Color::rgba(255, 255, 255, 128);

        // Both square and rounded panels should have a uniform interior,
        // including along what used to be internal triangle edges.
        for radius in [0.0, 6.0] {
            renderer.pixels.fill(0);
            renderer.fill_rounded_rect(bounds, pivot, 0.05, color, radius);
            let alpha = |x: usize, y: usize| renderer.pixels()[(y * 64 + x) * 4 + 3];
            for y in 18..46 {
                for x in 18..46 {
                    assert_eq!(alpha(x, y), 128);
                }
            }
            assert!(
                renderer
                    .pixels()
                    .chunks_exact(4)
                    .any(|pixel| (1..128).contains(&pixel[3]))
            );
            assert!(
                renderer
                    .pixels()
                    .chunks_exact(4)
                    .all(|pixel| pixel[3] <= 128)
            );
        }
    }

    #[test]
    fn rich_text_character_offsets_move_visual_and_letter_bounds() {
        let base = TextRenderRequest {
            text: "AB".to_string(),
            bounds: Rect::default(),
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 20.0,
            min_scale: 20.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::High,
        };
        let original = measure_text(&base).expect("base metrics");
        let mut offset = base;
        offset.rich_text.push(TextStyleRange {
            start: 1,
            end: 2,
            bold: false,
            italic: false,
            underline: false,
            color: None,
            size: None,
            font: None,
            offset_x: Some(6.0f32.to_bits()),
            offset_y: Some((-4.0f32).to_bits()),
        });
        let moved = measure_text(&offset).expect("offset metrics");
        assert!((moved.letter_bounds[0].x - original.letter_bounds[0].x).abs() < 0.01);
        assert!((moved.letter_bounds[0].y - original.letter_bounds[0].y).abs() < 0.01);
        assert!((moved.letter_bounds[1].x - original.letter_bounds[1].x - 6.0).abs() < 0.01);
        assert!((moved.letter_bounds[1].y - original.letter_bounds[1].y + 4.0).abs() < 0.01);
    }

    #[test]
    fn smooth_sampling_averages_footprint_without_transparent_halos() {
        // A 4x4 checkerboard of white opaque texels and transparent black ones.
        let mut image = RgbaImage::new(4, 4);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = if (x + y) % 2 == 0 {
                image::Rgba([255, 255, 255, 255])
            } else {
                image::Rgba([0, 0, 0, 0])
            };
        }
        // Drawn at 1/4 size, one pixel covers the whole image: half coverage,
        // and the color stays white instead of turning gray.
        let sample = sample_rgba_smooth(&image, 2.0, 2.0, 4.0, 4.0);
        assert_eq!((sample.r, sample.g, sample.b), (255, 255, 255));
        assert!((120..=135).contains(&sample.a), "alpha {}", sample.a);
        // Point sampling the same spot lands on a single texel.
        let point = sample_rgba(&image, 2.0, 2.0, TextureFilter::Nearest);
        assert!(matches!(point.a, 0 | 255));
    }

    #[test]
    fn clip_limits_the_commands_after_it() {
        let mut renderer = SoftwareRenderer::new(8, 8);
        renderer.clear_transparent();
        let rect = |x: f32, w: f32| DrawCommand::Rect {
            x,
            y: 0.0,
            w,
            h: 8.0,
            rotation: 0.0,
            offset: Vec2::default(),
            color: Color::WHITE,
            shader: None,
        };
        let commands = [
            DrawCommand::Clip(Some(Rect {
                x: 2.0,
                y: 3.0,
                w: 2.0,
                h: 2.0,
            })),
            rect(0.0, 5.5),
            DrawCommand::Clip(None),
            rect(6.0, 2.0),
        ];
        renderer
            .draw_commands_with_lights(&commands, &[], &[], None, Default::default())
            .expect("draw");
        for y in 0..8usize {
            for x in 0..8usize {
                let drawn = renderer.pixels()[(y * 8 + x) * 4 + 3] != 0;
                let expected = x >= 6 || ((2..4).contains(&x) && (3..5).contains(&y));
                assert_eq!(drawn, expected, "{x},{y}");
            }
        }
    }

    #[test]
    fn texture_filter_names_parse_and_round_trip() {
        for filter in [
            TextureFilter::Nearest,
            TextureFilter::Linear,
            TextureFilter::Smooth,
        ] {
            assert_eq!(TextureFilter::parse(filter.as_str()), Some(filter));
        }
        assert_eq!(TextureFilter::parse("inherit"), None);
        assert_eq!(
            TextureFilter::parse(" Mipmap "),
            Some(TextureFilter::Smooth)
        );
    }

    #[test]
    fn software_geometry_antialiasing_is_configurable() {
        let platform = crate::platform::new_shared_platform_state();
        {
            let mut state = lock_platform_state(&platform);
            state.set_clear_color(Color::rgba(0, 0, 0, 0));
            state.set_antialiasing(Antialiasing::Off);
        }
        let command = DrawCommand::Circle {
            center: Vec2 { x: 8.2, y: 8.4 },
            radius: 4.3,
            color: Color::WHITE,
            shader: None,
        };
        let mut renderer = SoftwareRenderer::new(18, 18);
        renderer
            .render_commands(&platform, std::slice::from_ref(&command))
            .expect("hard circle");
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| matches!(pixel[3], 0 | 255))
        );

        lock_platform_state(&platform).set_antialiasing(Antialiasing::High);
        renderer
            .render_commands(&platform, &[command])
            .expect("smooth circle");
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .any(|pixel| pixel[3] > 0 && pixel[3] < 255)
        );
    }

    #[test]
    fn software_mesh_attributes_use_perspective_correct_weights() {
        let vertex = |clip_w| crate::render3d::ProjectedVertex {
            clip_position: [0.0, 0.0, 0.0, clip_w],
            ndc: [0.0; 3],
            uv: [0.0; 2],
            color: [1.0; 4],
            world_position: [0.0; 3],
            world_normal: [0.0, 0.0, 1.0],
            world_tangent: [1.0, 0.0, 0.0],
            tangent_sign: 1.0,
        };
        let vertices = [vertex(1.0), vertex(2.0), vertex(4.0)];
        let weights = perspective_correct_weights(&vertices, [0.25, 0.25, 0.5])
            .expect("valid perspective weights");
        assert!((weights[0] - 0.5).abs() < 1e-6);
        assert!((weights[1] - 0.25).abs() < 1e-6);
        assert!((weights[2] - 0.25).abs() < 1e-6);
    }

    #[test]
    fn translucent_meshes_blend_after_opaque_independent_of_submission_order() {
        use crate::mesh::{MeshData, MeshHandle, Submesh, Vertex};
        let mesh = MeshHandle::new(
            MeshData::new(
                "layers",
                vec![
                    Vertex::from_position([-1.0, -1.0, 0.0]),
                    Vertex::from_position([1.0, -1.0, 0.0]),
                    Vertex::from_position([0.0, 1.0, 0.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "layer".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .unwrap(),
        )
        .unwrap();
        let camera = crate::render3d::Camera3D::default();
        let layer = |z, tint| {
            DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
                mesh: mesh.clone(),
                model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, z)),
                view_projection: camera.view_projection(1.0),
                camera_position: camera.position,
                tint,
                texture: None,
                materials: Vec::new(),
                surface_shader: Default::default(),
                shader: None,
                double_sided: true,
                casts_shadows: false,
                receives_shadows: false,
                filter: None,
            })
        };
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(0, 0, 0, 0));
        lock_platform_state(&platform).set_antialiasing(Antialiasing::Off);
        let near = layer(2.0, Color::rgba(255, 0, 0, 128));
        let middle = layer(1.0, Color::rgba(0, 0, 255, 128));
        let far = layer(0.0, Color::rgba(0, 255, 0, 255));
        let mut a = SoftwareRenderer::new(64, 64);
        let mut b = SoftwareRenderer::new(64, 64);
        a.render_commands(&platform, &[near.clone(), far.clone(), middle.clone()])
            .unwrap();
        b.render_commands(&platform, &[middle.clone(), far.clone(), near.clone()])
            .unwrap();
        assert_eq!(
            a.pixels(),
            b.pixels(),
            "layer ordering must not depend on entity creation order"
        );
        let pixel = &a.pixels()[(32 * 64 + 32) * 4..(32 * 64 + 32) * 4 + 4];
        assert!(
            pixel[0] > pixel[2] && pixel[2] > 0 && pixel[1] > 0,
            "all three layers must contribute: {pixel:?}"
        );
        assert_eq!(pixel[3], 255);
        a.render_commands(&platform, &[near, middle]).unwrap();
        assert!(
            (190..=193).contains(&a.pixels()[(32 * 64 + 32) * 4 + 3]),
            "two half-alpha layers have three-quarter coverage"
        );
        assert!(
            a.depth[32 * 64 + 32].is_infinite(),
            "translucent fragments must not write opaque depth"
        );
    }

    #[test]
    fn software_renderer_draws_projected_mesh_with_depth() {
        use crate::mesh::{MeshData, MeshHandle, Submesh, Vertex};

        let mesh = MeshHandle::new(
            MeshData::new(
                "triangle",
                vec![
                    Vertex::from_position([-0.8, -0.8, 0.0]),
                    Vertex::from_position([0.8, -0.8, 0.0]),
                    Vertex::from_position([0.0, 0.8, 0.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .expect("mesh data"),
        )
        .expect("mesh handle");
        let camera = crate::render3d::Camera3D::default();
        let command = |z, tint| {
            DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
                mesh: mesh.clone(),
                model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, z)),
                view_projection: camera.view_projection(1.0),
                camera_position: camera.position,
                tint,
                texture: None,
                materials: Vec::new(),
                surface_shader: Default::default(),
                shader: None,
                double_sided: true,
                casts_shadows: true,
                receives_shadows: true,
                filter: None,
            })
        };
        let near = command(2.0, Color::rgba(255, 0, 0, 255));
        let far = command(-2.0, Color::rgba(0, 255, 0, 255));
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(0, 0, 0, 255));
        let mut renderer = SoftwareRenderer::new(64, 64);
        renderer
            .render_commands(&platform, &[near, far])
            .expect("render overlapping meshes");
        let center = (32usize * 64 + 32) * 4;
        assert!(
            renderer.pixels()[center] > renderer.pixels()[center + 1],
            "far mesh overwrote a nearer mesh: {:?}",
            &renderer.pixels()[center..center + 4]
        );
        assert!(renderer.depth[32 * 64 + 32].is_finite());
    }

    #[test]
    fn software_3d_antialiasing_respects_global_quality_without_touching_2d_overlays() {
        use crate::mesh::{MeshData, MeshHandle, Submesh, Vertex};

        let mesh = MeshHandle::new(
            MeshData::new(
                "antialiased triangle",
                vec![
                    Vertex::from_position([-0.73, -0.67, 0.0]),
                    Vertex::from_position([0.78, -0.61, 0.0]),
                    Vertex::from_position([-0.08, 0.81, 0.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .expect("mesh data"),
        )
        .expect("mesh handle");
        let camera = crate::render3d::Camera3D::default();
        let mesh_command = DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
            mesh,
            model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, 2.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        });
        let platform = crate::platform::new_shared_platform_state();
        {
            let mut state = lock_platform_state(&platform);
            state.set_clear_color(Color::rgba(0, 0, 0, 0));
            state.set_antialiasing(Antialiasing::Off);
        }
        let mut renderer = SoftwareRenderer::new(64, 64);
        renderer
            .render_commands(&platform, std::slice::from_ref(&mesh_command))
            .expect("hard 3D triangle");
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| matches!(pixel[3], 0 | 255)),
            "off mode must retain center-sampled 3D coverage"
        );
        assert!(renderer.three_d_aa_scratch.is_empty());

        lock_platform_state(&platform).set_antialiasing(Antialiasing::High);
        let overlay = DrawCommand::Rect {
            x: 0.0,
            y: 0.0,
            w: 8.0,
            h: 64.0,
            rotation: 0.0,
            offset: Vec2::default(),
            color: Color::rgba(20, 40, 60, 255),
            shader: None,
        };
        renderer
            .render_commands(&platform, &[mesh_command, overlay])
            .expect("smoothed 3D triangle with 2D overlay");
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .any(|pixel| pixel[3] > 0 && pixel[3] < 255),
            "high mode must generate partial 3D edge coverage"
        );
        for y in 0..64usize {
            let offset = (y * 64 + 4) * 4;
            assert_eq!(
                &renderer.pixels()[offset..offset + 4],
                &[20, 40, 60, 255],
                "the 2D overlay must be drawn after the 3D AA pass"
            );
        }
    }

    #[test]
    fn software_renderer_does_not_allocate_depth_for_2d_frames() {
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(1, 2, 3, 255));
        let mut renderer = SoftwareRenderer::new(640, 360);
        assert!(renderer.depth.is_empty());
        assert_eq!(renderer.depth.capacity(), 0);
        assert!(renderer.three_d_aa_scratch.is_empty());
        assert_eq!(renderer.three_d_aa_scratch.capacity(), 0);

        renderer
            .render_commands(
                &platform,
                &[DrawCommand::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 32.0,
                    h: 32.0,
                    rotation: 0.0,
                    offset: Vec2::default(),
                    color: Color::WHITE,
                    shader: None,
                }],
            )
            .expect("render 2D frame");
        assert!(renderer.depth.is_empty());
        assert_eq!(renderer.depth.capacity(), 0);
        assert!(renderer.three_d_aa_scratch.is_empty());
        assert_eq!(renderer.three_d_aa_scratch.capacity(), 0);

        renderer.resize(800, 450);
        assert!(renderer.depth.is_empty());
        assert_eq!(renderer.depth.capacity(), 0);
    }

    #[test]
    fn software_textured_mesh_observes_image_edits_on_the_next_draw() {
        use crate::mesh::{MeshData, MeshHandle, Submesh, Vertex};

        let mesh = MeshHandle::new(
            MeshData::new(
                "textured triangle",
                vec![
                    Vertex::from_position([-0.8, -0.8, 0.0]),
                    Vertex::from_position([0.8, -0.8, 0.0]),
                    Vertex::from_position([0.0, 0.8, 0.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .expect("mesh data"),
        )
        .expect("mesh handle");
        let texture =
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255])));
        let camera = crate::render3d::Camera3D::default();
        let command = DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
            mesh,
            model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, 2.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: Some(texture.clone()),
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        });
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(0, 0, 0, 255));
        let mut renderer = SoftwareRenderer::new(64, 64);
        renderer
            .render_commands(&platform, std::slice::from_ref(&command))
            .expect("render red texture");
        let center = (32usize * 64 + 32) * 4;
        assert!(renderer.pixels()[center] > renderer.pixels()[center + 1]);

        texture
            .replace_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([0, 255, 0, 255])))
            .expect("edit live texture");
        renderer
            .render_commands(&platform, &[command])
            .expect("render edited green texture");
        assert!(renderer.pixels()[center + 1] > renderer.pixels()[center]);
    }

    #[test]
    fn software_mesh_uses_imported_base_color_texture_per_submesh() {
        use crate::mesh::{MeshData, MeshHandle, MeshMaterial, Submesh, TextureBinding, Vertex};

        let red = ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255])));
        let green =
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([0, 255, 0, 255])));
        let material = |name: &str, image: ImageHandle| {
            let mut material = MeshMaterial::named(name);
            material.base_color_texture = Some(TextureBinding {
                source: format!("{name}.png"),
                tex_coord: 0,
                image: Some(image),
            });
            material
        };
        let mesh = MeshHandle::new(
            MeshData::new(
                "two materials",
                vec![
                    Vertex::from_position([-0.9, -0.7, 0.0]),
                    Vertex::from_position([-0.1, -0.7, 0.0]),
                    Vertex::from_position([-0.5, 0.7, 0.0]),
                    Vertex::from_position([0.1, -0.7, 0.0]),
                    Vertex::from_position([0.9, -0.7, 0.0]),
                    Vertex::from_position([0.5, 0.7, 0.0]),
                ],
                vec![0, 1, 2, 3, 4, 5],
                vec![
                    Submesh {
                        name: "left".into(),
                        first_index: 0,
                        index_count: 3,
                        material: Some(0),
                    },
                    Submesh {
                        name: "right".into(),
                        first_index: 3,
                        index_count: 3,
                        material: Some(1),
                    },
                ],
                vec![material("red", red), material("green", green)],
                true,
            )
            .expect("mesh data"),
        )
        .expect("mesh handle");
        let camera = crate::render3d::Camera3D::default();
        let command = DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
            mesh,
            model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, 2.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: None,
            materials: Vec::new(),
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        });
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(0, 0, 0, 255));
        let mut renderer = SoftwareRenderer::new(64, 64);
        renderer
            .render_commands(&platform, &[command])
            .expect("render imported material textures");

        let mut left_red = 0usize;
        let mut right_green = 0usize;
        for (index, pixel) in renderer.pixels().chunks_exact(4).enumerate() {
            let x = index % 64;
            if x < 32 && pixel[0] > pixel[1] {
                left_red += 1;
            }
            if x >= 32 && pixel[1] > pixel[0] {
                right_green += 1;
            }
        }
        assert!(left_red > 20, "left material did not render its red image");
        assert!(
            right_green > 20,
            "right material did not render its green image"
        );
    }

    #[test]
    fn software_mesh_observes_reusable_material_texture_edits() {
        use crate::mesh::{
            MaterialHandle, MeshData, MeshHandle, MeshMaterial, Submesh, TextureBinding, Vertex,
        };

        let red = ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([255, 0, 0, 255])));
        let green =
            ImageHandle::from_rgba_image(RgbaImage::from_pixel(1, 1, Rgba([0, 255, 0, 255])));
        let mut initial = MeshMaterial::named("live override");
        initial.base_color_texture = Some(TextureBinding {
            source: "red.png".into(),
            tex_coord: 0,
            image: Some(red),
        });
        let material = MaterialHandle::new(initial).expect("material handle");
        let mesh = MeshHandle::new(
            MeshData::new(
                "material override triangle",
                vec![
                    Vertex::from_position([-0.8, -0.8, 0.0]),
                    Vertex::from_position([0.8, -0.8, 0.0]),
                    Vertex::from_position([0.0, 0.8, 0.0]),
                ],
                vec![0, 1, 2],
                vec![Submesh {
                    name: "triangle".into(),
                    first_index: 0,
                    index_count: 3,
                    material: None,
                }],
                Vec::new(),
                true,
            )
            .expect("mesh data"),
        )
        .expect("mesh handle");
        let camera = crate::render3d::Camera3D::default();
        let command = DrawCommand::Mesh3D(crate::render3d::Mesh3DCommand {
            mesh,
            model: crate::render3d::Mat4::translation(crate::render3d::Vec3::new(0.0, 0.0, 2.0)),
            view_projection: camera.view_projection(1.0),
            camera_position: camera.position,
            tint: Color::WHITE,
            texture: None,
            materials: vec![Some(material.clone())],
            surface_shader: Default::default(),
            shader: None,
            double_sided: true,
            casts_shadows: true,
            receives_shadows: true,
            filter: None,
        });
        let platform = crate::platform::new_shared_platform_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(0, 0, 0, 255));
        let mut renderer = SoftwareRenderer::new(64, 64);
        let center = (32usize * 64 + 32) * 4;

        renderer
            .render_commands(&platform, std::slice::from_ref(&command))
            .expect("render red material");
        assert!(renderer.pixels()[center] > renderer.pixels()[center + 1]);

        material
            .mutate(move |material| {
                material.base_color_texture = Some(TextureBinding {
                    source: "green.png".into(),
                    tex_coord: 0,
                    image: Some(green),
                });
                Ok(())
            })
            .expect("edit reusable material");
        renderer
            .render_commands(&platform, &[command])
            .expect("render edited green material");
        assert!(renderer.pixels()[center + 1] > renderer.pixels()[center]);
    }

    #[test]
    fn cached_text_layout_is_shared_and_public_metrics_remain_independent() {
        let request = TextRenderRequest {
            text: "Cached layout identity".repeat(8),
            bounds: Rect::default(),
            rotation: 0.0,
            pivot: Vec2::default(),
            color: Color::WHITE,
            font: FontHandle::Default,
            scale: 19.0,
            min_scale: 19.0,
            text_scale: TextScaleMode::None,
            align_x: TextAlignX::Left,
            align_y: TextAlignY::Top,
            wrap: TextWrapMode::None,
            padding_x: 0.0,
            padding_y: 0.0,
            line_spacing: 1.0,
            letter_spacing: 0.0,
            tab_size: 4.0,
            stretch_width: 0.0,
            stretch_height: 0.0,
            rich_text: Vec::new(),
            antialiasing: TextAntialiasing::Off,
        };
        let first = prepare_text_layout(&request).expect("first layout");
        let second = prepare_text_layout(&request).expect("cached layout");
        assert!(Arc::ptr_eq(&first, &second));
        let mut metrics = measure_text(&request).expect("metrics");
        metrics.letter_bounds.clear();
        assert!(!first.metrics.letter_bounds.is_empty());
        assert_eq!(
            text_letter_bounds(&request).len(),
            first.metrics.letter_bounds.len()
        );
        let mut changed = request.clone();
        changed.scale += 1.0;
        let changed_layout = prepare_text_layout(&changed).expect("changed layout");
        assert!(!Arc::ptr_eq(&first, &changed_layout));
        rasterize_text_sprite(&request).expect("render shared layout");
        assert!(Arc::ptr_eq(&first, &prepare_text_layout(&request).unwrap()));

        let original = rasterize_text_sprite(&request).unwrap();
        let mut translated = request.clone();
        translated.bounds.x = -1234.25;
        translated.bounds.y = 345.75;
        translated.pivot = Vec2 {
            x: -1200.0,
            y: 350.0,
        };
        let moved = rasterize_text_sprite(&translated).unwrap();
        assert!(
            Arc::ptr_eq(&original.image, &moved.image),
            "camera movement must reuse glyph pixels"
        );
        assert_eq!(
            moved.dest.x,
            (original.dest.x + translated.bounds.x).round()
        );
        assert_eq!(
            moved.dest.y,
            (original.dest.y + translated.bounds.y).round()
        );
        assert_eq!(moved.pivot.x, translated.pivot.x);
        assert_eq!(moved.pivot.y, translated.pivot.y);
        assert_eq!(
            text_sprite_cache_id(&request),
            text_sprite_cache_id(&translated),
            "camera movement must reuse the GPU texture"
        );
        assert_ne!(
            text_render_request_cache_id(&request),
            text_render_request_cache_id(&translated),
            "caret layout must retain world positions"
        );
        translated.scale += 1.0;
        assert_ne!(
            text_sprite_cache_id(&request),
            text_sprite_cache_id(&translated),
            "font edits must invalidate the GPU texture"
        );
    }
    fn wrap_paragraph_word_reference(
        font: &Font,
        text: &str,
        px: f32,
        limit: f32,
        letter_spacing: f32,
        tab_size: f32,
    ) -> Vec<String> {
        if limit <= 0.0 || !limit.is_finite() {
            return vec![text.to_string()];
        }

        let tokens = whitespace_preserving_tokens(text);
        if text.is_empty() {
            return vec![String::new()];
        }

        let mut lines = Vec::new();
        let mut current = String::new();

        for token in tokens {
            let mut candidate = String::with_capacity(current.len() + token.len());
            candidate.push_str(&current);
            candidate.push_str(token);
            let candidate_width =
                measure_line_width(font, &candidate, px, letter_spacing, tab_size);
            if !current.is_empty() && candidate_width > limit {
                lines.push(current);
                current = String::new();
            }

            let token_width = measure_line_width(font, token, px, letter_spacing, tab_size);
            let token_is_word = token.chars().any(|ch| !ch.is_whitespace());
            if current.is_empty() && token_is_word && token_width > limit {
                let mut wrapped =
                    wrap_paragraph_char(font, token, px, limit, letter_spacing, tab_size);
                current = wrapped.pop().unwrap_or_default();
                lines.extend(wrapped);
            } else {
                current.push_str(token);
            }
        }

        if current.is_empty() {
            lines.push(String::new());
        } else {
            lines.push(current);
        }

        lines
    }

    #[test]
    fn incremental_word_wrap_matches_full_measurement_with_kerning_and_whitespace() {
        let font = load_font(&FontHandle::Default).expect("default font");
        for text in [
            "",
            " ",
            "AV AVATAR To Wa",
            "  a\t b   c  ",
            "é漢字 test café 🌍",
            "averylongwordwithoutspaces next",
            "one two three four five six seven",
        ] {
            for limit in [0.0, 1.0, 19.0, 53.5, 200.0, 1000.0, f32::INFINITY, f32::NAN] {
                for spacing in [-20.0, -0.7, 0.0, 2.3] {
                    for tab_size in [1.0, 4.0, f32::NAN] {
                        assert_eq!(
                            wrap_paragraph_word(&font, text, 19.0, limit, spacing, tab_size),
                            wrap_paragraph_word_reference(
                                &font, text, 19.0, limit, spacing, tab_size
                            ),
                            "{text:?}, limit {limit}, spacing {spacing}, tab {tab_size}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "performance benchmark; run in release mode with --ignored --nocapture"]
    fn benchmark_word_wrapping() {
        use std::{hint::black_box, time::Instant};
        let font = load_font(&FontHandle::Default).expect("default font");
        let text = "AVATAR and To with Unicode café text ".repeat(200);
        for limit in [300.0, 1920.0, 100_000.0] {
            for (name, wrap) in [
                (
                    "full measurement",
                    wrap_paragraph_word_reference
                        as fn(&Font, &str, f32, f32, f32, f32) -> Vec<String>,
                ),
                ("incremental", wrap_paragraph_word),
            ] {
                let start = Instant::now();
                for _ in 0..100 {
                    black_box(wrap(&font, black_box(&text), 19.0, limit, 0.0, 4.0));
                }
                eprintln!(
                    "word wrap limit {limit}, {name}: {:?}/layout",
                    start.elapsed() / 100
                );
            }
        }
    }

    #[test]
    fn drained_frames_reuse_memory_without_mixing_their_commands() {
        let circle = |x| DrawCommand::Circle {
            center: Vec2 { x, y: 0.0 },
            radius: 1.0,
            color: Color::WHITE,
            shader: None,
        };
        let places = |commands: &[DrawCommand]| -> Vec<f32> {
            let x = |command: &DrawCommand| match command {
                DrawCommand::Circle { center, .. } => center.x,
                _ => f32::NEG_INFINITY,
            };
            commands.iter().map(x).collect()
        };
        let mut state = RenderState::default();
        let mut held = Vec::new();
        for frame in 0..8 {
            let first = frame as f32 * 100.0;
            state.camera_offset.x = (frame % 3) as f32;
            let count = [5, 40, 0, 7][frame % 4];
            state.queue_all((0..count).map(|index| circle(first + index as f32)));
            state.set_screen_space(true);
            state.queue(circle(first + 90.0));
            state.set_screen_space(false);
            let mut expected: Vec<f32> = (0..count)
                .map(|index| first + (index + frame % 3) as f32)
                .collect();
            expected.extend([f32::NEG_INFINITY, first + 90.0]);
            let commands = state.drain_without_remembering();
            assert_eq!(places(&commands), expected);
            state.remember_last_frame(Arc::new(commands));
            let last = state.last_frame_commands.clone().expect("a last frame");
            assert_eq!(places(&last), expected);
            // Someone may still look at an older frame.
            if frame % 2 == 0 {
                held.push((last, expected));
            }
        }
        for (commands, expected) in held {
            assert_eq!(places(&commands), expected);
        }
    }

    #[test]
    fn screen_space_hud_is_drawn_after_post_processing() {
        use crate::post_process::{Effect, InvertConfig};
        let platform = crate::platform::new_shared_platform_state();
        let state = new_shared_render_state();
        lock_platform_state(&platform).set_clear_color(Color::rgba(100, 20, 10, 255));
        {
            let mut state = state.lock().unwrap();
            state.edit_post_process(|stack| {
                stack.push(Effect::Invert(InvertConfig::default()));
            });
            state.set_screen_space(true);
            state.queue(DrawCommand::Rect {
                x: 0.0,
                y: 0.0,
                w: 1.0,
                h: 1.0,
                rotation: 0.0,
                offset: Vec2::default(),
                color: Color::rgba(220, 40, 10, 255),
                shader: None,
            });
            state.set_screen_space(false);
        }
        let mut renderer = SoftwareRenderer::new(2, 2);
        renderer.render(&platform, &state).unwrap();
        assert_eq!(&renderer.pixels()[0..4], &[220, 40, 10, 255]);
        assert_eq!(&renderer.pixels()[4..8], &[155, 235, 245, 255]);
    }

    #[test]
    fn two_d_post_process_applies_ordered_effects_and_keeps_frame_history() {
        use crate::post_process::{Effect, InvertConfig, MotionBlurConfig, QuantizationConfig};
        let platform = crate::platform::new_shared_platform_state();
        let state = new_shared_render_state();
        let lighting = crate::lighting::LightConfig {
            enabled: false,
            ..Default::default()
        };
        let mut renderer = SoftwareRenderer::new(2, 2);
        lock_platform_state(&platform).set_clear_color(Color::rgba(100, 20, 10, 255));
        state.lock().unwrap().edit_post_process(|stack| {
            stack.push(Effect::Invert(InvertConfig::default()));
            stack.push(Effect::Quantization(QuantizationConfig {
                levels: 3,
                dither_strength: 0.0,
            }));
        });
        renderer
            .render_post_processed_2d(&platform, &state, &[], &lighting, &[], &[])
            .unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| pixel == [128, 255, 255, 255])
        );
        state.lock().unwrap().edit_post_process(|stack| {
            stack.effects.clear();
            stack.push(Effect::MotionBlur(MotionBlurConfig { strength: 0.5 }));
        });
        renderer
            .render_post_processed_2d(&platform, &state, &[], &lighting, &[], &[])
            .unwrap();
        lock_platform_state(&platform).set_clear_color(Color::rgba(200, 40, 30, 255));
        renderer
            .render_post_processed_2d(&platform, &state, &[], &lighting, &[], &[])
            .unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| pixel == [150, 30, 20, 255])
        );
        renderer.resize(3, 2);
        renderer
            .render_post_processed_2d(&platform, &state, &[], &lighting, &[], &[])
            .unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| pixel == [200, 40, 30, 255])
        );
        state
            .lock()
            .unwrap()
            .edit_post_process(|stack| stack.enabled = false);
        lock_platform_state(&platform).set_clear_color(Color::rgba(1, 2, 3, 255));
        renderer
            .render_post_processed_2d(&platform, &state, &[], &lighting, &[], &[])
            .unwrap();
        assert!(
            renderer
                .pixels()
                .chunks_exact(4)
                .all(|pixel| pixel == [1, 2, 3, 255])
        );
    }
}
