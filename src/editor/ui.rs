//! Immediate-mode editor controls. GPU windows record batched draw commands
//! for the game renderer; the pixel painter is the compatibility/test path.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use fontdue::{Font, Metrics};
use serde::{Deserialize, Serialize};

/// Open Sans — a clean, highly legible proportional sans-serif used for all
/// editor chrome (labels, buttons, fields). Pairs naturally with Material Icons.
const EDITOR_FONT_BYTES: &[u8] = include_bytes!("assets/OpenSans-Regular.ttf");

/// Google Material Icons, rendered by codepoint for editor glyphs.
const ICON_FONT_BYTES: &[u8] = include_bytes!("assets/MaterialIcons-Regular.ttf");

/// UI labels reuse a very small set of font sizes and characters. Caching the
/// coverage masks avoids asking `fontdue` to rasterize the same glyph hundreds
/// of times every redraw. Both limits are deliberately conservative: custom
/// fonts and unusual Unicode input cannot grow editor memory without bound.
const GLYPH_CACHE_ENTRY_LIMIT: usize = 1_024;
const GLYPH_CACHE_BYTE_LIMIT: usize = 8 * 1024 * 1024;

/// Named Google Material Icons codepoints used across the editor.
pub mod icon {
    pub const ADD: char = '\u{e145}';
    pub const SAVE: char = '\u{e161}';
    pub const FOLDER_OPEN: char = '\u{e2c8}';
    pub const DELETE: char = '\u{e872}';
    pub const PLAY: char = '\u{e037}';
    pub const PAUSE: char = '\u{e034}';
    pub const STOP: char = '\u{e047}';
    pub const SKIP_NEXT: char = '\u{e044}';
    pub const REPLAY: char = '\u{e042}';
    pub const CODE: char = '\u{e86f}';
    pub const GRID_ON: char = '\u{e3ec}';
    pub const GRID_OFF: char = '\u{e3eb}';
    pub const CROP_SQUARE: char = '\u{e3c6}';
    pub const TITLE: char = '\u{e264}';
    pub const TEXT_FIELDS: char = '\u{e262}';
    pub const NUMBERS: char = '\u{eac7}';
    pub const CHECK_BOX: char = '\u{e834}';
    pub const EXTENSION: char = '\u{e87b}';
    pub const FORMAT_LIST_BULLETED: char = '\u{e241}';
    pub const TABLE_ROWS: char = '\u{f101}';
    pub const IMAGE: char = '\u{e3f4}';
    pub const DATA_OBJECT: char = '\u{ead3}';
    pub const TUNE: char = '\u{e429}';
    pub const VIEW_IN_AR: char = '\u{e9fe}';
    pub const NOTE_ADD: char = '\u{e89c}';
    pub const ADD_CIRCLE: char = '\u{e147}';
    pub const ACCOUNT_TREE: char = '\u{e97a}';
    pub const VIEW_QUILT: char = '\u{e8f1}';
    pub const PLAYLIST_ADD: char = '\u{e03b}';
    pub const BORDER_ALL: char = '\u{e228}';
    pub const EXPAND_MORE: char = '\u{e5cf}';
    pub const CHEVRON_RIGHT: char = '\u{e5cc}';
    pub const CHEVRON_LEFT: char = '\u{e5cb}';
    pub const CONTENT_COPY: char = '\u{e14d}';
    pub const CONTENT_PASTE: char = '\u{e14f}';
    pub const CREATE_NEW_FOLDER: char = '\u{e2cc}';
    pub const EDIT: char = '\u{e3c9}';
    pub const OPEN_IN_NEW: char = '\u{e89e}';
    pub const FOLDER: char = '\u{e2c7}';
    pub const ARROW_UPWARD: char = '\u{e5d8}';
    pub const ARROW_DOWNWARD: char = '\u{e5db}';
    pub const INSERT_DRIVE_FILE: char = '\u{e24d}';
    pub const AUDIOTRACK: char = '\u{e3a1}';
    pub const FONT_DOWNLOAD: char = '\u{e167}';
    pub const ARTICLE: char = '\u{ef42}';
    pub const PALETTE: char = '\u{e40a}';
    pub const SEARCH: char = '\u{e8b6}';
    pub const HISTORY: char = '\u{e889}';
    pub const VISIBILITY: char = '\u{e8f4}';
    pub const VISIBILITY_OFF: char = '\u{e8f5}';
    pub const RESTART_ALT: char = '\u{f053}';
    pub const CENTER_FOCUS: char = '\u{e3b4}';
    pub const MY_LOCATION: char = '\u{e55c}';
    pub const SWAP: char = '\u{e8f1}';
    /// A panel header's buttons to float it and to dock it.
    pub const FLOAT: char = '\u{e8aa}';
    pub const DOCK: char = '\u{e949}';
    pub const CHECK: char = '\u{e5ca}';
    pub const MORE_VERT: char = '\u{e5d4}';
    pub const LOCK: char = '\u{e897}';
    pub const LOCK_OPEN: char = '\u{e898}';
    pub const UNFOLD_MORE: char = '\u{e5d7}';
    pub const UNFOLD_LESS: char = '\u{e5d6}';
    pub const FULLSCREEN: char = '\u{e5d0}';
    pub const FULLSCREEN_EXIT: char = '\u{e5d1}';
    pub const SELECT_ALL: char = '\u{e162}';
    pub const ZOOM_OUT_MAP: char = '\u{e56b}';
    pub const NEAR_ME: char = '\u{e569}';
    pub const TEXTURE: char = '\u{e421}';
    pub const ANCHOR: char = '\u{f1cd}';
    pub const WORKSPACES: char = '\u{e1a0}';
    pub const LIGHTBULB: char = '\u{e0f0}';
    pub const KEYBOARD: char = '\u{e312}';
    pub const SETTINGS: char = '\u{e8b8}';
    pub const POLYLINE: char = '\u{ebbb}';
    pub const CLOUD_DOWNLOAD: char = '\u{e2c0}';
    pub const GRID_4X4: char = '\u{e05f}';
    pub const OPEN_WITH: char = '\u{e89f}';
    pub const ASPECT_RATIO: char = '\u{e85b}';
    pub const ROTATE_RIGHT: char = '\u{e419}';
    pub const TRANSFORM: char = '\u{e428}';
    pub const PHONE_ANDROID: char = '\u{e324}';
    pub const VIDEOCAM: char = '\u{e04b}';
    pub const SCREEN_ROTATION: char = '\u{e1c1}';
    pub const WB_SUNNY: char = '\u{e430}';
    pub const VOLUME_UP: char = '\u{e050}';
    pub const CLOSE: char = '\u{e5cd}';
    /// Rates a language's relative runtime speed in the Hub.
    pub const BOLT: char = '\u{ea0b}';
    /// A language whose runtime has to be downloaded first.
    pub const DOWNLOAD: char = '\u{f090}';
    pub const ERROR: char = '\u{e000}';
    pub const LIGHT_MODE: char = '\u{e518}';
    pub const DARK_MODE: char = '\u{e51c}';
    pub const UNDO: char = '\u{e166}';
    pub const REDO: char = '\u{e15a}';
    pub const WARNING: char = '\u{e002}';
    pub const HELP: char = '\u{e887}';
    pub const CHECK_CIRCLE: char = '\u{e86c}';
    pub const SWAP_HORIZ: char = '\u{e8d4}';
    pub const DESKTOP: char = '\u{e30c}';
    pub const WINDOW: char = '\u{f088}';
    pub const GLOBE: char = '\u{e894}';
    pub const ANDROID: char = '\u{e859}';
    pub const PHONE_IPHONE: char = '\u{e325}';
    pub const AUTO_FIX: char = '\u{e663}';
    pub const BUILD: char = '\u{e869}';
    pub const ARROW_BACK: char = '\u{e5c4}';
    pub const TERMINAL: char = '\u{eb8e}';
    /// A pair of dice: the Hub's "surprise me" language pick.
    pub const CASINO: char = '\u{eb40}';
}

/// An RGBA color in `[r, g, b, a]` byte order.
pub type Rgba = [u8; 4];

/// A rectangle in framebuffer pixel coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn shrink(&self, amount: f32) -> Rect {
        Rect::new(
            self.x + amount,
            self.y + amount,
            (self.w - amount * 2.0).max(0.0),
            (self.h - amount * 2.0).max(0.0),
        )
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// Corner radius for panels, cards and modal dialogs. Controls inside them use
/// [`Theme::corner_radius`]; these are the containers.
pub const PANEL_RADIUS: f32 = 6.0;

/// Corner radius for recessed strips and rows drawn inside a panel, such as a
/// path preview or a list row.
pub const INSET_RADIUS: f32 = 3.0;

/// Dim drawn over the app behind a modal dialog.
pub const SCRIM: Rgba = [0, 0, 0, 120];

/// The editor color palette. Serializable so it can be loaded from and written
/// to `editor_theme.json`; the [`Default`] is a Visual Studio Code "Dark+"
/// inspired scheme.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    /// Side panel background.
    pub panel: Rgba,
    /// Alternate/recessed panel background (rows, sub-headers).
    pub panel_alt: Rgba,
    /// Title bar / toolbar background.
    pub toolbar: Rgba,
    /// 2D viewport backdrop behind the scene area.
    pub viewport_bg: Rgba,
    /// Hairline borders.
    pub border: Rgba,
    /// Primary text.
    pub text: Rgba,
    /// Secondary/disabled text.
    pub text_dim: Rgba,
    /// Button face.
    pub button: Rgba,
    /// Button face when hovered.
    pub button_hover: Rgba,
    /// Selected/active highlight (e.g. selected list row).
    pub button_active: Rgba,
    /// Text input background.
    pub field: Rgba,
    /// Text input background when focused.
    pub field_focus: Rgba,
    /// Accent color (focus rings, highlights).
    pub accent: Rgba,
    /// Selection outline in the viewport.
    pub selection: Rgba,
    /// Destructive action color.
    pub danger: Rgba,
    /// Splitter handle color.
    pub splitter: Rgba,
    /// Splitter handle color when hovered/dragged.
    pub splitter_hover: Rgba,
    /// Panel header strip background.
    pub header: Rgba,
    /// Faint viewport grid lines.
    pub grid: Rgba,
    /// Corner radius for buttons and fields, in pixels.
    pub corner_radius: f32,
}

impl Default for Theme {
    fn default() -> Self {
        super::theme::PRESETS[0].theme()
    }
}

/// Pack an RGBA color into the `0x00RRGGBB` word softbuffer presents.
#[inline]
fn pack(color: Rgba) -> u32 {
    (color[2] as u32) | ((color[1] as u32) << 8) | ((color[0] as u32) << 16)
}

/// Alpha-blend `src` over an existing packed `dst` pixel.
#[inline]
fn blend(dst: u32, src: Rgba) -> u32 {
    let a = src[3] as u32;
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return pack(src);
    }
    let inv = 255 - a;
    let dr = (dst >> 16) & 0xff;
    let dg = (dst >> 8) & 0xff;
    let db = dst & 0xff;
    let r = (src[0] as u32 * a + dr * inv) / 255;
    let g = (src[1] as u32 * a + dg * inv) / 255;
    let b = (src[2] as u32 * a + db * inv) / 255;
    b | (g << 8) | (r << 16)
}

/// Twice the signed area of triangle `(a, b, c)`. Used as an edge function for
/// point-in-triangle tests.
fn edge(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

/// Signed distance from a point to a rounded rectangle's edge (negative
/// inside). Used to render antialiased rounded corners.
fn round_rect_sdf(rect: Rect, radius: f32, cx: f32, cy: f32) -> f32 {
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let r = radius.min(hw).min(hh).max(0.0);
    let px = cx - (rect.x + hw);
    let py = cy - (rect.y + hh);
    let dx = px.abs() - (hw - r);
    let dy = py.abs() - (hh - r);
    let ax = dx.max(0.0);
    let ay = dy.max(0.0);
    (ax * ax + ay * ay).sqrt() + dx.max(dy).min(0.0) - r
}

/// A conservative span strictly inside the antialiased edge. The middle rows
/// can extend almost to the sides; corner rows retain only the central strip.
/// Leave a whole pixel of margin so fractional bounds keep the scalar SDF's
/// coverage and rounding exactly at the boundary.
fn round_rect_inner_span(rect: Rect, radius: f32, y: i64) -> Option<(i64, i64)> {
    let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
    let cy = y as f32 + 0.5;
    if cy < rect.y + 1.0 || cy > rect.bottom() - 1.0 {
        return None;
    }
    let inset = if cy >= rect.y + r + 1.0 && cy <= rect.bottom() - r - 1.0 {
        1.0
    } else {
        r + 1.0
    };
    let left = (rect.x + inset).ceil() as i64;
    let right = (rect.right() - inset).floor() as i64;
    (left < right).then_some((left, right))
}

/// A pair of fonts (UI text + Material Icons), loaded once and shared cheaply.
#[derive(Clone)]
pub struct Fonts {
    pub text: Arc<Font>,
    pub icons: Arc<Font>,
    glyph_cache: Arc<Mutex<GlyphRasterCache>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum FontFace {
    Text,
    Icons,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct GlyphCacheKey {
    face: FontFace,
    character: char,
    size_bits: u32,
}

#[derive(Debug)]
pub(super) struct CachedGlyph {
    pub(super) metrics: Metrics,
    pub(super) bitmap: Box<[u8]>,
}

#[derive(Debug)]
struct GlyphCacheEntry {
    glyph: Arc<CachedGlyph>,
    last_used: u64,
}

#[derive(Debug)]
struct GlyphRasterCache {
    entries: HashMap<GlyphCacheKey, GlyphCacheEntry>,
    bitmap_bytes: usize,
    clock: u64,
    entry_limit: usize,
    byte_limit: usize,
}

impl GlyphRasterCache {
    fn new(entry_limit: usize, byte_limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            bitmap_bytes: 0,
            clock: 0,
            entry_limit,
            byte_limit,
        }
    }

    fn get(&mut self, key: GlyphCacheKey) -> Option<Arc<CachedGlyph>> {
        self.clock = self.clock.wrapping_add(1);
        let entry = self.entries.get_mut(&key)?;
        entry.last_used = self.clock;
        Some(Arc::clone(&entry.glyph))
    }

    fn insert(&mut self, key: GlyphCacheKey, glyph: Arc<CachedGlyph>) {
        let bytes = glyph.bitmap.len();
        if self.entry_limit == 0 || bytes > self.byte_limit {
            return;
        }
        if let Some(existing) = self.entries.remove(&key) {
            self.bitmap_bytes = self
                .bitmap_bytes
                .saturating_sub(existing.glyph.bitmap.len());
        }
        while !self.entries.is_empty()
            && (self.entries.len() >= self.entry_limit
                || self.bitmap_bytes.saturating_add(bytes) > self.byte_limit)
        {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_used)
                .map(|(key, _)| *key)
            else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bitmap_bytes = self.bitmap_bytes.saturating_sub(removed.glyph.bitmap.len());
            }
        }
        self.clock = self.clock.wrapping_add(1);
        self.bitmap_bytes = self.bitmap_bytes.saturating_add(bytes);
        self.entries.insert(
            key,
            GlyphCacheEntry {
                glyph,
                last_used: self.clock,
            },
        );
    }
}

impl Fonts {
    fn rasterize_cached(&self, face: FontFace, character: char, size: f32) -> Arc<CachedGlyph> {
        let key = GlyphCacheKey {
            face,
            character,
            size_bits: size.to_bits(),
        };
        if let Ok(mut cache) = self.glyph_cache.lock()
            && let Some(glyph) = cache.get(key)
        {
            return glyph;
        }

        // Rasterize outside the lock so separate editor windows never block
        // each other on the expensive part of a cache miss.
        let font = match face {
            FontFace::Text => &self.text,
            FontFace::Icons => &self.icons,
        };
        let (metrics, bitmap) = font.rasterize(character, size);
        let glyph = Arc::new(CachedGlyph {
            metrics,
            bitmap: bitmap.into_boxed_slice(),
        });
        if let Ok(mut cache) = self.glyph_cache.lock() {
            // Another window may have populated the same key meanwhile. Reuse
            // that allocation and discard this duplicate if so.
            if let Some(existing) = cache.get(key) {
                return existing;
            }
            cache.insert(key, Arc::clone(&glyph));
        }
        glyph
    }
}

/// An active rotation applied to subsequent drawing: rotate by `angle`
/// (encoded as `sin`/`cos`) about the screen-space pivot `(px, py)`.
#[derive(Clone, Copy)]
pub struct RotXform {
    pub(super) px: f32,
    pub(super) py: f32,
    pub(super) sin: f32,
    pub(super) cos: f32,
}

/// Draws shapes and text into a borrowed framebuffer with an optional clip.
pub struct Painter<'a> {
    buffer: &'a mut [u32],
    canvas: Option<&'a mut super::canvas::Canvas>,
    width: usize,
    height: usize,
    font: Arc<Font>,
    fonts: Fonts,
    /// Clip bounds in pixels: `[x0, y0, x1, y1)`.
    clip: [i64; 4],
    /// When set, fills and images are rasterized rotated about a pivot so the
    /// editor preview can mirror the runtime's per-entity rotation.
    rot: Option<RotXform>,
    /// Opacity applied to everything drawn (1 = as given), for fades.
    fade: f32,
}

impl<'a> Painter<'a> {
    pub fn new(buffer: &'a mut [u32], width: usize, height: usize, fonts: Fonts) -> Self {
        Self {
            buffer,
            canvas: None,
            width,
            height,
            font: Arc::clone(&fonts.text),
            fonts,
            clip: [0, 0, width as i64, height as i64],
            rot: None,
            fade: 1.0,
        }
    }

    pub(super) fn recording(
        canvas: &'a mut super::canvas::Canvas,
        width: usize,
        height: usize,
        fonts: Fonts,
    ) -> Self {
        Self {
            buffer: &mut [],
            canvas: Some(canvas),
            width,
            height,
            font: Arc::clone(&fonts.text),
            fonts,
            clip: [0, 0, width as i64, height as i64],
            rot: None,
            fade: 1.0,
        }
    }

    #[cfg(all(test, feature = "vulkan", target_os = "linux"))]
    pub fn uses_game_renderer(&self) -> bool {
        self.canvas.is_some()
    }

    /// Draw the scene frame `serial` again. False if it is no longer there.
    pub fn reuse_game_scene(&mut self, serial: u64, area: Rect) -> bool {
        let clip = self.clip;
        self.canvas.as_deref_mut().is_some_and(|canvas| canvas.reuse_scene(serial, area, clip))
    }

    pub fn is_recording(&self) -> bool {
        self.canvas.is_some()
    }

    pub fn game_scene(
        &mut self,
        serial: u64,
        platform: crate::platform::SharedPlatformState,
        state: crate::renderer::SharedRenderState,
        area: Rect,
        logical: [u32; 2],
    ) -> bool {
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.scene(serial, platform, state, area, logical, self.clip);
            true
        } else {
            false
        }
    }

    /// Rotate subsequent drawing by `angle` radians about the screen point
    /// `(px, py)`. Returns the previous transform to restore afterwards with
    /// [`Painter::set_rotation_raw`]. A near-zero angle clears rotation so the
    /// fast axis-aligned paths stay in use.
    pub fn push_rotation(&mut self, px: f32, py: f32, angle: f32) -> Option<RotXform> {
        let prev = self.rot;
        self.rot = if angle.abs() < 1e-4 {
            None
        } else {
            Some(RotXform {
                px,
                py,
                sin: angle.sin(),
                cos: angle.cos(),
            })
        };
        prev
    }

    pub fn set_rotation_raw(&mut self, rot: Option<RotXform>) {
        self.rot = rot;
    }

    /// Scale subsequent drawing by `scale` about the screen point `(px, py)`
    /// (opening dialogs grow into place). Returns the previous transform for
    /// [`Self::set_rotation_raw`].
    pub fn push_scale(&mut self, px: f32, py: f32, scale: f32) -> Option<RotXform> {
        let prev = self.rot;
        if (scale - 1.0).abs() > 1e-4 && scale > 0.0 {
            // A rotation by 0 whose "cosine" is the scale: every transform
            // site (software and recorded) scales about the pivot.
            self.rot = Some(RotXform { px, py, sin: 0.0, cos: scale });
        }
        prev
    }

    /// Multiply the opacity of subsequent drawing by `fade` (0..1). Returns
    /// the previous fade to restore.
    pub fn set_fade(&mut self, fade: f32) -> f32 {
        std::mem::replace(&mut self.fade, fade.clamp(0.0, 1.0))
    }

    pub fn fade(&self) -> f32 {
        self.fade
    }

    fn faded(&self, color: Rgba) -> Rgba {
        if self.fade >= 1.0 {
            color
        } else {
            [color[0], color[1], color[2], (color[3] as f32 * self.fade).round() as u8]
        }
    }

    /// Axis-aligned screen bounds of `rect` after the active rotation, or
    /// `rect` unchanged when there is no rotation. Used to widen clips so they
    /// don't crop rotated content.
    pub fn rotated_bounds(&self, rect: Rect) -> Rect {
        let Some(rot) = self.rot else {
            return rect;
        };
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for (x, y) in [
            (rect.x, rect.y),
            (rect.right(), rect.y),
            (rect.right(), rect.bottom()),
            (rect.x, rect.bottom()),
        ] {
            let dx = x - rot.px;
            let dy = y - rot.py;
            let sx = rot.px + dx * rot.cos - dy * rot.sin;
            let sy = rot.py + dx * rot.sin + dy * rot.cos;
            min_x = min_x.min(sx);
            min_y = min_y.min(sy);
            max_x = max_x.max(sx);
            max_y = max_y.max(sy);
        }
        Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
    }

    /// Rasterize a rotated quad: walk the screen pixels covering `bounds`
    /// (the rotated extent of `rect`), inverse-rotate each back into `rect`'s
    /// unrotated space, and blend whatever color `sample` returns there. Only
    /// meaningful while `self.rot` is `Some`.
    fn rasterize_rotated(
        &mut self,
        bounds: Rect,
        mut sample: impl FnMut(f32, f32) -> Option<Rgba>,
    ) {
        let Some(rot) = self.rot else {
            return;
        };
        let x0 = (bounds.x.floor() as i64).max(self.clip[0]);
        let y0 = (bounds.y.floor() as i64).max(self.clip[1]);
        let x1 = (bounds.right().ceil() as i64).min(self.clip[2]);
        let y1 = (bounds.bottom().ceil() as i64).min(self.clip[3]);
        // A scaled transform (see push_scale) divides back out by scale².
        let inverse_scale = (rot.cos * rot.cos + rot.sin * rot.sin).max(1e-6).recip();
        for py in y0..y1 {
            for px in x0..x1 {
                let dx = (px as f32 + 0.5 - rot.px) * inverse_scale;
                let dy = (py as f32 + 0.5 - rot.py) * inverse_scale;
                // Inverse rotation (by -angle) back into unrotated space.
                let lx = rot.px + dx * rot.cos + dy * rot.sin;
                let ly = rot.py - dx * rot.sin + dy * rot.cos;
                if let Some(color) = sample(lx, ly) {
                    self.put(px, py, color);
                }
            }
        }
    }

    /// Rasterize a shape whose unrotated extent is `bounds`, evaluating
    /// `sample` at each pixel centre (in unrotated space). Honors the active
    /// rotation transparently, so callers describe shapes once and get rotation
    /// for free.
    fn rasterize_shape(&mut self, bounds: Rect, mut sample: impl FnMut(f32, f32) -> Option<Rgba>) {
        if self.rot.is_some() {
            self.rasterize_rotated(bounds, sample);
            return;
        }
        let x0 = (bounds.x.floor() as i64).max(self.clip[0]);
        let y0 = (bounds.y.floor() as i64).max(self.clip[1]);
        let x1 = (bounds.right().ceil() as i64).min(self.clip[2]);
        let y1 = (bounds.bottom().ceil() as i64).min(self.clip[3]);
        for py in y0..y1 {
            for px in x0..x1 {
                if let Some(color) = sample(px as f32 + 0.5, py as f32 + 0.5) {
                    self.put(px, py, color);
                }
            }
        }
    }

    /// Fill an antialiased circle centred on `(cx, cy)`.
    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: Rgba) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            let pad = radius + 1.0;
            canvas.shape(
                Rect::new(cx - pad, cy - pad, pad * 2.0, pad * 2.0),
                radius,
                2.0,
                color,
                self.clip,
                self.rot,
                [0.0; 4],
            );
            return;
        }
        if color[3] == 0 || radius <= 0.0 {
            return;
        }
        let pad = radius + 1.0;
        let bounds = Rect::new(cx - pad, cy - pad, pad * 2.0, pad * 2.0);
        self.rasterize_shape(bounds, |x, y| {
            let dist = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
            let coverage = (radius + 0.5 - dist).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                None
            } else {
                Some([
                    color[0],
                    color[1],
                    color[2],
                    (color[3] as f32 * coverage) as u8,
                ])
            }
        });
    }

    /// Fill a triangle given its three (screen-space) vertices.
    pub fn fill_triangle(
        &mut self,
        mut p0: (f32, f32),
        mut p1: (f32, f32),
        mut p2: (f32, f32),
        color: Rgba,
    ) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.triangle([p0, p1, p2], color, self.clip, self.rot);
            return;
        }
        if color[3] == 0
            || ![p0.0, p0.1, p1.0, p1.1, p2.0, p2.1]
                .iter()
                .all(|value| value.is_finite())
        {
            return;
        }

        if let Some(rot) = self.rot {
            let transform = |point: (f32, f32)| {
                let dx = point.0 - rot.px;
                let dy = point.1 - rot.py;
                (
                    rot.px + dx * rot.cos - dy * rot.sin,
                    rot.py + dx * rot.sin + dy * rot.cos,
                )
            };
            p0 = transform(p0);
            p1 = transform(p1);
            p2 = transform(p2);
        }

        let area = edge(p0, p1, p2);
        if area.abs() < 1e-6 {
            return;
        }
        let sign = area.signum();
        let x0 = (p0.0.min(p1.0).min(p2.0).floor() as i64).max(self.clip[0]);
        let x1 = (p0.0.max(p1.0).max(p2.0).ceil() as i64).min(self.clip[2]);
        let y0 = (p0.1.min(p1.1).min(p2.1).floor() as i64).max(self.clip[1]);
        let y1 = (p0.1.max(p1.1).max(p2.1).ceil() as i64).min(self.clip[3]);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        // Edge functions are affine, so advance them with additions instead
        // of recomputing three cross products for every framebuffer pixel.
        // Large projected quads commonly cover the whole 3D viewport; this
        // keeps their raster cost close to the unavoidable number of writes.
        let sample = (x0 as f32 + 0.5, y0 as f32 + 0.5);
        let row_w0 = edge(p1, p2, sample) * sign;
        let row_w1 = edge(p2, p0, sample) * sign;
        let row_w2 = edge(p0, p1, sample) * sign;
        let x_step0 = -(p2.1 - p1.1) * sign;
        let x_step1 = -(p0.1 - p2.1) * sign;
        let x_step2 = -(p1.1 - p0.1) * sign;
        let y_step0 = (p2.0 - p1.0) * sign;
        let y_step1 = (p0.0 - p2.0) * sign;
        let y_step2 = (p1.0 - p0.0) * sign;
        let opaque = color[3] == 255;
        let packed = pack(color);

        for y in y0..y1 {
            let row_offset = y as usize * self.width;
            let row_delta = (y - y0) as f32;
            let mut w0 = row_w0 + y_step0 * row_delta;
            let mut w1 = row_w1 + y_step1 * row_delta;
            let mut w2 = row_w2 + y_step2 * row_delta;
            for x in x0..x1 {
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let pixel = &mut self.buffer[row_offset + x as usize];
                    if opaque {
                        *pixel = packed;
                    } else {
                        *pixel = blend(*pixel, color);
                    }
                }
                w0 += x_step0;
                w1 += x_step1;
                w2 += x_step2;
            }
        }
    }

    /// Fill a screen-space triangle using the same zero-to-one depth convention
    /// as the 3D renderers. `depth_buffer` is framebuffer-sized and is shared by
    /// every triangle in one Scene View pass, so intersecting/adjacent faces are
    /// resolved per pixel instead of by an unreliable average triangle depth.
    #[cfg(test)]
    pub fn fill_triangle_depth_tested(
        &mut self,
        points: [(f32, f32); 3],
        depths: [f32; 3],
        color: Rgba,
        depth_buffer: &mut [f32],
    ) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.triangle(points, color, self.clip, self.rot);
            return;
        }
        if color[3] == 0
            || depth_buffer.len() != self.width.saturating_mul(self.height)
            || points
                .iter()
                .flat_map(|point| [point.0, point.1])
                .chain(depths)
                .any(|value| !value.is_finite())
        {
            return;
        }

        let [p0, p1, p2] = points;
        let area = edge(p0, p1, p2);
        if area.abs() < 1e-6 {
            return;
        }
        let sign = area.signum();
        let inverse_area = area.abs().recip();
        let x0 = (p0.0.min(p1.0).min(p2.0).floor() as i64).max(self.clip[0]);
        let x1 = (p0.0.max(p1.0).max(p2.0).ceil() as i64).min(self.clip[2]);
        let y0 = (p0.1.min(p1.1).min(p2.1).floor() as i64).max(self.clip[1]);
        let y1 = (p0.1.max(p1.1).max(p2.1).ceil() as i64).min(self.clip[3]);
        if x1 <= x0 || y1 <= y0 {
            return;
        }

        let sample = (x0 as f32 + 0.5, y0 as f32 + 0.5);
        let row_w0 = edge(p1, p2, sample) * sign;
        let row_w1 = edge(p2, p0, sample) * sign;
        let row_w2 = edge(p0, p1, sample) * sign;
        let x_step0 = -(p2.1 - p1.1) * sign;
        let x_step1 = -(p0.1 - p2.1) * sign;
        let x_step2 = -(p1.1 - p0.1) * sign;
        let y_step0 = (p2.0 - p1.0) * sign;
        let y_step1 = (p0.0 - p2.0) * sign;
        let y_step2 = (p1.0 - p0.0) * sign;
        let opaque = color[3] == 255;
        let packed = pack(color);

        for y in y0..y1 {
            let row_offset = y as usize * self.width;
            let row_delta = (y - y0) as f32;
            let mut w0 = row_w0 + y_step0 * row_delta;
            let mut w1 = row_w1 + y_step1 * row_delta;
            let mut w2 = row_w2 + y_step2 * row_delta;
            for x in x0..x1 {
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let barycentric = [w0 * inverse_area, w1 * inverse_area, w2 * inverse_area];
                    let depth = depths[0] * barycentric[0]
                        + depths[1] * barycentric[1]
                        + depths[2] * barycentric[2];
                    let pixel_index = row_offset + x as usize;
                    if (0.0..=1.0).contains(&depth) && depth < depth_buffer[pixel_index] {
                        depth_buffer[pixel_index] = depth;
                        let pixel = &mut self.buffer[pixel_index];
                        if opaque {
                            *pixel = packed;
                        } else {
                            *pixel = blend(*pixel, color);
                        }
                    }
                }
                w0 += x_step0;
                w1 += x_step1;
                w2 += x_step2;
            }
        }
    }

    /// Stroke an antialiased one-pixel line segment.
    pub fn stroke_line(&mut self, mut x0: f32, mut y0: f32, mut x1: f32, mut y1: f32, color: Rgba) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.line((x0, y0), (x1, y1), color, self.clip, self.rot);
            return;
        }
        if color[3] == 0 || ![x0, y0, x1, y1].iter().all(|value| value.is_finite()) {
            return;
        }

        // A line remains a line under the painter's rigid transform. Applying
        // it to the two endpoints up front lets the fast screen-space walker
        // below replace the old rotated-bounding-box scan as well.
        if let Some(rot) = self.rot {
            let transform = |x: f32, y: f32| {
                let dx = x - rot.px;
                let dy = y - rot.py;
                (
                    rot.px + dx * rot.cos - dy * rot.sin,
                    rot.py + dx * rot.sin + dy * rot.cos,
                )
            };
            (x0, y0) = transform(x0, y0);
            (x1, y1) = transform(x1, y1);
        }

        let dx = x1 - x0;
        let dy = y1 - y0;
        let len_sq = dx * dx + dy * dy;
        if len_sq <= 1e-6 {
            let previous = self.rot.take();
            { let fade = self.set_fade(1.0); self.fill_circle(x0, y0, 0.75, color); self.fade = fade; }
            self.rot = previous;
            return;
        }

        // Only visit a narrow strip around the segment. The previous generic
        // shape rasterizer visited every pixel in a line's axis-aligned bounds;
        // a viewport-sized diagonal therefore did O(width * height) work. This
        // path is O(max(width, height)) while retaining the same exact
        // distance-to-segment antialiasing at each candidate pixel.
        let clip = self.clip;
        let steep = dy.abs() > dx.abs();
        // Along the line, `a` is the axis it runs along and `b` the other one.
        let (a0, b0, a1, da, db) =
            if steep { (y0, x0, y1, dy, dx) } else { (x0, y0, x1, dx, dy) };
        let (clip_a, clip_b) = if steep {
            ([clip[1], clip[3]], [clip[0], clip[2]])
        } else {
            ([clip[0], clip[2]], [clip[1], clip[3]])
        };
        let slope = db / da;
        // Away from its ends, a pixel's distance to the line is its offset
        // across times this.
        let across = da.abs() / len_sq.sqrt();
        let start = ((a0.min(a1) + 1.0).ceil() as i64).max(clip_a[0]);
        let end = ((a0.max(a1) - 1.0).floor() as i64 - 1).min(clip_a[1] - 1);
        let middle = start..=end;
        let width = self.width;
        for a in middle.clone() {
            let line = b0 + (a as f32 + 0.5 - a0) * slope;
            // Truncation rounds down here: the offset keeps it positive.
            let centre = (line - 0.5 + 65536.0) as i64 - 65536;
            for b in (centre - 1).max(clip_b[0])..(centre + 3).min(clip_b[1]) {
                let coverage = 1.0 - (b as f32 + 0.5 - line).abs() * across;
                let alpha = (color[3] as f32 * coverage) as u8;
                if coverage > 0.0 && alpha != 0 {
                    let index = if steep {
                        a as usize * width + b as usize
                    } else {
                        b as usize * width + a as usize
                    };
                    let pixel = &mut self.buffer[index];
                    *pixel = blend(*pixel, [color[0], color[1], color[2], alpha]);
                }
            }
        }
        // Its rounded ends measure the distance to the end point.
        let mut plot = |x: i64, y: i64| {
            if x < clip[0] || x >= clip[2] || y < clip[1] || y >= clip[3] {
                return;
            }
            let sample_x = x as f32 + 0.5;
            let sample_y = y as f32 + 0.5;
            let t = (((sample_x - x0) * dx + (sample_y - y0) * dy) / len_sq).clamp(0.0, 1.0);
            let px = x0 + dx * t;
            let py = y0 + dy * t;
            let dist = ((sample_x - px).powi(2) + (sample_y - py).powi(2)).sqrt();
            let coverage = (1.0 - dist).clamp(0.0, 1.0);
            if coverage > 0.0 {
                self.put(
                    x,
                    y,
                    [
                        color[0],
                        color[1],
                        color[2],
                        (color[3] as f32 * coverage) as u8,
                    ],
                );
            }
        };

        if dx.abs() >= dy.abs() {
            let start = ((x0.min(x1) - 1.0).floor() as i64).max(clip[0]);
            let end = ((x0.max(x1) + 1.0).ceil() as i64).min(clip[2] - 1);
            let ends = (start..=end).filter(|x| !middle.contains(x));
            for x in ends {
                let t = ((x as f32 + 0.5 - x0) / dx).clamp(0.0, 1.0);
                let centre = (y0 + dy * t - 0.5).floor() as i64;
                for y in centre - 1..=centre + 2 {
                    plot(x, y);
                }
            }
        } else {
            let start = ((y0.min(y1) - 1.0).floor() as i64).max(clip[1]);
            let end = ((y0.max(y1) + 1.0).ceil() as i64).min(clip[3] - 1);
            let ends = (start..=end).filter(|y| !middle.contains(y));
            for y in ends {
                let t = ((y as f32 + 0.5 - y0) / dy).clamp(0.0, 1.0);
                let centre = (x0 + dx * t - 0.5).floor() as i64;
                for x in centre - 1..=centre + 2 {
                    plot(x, y);
                }
            }
        }
    }

    pub fn width(&self) -> f32 {
        self.width as f32
    }

    pub fn height(&self) -> f32 {
        self.height as f32
    }

    /// Restrict drawing to `rect` (intersected with the framebuffer). Returns
    /// the previous clip so it can be restored with [`Painter::set_clip_raw`].
    pub fn push_clip(&mut self, rect: Rect) -> [i64; 4] {
        let prev = self.clip;
        let x0 = rect.x.floor() as i64;
        let y0 = rect.y.floor() as i64;
        let x1 = rect.right().ceil() as i64;
        let y1 = rect.bottom().ceil() as i64;
        self.clip = [
            x0.max(prev[0]).max(0),
            y0.max(prev[1]).max(0),
            x1.min(prev[2]).min(self.width as i64),
            y1.min(prev[3]).min(self.height as i64),
        ];
        prev
    }

    pub fn set_clip_raw(&mut self, clip: [i64; 4]) {
        self.clip = clip;
    }

    fn in_clip(&self, x: i64, y: i64) -> bool {
        x >= self.clip[0] && x < self.clip[2] && y >= self.clip[1] && y < self.clip[3]
    }

    /// Fill the entire framebuffer with a solid color (ignores clip).
    pub fn clear(&mut self, color: Rgba) {
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.clear = color;
            canvas.commands.clear();
            return;
        }
        let packed = pack(color);
        for pixel in self.buffer.iter_mut() {
            *pixel = packed;
        }
    }

    #[inline]
    fn put(&mut self, x: i64, y: i64, color: Rgba) {
        if color[3] == 0 || !self.in_clip(x, y) {
            return;
        }
        let idx = y as usize * self.width + x as usize;
        self.buffer[idx] = blend(self.buffer[idx], color);
    }


    /// Draw an image into `dest`, sampling the optional `src` sub-rectangle
    /// (in image pixels) with nearest-neighbour, multiplied by `tint`. Clipped
    /// and alpha-blended. Used for accurate sprite/9-slice/tile previews.
    /// Draw frame `revision` of a live image (a video-like stream such as the
    /// Game View). The GPU canvas reuses one texture per `stream`.
    pub fn draw_stream_image(
        &mut self,
        stream: u64,
        revision: u64,
        img: &image::RgbaImage,
        dest: Rect,
        tint: Rgba,
    ) {
        let faded = self.faded(tint);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.stream_image(stream, revision, img, dest, None, faded, self.clip, self.rot);
            return;
        }
        self.draw_image(img, dest, None, tint);
    }

    pub fn draw_image(
        &mut self,
        img: &image::ImageBuffer<image::Rgba<u8>, impl std::ops::Deref<Target = [u8]>>,
        dest: Rect,
        src: Option<Rect>,
        tint: Rgba,
    ) {
        let tint = self.faded(tint);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.image(
                img.as_raw(),
                [img.width(), img.height()],
                dest,
                src,
                tint,
                self.clip,
                self.rot,
            );
            return;
        }
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        if iw <= 0.0 || ih <= 0.0 || dest.w <= 0.0 || dest.h <= 0.0 {
            return;
        }
        let src = src.unwrap_or(Rect::new(0.0, 0.0, iw, ih));
        if src.w <= 0.0 || src.h <= 0.0 {
            return;
        }
        if self.rot.is_some() {
            let bounds = self.rotated_bounds(dest);
            self.rasterize_rotated(bounds, |x, y| {
                if x < dest.x || x >= dest.right() || y < dest.y || y >= dest.bottom() {
                    return None;
                }
                let u = (x - dest.x) / dest.w;
                let v = (y - dest.y) / dest.h;
                let sx = (src.x + u * src.w).clamp(0.0, iw - 1.0) as u32;
                let sy = (src.y + v * src.h).clamp(0.0, ih - 1.0) as u32;
                let p = img.get_pixel(sx, sy).0;
                let a = (p[3] as u32 * tint[3] as u32 / 255) as u8;
                if a == 0 {
                    return None;
                }
                Some([
                    (p[0] as u32 * tint[0] as u32 / 255) as u8,
                    (p[1] as u32 * tint[1] as u32 / 255) as u8,
                    (p[2] as u32 * tint[2] as u32 / 255) as u8,
                    a,
                ])
            });
            return;
        }
        let x0 = (dest.x.floor() as i64).max(self.clip[0]);
        let y0 = (dest.y.floor() as i64).max(self.clip[1]);
        let x1 = (dest.right().ceil() as i64).min(self.clip[2]);
        let y1 = (dest.bottom().ceil() as i64).min(self.clip[3]);
        // Scene and Game View frames already match the logical viewport. Copy
        // those rows directly, retaining alpha for overlays, rather than
        // resampling and multiplying four white tint channels for every pixel.
        if tint == [255; 4]
            && dest.w == iw
            && dest.h == ih
            && dest.x.fract() == 0.0
            && dest.y.fract() == 0.0
            && src.x == 0.0
            && src.y == 0.0
            && src.w == iw
            && src.h == ih
            && x0 < x1
            && y0 < y1
        {
            let stride = img.width() as usize * 4;
            let source_x = (x0 - dest.x as i64) as usize * 4;
            let count = (x1 - x0) as usize;
            for y in y0..y1 {
                let source_y = (y - dest.y as i64) as usize;
                let start = source_y * stride + source_x;
                let source = &img.as_raw()[start..start + count * 4];
                let row = y as usize * self.width + x0 as usize;
                let destination = &mut self.buffer[row..row + count];
                // Opaque rows need no blending, which lets the copy vectorize.
                if source.chunks_exact(4).fold(255, |all, rgba| all & rgba[3]) == 255 {
                    for (pixel, rgba) in destination.iter_mut().zip(source.chunks_exact(4)) {
                        *pixel = u32::from_be_bytes([0, rgba[0], rgba[1], rgba[2]]);
                    }
                    continue;
                }
                for (pixel, rgba) in destination.iter_mut().zip(source.chunks_exact(4)) {
                    let color = [rgba[0], rgba[1], rgba[2], rgba[3]];
                    if color[3] == 255 {
                        *pixel = pack(color);
                    } else if color[3] != 0 {
                        *pixel = blend(*pixel, color);
                    }
                }
            }
            return;
        }
        for py in y0..y1 {
            let v = (py as f32 + 0.5 - dest.y) / dest.h;
            let sy = (src.y + v * src.h).clamp(0.0, ih - 1.0) as u32;
            for px in x0..x1 {
                let u = (px as f32 + 0.5 - dest.x) / dest.w;
                let sx = (src.x + u * src.w).clamp(0.0, iw - 1.0) as u32;
                let p = img.get_pixel(sx, sy).0;
                let a = (p[3] as u32 * tint[3] as u32 / 255) as u8;
                if a == 0 {
                    continue;
                }
                let c = [
                    (p[0] as u32 * tint[0] as u32 / 255) as u8,
                    (p[1] as u32 * tint[1] as u32 / 255) as u8,
                    (p[2] as u32 * tint[2] as u32 / 255) as u8,
                    a,
                ];
                if a == 255 {
                    self.buffer[py as usize * self.width + px as usize] = pack(c);
                } else {
                    self.put(px, py, c);
                }
            }
        }
    }

    /// Fill a rectangle, clipped and alpha-blended.
    pub fn fill_rect(&mut self, rect: Rect, color: Rgba) {
        let color = self.faded(color);
        // Screen-covering fills (dialog scrims) ignore a scale transform, so
        // a dialog growing into place never uncovers the screen's edges.
        if self.rot.is_some_and(|rot| rot.sin == 0.0)
            && rect.x <= 0.0
            && rect.y <= 0.0
            && rect.right() >= self.width as f32
            && rect.bottom() >= self.height as f32
        {
            let rot = self.rot.take();
            self.fill_rect_faded(rect, color);
            self.rot = rot;
            return;
        }
        self.fill_rect_faded(rect, color);
    }

    fn fill_rect_faded(&mut self, rect: Rect, color: Rgba) {
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.rect(rect, color, self.clip, self.rot);
            return;
        }
        if color[3] == 0 {
            return;
        }
        if self.rot.is_some() {
            let bounds = self.rotated_bounds(rect);
            self.rasterize_rotated(bounds, |x, y| {
                if x >= rect.x && x < rect.right() && y >= rect.y && y < rect.bottom() {
                    Some(color)
                } else {
                    None
                }
            });
            return;
        }
        let x0 = (rect.x.floor() as i64).max(self.clip[0]);
        let y0 = (rect.y.floor() as i64).max(self.clip[1]);
        let x1 = (rect.right().ceil() as i64).min(self.clip[2]);
        let y1 = (rect.bottom().ceil() as i64).min(self.clip[3]);
        // Empty and reversed rectangles used to be harmless because the
        // per-pixel ranges below simply had no iterations.  Keep that
        // behaviour before constructing an opaque row slice, whose bounds
        // must be ordered.
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        if color[3] == 255 {
            let packed = pack(color);
            for y in y0..y1 {
                let row = y as usize * self.width;
                self.buffer[row + x0 as usize..row + x1 as usize].fill(packed);
            }
            return;
        }
        for y in y0..y1 {
            let row = y as usize * self.width;
            for x in x0..x1 {
                let idx = row + x as usize;
                self.buffer[idx] = blend(self.buffer[idx], color);
            }
        }
    }

    /// Fill a rounded rectangle with antialiased corners.
    pub fn fill_round_rect(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.shape(rect, radius, 0.0, color, self.clip, self.rot, [0.0; 4]);
            return;
        }
        if radius <= 0.5 {
            self.fill_rect_faded(rect, color);
            return;
        }
        if color[3] == 0 {
            return;
        }
        if self.rot.is_some() {
            let bounds = self.rotated_bounds(rect);
            self.rasterize_rotated(bounds, |x, y| {
                let coverage = (0.5 - round_rect_sdf(rect, radius, x, y)).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    None
                } else {
                    Some([
                        color[0],
                        color[1],
                        color[2],
                        (color[3] as f32 * coverage) as u8,
                    ])
                }
            });
            return;
        }
        let x0 = (rect.x.floor() as i64).max(self.clip[0]);
        let y0 = (rect.y.floor() as i64).max(self.clip[1]);
        let x1 = (rect.right().ceil() as i64).min(self.clip[2]);
        let y1 = (rect.bottom().ceil() as i64).min(self.clip[3]);
        let packed = pack(color);
        for y in y0..y1 {
            let inner = round_rect_inner_span(rect, radius, y)
                .map(|(left, right)| (left.max(x0), right.min(x1)))
                .filter(|(left, right)| left < right);
            if let Some((left, right)) = inner {
                let row = y as usize * self.width;
                let span = &mut self.buffer[row + left as usize..row + right as usize];
                if color[3] == 255 {
                    span.fill(packed);
                } else {
                    for pixel in span {
                        *pixel = blend(*pixel, color);
                    }
                }
            }
            let (left_end, right_start) = inner.unwrap_or((x1, x1));
            for x in (x0..left_end).chain(right_start..x1) {
                let sdf = round_rect_sdf(rect, radius, x as f32 + 0.5, y as f32 + 0.5);
                let coverage = (0.5 - sdf).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                let alpha = (color[3] as f32 * coverage) as u8;
                self.put(x, y, [color[0], color[1], color[2], alpha]);
            }
        }
    }

    /// Stroke a one-pixel rectangle outline.
    pub fn stroke_rect(&mut self, rect: Rect, color: Rgba) {
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, 1.0), color);
        self.fill_rect(Rect::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0), color);
        self.fill_rect(Rect::new(rect.x, rect.y, 1.0, rect.h), color);
        self.fill_rect(Rect::new(rect.right() - 1.0, rect.y, 1.0, rect.h), color);
    }

    /// Stroke an antialiased rounded rectangle outline.
    pub fn stroke_round_rect(&mut self, rect: Rect, radius: f32, color: Rgba) {
        let color = self.faded(color);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            canvas.shape(rect, radius, 1.0, color, self.clip, self.rot, [0.0; 4]);
            return;
        }
        if radius <= 0.5 {
            { let fade = self.set_fade(1.0); self.stroke_rect(rect, color); self.fade = fade; }
            return;
        }
        if self.rot.is_some() {
            // Grow the sampled extent by a pixel so the antialiased outer band
            // of the outline isn't clipped at the rotated rect edge.
            let outer = Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0);
            let bounds = self.rotated_bounds(outer);
            self.rasterize_rotated(bounds, |x, y| {
                let coverage = (1.0 - round_rect_sdf(rect, radius, x, y).abs()).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    None
                } else {
                    Some([
                        color[0],
                        color[1],
                        color[2],
                        (color[3] as f32 * coverage) as u8,
                    ])
                }
            });
            return;
        }
        let x0 = ((rect.x - 1.0).floor() as i64).max(self.clip[0]);
        let y0 = ((rect.y - 1.0).floor() as i64).max(self.clip[1]);
        let x1 = ((rect.right() + 1.0).ceil() as i64).min(self.clip[2]);
        let y1 = ((rect.bottom() + 1.0).ceil() as i64).min(self.clip[3]);
        for y in y0..y1 {
            let inner = round_rect_inner_span(rect, radius, y)
                .map(|(left, right)| (left.max(x0), right.min(x1)))
                .filter(|(left, right)| left < right);
            let (left_end, right_start) = inner.unwrap_or((x1, x1));
            for x in (x0..left_end).chain(right_start..x1) {
                let sdf = round_rect_sdf(rect, radius, x as f32 + 0.5, y as f32 + 0.5);
                let coverage = (1.0 - sdf.abs()).clamp(0.0, 1.0);
                if coverage <= 0.0 {
                    continue;
                }
                let alpha = (color[3] as f32 * coverage) as u8;
                self.put(x, y, [color[0], color[1], color[2], alpha]);
            }
        }
    }

    pub(super) fn font_identity(&self) -> usize {
        Arc::as_ptr(&self.font) as usize
    }

    /// Measure the advance width of a string at the given pixel size.
    pub fn text_width(&self, text: &str, size: f32) -> f32 {
        let mut width = 0.0;
        for ch in text.chars() {
            width += self.font.metrics(ch, size).advance_width;
        }
        width
    }

    /// Draw left-aligned text with `x`/`y` marking the top-left of the line.
    pub fn text(&mut self, x: f32, y: f32, text: &str, size: f32, color: Rgba) {
        let color = self.faded(color);
        let ascent = self
            .font
            .horizontal_line_metrics(size)
            .map(|m| m.ascent)
            .unwrap_or(size);
        let baseline = y + ascent;
        let scale = self
            .canvas
            .as_ref()
            .map(|canvas| canvas.font_scale())
            .unwrap_or(1.0);
        let mut pen = x;
        for ch in text.chars() {
            let glyph = self
                .fonts
                .rasterize_cached(FontFace::Text, ch, size * scale);
            let metrics = glyph.metrics;
            let gx = pen + metrics.xmin as f32 / scale;
            let gy = baseline - (metrics.height as f32 + metrics.ymin as f32) / scale;
            if let Some(canvas) = self.canvas.as_deref_mut() {
                if metrics.width > 0 && metrics.height > 0 {
                    canvas.glyph(
                        glyph.clone(),
                        Rect::new(
                            (gx * scale).round() / scale,
                            (gy * scale).round() / scale,
                            metrics.width as f32 / scale,
                            metrics.height as f32 / scale,
                        ),
                        color,
                        self.clip,
                        self.rot,
                    );
                }
            } else {
                self.blit_coverage(gx, gy, metrics.width, metrics.height, &glyph.bitmap, color);
            }
            pen += metrics.advance_width / scale;
        }
    }

    /// Draw text clipped to `max_width`, appending an ellipsis when truncated.
    pub fn text_clipped(
        &mut self,
        x: f32,
        y: f32,
        text: &str,
        size: f32,
        color: Rgba,
        max_width: f32,
    ) {
        if !max_width.is_finite() || max_width <= 0.0 {
            return;
        }
        // Advance widths do not include every glyph's raster overhang. Keep a
        // real clip in addition to choosing a fitting string so italics,
        // custom fonts and the ellipsis can never bleed into adjacent widgets.
        let previous_clip = self.push_clip(Rect::new(x, 0.0, max_width, self.height as f32));
        if self.text_width(text, size) <= max_width {
            self.text(x, y, text, size, color);
            self.set_clip_raw(previous_clip);
            return;
        }
        let ell_w = self.text_width("…", size);
        if ell_w > max_width {
            self.set_clip_raw(previous_clip);
            return;
        }
        let mut truncated = String::new();
        let mut width = 0.0;
        for ch in text.chars() {
            let cw = self.font.metrics(ch, size).advance_width;
            if width + cw + ell_w > max_width {
                break;
            }
            truncated.push(ch);
            width += cw;
        }
        truncated.push('…');
        self.text(x, y, &truncated, size, color);
        self.set_clip_raw(previous_clip);
    }

    /// The lines that [`Self::text_wrapped`] makes of a text.
    pub fn wrapped_lines(&self, text: &str, size: f32, width: f32) -> Vec<String> {
        wrap_text_lines(self, text, size, width)
    }

    /// Draw text word-wrapped inside `rect`, hard-breaking a single overlong
    /// word and adding an ellipsis when the available height is exhausted.
    pub fn text_wrapped(
        &mut self,
        rect: Rect,
        text: &str,
        size: f32,
        line_height: f32,
        color: Rgba,
    ) {
        if rect.w <= 0.0 || rect.h <= 0.0 || line_height <= 0.0 {
            return;
        }
        let max_lines = (rect.h / line_height).floor() as usize;
        if max_lines == 0 {
            return;
        }
        let mut lines = wrap_text_lines(self, text, size, rect.w);
        let vertically_truncated = lines.len() > max_lines;
        lines.truncate(max_lines);
        if vertically_truncated {
            if let Some(last) = lines.last_mut() {
                last.push('…');
            }
        }

        let previous_clip = self.push_clip(rect);
        for (index, line) in lines.iter().enumerate() {
            self.text_clipped(
                rect.x,
                rect.y + index as f32 * line_height,
                line,
                size,
                color,
                rect.w,
            );
        }
        self.set_clip_raw(previous_clip);
    }

    /// Draw a Material Icons glyph, with its box centered on `(cx, cy)`.
    pub fn icon_centered(&mut self, cx: f32, cy: f32, glyph: char, size: f32, color: Rgba) {
        let color = self.faded(color);
        let scale = self
            .canvas
            .as_ref()
            .map(|canvas| canvas.font_scale())
            .unwrap_or(1.0);
        let glyph = self
            .fonts
            .rasterize_cached(FontFace::Icons, glyph, size * scale);
        let metrics = glyph.metrics;
        let gx = cx - metrics.width as f32 / (2.0 * scale);
        let gy = cy - metrics.height as f32 / (2.0 * scale);
        if let Some(canvas) = self.canvas.as_deref_mut() {
            if metrics.width > 0 && metrics.height > 0 {
                canvas.glyph(
                    glyph.clone(),
                    Rect::new(
                        (gx * scale).round() / scale,
                        (gy * scale).round() / scale,
                        metrics.width as f32 / scale,
                        metrics.height as f32 / scale,
                    ),
                    color,
                    self.clip,
                    self.rot,
                );
            }
        } else {
            self.blit_coverage(gx, gy, metrics.width, metrics.height, &glyph.bitmap, color);
        }
    }

    fn blit_coverage(&mut self, x: f32, y: f32, w: usize, h: usize, bitmap: &[u8], color: Rgba) {
        if w == 0 || h == 0 {
            return;
        }
        if self.rot.is_some() {
            // Sample the glyph's coverage mask in its own (unrotated) space so
            // text rotates along with the entity it belongs to.
            let glyph = Rect::new(x, y, w as f32, h as f32);
            let bounds = self.rotated_bounds(glyph);
            self.rasterize_rotated(bounds, |lx, ly| {
                let gx = (lx - x).floor() as i64;
                let gy = (ly - y).floor() as i64;
                if gx < 0 || gy < 0 || gx >= w as i64 || gy >= h as i64 {
                    return None;
                }
                let coverage = bitmap[gy as usize * w + gx as usize];
                if coverage == 0 {
                    return None;
                }
                Some([
                    color[0],
                    color[1],
                    color[2],
                    (coverage as u32 * color[3] as u32 / 255) as u8,
                ])
            });
            return;
        }
        let ox = x.round() as i64;
        let oy = y.round() as i64;
        for gy in 0..h {
            let py = oy + gy as i64;
            for gx in 0..w {
                let px = ox + gx as i64;
                let coverage = bitmap[gy * w + gx];
                if coverage == 0 {
                    continue;
                }
                let alpha = (coverage as u32 * color[3] as u32 / 255) as u8;
                self.put(px, py, [color[0], color[1], color[2], alpha]);
            }
        }
    }
}

/// Wrap text to measured pixel width. Whitespace between words is normalized
/// for display, while explicit line breaks are preserved. A word wider than
/// the available width is split at Unicode scalar boundaries.
fn wrap_text_lines(painter: &Painter<'_>, text: &str, size: f32, max_width: f32) -> Vec<String> {
    if max_width <= 0.0 || !max_width.is_finite() {
        return Vec::new();
    }

    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        if paragraph.is_empty() {
            lines.push(String::new());
            continue;
        }

        let mut current = String::new();
        let mut width = 0.0;
        for word in paragraph.split_whitespace() {
            if !current.is_empty() {
                // Add advances in display order to preserve rounding at line breaks.
                let mut candidate = width + painter.font.metrics(' ', size).advance_width;
                for ch in word.chars() {
                    candidate += painter.font.metrics(ch, size).advance_width;
                    if candidate > max_width {
                        break;
                    }
                }
                if candidate <= max_width {
                    current.push(' ');
                    current.push_str(word);
                    width = candidate;
                    continue;
                }
                lines.push(std::mem::take(&mut current));
                width = 0.0;
            }

            // Hard-break long paths without copying and measuring each prefix.
            for ch in word.chars() {
                let advance = painter.font.metrics(ch, size).advance_width;
                if !current.is_empty() && width + advance > max_width {
                    lines.push(std::mem::take(&mut current));
                    width = 0.0;
                }
                current.push(ch);
                width += advance;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Editor micro-animation clock. Immediate-mode widgets have no retained
/// objects, so eased values live here keyed by a stable hash of the widget
/// (kind, label and position). Every value carries its own timestamp, which
/// keeps animations correct when several editor windows draw at different
/// cadences. Tests and `NEOLOVE_REDUCE_MOTION=1` snap straight to targets.
pub(crate) mod motion {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    use std::sync::OnceLock;
    use std::time::Instant;

    /// Exponential approach rate: ~95% of the way in 140 ms.
    pub const RATE: f32 = 21.0;
    const MAX_ENTRIES: usize = 4096;

    struct Entry {
        value: f32,
        updated: Instant,
    }

    #[derive(Clone, Copy)]
    struct Change {
        content: u64,
        started: Option<Instant>,
        seen: Instant,
    }

    thread_local! {
        static CHANGES: RefCell<HashMap<u64, Change>> = RefCell::new(HashMap::new());
        static VALUES: RefCell<HashMap<u64, Entry>> = RefCell::new(HashMap::new());
        static TOOLTIP: RefCell<Option<(u64, Instant, Instant)>> = const { RefCell::new(None) };
    }

    #[cfg(test)]
    thread_local! {
        static TEST_MOTION: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// Let this test thread see animations (tests run with reduced motion).
    #[cfg(test)]
    pub fn enable_for_test(enabled: bool) {
        TEST_MOTION.with(|motion| motion.set(enabled));
    }

    pub fn reduced() -> bool {
        static REDUCED: OnceLock<bool> = OnceLock::new();
        #[cfg(test)]
        if TEST_MOTION.with(|motion| motion.get()) {
            return false;
        }
        cfg!(test)
            || *REDUCED.get_or_init(|| {
                std::env::var("NEOLOVE_REDUCE_MOTION")
                    .is_ok_and(|value| !value.is_empty() && value != "0")
            })
    }

    pub fn key(kind: &str, label: &str, x: f32, y: f32) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        kind.hash(&mut hasher);
        label.hash(&mut hasher);
        (x.round() as i32).hash(&mut hasher);
        (y.round() as i32).hash(&mut hasher);
        hasher.finish()
    }

    /// Ease the value stored under `key` toward `target`. A widget seen for
    /// the first time starts at `initial`. Returns the value and whether it is
    /// still moving.
    pub fn approach(key: u64, target: f32, initial: f32, rate: f32) -> (f32, bool) {
        if reduced() {
            return (target, false);
        }
        let now = Instant::now();
        VALUES.with(|values| {
            let mut values = values.borrow_mut();
            if values.len() > MAX_ENTRIES {
                values.retain(|_, entry| now.duration_since(entry.updated).as_secs_f32() < 2.0);
            }
            let entry = values.entry(key).or_insert(Entry {
                value: initial,
                updated: now,
            });
            let dt = now.duration_since(entry.updated).as_secs_f32().min(0.1);
            entry.updated = now;
            entry.value += (target - entry.value) * (1.0 - (-rate * dt).exp());
            if (target - entry.value).abs() < 0.004 {
                entry.value = target;
            }
            (entry.value, entry.value != target)
        })
    }

    /// Set the value stored under `key` without easing.
    pub fn jump(key: u64, value: f32) {
        if !reduced() {
            VALUES.with(|values| {
                values.borrow_mut().insert(key, Entry { value, updated: Instant::now() });
            });
        }
    }

    /// Progress from 0 to 1 since `content` last changed in the place `slot`.
    /// What a place shows first doesn't count as a change, unless `appears`,
    /// which also starts over after the place was gone for a moment.
    pub fn since_change(slot: u64, content: u64, seconds: f32, appears: bool) -> f32 {
        if reduced() {
            return 1.0;
        }
        let now = Instant::now();
        CHANGES.with(|changes| {
            let mut changes = changes.borrow_mut();
            if changes.len() > MAX_ENTRIES {
                changes.retain(|_, change| now.duration_since(change.seen).as_secs_f32() < 2.0);
            }
            let known = changes.get(&slot).copied();
            let gone = appears && known.is_none_or(|change| now.duration_since(change.seen).as_secs_f32() > 0.25);
            let started = match known {
                Some(change) if change.content == content && !gone => change.started,
                Some(_) => Some(now),
                None => gone.then_some(now),
            };
            changes.insert(slot, Change { content, started, seen: now });
            started.map_or(1.0, |started| {
                ease_out_cubic(now.duration_since(started).as_secs_f32() / seconds)
            })
        })
    }

    /// Fade-in progress for the tooltip `key`; restarts when the tooltip
    /// changes or was hidden for a moment.
    pub fn tooltip_progress(key: u64) -> (f32, bool) {
        if reduced() {
            return (1.0, false);
        }
        let now = Instant::now();
        TOOLTIP.with(|state| {
            let mut state = state.borrow_mut();
            let started = match *state {
                Some((current, started, seen))
                    if current == key && now.duration_since(seen).as_secs_f32() < 0.25 =>
                {
                    started
                }
                _ => now,
            };
            *state = Some((key, started, now));
            let t = (now.duration_since(started).as_secs_f32() / 0.14).clamp(0.0, 1.0);
            (ease_out_cubic(t), t < 1.0)
        })
    }

    pub fn ease_out_cubic(t: f32) -> f32 {
        let inverse = 1.0 - t.clamp(0.0, 1.0);
        1.0 - inverse * inverse * inverse
    }
}

/// Mouse wheel steps, handed to widgets over a few frames so that everything
/// that scrolls or zooms glides. Trackpads report small movements already.
#[derive(Default)]
pub(crate) struct Wheel {
    /// Movement widgets haven't seen yet.
    pending: f32,
    /// Movement since the last frame.
    fresh: f32,
    last: Option<std::time::Instant>,
}

impl Wheel {
    /// Share of the remaining movement covered per second, as a rate.
    const RATE: f32 = 20.0;

    pub fn turn(&mut self, steps: f32) {
        // Turning back stops the glide instead of fighting it.
        if self.pending * steps < 0.0 {
            self.pending = 0.0;
        }
        self.pending += steps;
        self.fresh += steps;
    }

    /// Movement for this frame, and the steps turned since the last one.
    pub fn take(&mut self) -> (f32, f32) {
        let fresh = std::mem::take(&mut self.fresh);
        let now = std::time::Instant::now();
        let elapsed = self.last.map_or(1.0 / 60.0, |last| now.duration_since(last).as_secs_f32());
        let step = if motion::reduced() || self.pending.abs() < 0.02 {
            self.pending
        } else {
            self.pending * (1.0 - (-Self::RATE * elapsed.min(0.05)).exp())
        };
        self.pending -= step;
        self.last = self.gliding().then_some(now);
        (step, fresh)
    }

    pub fn gliding(&self) -> bool {
        self.pending != 0.0
    }
}

/// Mix two colours; `t = 0` gives `from`.
pub(crate) fn mix_rgba(from: Rgba, to: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    [
        channel(from[0], to[0]),
        channel(from[1], to[1]),
        channel(from[2], to[2]),
        channel(from[3], to[3]),
    ]
}

pub(crate) fn with_alpha_scaled(color: Rgba, factor: f32) -> Rgba {
    [
        color[0],
        color[1],
        color[2],
        (color[3] as f32 * factor.clamp(0.0, 1.0)).round() as u8,
    ]
}

/// Per-frame input gathered from winit events before the UI runs.
#[derive(Clone, Debug, Default)]
pub struct FrameInput {
    pub mouse_x: f32,
    pub mouse_y: f32,
    /// Left button transitioned to pressed this frame.
    pub mouse_pressed: bool,
    /// Left button is currently held.
    pub mouse_down: bool,
    /// Left button double-clicked this frame.
    pub double_click: bool,
    /// Right button pressed this frame (opens context menus).
    pub right_pressed: bool,
    /// Right button is currently held. The 3D scene view uses this for mouse
    /// look; the existing one-shot `right_pressed` context-menu path remains
    /// unchanged for 2D scenes.
    pub right_down: bool,
    /// Right button transitioned to released this frame. The 3D viewport uses
    /// this edge to distinguish a context click from a fly-look drag.
    pub right_released: bool,
    /// Pointer/fly input crossed the context-click threshold during this RMB
    /// gesture, including when press and release were coalesced into one frame.
    pub right_dragged: bool,
    /// Middle button is currently held (pans the viewport).
    pub middle_down: bool,
    /// Middle button transitioned to pressed this frame.
    pub middle_pressed: bool,
    /// Back (mouse 4) pressed this frame.
    pub back_pressed: bool,
    /// Forward (mouse 5) pressed this frame.
    pub forward_pressed: bool,
    /// Wheel steps and two-finger scrolling this frame (positive = scroll up).
    pub scroll: f32,
    /// Steps scrolled since the last frame, sideways and up, before [`Wheel`]
    /// spreads them out. Games being played get these.
    pub wheel: [f32; 2],
    /// Points two fingers scrolled on a trackpad, right and down. The second is
    /// part of `scroll` too. Views use [`FrameInput::view_gesture`].
    pub trackpad: [f32; 2],
    /// The two-finger scroll began with Ctrl or Command held.
    pub trackpad_zooms: bool,
    /// Logarithm of the scale a pinch zooms in by.
    pub pinch: f32,
    /// More scrolling follows without further input.
    pub scroll_gliding: bool,
    /// Printable characters typed this frame.
    pub typed: String,
    pub backspace: bool,
    pub enter: bool,
    pub escape: bool,
    /// The Delete key was pressed (used to remove the selection).
    pub delete: bool,
    pub left: bool,
    pub right: bool,
    pub home: bool,
    pub end: bool,
    /// Tab moves to the next text field, and Shift+Tab to the one before.
    pub tab: bool,
    /// Ctrl/Cmd shortcut requests for this frame.
    pub copy: bool,
    pub paste: bool,
    pub cut: bool,
    pub save: bool,
    pub duplicate: bool,
    pub undo: bool,
    pub redo: bool,
    pub select_all: bool,
    pub invert_selection: bool,
    pub group_selection: bool,
    pub unparent_selection: bool,
    pub hide_selection: bool,
    pub show_all: bool,
    pub lock_selection: bool,
    pub unlock_all: bool,
    pub frame_all: bool,
    pub maximize_view: bool,
    pub toggle_grid: bool,
    pub toggle_snap: bool,
    /// Ctrl+1..4 tool shortcuts (Select, Move, Scale, Rotate), the layout
    /// Roblox Studio users know. 0 when none was pressed.
    pub tool_shortcut: u8,
    /// A Ctrl+letter editor command (`r` rotate, `t` tilt, `l` local/world,
    /// `e` extrude) or `?` (F1) for the hotkey help; `\0` when none.
    pub command_key: char,
    /// Modifier keys held during this frame.
    pub ctrl: bool,
    pub shift: bool,
    /// Alt/Option enables orbit-around-selection in the 3D Scene View.
    pub alt: bool,
    /// `F` frames the selection; `F2` renames it; `0` resets the view.
    pub focus_selection: bool,
    pub rename: bool,
    pub reset_view: bool,
    /// Arrow-key nudge direction (-1/0/1); `nudge_big` uses the grid step.
    pub nudge_x: f32,
    pub nudge_y: f32,
    pub nudge_big: bool,
    /// Continuous 3D fly-camera movement keys. They are intentionally kept
    /// separate from text input and one-shot editor shortcuts.
    pub key_w: bool,
    pub key_a: bool,
    pub key_s: bool,
    pub key_d: bool,
    pub key_q: bool,
    pub key_e: bool,
    /// Complete runtime key state from the editor window. Scene View ignores
    /// this; the embedded 3D Game View forwards it to the isolated runtime.
    pub runtime_keys_down: Vec<String>,
    /// Mouse motion while the game preview holds the mouse.
    pub locked_motion: [f32; 2],
    /// Physical pixels per logical window point. Viewport interaction divides
    /// pointer travel by this so camera sensitivity is DPI-independent.
    pub display_scale: f32,
}

impl FrameInput {
    /// The key that deletes the selection. A Mac's keyboard says "delete" on
    /// the key that is Backspace elsewhere.
    pub fn delete_key(&self) -> bool {
        self.delete || (cfg!(target_os = "macos") && self.backspace)
    }
}

/// The result of running an editable text field for one frame.
pub struct TextFieldResponse {
    /// The field's text after this frame's edits.
    pub text: String,
    /// The text changed this frame.
    pub changed: bool,
}

/// The immediate-mode context threaded through a frame: a painter plus input,
/// the active theme, and the single piece of retained UI state we need — the
/// focused text field.
pub struct Ui<'a> {
    pub painter: Painter<'a>,
    pub input: FrameInput,
    pub theme: Theme,
    focus: Option<String>,
    edit_buffer: String,
    edit_cursor: usize,
    edit_selection_anchor: Option<usize>,
    /// The control which owns the current left-button drag. Keeping this across
    /// frames lets sliders, colour pickers, and text selection keep responding
    /// after the pointer leaves their bounds.
    pointer_capture: Option<String>,
    /// When set, pointer interactions only register inside this rectangle. Used
    /// so widgets scrolled out of a clipped panel cannot be clicked.
    input_clip: Option<Rect>,
    /// An open popup's area: widgets drawn beneath it must not react to the
    /// pointer there (nor capture a drag meant for the popup).
    pub(crate) input_block: Option<Rect>,
    /// Tooltip text to display this frame (set by hovering a tipped widget).
    pending_tooltip: Option<String>,
    /// Set when something wants continuous redraws (editing, dragging).
    pub wants_redraw: bool,
    /// The text field drawn before the current one, for Tab.
    last_field: Option<(String, String, Rect)>,
    /// Tab was pressed: the next text field takes the focus.
    tab_forward: bool,
    /// Where Tab put the focus, for panels to scroll to.
    pub(crate) reveal: Option<Rect>,
}

/// A section being drawn; see [`Ui::begin_section`].
pub(crate) struct Section {
    key: u64,
    y: f32,
    shown: f32,
    /// Clips to restore, while the section is sliding.
    clips: Option<([i64; 4], Option<Rect>)>,
}

impl<'a> Ui<'a> {
    pub fn new(
        painter: Painter<'a>,
        input: FrameInput,
        theme: Theme,
        focus: Option<String>,
        edit_buffer: String,
        edit_cursor: usize,
        edit_selection_anchor: Option<usize>,
        pointer_capture: Option<String>,
    ) -> Self {
        let pointer_capture = if input.mouse_down {
            pointer_capture
        } else {
            None
        };
        let wants_redraw = input.scroll_gliding;
        Self {
            painter,
            input,
            theme,
            focus,
            edit_buffer,
            edit_cursor,
            edit_selection_anchor,
            pointer_capture,
            input_clip: None,
            input_block: None,
            pending_tooltip: None,
            wants_redraw,
            last_field: None,
            tab_forward: false,
            reveal: None,
        }
    }

    /// Pull the retained focus state back out at the end of a frame.
    pub fn into_focus_state(
        mut self,
    ) -> (Option<String>, String, usize, Option<usize>, Option<String>) {
        // Tab in the last field stays there.
        if std::mem::take(&mut self.tab_forward)
            && let Some((id, value, _)) = self.last_field.take()
        {
            self.focus_text(&id, &value);
        }
        (
            self.focus,
            self.edit_buffer,
            self.edit_cursor,
            self.edit_selection_anchor,
            self.pointer_capture,
        )
    }

    pub fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Release the active text field, used when a modal containing that field
    /// closes.
    pub fn clear_focus(&mut self) {
        self.focus = None;
        self.edit_buffer.clear();
        self.edit_cursor = 0;
        self.edit_selection_anchor = None;
    }

    /// Focus a text field from a dialog or interaction that opens during the
    /// current frame, with the caret placed at the end of its initial value.
    pub fn focus_text(&mut self, id: &str, value: &str) {
        self.focus = Some(id.to_string());
        self.edit_buffer = value.to_string();
        self.edit_cursor = char_len(value);
        self.edit_selection_anchor = None;
        self.wants_redraw = true;
    }

    /// Focus a text field with its whole value selected, as Tab does.
    pub(crate) fn focus_all(&mut self, id: &str, value: &str) {
        self.focus_text(id, value);
        self.edit_selection_anchor = (self.edit_cursor > 0).then_some(0);
    }

    /// Keep Shift+Tab inside the dialog that is about to be drawn.
    pub(crate) fn begin_dialog_fields(&mut self) {
        // Those of what lies under the dialog don't belong on it.
        self.pending_tooltip = None;
        self.last_field = None;
    }

    /// The current edit buffer (the text of whatever field is/was focused this
    /// frame). Used by modal prompts to read their value reliably.
    pub fn last_edit(&self) -> &str {
        &self.edit_buffer
    }

    /// The text field `id` has keyboard focus.
    pub fn is_focused(&self, id: &str) -> bool {
        self.focus.as_deref() == Some(id)
    }

    /// Restrict pointer interaction to `rect` until [`Ui::reset_input_clip`].
    pub fn set_input_clip(&mut self, rect: Rect) {
        self.input_clip = Some(rect);
    }

    pub(crate) fn input_clip(&self) -> Option<Rect> {
        self.input_clip
    }

    /// Puts back what [`Self::input_clip`] gave.
    pub(crate) fn restore_input_clip(&mut self, clip: Option<Rect>) {
        self.input_clip = clip;
    }

    pub fn reset_input_clip(&mut self) {
        self.input_clip = None;
    }

    pub(crate) fn hovered(&self, rect: Rect) -> bool {
        if self
            .input_block
            .is_some_and(|block| block.contains(self.input.mouse_x, self.input.mouse_y))
        {
            return false;
        }
        if let Some(clip) = self.input_clip {
            if !clip.contains(self.input.mouse_x, self.input.mouse_y) {
                return false;
            }
        }
        rect.contains(self.input.mouse_x, self.input.mouse_y)
    }

    /// Eased value for one widget property (hover, press, open...).
    pub(crate) fn animate(&mut self, key: u64, target: f32, initial: f32) -> f32 {
        let (value, moving) = motion::approach(key, target, initial, motion::RATE);
        if moving {
            self.wants_redraw = true;
        }
        value
    }

    /// Progress from 0 to 1 since a place started showing something else.
    pub(crate) fn since_change(&mut self, slot: u64, content: u64, seconds: f32) -> f32 {
        let progress = motion::since_change(slot, content, seconds, false);
        self.wants_redraw |= progress < 1.0;
        progress
    }

    /// Fill `rect` as the pointer reaches it or it is chosen. Returns how far
    /// that has got.
    pub(crate) fn highlight(
        &mut self,
        kind: &str,
        label: &str,
        rect: Rect,
        radius: f32,
        color: Rgba,
        lit: bool,
    ) -> f32 {
        let target = if lit { 1.0 } else { 0.0 };
        let shown = self.animate(motion::key(kind, label, rect.x, rect.y), target, 0.0);
        if shown > 0.01 {
            self.painter.fill_round_rect(rect, radius, with_alpha_scaled(color, shown));
        }
        shown
    }

    /// Fade in and grow what is drawn until [`Self::end_appear`], from the
    /// point `(x, y)`, each time `key` is drawn again after being gone.
    pub(crate) fn begin_appear(&mut self, key: u64, x: f32, y: f32) -> Option<(Option<RotXform>, f32)> {
        let shown = motion::since_change(key, 0, 0.13, true);
        (shown < 1.0).then(|| {
            self.wants_redraw = true;
            let fade = self.painter.fade() * shown;
            (self.painter.push_scale(x, y, 0.95 + 0.05 * shown), self.painter.set_fade(fade))
        })
    }

    pub(crate) fn end_appear(&mut self, previous: Option<(Option<RotXform>, f32)>) {
        if let Some((transform, fade)) = previous {
            self.painter.set_rotation_raw(transform);
            self.painter.set_fade(fade);
        }
    }

    /// Start a section that slides open and shut below `y`. `None` while it is
    /// shut; otherwise draw it and pass where it ends to
    /// [`Self::end_section`].
    pub(crate) fn begin_section(&mut self, id: &str, open: bool, y: f32) -> Option<Section> {
        let key = motion::key("section", id, 0.0, 0.0);
        let target = if open { 1.0 } else { 0.0 };
        let shown = self.animate(key, target, target);
        if shown <= 0.0 {
            return None;
        }
        let mut section = Section { key, y, shown, clips: None };
        if shown < 1.0 {
            // As tall as in the last frame; nothing on the first one.
            let height = motion::approach(key ^ 1, 0.0, 0.0, 0.0).0 * shown;
            let clip = Rect::new(0.0, y, self.painter.width(), height);
            section.clips = Some((self.painter.push_clip(clip), self.input_clip));
            let outer = self.input_clip.unwrap_or(clip);
            let bottom = clip.bottom().min(outer.bottom());
            let top = clip.y.max(outer.y);
            self.input_clip = Some(Rect::new(outer.x, top, outer.w, (bottom - top).max(0.0)));
        }
        Some(section)
    }

    /// Finish a section whose content ends at `y`. Returns where it ends while
    /// sliding.
    pub(crate) fn end_section(&mut self, section: Section, y: f32) -> f32 {
        let height = y - section.y;
        motion::jump(section.key ^ 1, height);
        match section.clips {
            Some((clip, input_clip)) => {
                self.painter.set_clip_raw(clip);
                self.input_clip = input_clip;
                section.y + height * section.shown
            }
            None => y,
        }
    }

    /// The handle at the right edge of a scrolled `view`. It lights up while
    /// scrolling and widens under the pointer.
    pub(crate) fn scroll_thumb(&mut self, view: Rect, content_height: f32, scroll: f32) {
        let hidden = content_height - view.h;
        if hidden <= 0.0 || view.h <= 0.0 {
            return;
        }
        let key = motion::key("scroll_thumb", "", view.x, view.y);
        let near = self.hovered(Rect::new(view.right() - 12.0, view.y, 12.0, view.h));
        let wide = self.animate(key, if near { 1.0 } else { 0.0 }, 0.0);
        let still = self.since_change(key, scroll.to_bits() as u64, 0.6);
        let height = (view.h * view.h / content_height).max(20.0).min(view.h);
        let y = view.y + (scroll / hidden).clamp(0.0, 1.0) * (view.h - height);
        let width = 4.0 + 2.0 * wide;
        let color = mix_rgba(self.theme.text_dim, self.theme.text, (1.0 - still).max(wide) * 0.7);
        self.painter.fill_round_rect(
            Rect::new(view.right() - 2.0 - width, y, width, height),
            width * 0.5,
            color,
        );
    }

    /// The colour of a label that fades in when its text changes in place.
    fn new_label(&mut self, rect: Rect, label: &str, color: Rgba) -> Rgba {
        let slot = motion::key("label", "", rect.x, rect.y);
        let shown = self.since_change(slot, motion::key(label, "", 0.0, 0.0), 0.18);
        with_alpha_scaled(color, 0.25 + 0.75 * shown)
    }

    /// The triangle of something that folds: pointing right when shut, turning
    /// down as `open` goes to 1.
    pub(crate) fn fold_triangle(&mut self, cx: f32, cy: f32, open: f32, color: Rgba) {
        let (sin, cos) = (open * std::f32::consts::FRAC_PI_2).sin_cos();
        let rotate = |x: f32, y: f32| (cx + x * cos - y * sin, cy + x * sin + y * cos);
        self.painter.fill_triangle(rotate(-2.5, -4.5), rotate(3.5, 0.0), rotate(-2.5, 4.5), color);
    }

    /// Hover and press progress for a button-like widget.
    fn button_motion(&mut self, kind: &str, rect: Rect, label: &str, hovered: bool) -> (f32, f32) {
        let key = motion::key(kind, label, rect.x, rect.y);
        let hover = self.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
        let pressed = hovered && self.input.mouse_down;
        if hovered && self.input.mouse_pressed {
            // Even the shortest click shows.
            motion::jump(key ^ 0x9e37_79b9, 1.0);
        }
        let press = self.animate(key ^ 0x9e37_79b9, if pressed { 1.0 } else { 0.0 }, 0.0);
        (hover, press)
    }

    /// Shared face for buttons: eased hover tint, a press dip, a hairline top
    /// highlight and a soft accent edge while hovered.
    fn draw_button_face(&mut self, rect: Rect, base: Rgba, hover: f32, press: f32) -> Rgba {
        let radius = self.theme.corner_radius;
        let bg = mix_rgba(base, lighten(base, 0.12), hover);
        let bg = mix_rgba(bg, [0, 0, 0, bg[3]], press * 0.14);
        let face = rect.shrink(press * 0.6);
        self.painter.fill_round_rect(face, radius, bg);
        if face.w > 2.0 * radius && face.h > 6.0 {
            self.painter.fill_rect(
                Rect::new(face.x + radius, face.y + 0.5, face.w - radius * 2.0, 1.0),
                [255, 255, 255, (10.0 + 10.0 * hover) as u8],
            );
        }
        if hover > 0.01 {
            self.painter.stroke_round_rect(
                face,
                radius,
                with_alpha_scaled(self.theme.accent, hover * 0.45),
            );
        }
        bg
    }

    /// The face of tool buttons: nothing at rest, a tint under the pointer, and
    /// the accent while on. Returns the color for what is drawn on it.
    fn draw_ghost_face(&mut self, rect: Rect, on: f32, hover: f32, press: f32, idle: Rgba) -> Rgba {
        let radius = self.theme.corner_radius;
        let rest = with_alpha_scaled(self.theme.text, 0.1 * hover + 0.08 * press);
        if on < 1.0 && rest[3] > 0 {
            self.painter.fill_round_rect(rect, radius, rest);
        }
        if on > 0.0 {
            let face = mix_rgba(self.theme.accent, lighten(self.theme.accent, 0.12), hover);
            let face = mix_rgba(face, [0, 0, 0, 255], press * 0.14);
            self.painter.fill_round_rect(rect, radius, with_alpha_scaled(face, on));
            let lit = readable_text_color(face, [255, 255, 255, 255]);
            return mix_rgba(mix_rgba(idle, self.theme.text, hover), lit, on);
        }
        // Colors with a meaning, such as red for delete, keep it.
        if idle == self.theme.text_dim { mix_rgba(idle, self.theme.text, hover) } else { idle }
    }

    /// Capture a pointer drag that began inside `rect`. Once captured, the
    /// control remains active until release even if the cursor crosses a panel,
    /// window, or widget boundary. Callers should clamp the resulting value.
    pub fn pointer_drag(&mut self, id: &str, rect: Rect) -> bool {
        // `mouse_down` also covers a control which appears under an already
        // held pointer (for example, opening a colour picker by pressing its
        // swatch). With no existing owner it is safe for that new control to
        // claim the drag immediately.
        if self.pointer_capture.is_none() && self.input.mouse_down && self.hovered(rect) {
            self.pointer_capture = Some(id.to_string());
        }
        if !self.input.mouse_down {
            if self.pointer_capture.as_deref() == Some(id) {
                self.pointer_capture = None;
            }
            return false;
        }
        let active = self.pointer_capture.as_deref() == Some(id);
        if active {
            self.wants_redraw = true;
        }
        active
    }

    /// A soft shadow under something that floats above the rest.
    pub(crate) fn shadow(&mut self, rect: Rect) {
        for (spread, alpha) in [(10.0, 10), (6.0, 16), (3.0, 24)] {
            let rect = Rect::new(rect.x - spread, rect.y - spread + 4.0, rect.w + spread * 2.0, rect.h + spread * 2.0);
            self.painter.fill_round_rect(rect, PANEL_RADIUS + spread, [0, 0, 0, alpha]);
        }
    }

    /// The face of controls that are not the main thing to press.
    pub(crate) fn quiet_face(&self) -> Rgba {
        let mut face = mix_rgba(self.theme.panel, self.theme.text, 0.1);
        face[3] = 255;
        face
    }

    /// Draw a clickable button. Returns true on the frame it is pressed.
    pub fn button(&mut self, rect: Rect, label: &str) -> bool {
        let clicked = self.button_colored(rect, label, self.quiet_face(), self.theme.text);
        self.quiet_edge(rect);
        clicked
    }

    fn quiet_edge(&mut self, rect: Rect) {
        let edge = mix_rgba(self.theme.border, self.theme.text, 0.08);
        let edge = if self.hovered(rect) { mix_rgba(edge, self.theme.accent, 0.5) } else { edge };
        self.painter.stroke_round_rect(rect, self.theme.corner_radius, edge);
    }

    /// The button that does what a dialog is for.
    pub fn primary_button(&mut self, rect: Rect, label: &str) -> bool {
        self.button_colored(rect, label, self.theme.button, self.theme.text)
    }

    /// A button that is there but can't be used, and says why.
    pub fn disabled_button(&mut self, rect: Rect, label: &str, why: &str) {
        let face = mix_rgba(self.theme.panel, self.theme.text, 0.05);
        self.painter.fill_round_rect(rect, self.theme.corner_radius, face);
        let edge = with_alpha_scaled(self.theme.border, 0.6);
        self.painter.stroke_round_rect(rect, self.theme.corner_radius, edge);
        let width = self.painter.text_width(label, 14.0);
        self.painter.text_clipped(
            (rect.x + (rect.w - width) * 0.5).max(rect.x + 4.0),
            rect.y + (rect.h - 14.0) * 0.5 - TEXT_LIFT,
            label,
            14.0,
            with_alpha_scaled(self.theme.text_dim, 0.7),
            rect.w - 8.0,
        );
        self.tooltip(rect, why);
    }

    /// Where [`Self::segmented`] draws one of its options.
    pub fn segment(&self, rect: Rect, options: &[&str], index: usize) -> Rect {
        let width = |option: &&str| self.painter.text_width(option, 13.0) + 16.0;
        let scale = rect.w / options.iter().map(width).sum::<f32>().max(1.0);
        let before: f32 = options.iter().take(index).map(width).sum();
        let own = options.get(index).map_or(0.0, width);
        Rect::new(rect.x + before * scale, rect.y, own * scale, rect.h)
    }

    /// Joined buttons of which one is chosen. Returns the one clicked.
    pub fn segmented(&mut self, rect: Rect, options: &[&str], current: usize) -> Option<usize> {
        let radius = self.theme.corner_radius;
        self.painter.fill_round_rect(rect, radius, self.theme.field);
        self.painter.stroke_round_rect(rect, radius, self.theme.border);
        let key = motion::key("segmented", options.first().unwrap_or(&""), rect.x, rect.y);
        let mut clicked = None;
        let bounds: Vec<Rect> =
            (0..options.len()).map(|index| self.segment(rect, options, index)).collect();
        if let Some(chosen) = bounds.get(current) {
            // The chosen face slides from one to the next.
            let x = self.animate(key, chosen.x, chosen.x);
            let w = self.animate(key ^ 1, chosen.w, chosen.w);
            let face = Rect::new(x + 2.0, rect.y + 2.0, w - 4.0, rect.h - 4.0);
            self.painter.fill_round_rect(face, (radius - 1.0).max(0.0), self.theme.button);
        }
        for (index, (option, part)) in options.iter().zip(&bounds).enumerate() {
            let hovered = self.hovered(*part);
            let color = if index == current {
                readable_text_color(self.theme.button, self.theme.text)
            } else if hovered {
                self.theme.text
            } else {
                self.theme.text_dim
            };
            let width = self.painter.text_width(option, 13.0);
            self.painter.text_clipped(
                (part.x + (part.w - width) * 0.5).max(part.x + 4.0),
                part.y + (part.h - 13.0) * 0.5 - TEXT_LIFT,
                option,
                13.0,
                color,
                part.w - 6.0,
            );
            if hovered && self.input.mouse_pressed {
                clicked = Some(index);
            }
        }
        clicked
    }

    /// An on-off switch. Returns the new value when clicked.
    pub fn switch(&mut self, rect: Rect, value: bool) -> Option<bool> {
        let hovered = self.hovered(rect);
        let key = motion::key("switch", "", rect.x, rect.y);
        let target = if value { 1.0 } else { 0.0 };
        let on = self.animate(key, target, target);
        let hover = self.animate(key ^ 1, if hovered { 1.0 } else { 0.0 }, 0.0);
        let track = mix_rgba(self.theme.field, self.theme.accent, on);
        let edge = mix_rgba(self.theme.border, self.theme.text_dim, 0.4 + 0.6 * hover);
        self.painter.fill_round_rect(rect, rect.h * 0.5, track);
        self.painter
            .stroke_round_rect(rect, rect.h * 0.5, mix_rgba(edge, self.theme.accent, on));
        let radius = rect.h * 0.5 - 3.0;
        let x = rect.x + rect.h * 0.5 + on * (rect.w - rect.h);
        let knob = mix_rgba(self.theme.text_dim, readable_text_color(self.theme.accent, [255; 4]), on);
        self.painter.fill_circle(x, rect.y + rect.h * 0.5, radius + hover * 0.6, knob);
        (hovered && self.input.mouse_pressed).then_some(!value)
    }

    pub fn button_colored(
        &mut self,
        rect: Rect,
        label: &str,
        base: Rgba,
        text_color: Rgba,
    ) -> bool {
        let hovered = self.hovered(rect);
        let (hover, press) = self.button_motion("button", rect, label, hovered);
        self.draw_button_face(rect, base, hover, press);
        // Chosen for the button at rest, so that hovering doesn't change it.
        let text_color = readable_text_color(base, text_color);
        let text_color = self.new_label(rect, label, text_color);
        let size = 14.0;
        let tw = self.painter.text_width(label, size);
        let tx = rect.x + (rect.w - tw) / 2.0;
        let ty = rect.y + (rect.h - size) / 2.0 - TEXT_LIFT;
        self.painter.text_clipped(
            tx.max(rect.x + 4.0),
            ty,
            label,
            size,
            text_color,
            rect.w - 8.0,
        );
        hovered && self.input.mouse_pressed
    }

    /// A field-like button with a dropdown chevron.
    pub fn dropdown_button(&mut self, rect: Rect, label: &str) -> bool {
        let hovered = self.hovered(rect);
        let (hover, press) = self.button_motion("dropdown", rect, label, hovered);
        let bg = self.draw_button_face(rect, self.theme.field, hover, press);
        self.quiet_edge(rect);
        let text_color = readable_text_color(bg, self.theme.text);
        let label_color = self.new_label(rect, label, text_color);
        let icon_w = 22.0_f32.min(rect.w.max(0.0));
        self.painter.text_clipped(
            rect.x + 8.0,
            rect.y + (rect.h - 14.0) / 2.0 - TEXT_LIFT,
            label,
            14.0,
            label_color,
            (rect.w - icon_w - 12.0).max(0.0),
        );
        // The chevron dips slightly on hover, hinting that the field opens.
        self.painter.icon_centered(
            rect.right() - icon_w * 0.5,
            rect.y + rect.h * 0.5 + hover * 1.5,
            icon::EXPAND_MORE,
            16.0,
            text_color,
        );
        hovered && self.input.mouse_pressed
    }

    /// A button with a leading Material icon and a text label.
    pub fn icon_button(&mut self, rect: Rect, glyph: char, label: &str) -> bool {
        self.icon_button_with(rect, glyph, label, self.theme.button)
    }

    /// An icon button that isn't the main thing to press.
    pub fn quiet_icon_button(&mut self, rect: Rect, glyph: char, label: &str) -> bool {
        let clicked = self.icon_button_with(rect, glyph, label, self.quiet_face());
        self.quiet_edge(rect);
        clicked
    }

    fn icon_button_with(&mut self, rect: Rect, glyph: char, label: &str, base: Rgba) -> bool {
        let hovered = self.hovered(rect);
        let (hover, press) = self.button_motion("icon_button", rect, label, hovered);
        self.draw_button_face(rect, base, hover, press);
        let text_color = readable_text_color(base, self.theme.text);
        let icon_size = 16.0 + hover * 1.0 - press * 1.0;
        let cy = rect.y + rect.h / 2.0;
        let label_w = self.painter.text_width(label, 14.0);
        // Center the icon+label group as a unit.
        let group_w = icon_size + 4.0 + label_w;
        let start = rect.x + (rect.w - group_w).max(0.0) / 2.0 + 8.0;
        self.painter
            .icon_centered(start, cy, glyph, icon_size, text_color);
        let label_x = start + icon_size / 2.0 + 4.0;
        self.painter.text_clipped(
            label_x,
            cy - 7.0 - TEXT_LIFT,
            label,
            14.0,
            text_color,
            (rect.right() - label_x - 6.0).max(0.0),
        );
        hovered && self.input.mouse_pressed
    }

    /// A compact square button containing only a Material icon. `active`
    /// highlights it (e.g. a toggle that is on).
    pub fn icon_toggle(
        &mut self,
        rect: Rect,
        glyph: char,
        active: bool,
        tooltip_color: Rgba,
    ) -> bool {
        let hovered = self.hovered(rect);
        let label = glyph.to_string();
        let key = motion::key("icon_toggle_on", &label, rect.x, rect.y);
        let target = if active { 1.0 } else { 0.0 };
        let on = self.animate(key, target, target);
        let (hover, press) = self.button_motion("icon_toggle", rect, &label, hovered);
        let color = self.draw_ghost_face(rect, on, hover, press, tooltip_color);
        self.painter.icon_centered(
            rect.x + rect.w / 2.0,
            rect.y + rect.h / 2.0,
            glyph,
            17.0 + hover * 1.0 - press * 1.5,
            color,
        );
        hovered && self.input.mouse_pressed
    }

    /// A tool-strip button in the editor's standard button style: an icon,
    /// then a label when there is room for it. Active buttons take the accent
    /// colour. The label is clipped, so a narrowing button hides it smoothly.
    pub fn strip_pill(&mut self, rect: Rect, glyph: char, label: &str, active: bool) -> bool {
        let hovered = self.hovered(rect);
        let id = format!("{label}{glyph}");
        let key = motion::key("strip_on", &id, rect.y, 0.0);
        let target = if active { 1.0 } else { 0.0 };
        let on = self.animate(key, target, target);
        let (hover, press) = self.button_motion("strip", rect, &id, hovered);
        let color = self.draw_ghost_face(rect, on, hover, press, self.theme.text);
        let icon_w = rect.h.min(rect.w);
        self.painter.icon_centered(
            rect.x + icon_w * 0.5,
            rect.y + rect.h * 0.5,
            glyph,
            17.0 + hover * 1.0 - press * 1.5,
            color,
        );
        let room = rect.w - icon_w - 2.0;
        if !label.is_empty() && room > 4.0 {
            self.painter.text_clipped(
                rect.x + icon_w - 3.0,
                rect.y + (rect.h - 14.0) * 0.5 - TEXT_LIFT,
                label,
                14.0,
                with_alpha_scaled(color, (room / 24.0).clamp(0.0, 1.0)),
                room,
            );
        }
        hovered && self.input.mouse_pressed
    }

    /// A standard button face with nothing on it, for callers that draw
    /// their own content (colour and material swatches).
    pub fn blank_button(&mut self, rect: Rect, id: &str) -> bool {
        let hovered = self.hovered(rect);
        let (hover, press) = self.button_motion("blank", rect, id, hovered);
        self.draw_button_face(rect, self.theme.button, hover, press);
        hovered && self.input.mouse_pressed
    }

    /// Draw a Material icon at a label position (no interaction).
    pub fn icon(&mut self, cx: f32, cy: f32, glyph: char, size: f32, color: Rgba) {
        self.painter.icon_centered(cx, cy, glyph, size, color);
    }

    /// A collapsing section header with a disclosure triangle. Returns the new
    /// expanded state (toggles when clicked).
    pub fn collapsing_header(&mut self, rect: Rect, label: &str, expanded: bool) -> bool {
        let hovered = self.hovered(rect);
        let key = motion::key("collapsing", label, rect.x, rect.y);
        let hover = self.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
        let open_target = if expanded { 1.0 } else { 0.0 };
        let open = self.animate(key ^ 0x51ed_270b, open_target, open_target);
        let bg = mix_rgba(self.theme.header, self.theme.panel_alt, hover);
        self.painter.fill_round_rect(rect, 3.0, bg);
        // A vector disclosure triangle rotates smoothly between closed and open.
        let arrow = mix_rgba(
            with_alpha_scaled(self.theme.text, 0.7),
            self.theme.text,
            hover.max(open),
        );
        self.fold_triangle(rect.x + 12.0, rect.y + rect.h / 2.0, open, arrow);
        self.painter.text_clipped(
            rect.x + 24.0 + hover * 1.5,
            rect.y + (rect.h - 14.0) / 2.0 - TEXT_LIFT,
            label,
            14.0,
            self.theme.text,
            (rect.w - 32.0).max(0.0),
        );
        if hovered && self.input.mouse_pressed {
            !expanded
        } else {
            expanded
        }
    }

    /// A row in a popup menu. Returns true when clicked. A leading icon is
    /// optional (pass `'\0'` to omit).
    pub fn menu_item(&mut self, rect: Rect, glyph: char, label: &str, danger: bool) -> bool {
        self.menu_row(rect, glyph, label, danger, false, true)
    }

    /// A menu row that the arrow keys can mark. While they do, the pointer
    /// doesn't light other rows (`pointer`). Returns true when clicked.
    pub fn menu_row(
        &mut self,
        rect: Rect,
        glyph: char,
        label: &str,
        danger: bool,
        marked: bool,
        pointer: bool,
    ) -> bool {
        let hovered = self.hovered(rect);
        let hover = {
            let key = motion::key("menu_item", label, rect.x, rect.y);
            self.animate(key, if marked || pointer && hovered { 1.0 } else { 0.0 }, 0.0)
        };
        let color = if danger {
            self.theme.danger
        } else {
            self.theme.text
        };
        let lit = readable_text_color(self.theme.button_active, color);
        let color = mix_rgba(color, lit, hover);
        if hover > 0.01 {
            self.painter.fill_round_rect(
                rect.shrink(1.0),
                3.0,
                with_alpha_scaled(self.theme.button_active, hover),
            );
            // An accent tab grows from the row's centre.
            let bar_h = (rect.h - 8.0).max(0.0) * hover;
            self.painter.fill_round_rect(
                Rect::new(rect.x + 2.0, rect.y + (rect.h - bar_h) / 2.0, 2.0, bar_h),
                1.0,
                if danger {
                    self.theme.danger
                } else {
                    self.theme.accent
                },
            );
        }
        let shift = hover * 2.0;
        let mut tx = rect.x + 10.0 + shift;
        // A space keeps the icon column without drawing anything, so
        // checkable items line up whether or not they are ticked.
        if glyph != '\0' {
            if glyph != ' ' {
                self.painter.icon_centered(
                    rect.x + 14.0 + shift,
                    rect.y + rect.h / 2.0,
                    glyph,
                    15.0,
                    color,
                );
            }
            tx = rect.x + 28.0 + shift;
        }
        self.painter.text_clipped(
            tx,
            rect.y + (rect.h - 14.0) / 2.0 - TEXT_LIFT,
            label,
            14.0,
            color,
            (rect.right() - tx - 8.0).max(0.0),
        );
        hovered && self.input.mouse_pressed
    }

    /// A horizontal slider in `[min, max]`. Returns `Some(new)` when dragged.
    pub fn slider(&mut self, rect: Rect, value: f32, min: f32, max: f32) -> Option<f32> {
        let track = Rect::new(rect.x, rect.y + rect.h / 2.0 - 2.0, rect.w, 4.0);
        self.painter.fill_round_rect(track, 2.0, self.theme.field);
        let t = if (max - min).abs() < f32::EPSILON {
            0.0
        } else {
            ((value - min) / (max - min)).clamp(0.0, 1.0)
        };
        let drag_id = format!(
            "slider:{:08x}:{:08x}:{:08x}:{:08x}",
            rect.x.to_bits(),
            rect.y.to_bits(),
            rect.w.to_bits(),
            rect.h.to_bits()
        );
        let dragging = self.pointer_capture.as_deref() == Some(drag_id.as_str());
        // The knob follows the pointer, but glides when something else changes
        // the value.
        let glide = motion::key("slider_value", "", rect.x, rect.y);
        if dragging {
            motion::jump(glide, t);
        }
        let t = self.animate(glide, t, t);
        let knob_x = rect.x + t * rect.w;
        self.painter.fill_round_rect(
            Rect::new(rect.x, rect.y + rect.h / 2.0 - 2.0, t * rect.w, 4.0),
            2.0,
            self.theme.accent,
        );
        let key = motion::key("slider", "", rect.x, rect.y);
        let hovered = self.hovered(rect);
        let hover = self.animate(key, if hovered || dragging { 1.0 } else { 0.0 }, 0.0);
        let grab = self.animate(key ^ 0x2545_f491, if dragging { 1.0 } else { 0.0 }, 0.0);
        let cy = rect.y + rect.h / 2.0;
        if hover > 0.01 {
            self.painter.fill_circle(
                knob_x,
                cy,
                6.0 + 5.0 * hover + 2.0 * grab,
                with_alpha_scaled(self.theme.accent, 0.22 * hover + 0.12 * grab),
            );
        }
        self.painter.fill_circle(
            knob_x,
            cy,
            5.5 + 1.0 * hover,
            mix_rgba(self.theme.text, [255, 255, 255, 255], hover),
        );
        if self.pointer_drag(&drag_id, rect) {
            let nt = ((self.input.mouse_x - rect.x) / rect.w.max(1.0)).clamp(0.0, 1.0);
            Some(min + nt * (max - min))
        } else {
            None
        }
    }

    /// A clickable color swatch (opens a picker). Returns true when clicked.
    pub fn swatch_button(&mut self, rect: Rect, color: Rgba) -> bool {
        // Checkerboard backdrop so partial alpha (transparency) is visible: the
        // colour is drawn with its real alpha on top, letting the pattern show
        // through translucent swatches.
        let prev = self.painter.push_clip(rect);
        self.painter
            .fill_round_rect(rect, 3.0, [255, 255, 255, 255]);
        let cell = (rect.h * 0.5).max(3.0);
        let cols = (rect.w / cell).ceil() as i32;
        let rows = (rect.h / cell).ceil() as i32;
        for r in 0..rows {
            for c in 0..cols {
                if (r + c) % 2 == 1 {
                    self.painter.fill_rect(
                        Rect::new(
                            rect.x + c as f32 * cell,
                            rect.y + r as f32 * cell,
                            cell,
                            cell,
                        ),
                        [176, 176, 176, 255],
                    );
                }
            }
        }
        self.painter.set_clip_raw(prev);
        self.painter.fill_round_rect(rect, 3.0, color);
        let hovered = self.hovered(rect);
        let key = motion::key("swatch", "", rect.x, rect.y);
        let hover = self.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
        let border = mix_rgba(self.theme.border, self.theme.accent, hover);
        self.painter.stroke_round_rect(rect, 3.0, border);
        if hover > 0.01 {
            self.painter.stroke_round_rect(
                Rect::new(rect.x - 1.0, rect.y - 1.0, rect.w + 2.0, rect.h + 2.0),
                4.0,
                with_alpha_scaled(self.theme.accent, hover * 0.35),
            );
        }
        self.hovered(rect) && self.input.mouse_pressed
    }

    /// Register `text` as the tooltip to show this frame if `rect` is hovered.
    pub fn tooltip(&mut self, rect: Rect, text: &str) {
        if !text.is_empty() && self.hovered(rect) {
            self.pending_tooltip = Some(text.to_string());
        }
    }

    /// Draw the pending tooltip near the cursor. Call once at the very end of a
    /// frame so it sits above all other content.
    pub fn draw_tooltip(&mut self) {
        let Some(text) = self.pending_tooltip.take() else {
            return;
        };
        let size = 13.0;
        let line_height = 16.0;
        let pad = 7.0;
        let viewport_w = self.painter.width();
        let viewport_h = self.painter.height();
        let max_w = (viewport_w - 8.0).min(360.0);
        let max_h = viewport_h - 8.0;
        if max_w <= pad * 2.0 || max_h <= pad * 2.0 {
            return;
        }
        let lines = wrap_text_lines(&self.painter, &text, size, max_w - pad * 2.0);
        let visible_lines = lines
            .len()
            .min(((max_h - pad * 2.0) / line_height).floor().max(1.0) as usize);
        let content_w = lines
            .iter()
            .take(visible_lines)
            .map(|line| self.painter.text_width(line, size))
            .fold(0.0_f32, f32::max)
            .min(max_w - pad * 2.0);
        let w = (content_w + pad * 2.0).max(40.0).min(max_w);
        let h = (visible_lines as f32 * line_height + pad * 2.0).min(max_h);
        // Position below-right of the cursor, nudged on-screen.
        let mut x = self.input.mouse_x + 14.0;
        let mut y = self.input.mouse_y + 18.0;
        if x + w > viewport_w {
            x = viewport_w - w - 2.0;
        }
        if y + h > viewport_h {
            y = self.input.mouse_y - h - 6.0;
        }
        x = x.max(2.0);
        y = y.clamp(2.0, (viewport_h - h - 2.0).max(2.0));
        let (appear, moving) = motion::tooltip_progress(motion::key("tooltip", &text, 0.0, 0.0));
        if moving {
            self.wants_redraw = true;
        }
        let y = y + (1.0 - appear) * 4.0;
        let rect = Rect::new(x, y, w, h);
        // Soft drop shadow, then the body; everything fades in together.
        self.painter.fill_round_rect(
            Rect::new(x + 1.0, y + 3.0, w, h),
            6.0,
            [0, 0, 0, (70.0 * appear) as u8],
        );
        self.painter
            .fill_round_rect(rect, 5.0, with_alpha_scaled(self.theme.panel, appear * 0.98));
        self.painter.stroke_round_rect(
            rect,
            5.0,
            with_alpha_scaled(mix_rgba(self.theme.border, self.theme.text, 0.25), appear),
        );
        self.painter.text_wrapped(
            Rect::new(x + pad, y + pad, w - pad * 2.0, h - pad * 2.0),
            &text,
            size,
            line_height,
            with_alpha_scaled(self.theme.text, appear),
        );
    }

    /// A selectable list row. Returns true when clicked.
    pub fn list_row(&mut self, rect: Rect, label: &str, selected: bool, indent: f32) -> bool {
        let hovered = self.hovered(rect);
        let key = motion::key("list_row", label, rect.x, rect.y);
        let hover = self.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
        let selected_target = if selected { 1.0 } else { 0.0 };
        let chosen = self.animate(key ^ 0x7f4a_7c15, selected_target, selected_target);
        let bg = mix_rgba(
            mix_rgba(self.theme.panel, self.theme.panel_alt, hover),
            self.theme.button_active,
            chosen,
        );
        self.painter.fill_rect(rect, bg);
        if chosen > 0.01 {
            // Accent strip on the active row, growing from its centre.
            let strip_h = rect.h * chosen;
            self.painter.fill_rect(
                Rect::new(rect.x, rect.y + (rect.h - strip_h) / 2.0, 2.0, strip_h),
                self.theme.accent,
            );
        }
        let text_color = readable_text_color(
            bg,
            if selected {
                [255, 255, 255, 255]
            } else {
                self.theme.text
            },
        );
        self.painter.text_clipped(
            rect.x + 8.0 + indent,
            rect.y + (rect.h - 14.0) / 2.0 - TEXT_LIFT,
            label,
            14.0,
            text_color,
            rect.w - 16.0 - indent,
        );
        hovered && self.input.mouse_pressed
    }

    /// Draw a static label.
    pub fn label(&mut self, x: f32, y: f32, text: &str, color: Rgba) {
        self.painter.text(x, y, text, 14.0, color);
    }

    /// A checkbox. Returns `Some(new_value)` when toggled this frame.
    pub fn checkbox(&mut self, rect: Rect, value: bool) -> Option<bool> {
        let hovered = self.hovered(rect);
        let radius = (self.theme.corner_radius - 1.0).max(0.0);
        let key = motion::key("checkbox", "", rect.x, rect.y);
        let target = if value { 1.0 } else { 0.0 };
        let on = self.animate(key, target, target);
        let hover = self.animate(key ^ 0x3c6e_f372, if hovered { 1.0 } else { 0.0 }, 0.0);
        let base = mix_rgba(self.theme.field, self.theme.accent, on);
        let bg = mix_rgba(base, lighten(base, 0.1), hover);
        self.painter.fill_round_rect(rect, radius, bg);
        self.painter.stroke_round_rect(
            rect,
            radius,
            mix_rgba(self.theme.border, self.theme.accent, hover.max(on)),
        );
        if on > 0.05 {
            // The tick pops in slightly oversized, then settles.
            let pop = 1.0 + 0.18 * (on * std::f32::consts::PI).sin();
            self.painter.icon_centered(
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                icon::CHECK,
                rect.w.min(rect.h) * 0.72 * on.clamp(0.4, 1.0) * pop,
                with_alpha_scaled(readable_text_color(self.theme.accent, [255; 4]), on),
            );
        }
        if hovered && self.input.mouse_pressed {
            Some(!value)
        } else {
            None
        }
    }

    /// An editable single-line text field identified by a stable `id`. The
    /// caller passes the current `value`; the response reports the edited text.
    pub fn text_field(&mut self, id: &str, rect: Rect, value: &str) -> TextFieldResponse {
        self.text_field_with(id, rect, value, "", 0.0)
    }

    /// What to show in a list with nothing in it: a picture, what is so, and
    /// what to do about it, centered under `y`. Returns where it ends.
    pub(crate) fn empty_state(
        &mut self,
        area: Rect,
        y: f32,
        glyph: char,
        title: &str,
        hint: &str,
    ) -> f32 {
        let center = area.x + area.w * 0.5;
        let faint = with_alpha_scaled(self.theme.text_dim, 0.7);
        self.icon(center, y + 18.0, glyph, 28.0, faint);
        let lines =
            [(38.0, 13.0, self.theme.text, title), (57.0, 11.0, self.theme.text_dim, hint)];
        for (offset, size, color, text) in lines {
            let width = self.painter.text_width(text, size).min(area.w - 8.0);
            self.painter.text_clipped(center - width * 0.5, y + offset, text, size, color, area.w - 8.0);
        }
        y + 76.0
    }

    /// A field to search in: a magnifier, a hint while it is empty, and a
    /// button that clears it.
    pub fn search_field(
        &mut self,
        id: &str,
        rect: Rect,
        value: &str,
        hint: &str,
    ) -> TextFieldResponse {
        let clear = Rect::new(rect.right() - rect.h, rect.y, rect.h, rect.h);
        let cleared = !value.is_empty() && self.input.mouse_pressed && self.hovered(clear);
        let mut response = self.text_field_with(id, rect, value, hint, 18.0);
        if cleared {
            self.focus_text(id, "");
            response = TextFieldResponse { text: String::new(), changed: true };
        }
        let cy = rect.y + rect.h * 0.5;
        self.painter.icon_centered(rect.x + 13.0, cy, icon::SEARCH, 14.0, self.theme.text_dim);
        if !response.text.is_empty() {
            let color = if self.hovered(clear) { self.theme.text } else { self.theme.text_dim };
            self.painter.icon_centered(clear.x + clear.w * 0.5, cy, icon::CLOSE, 13.0, color);
            self.tooltip(clear, "Clear");
        }
        response
    }

    /// A text field that shows `hint` while it is empty, with its text moved
    /// `inset` to the right.
    pub fn text_field_with(
        &mut self,
        id: &str,
        rect: Rect,
        value: &str,
        hint: &str,
        inset: f32,
    ) -> TextFieldResponse {
        let size = 14.0;
        if std::mem::take(&mut self.tab_forward) {
            self.focus_all(id, value);
            self.reveal = Some(rect);
        } else if self.input.tab && self.focus.as_deref() == Some(id) {
            self.input.tab = false;
            if !self.input.shift {
                self.clear_focus();
                self.tab_forward = true;
            } else if let Some((id, value, rect)) = self.last_field.take() {
                self.focus_all(&id, &value);
                self.reveal = Some(rect);
            }
        }
        self.last_field = Some((id.to_string(), value.to_string(), rect));
        let focused = self.focus.as_deref() == Some(id);
        // Long text scrolls sideways to keep the caret in view.
        let field_key = motion::key("text_scroll", id, 0.0, 0.0);
        let mut scrolled = if focused { text_scroll(field_key) } else { 0.0 };
        let left = rect.x + 6.0 + inset;
        let text_x = left - scrolled;
        let hovered = self.hovered(rect);
        let drag_id = format!("text:{id}");
        let dragging = self.pointer_drag(&drag_id, rect);

        if self.input.mouse_pressed {
            if hovered {
                let was_focused = focused;
                if !focused {
                    self.focus = Some(id.to_string());
                    self.edit_buffer = value.to_string();
                    self.edit_cursor = char_len(&self.edit_buffer);
                    self.edit_selection_anchor = None;
                }
                let clicked = cursor_index_at_x(
                    &self.painter,
                    &self.edit_buffer,
                    size,
                    text_x,
                    self.input.mouse_x,
                );
                if self.input.double_click {
                    self.edit_selection_anchor = Some(0);
                    self.edit_cursor = char_len(&self.edit_buffer);
                } else if self.input.shift && was_focused {
                    if self.edit_selection_anchor.is_none() {
                        self.edit_selection_anchor = Some(self.edit_cursor);
                    }
                    self.edit_cursor = clicked;
                } else {
                    self.edit_cursor = clicked;
                    self.edit_selection_anchor = None;
                }
            } else if focused {
                self.focus = None;
            }
        }

        let focused = self.focus.as_deref() == Some(id);
        let mut changed = false;

        if focused {
            self.wants_redraw = true;
            clamp_edit_state(
                &self.edit_buffer,
                &mut self.edit_cursor,
                &mut self.edit_selection_anchor,
            );

            if dragging && !self.input.mouse_pressed {
                if self.edit_selection_anchor.is_none() {
                    self.edit_selection_anchor = Some(self.edit_cursor);
                }
                self.edit_cursor = cursor_index_at_x(
                    &self.painter,
                    &self.edit_buffer,
                    size,
                    text_x,
                    self.input.mouse_x,
                );
                clamp_empty_selection(&mut self.edit_selection_anchor, self.edit_cursor);
            }

            if self.input.select_all {
                self.edit_selection_anchor = Some(0);
                self.edit_cursor = char_len(&self.edit_buffer);
            }
            if self.input.copy
                && let Some((start, end)) =
                    selection_range(self.edit_cursor, self.edit_selection_anchor)
            {
                let selected = slice_char_range(&self.edit_buffer, start, end);
                write_clipboard(&selected);
            }
            if self.input.cut
                && let Some((start, end)) =
                    selection_range(self.edit_cursor, self.edit_selection_anchor)
            {
                let selected = slice_char_range(&self.edit_buffer, start, end);
                write_clipboard(&selected);
                replace_char_range(&mut self.edit_buffer, start, end, "");
                self.edit_cursor = start;
                self.edit_selection_anchor = None;
                changed = true;
            }
            if self.input.paste
                && let Some(text) = read_clipboard()
            {
                let pasted = normalize_pasted_text(&text);
                if !pasted.is_empty() {
                    insert_text_at_cursor(
                        &mut self.edit_buffer,
                        &mut self.edit_cursor,
                        &mut self.edit_selection_anchor,
                        &pasted,
                    );
                    changed = true;
                }
            }

            let len = char_len(&self.edit_buffer);
            let extend_selection = self.input.shift;
            let move_cursor =
                |next: usize, cursor: &mut usize, selection_anchor: &mut Option<usize>| {
                    if extend_selection {
                        if selection_anchor.is_none() {
                            *selection_anchor = Some(*cursor);
                        }
                    } else {
                        *selection_anchor = None;
                    }
                    *cursor = next.min(len);
                    clamp_empty_selection(selection_anchor, *cursor);
                };
            if self.input.home {
                move_cursor(0, &mut self.edit_cursor, &mut self.edit_selection_anchor);
            }
            if self.input.end {
                move_cursor(len, &mut self.edit_cursor, &mut self.edit_selection_anchor);
            }
            if self.input.left {
                move_cursor(
                    self.edit_cursor.saturating_sub(1),
                    &mut self.edit_cursor,
                    &mut self.edit_selection_anchor,
                );
            }
            if self.input.right {
                move_cursor(
                    (self.edit_cursor + 1).min(len),
                    &mut self.edit_cursor,
                    &mut self.edit_selection_anchor,
                );
            }

            for ch in self.input.typed.chars() {
                if !self.input.ctrl && !ch.is_control() {
                    let mut text = [0; 4];
                    insert_text_at_cursor(
                        &mut self.edit_buffer,
                        &mut self.edit_cursor,
                        &mut self.edit_selection_anchor,
                        ch.encode_utf8(&mut text),
                    );
                    changed = true;
                }
            }
            if self.input.backspace {
                if delete_selection_or_range(
                    &mut self.edit_buffer,
                    &mut self.edit_cursor,
                    &mut self.edit_selection_anchor,
                    true,
                ) {
                    changed = true;
                }
            }
            if self.input.delete {
                if delete_selection_or_range(
                    &mut self.edit_buffer,
                    &mut self.edit_cursor,
                    &mut self.edit_selection_anchor,
                    false,
                ) {
                    changed = true;
                }
            }
            if self.input.escape {
                self.focus = None;
            }
            if self.input.enter {
                self.focus = None;
            }
        }

        let display = if focused {
            self.edit_buffer.clone()
        } else {
            value.to_string()
        };

        let radius = (self.theme.corner_radius - 1.0).max(0.0);
        let key = motion::key("text_field", id, 0.0, 0.0);
        let focus_target = if focused { 1.0 } else { 0.0 };
        let focus = self.animate(key, focus_target, focus_target);
        let hover = self.animate(key ^ 0x1b87_3593, if hovered { 1.0 } else { 0.0 }, 0.0);
        let bg = mix_rgba(self.theme.field, self.theme.field_focus, focus);
        if focus > 0.01 {
            // Focus glow eases out around the field.
            self.painter.stroke_round_rect(
                Rect::new(rect.x - 1.5, rect.y - 1.5, rect.w + 3.0, rect.h + 3.0),
                radius + 1.5,
                with_alpha_scaled(self.theme.accent, 0.35 * focus),
            );
        }
        self.painter.fill_round_rect(rect, radius, bg);
        let idle_border = mix_rgba(self.theme.border, lighten(self.theme.border, 0.25), hover);
        let border = mix_rgba(idle_border, self.theme.accent, focus);
        self.painter.stroke_round_rect(rect, radius, border);

        let ty = rect.y + (rect.h - size) / 2.0 - TEXT_LIFT;
        let text_color = self.theme.text;
        if display.is_empty() && !hint.is_empty() {
            let hint_color = with_alpha_scaled(self.theme.text_dim, 0.85);
            self.painter
                .text_clipped(left, ty, hint, size, hint_color, rect.right() - left - 6.0);
        }
        if focused {
            let caret = text_prefix_width(&self.painter, &display, size, self.edit_cursor);
            let whole = self.painter.text_width(&display, size);
            let room = (rect.right() - left - 6.0).max(1.0);
            scrolled = scrolled
                .clamp((caret - room).max(0.0), caret.max(0.0))
                .min((whole - room).max(0.0));
            set_text_scroll(field_key, scrolled);
            let text_x = left - scrolled;
            let clip = Rect::new(
                left - 2.0,
                rect.y + 1.0,
                (rect.right() - left - 2.0).max(0.0),
                rect.h - 2.0,
            );
            let previous_clip = self.painter.push_clip(clip);
            if let Some((start, end)) =
                selection_range(self.edit_cursor, self.edit_selection_anchor)
            {
                let start_x = text_x + text_prefix_width(&self.painter, &display, size, start);
                let end_x = text_x + text_prefix_width(&self.painter, &display, size, end);
                let selection_rect = Rect::new(
                    start_x,
                    rect.y + 3.0,
                    (end_x - start_x).max(1.0),
                    rect.h - 6.0,
                );
                self.painter.fill_rect(
                    selection_rect,
                    [
                        self.theme.accent[0],
                        self.theme.accent[1],
                        self.theme.accent[2],
                        110,
                    ],
                );
            }
            self.painter.text(text_x, ty, &display, size, text_color);
            let caret_target = (text_x
                + text_prefix_width(&self.painter, &display, size, self.edit_cursor))
            .min(rect.right() - 4.0)
            .max(rect.x + 4.0);
            // The caret glides between positions instead of teleporting.
            let caret_x = {
                let (value, moving) =
                    motion::approach(key ^ 0x6a09_e667, caret_target, caret_target, 38.0);
                if moving {
                    self.wants_redraw = true;
                }
                value
            };
            let caret_alpha = if motion::reduced() {
                1.0
            } else {
                // Soft blink: a smooth fade rather than a hard on/off toggle.
                let time = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|elapsed| elapsed.as_secs_f32() % 1.06)
                    .unwrap_or(0.0);
                self.wants_redraw = true;
                0.55 + 0.45 * (time / 1.06 * std::f32::consts::TAU).cos()
            };
            self.painter.fill_rect(
                Rect::new(caret_x, rect.y + 4.0, 1.0, rect.h - 8.0),
                with_alpha_scaled(text_color, caret_alpha),
            );
            self.painter.set_clip_raw(previous_clip);
        } else {
            self.painter
                .text_clipped(text_x, ty, &display, size, text_color, rect.w - 12.0 - inset);
        }

        TextFieldResponse {
            text: if focused {
                self.edit_buffer.clone()
            } else {
                value.to_string()
            },
            changed,
        }
    }
}

/// Letters sit low in the height of a line. This centers them in a control.
const TEXT_LIFT: f32 = 1.5;

thread_local! {
    /// How far the text of the focused field has scrolled sideways.
    static TEXT_SCROLL: std::cell::Cell<(u64, f32)> = const { std::cell::Cell::new((0, 0.0)) };
}

fn text_scroll(key: u64) -> f32 {
    let (scrolled, amount) = TEXT_SCROLL.get();
    if scrolled == key { amount } else { 0.0 }
}

fn set_text_scroll(key: u64, amount: f32) {
    TEXT_SCROLL.set((key, amount));
}

fn char_len(text: &str) -> usize {
    text.chars().count()
}

fn byte_index_for_char(text: &str, char_index: usize) -> usize {
    if char_index == 0 {
        return 0;
    }
    text.char_indices()
        .nth(char_index)
        .map(|(index, _)| index)
        .unwrap_or(text.len())
}

fn clamp_edit_state(text: &str, cursor: &mut usize, selection_anchor: &mut Option<usize>) {
    let len = char_len(text);
    *cursor = (*cursor).min(len);
    if let Some(anchor) = selection_anchor.as_mut() {
        *anchor = (*anchor).min(len);
    }
    clamp_empty_selection(selection_anchor, *cursor);
}

fn clamp_empty_selection(selection_anchor: &mut Option<usize>, cursor: usize) {
    if selection_anchor.is_some_and(|anchor| anchor == cursor) {
        *selection_anchor = None;
    }
}

fn selection_range(cursor: usize, selection_anchor: Option<usize>) -> Option<(usize, usize)> {
    let anchor = selection_anchor?;
    if anchor == cursor {
        return None;
    }
    Some((anchor.min(cursor), anchor.max(cursor)))
}

fn slice_char_range(text: &str, start: usize, end: usize) -> String {
    let start = byte_index_for_char(text, start);
    let end = byte_index_for_char(text, end);
    text[start..end].to_string()
}

fn replace_char_range(text: &mut String, start: usize, end: usize, replacement: &str) {
    let start = byte_index_for_char(text, start);
    let end = byte_index_for_char(text, end);
    text.replace_range(start..end, replacement);
}

fn insert_text_at_cursor(
    text: &mut String,
    cursor: &mut usize,
    selection_anchor: &mut Option<usize>,
    inserted: &str,
) {
    let (start, end) = selection_range(*cursor, *selection_anchor).unwrap_or((*cursor, *cursor));
    replace_char_range(text, start, end, inserted);
    *cursor = start + char_len(inserted);
    *selection_anchor = None;
}

fn delete_selection_or_range(
    text: &mut String,
    cursor: &mut usize,
    selection_anchor: &mut Option<usize>,
    backspace: bool,
) -> bool {
    if let Some((start, end)) = selection_range(*cursor, *selection_anchor) {
        replace_char_range(text, start, end, "");
        *cursor = start;
        *selection_anchor = None;
        return true;
    }
    if backspace {
        if *cursor == 0 {
            return false;
        }
        replace_char_range(text, *cursor - 1, *cursor, "");
        *cursor -= 1;
        return true;
    }
    if *cursor >= char_len(text) {
        return false;
    }
    replace_char_range(text, *cursor, *cursor + 1, "");
    true
}

fn text_prefix_width(painter: &Painter<'_>, text: &str, size: f32, char_count: usize) -> f32 {
    let end = byte_index_for_char(text, char_count);
    painter.text_width(&text[..end], size)
}

fn cursor_index_at_x(painter: &Painter<'_>, text: &str, size: f32, start_x: f32, x: f32) -> usize {
    if x <= start_x {
        return 0;
    }
    let mut pen = start_x;
    for (index, ch) in text.chars().enumerate() {
        let width = painter.font.metrics(ch, size).advance_width;
        if x < pen + width * 0.5 {
            return index;
        }
        pen += width;
        if x < pen {
            return index + 1;
        }
    }
    char_len(text)
}

fn normalize_pasted_text(text: &str) -> String {
    text.chars()
        .map(|ch| if matches!(ch, '\r' | '\n') { ' ' } else { ch })
        .collect::<String>()
}

pub(super) fn read_clipboard() -> Option<String> {
    if let Some(text) = read_native_clipboard() {
        return Some(text);
    }
    read_clipboard_with_helper()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
fn read_native_clipboard() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

#[cfg(not(all(not(target_arch = "wasm32"), not(target_os = "android"))))]
fn read_native_clipboard() -> Option<String> {
    None
}

fn read_clipboard_with_helper() -> Option<String> {
    read_clipboard_with_platform_helper()
}

#[cfg(target_os = "macos")]
fn read_clipboard_with_platform_helper() -> Option<String> {
    try_read_clipboard_command("pbpaste", &[])
}

#[cfg(windows)]
fn read_clipboard_with_platform_helper() -> Option<String> {
    const READ: &str =
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; Get-Clipboard -Raw";
    try_read_clipboard_command("powershell", &["-NoProfile", "-Command", READ])
        .or_else(|| try_read_clipboard_command("powershell.exe", &["-NoProfile", "-Command", READ]))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn read_clipboard_with_platform_helper() -> Option<String> {
    try_read_clipboard_command("wl-paste", &["--no-newline"])
        .or_else(|| try_read_clipboard_command("xclip", &["-selection", "clipboard", "-o"]))
        .or_else(|| try_read_clipboard_command("xsel", &["--clipboard", "--output"]))
}

fn try_read_clipboard_command(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if output.status.success() {
        String::from_utf8(output.stdout).ok()
    } else {
        None
    }
}

pub(super) fn write_clipboard(text: &str) -> bool {
    if write_native_clipboard(text) {
        return true;
    }
    write_clipboard_with_helper(text)
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
fn write_native_clipboard(text: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text.to_string()))
        .is_ok()
}

#[cfg(not(all(not(target_arch = "wasm32"), not(target_os = "android"))))]
fn write_native_clipboard(_text: &str) -> bool {
    false
}

pub(super) fn write_clipboard_with_helper(text: &str) -> bool {
    write_clipboard_with_platform_helper(text)
}

#[cfg(target_os = "macos")]
fn write_clipboard_with_platform_helper(text: &str) -> bool {
    try_write_clipboard_command("pbcopy", &[], text)
}

#[cfg(windows)]
fn write_clipboard_with_platform_helper(text: &str) -> bool {
    const WRITE: &str = "Set-Clipboard -Value ([Console]::In.ReadToEnd())";
    try_write_clipboard_command("powershell", &["-NoProfile", "-Command", WRITE], text)
        || try_write_clipboard_command("powershell.exe", &["-NoProfile", "-Command", WRITE], text)
        || try_write_clipboard_command("clip", &[], text)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn write_clipboard_with_platform_helper(text: &str) -> bool {
    try_write_clipboard_command("wl-copy", &[], text)
        || try_write_clipboard_command("xclip", &["-selection", "clipboard"], text)
        || try_write_clipboard_command("xsel", &["--clipboard", "--input"], text)
}

fn try_write_clipboard_command(program: &str, args: &[&str], text: &str) -> bool {
    let mut child = match Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return false,
    };
    let mut wrote = true;
    if let Some(stdin) = child.stdin.as_mut() {
        wrote = stdin.write_all(text.as_bytes()).is_ok();
    }
    wrote && child.wait().is_ok_and(|status| status.success())
}

/// Lighten a color toward white by `t` in `[0, 1]`, preserving alpha.
fn lighten(color: Rgba, t: f32) -> Rgba {
    let mix = |c: u8| {
        (c as f32 + (255.0 - c as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [mix(color[0]), mix(color[1]), mix(color[2]), color[3]]
}

fn linear_channel(channel: u8) -> f32 {
    let value = channel as f32 / 255.0;
    if value <= 0.03928 {
        value / 12.92
    } else {
        ((value + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn relative_luminance(color: Rgba) -> f32 {
    0.2126 * linear_channel(color[0])
        + 0.7152 * linear_channel(color[1])
        + 0.0722 * linear_channel(color[2])
}

pub(super) fn contrast_ratio(a: Rgba, b: Rgba) -> f32 {
    let a = relative_luminance(a);
    let b = relative_luminance(b);
    let (lighter, darker) = if a >= b { (a, b) } else { (b, a) };
    (lighter + 0.05) / (darker + 0.05)
}

pub(super) fn readable_text_color(background: Rgba, preferred: Rgba) -> Rgba {
    if contrast_ratio(background, preferred) >= 4.5 {
        return preferred;
    }
    let dark = [22, 24, 28, preferred[3]];
    let light = [255, 255, 255, preferred[3]];
    if contrast_ratio(background, dark) >= contrast_ratio(background, light) {
        dark
    } else {
        light
    }
}

/// Load the editor's text and icon fonts once. Returns shareable handles so the
/// painter can be rebuilt cheaply each frame.
pub fn load_fonts() -> Result<Fonts, String> {
    load_fonts_from_path(None)
}

pub fn load_fonts_from_path(text_font_path: Option<&Path>) -> Result<Fonts, String> {
    let text = match text_font_path.filter(|path| !path.as_os_str().is_empty()) {
        Some(path) => {
            let bytes = std::fs::read(path)
                .map_err(|e| format!("failed to read editor font {}: {e}", path.display()))?;
            Font::from_bytes(bytes, fontdue::FontSettings::default())
                .map(Arc::new)
                .map_err(|e| format!("failed to load editor font {}: {e}", path.display()))?
        }
        None => Font::from_bytes(EDITOR_FONT_BYTES, fontdue::FontSettings::default())
            .map(Arc::new)
            .map_err(|e| format!("failed to load editor font: {e}"))?,
    };
    let icons = Font::from_bytes(ICON_FONT_BYTES, fontdue::FontSettings::default())
        .map(Arc::new)
        .map_err(|e| format!("failed to load icon font: {e}"))?;
    Ok(Fonts {
        text,
        icons,
        glyph_cache: Arc::new(Mutex::new(GlyphRasterCache::new(
            GLYPH_CACHE_ENTRY_LIMIT,
            GLYPH_CACHE_BYTE_LIMIT,
        ))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rect_contains_is_half_open() {
        let r = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert!(r.contains(0.0, 0.0));
        assert!(r.contains(9.9, 9.9));
        assert!(!r.contains(10.0, 5.0));
        assert!(!r.contains(-0.1, 5.0));
    }

    #[test]
    fn blend_handles_opaque_and_transparent() {
        assert_eq!(blend(0x000000, [255, 255, 255, 255]), 0xffffff);
        assert_eq!(blend(0x123456, [255, 255, 255, 0]), 0x123456);
    }

    #[test]
    fn pack_orders_channels_for_softbuffer() {
        assert_eq!(pack([0x12, 0x34, 0x56, 0xff]), 0x123456);
    }

    #[test]
    fn rounded_rect_spans_match_scalar_coverage() {
        let fonts = load_fonts().expect("fonts");
        let (width, height) = (96, 64);
        for i in 0..96 {
            let rect = Rect::new(
                (i % 9) as f32 - 4.25,
                (i % 7) as f32 - 2.75,
                0.25 + (i * 17 % 100) as f32,
                0.75 + (i * 11 % 70) as f32,
            );
            let radius = [0.6, 2.0, 6.5, 15.0, 100.0][i % 5];
            let color = [73, 159, 231, [0, 1, 127, 254, 255][i % 5]];
            for stroke in [false, true] {
                let mut expected = vec![0x345678; width * height];
                let mut actual = expected.clone();
                let clip = Rect::new(3.25, 2.75, 88.0, 57.0);
                let mut reference = Painter::new(&mut expected, width, height, fonts.clone());
                reference.push_clip(clip);
                let pad = if stroke { 1.0 } else { 0.0 };
                let bounds = Rect::new(
                    rect.x - pad,
                    rect.y - pad,
                    rect.w + pad * 2.0,
                    rect.h + pad * 2.0,
                );
                reference.rasterize_shape(bounds, |x, y| {
                    let sdf = round_rect_sdf(rect, radius, x, y);
                    let coverage = if stroke { 1.0 - sdf.abs() } else { 0.5 - sdf }.clamp(0.0, 1.0);
                    (coverage > 0.0).then_some([
                        color[0],
                        color[1],
                        color[2],
                        (color[3] as f32 * coverage) as u8,
                    ])
                });
                let mut painter = Painter::new(&mut actual, width, height, fonts.clone());
                painter.push_clip(clip);
                if stroke {
                    painter.stroke_round_rect(rect, radius, color);
                } else {
                    painter.fill_round_rect(rect, radius, color);
                }
                assert_eq!(actual, expected, "case {i}, stroke={stroke}");
            }
        }
    }

    #[test]
    fn viewport_frame_blit_matches_image_sampling_with_clipping_and_alpha() {
        let fonts = load_fonts().expect("fonts");
        let image = image::RgbaImage::from_fn(17, 13, |x, y| {
            image::Rgba([
                (x * 13) as u8,
                (y * 19) as u8,
                73,
                [0, 1, 127, 254, 255][(x + y) as usize % 5],
            ])
        });
        // Exercise both owned image assets and borrowed renderer framebuffers.
        let borrowed =
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(17, 13, image.as_raw().as_slice())
                .unwrap();
        for (x, y) in [(-4.0, -3.0), (0.0, 0.0), (7.0, 9.0), (30.0, 25.0)] {
            let dest = Rect::new(x, y, 17.0, 13.0);
            let mut expected = vec![0x345678; 32 * 32];
            let mut actual = expected.clone();
            let clip = Rect::new(2.0, 3.0, 27.0, 25.0);
            let mut reference = Painter::new(&mut expected, 32, 32, fonts.clone());
            reference.push_clip(clip);
            reference.rasterize_shape(dest, |px, py| {
                let sx = ((px - x) / dest.w * 17.0).clamp(0.0, 16.0) as u32;
                let sy = ((py - y) / dest.h * 13.0).clamp(0.0, 12.0) as u32;
                Some(image.get_pixel(sx, sy).0)
            });
            let mut painter = Painter::new(&mut actual, 32, 32, fonts.clone());
            painter.push_clip(clip);
            painter.draw_image(&borrowed, dest, None, [255; 4]);
            assert_eq!(actual, expected, "destination {dest:?}");
        }
    }

    #[test]
    fn glyph_rasters_are_shared_and_font_faces_stay_separate() {
        let fonts = load_fonts().expect("load fonts");
        let first = fonts.rasterize_cached(FontFace::Text, 'A', 14.0);
        let second = fonts.rasterize_cached(FontFace::Text, 'A', 14.0);
        let icon = fonts.rasterize_cached(FontFace::Icons, 'A', 14.0);

        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &icon));
        assert_eq!(
            fonts.glyph_cache.lock().expect("glyph cache").entries.len(),
            2
        );
    }

    #[test]
    fn glyph_raster_cache_evicts_lru_entries_to_stay_bounded() {
        let mut cache = GlyphRasterCache::new(2, 5);
        let key = |character| GlyphCacheKey {
            face: FontFace::Text,
            character,
            size_bits: 14.0f32.to_bits(),
        };
        let glyph = || {
            Arc::new(CachedGlyph {
                metrics: Metrics::default(),
                bitmap: vec![255, 128].into_boxed_slice(),
            })
        };

        cache.insert(key('a'), glyph());
        cache.insert(key('b'), glyph());
        assert!(cache.get(key('a')).is_some(), "refresh a's LRU age");
        cache.insert(key('c'), glyph());

        assert!(cache.entries.contains_key(&key('a')));
        assert!(!cache.entries.contains_key(&key('b')));
        assert!(cache.entries.contains_key(&key('c')));
        assert!(cache.entries.len() <= 2);
        assert!(cache.bitmap_bytes <= 5);
    }

    #[test]
    fn theme_round_trips_through_json() {
        let theme = Theme::default();
        let json = serde_json::to_string(&theme).expect("serialize theme");
        let restored: Theme = serde_json::from_str(&json).expect("deserialize theme");
        assert_eq!(restored.accent, theme.accent);
        assert_eq!(restored.corner_radius, theme.corner_radius);
    }

    #[test]
    fn theme_fills_missing_fields_with_defaults() {
        // A partial theme file should still parse thanks to `#[serde(default)]`.
        let restored: Theme =
            serde_json::from_str("{\"accent\":[1,2,3,255]}").expect("parse partial theme");
        assert_eq!(restored.accent, [1, 2, 3, 255]);
        assert_eq!(restored.text, Theme::default().text);
    }

    #[test]
    fn fill_circle_covers_centre_not_corners() {
        let mut buf = vec![0u32; 11 * 11];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 11, 11, fonts);
        painter.fill_circle(5.5, 5.5, 4.0, [255, 255, 255, 255]);
        assert_ne!(buf[5 * 11 + 5], 0, "centre should be filled");
        assert_eq!(buf[0], 0, "top-left corner is outside the circle");
        assert_eq!(buf[10 * 11 + 10], 0, "bottom-right corner is outside");
    }

    #[test]
    fn fill_triangle_uses_point_in_triangle_test() {
        let mut buf = vec![0u32; 12 * 12];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 12, 12, fonts);
        // Right triangle with the right angle at the bottom-left.
        painter.fill_triangle((0.0, 0.0), (0.0, 10.0), (10.0, 10.0), [255, 255, 255, 255]);
        assert_ne!(buf[8 * 12 + 2], 0, "(2,8) is inside the triangle");
        assert_eq!(buf[2 * 12 + 8], 0, "(8,2) is outside the triangle");
    }

    #[test]
    fn depth_tested_triangles_keep_the_nearest_fragment_regardless_of_draw_order() {
        let fonts = load_fonts().expect("load fonts");
        for near_first in [false, true] {
            let mut buffer = vec![0u32; 12 * 12];
            let mut depth = vec![f32::INFINITY; buffer.len()];
            let mut painter = Painter::new(&mut buffer, 12, 12, fonts.clone());
            let points = [(1.0, 1.0), (1.0, 11.0), (11.0, 11.0)];
            let mut draw = |depth_value, color| {
                painter.fill_triangle_depth_tested(
                    points,
                    [depth_value; 3],
                    color,
                    &mut depth,
                );
            };
            if near_first {
                draw(0.2, [255, 0, 0, 255]);
                draw(0.8, [0, 0, 255, 255]);
            } else {
                draw(0.8, [0, 0, 255, 255]);
                draw(0.2, [255, 0, 0, 255]);
            }
            drop(draw);
            drop(painter);
            assert_eq!(buffer[8 * 12 + 3], 0xff0000);
            assert!((depth[8 * 12 + 3] - 0.2).abs() < 1e-6);
        }
    }

    #[test]
    fn diagonal_line_only_rasterizes_its_narrow_coverage_strip() {
        let mut buf = vec![0u32; 128 * 96];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 128, 96, fonts);
        painter.stroke_line(2.0, 2.0, 125.0, 92.0, [255, 255, 255, 255]);

        assert_ne!(buf[47 * 128 + 64], 0, "the diagonal midpoint is covered");
        assert_eq!(buf[90 * 128 + 4], 0, "pixels far from the line stay clear");
        assert!(
            buf.iter().filter(|pixel| **pixel != 0).count() < 512,
            "a one-pixel line should touch O(length) pixels"
        );
    }

    #[test]
    fn opaque_fill_rect_replaces_only_the_clipped_rows() {
        let mut buf = vec![0x010203u32; 6 * 4];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 6, 4, fonts);
        let previous = painter.push_clip(Rect::new(2.0, 1.0, 3.0, 2.0));
        painter.fill_rect(Rect::new(0.0, 0.0, 6.0, 4.0), [0x12, 0x34, 0x56, 255]);
        painter.set_clip_raw(previous);

        assert_eq!(buf[1 * 6 + 2], 0x123456);
        assert_eq!(buf[2 * 6 + 4], 0x123456);
        assert_eq!(buf[0], 0x010203);
        assert_eq!(buf[3 * 6 + 5], 0x010203);
    }

    #[test]
    fn opaque_fill_rect_ignores_empty_and_reversed_rectangles() {
        let original = vec![0x010203u32; 6 * 4];
        let mut buf = original.clone();
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 6, 4, fonts);

        painter.fill_rect(Rect::new(4.0, 1.0, -3.0, 2.0), [255, 255, 255, 255]);
        painter.fill_rect(Rect::new(1.0, 3.0, 2.0, -2.0), [255, 255, 255, 255]);
        painter.fill_rect(Rect::new(2.0, 2.0, 0.0, 1.0), [255, 255, 255, 255]);

        assert_eq!(buf, original);
    }


    #[test]
    fn rotation_moves_painted_pixels() {
        let mut buf = vec![0u32; 5 * 5];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 5, 5, fonts);
        // A 90° rotation about (2,2) turns the top row into a column at x=3.
        painter.push_rotation(2.0, 2.0, std::f32::consts::FRAC_PI_2);
        painter.fill_rect(Rect::new(0.0, 0.0, 5.0, 1.0), [255, 255, 255, 255]);
        assert_ne!(buf[2 * 5 + 3], 0, "rotated strip lands on the x=3 column");
        assert_eq!(buf[0], 0, "the unrotated top-left is no longer painted");
    }

    #[test]
    fn clip_blocks_drawing_outside_region() {
        let mut buf = vec![0u32; 16];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buf, 4, 4, fonts);
        painter.push_clip(Rect::new(0.0, 0.0, 2.0, 2.0));
        painter.fill_rect(Rect::new(0.0, 0.0, 4.0, 4.0), [255, 255, 255, 255]);
        // Inside clip is painted; outside stays zero.
        assert_eq!(buf[0], 0xffffff);
        assert_eq!(buf[3], 0); // top-right, outside clip
        assert_eq!(buf[12], 0); // bottom-left, outside clip
    }

    #[test]
    fn clipped_text_with_no_room_draws_nothing() {
        let mut buffer = vec![0u32; 80 * 24];
        let fonts = load_fonts().expect("load fonts");
        let mut painter = Painter::new(&mut buffer, 80, 24, fonts);
        painter.text_clipped(
            10.0,
            4.0,
            "This must not leak",
            14.0,
            [255, 255, 255, 255],
            0.0,
        );
        assert!(buffer.iter().all(|pixel| *pixel == 0));
    }

    #[test]
    fn wrapping_hard_breaks_long_tokens_to_the_available_width() {
        let mut buffer = vec![0u32; 100 * 24];
        let fonts = load_fonts().expect("load fonts");
        let painter = Painter::new(&mut buffer, 100, 24, fonts);
        let max_width = 42.0;
        let lines = wrap_text_lines(
            &painter,
            "short words and/a/very/long/unbroken/path",
            13.0,
            max_width,
        );
        assert!(lines.len() > 2);
        assert!(
            lines
                .iter()
                .all(|line| painter.text_width(line, 13.0) <= max_width + 0.01),
            "wrapped lines exceeded {max_width}px: {lines:?}"
        );
    }

    #[test]
    fn icon_button_clips_an_overlong_label_to_its_bounds() {
        let width = 150usize;
        let height = 40usize;
        let mut buffer = vec![0u32; width * height];
        let fonts = load_fonts().expect("load fonts");
        let painter = Painter::new(&mut buffer, width, height, fonts);
        let mut ui = Ui::new(
            painter,
            FrameInput::default(),
            Theme::default(),
            None,
            String::new(),
            0,
            None,
            None,
        );
        let rect = Rect::new(10.0, 8.0, 62.0, 24.0);
        ui.icon_button(
            rect,
            icon::ADD,
            "An extremely long button label that used to overflow",
        );
        drop(ui);

        for y in 0..height {
            assert!(
                buffer[y * width + 72..(y + 1) * width]
                    .iter()
                    .all(|pixel| *pixel == 0),
                "button painted beyond its right edge on row {y}"
            );
        }
    }

    #[test]
    fn slider_keeps_pointer_capture_and_clamps_outside_its_bounds() {
        let fonts = load_fonts().expect("load fonts");
        let rect = Rect::new(20.0, 20.0, 100.0, 20.0);
        let mut capture = None;

        let mut buffer = vec![0u32; 200 * 60];
        let painter = Painter::new(&mut buffer, 200, 60, fonts.clone());
        let mut ui = Ui::new(
            painter,
            FrameInput {
                mouse_x: 70.0,
                mouse_y: 30.0,
                mouse_pressed: true,
                mouse_down: true,
                ..Default::default()
            },
            Theme::default(),
            None,
            String::new(),
            0,
            None,
            capture,
        );
        assert_eq!(ui.slider(rect, 0.0, 0.0, 1.0), Some(0.5));
        let (_, _, _, _, next_capture) = ui.into_focus_state();
        capture = next_capture;

        let mut buffer = vec![0u32; 200 * 60];
        let painter = Painter::new(&mut buffer, 200, 60, fonts.clone());
        let mut ui = Ui::new(
            painter,
            FrameInput {
                mouse_x: 180.0,
                mouse_y: 50.0,
                mouse_down: true,
                ..Default::default()
            },
            Theme::default(),
            None,
            String::new(),
            0,
            None,
            capture,
        );
        assert_eq!(ui.slider(rect, 0.5, 0.0, 1.0), Some(1.0));
        let (_, _, _, _, capture) = ui.into_focus_state();
        assert!(capture.is_some());

        let mut buffer = vec![0u32; 200 * 60];
        let painter = Painter::new(&mut buffer, 200, 60, fonts);
        let mut ui = Ui::new(
            painter,
            FrameInput {
                mouse_x: 180.0,
                mouse_y: 50.0,
                ..Default::default()
            },
            Theme::default(),
            None,
            String::new(),
            0,
            None,
            capture,
        );
        assert_eq!(ui.slider(rect, 1.0, 0.0, 1.0), None);
        let (_, _, _, _, capture) = ui.into_focus_state();
        assert!(capture.is_none());
    }

    #[test]
    fn fast_lines_match_the_distance_to_the_segment() {
        let fonts = load_fonts().expect("editor fonts");
        let (w, h) = (64usize, 48usize);
        for (x0, y0, x1, y1) in [
            (3.2, 5.7, 58.4, 40.1),
            (58.4, 40.1, 3.2, 5.7),
            (10.0, 44.0, 14.5, 2.25),
            (5.0, 20.5, 60.0, 20.5),
            (20.0, 3.0, 20.0, 45.0),
            (-30.0, -20.0, 90.0, 70.0),
            (30.0, 20.0, 31.2, 20.9),
            (4.0, 4.0, 40.0, 40.0),
        ] {
            let mut pixels = vec![0u32; w * h];
            Painter::new(&mut pixels, w, h, fonts.clone()).stroke_line(x0, y0, x1, y1, [255, 255, 255, 200]);
            let (dx, dy) = (x1 - x0, y1 - y0);
            for (index, pixel) in pixels.iter().enumerate() {
                let (x, y) = ((index % w) as f32 + 0.5, (index / w) as f32 + 0.5);
                let t = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                let distance = (x - x0 - dx * t).hypot(y - y0 - dy * t);
                let expected = 200.0 * (1.0 - distance).clamp(0.0, 1.0);
                let shown = (pixel & 0xff) as f32;
                assert!((shown - expected).abs() <= 1.5, "({x0},{y0})-({x1},{y1}) at {x},{y}: {shown} {expected}");
            }
        }
    }

    #[test]
    fn wheel_steps_glide_without_losing_any() {
        motion::enable_for_test(true);
        let mut wheel = Wheel::default();
        wheel.turn(3.0);
        let (first, fresh) = wheel.take();
        assert_eq!(fresh, 3.0, "games get the steps at once");
        assert!(first > 0.0 && first < 2.0 && wheel.gliding(), "{first}");
        let mut total = first;
        let mut frames = 1;
        while wheel.gliding() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            let (step, fresh) = wheel.take();
            assert_eq!(fresh, 0.0);
            total += step;
            frames += 1;
            assert!(frames < 500);
        }
        assert!((total - 3.0).abs() < 1e-4, "{total}");
        // Turning the other way starts moving that way immediately.
        wheel.turn(5.0);
        wheel.take();
        wheel.turn(-1.0);
        assert!(wheel.take().0 < 0.0);
        motion::enable_for_test(false);
        let mut wheel = Wheel::default();
        wheel.turn(2.0);
        assert_eq!(wheel.take(), (2.0, 2.0), "all at once with reduced motion");
        assert!(!wheel.gliding());
    }

    #[test]
    fn sections_slide_and_clip_input_while_they_do() {
        let fonts = load_fonts().expect("editor fonts");
        let mut pixels = vec![0; 100 * 100];
        let mut section = |open: bool| {
            let mut ui = Ui::new(
                Painter::new(&mut pixels, 100, 100, fonts.clone()),
                FrameInput { mouse_x: 50.0, mouse_y: 55.0, ..FrameInput::default() },
                Theme::default(),
                None,
                String::new(),
                0,
                None,
                None,
            );
            let section = ui.begin_section("test", open, 20.0)?;
            let hovered = ui.hovered(Rect::new(0.0, 50.0, 100.0, 10.0));
            let end = ui.end_section(section, 60.0);
            assert!(ui.input_clip.is_none(), "the clip is restored");
            Some((end, hovered))
        };
        assert_eq!(section(true), Some((60.0, true)), "a section that starts open doesn't slide");
        assert_eq!(section(false), None, "reduced motion shuts it at once");
        motion::enable_for_test(true);
        assert_eq!(section(true), Some((60.0, true)));
        std::thread::sleep(std::time::Duration::from_millis(30));
        let (end, hovered) = section(false).expect("still sliding shut");
        assert!(end > 20.0 && end < 55.0 && !hovered, "{end} {hovered}");
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(40));
            section(false);
        }
        assert_eq!(section(false), None);
        motion::enable_for_test(false);
    }

    #[test]
    fn text_selection_continues_to_nearest_character_outside_field() {
        let fonts = load_fonts().expect("load fonts");
        let rect = Rect::new(20.0, 20.0, 100.0, 24.0);
        let value = "abcdef";
        let mut buffer = vec![0u32; 220 * 64];
        let painter = Painter::new(&mut buffer, 220, 64, fonts.clone());
        let mut ui = Ui::new(
            painter,
            FrameInput {
                mouse_x: 42.0,
                mouse_y: 30.0,
                mouse_pressed: true,
                mouse_down: true,
                ..Default::default()
            },
            Theme::default(),
            None,
            String::new(),
            0,
            None,
            None,
        );
        ui.text_field("field", rect, value);
        let (focus, edit, cursor, anchor, capture) = ui.into_focus_state();

        let mut buffer = vec![0u32; 220 * 64];
        let painter = Painter::new(&mut buffer, 220, 64, fonts);
        let mut ui = Ui::new(
            painter,
            FrameInput {
                mouse_x: 210.0,
                mouse_y: 55.0,
                mouse_down: true,
                ..Default::default()
            },
            Theme::default(),
            focus,
            edit,
            cursor,
            anchor,
            capture,
        );
        ui.text_field("field", rect, value);
        let (_, _, cursor, anchor, capture) = ui.into_focus_state();
        assert_eq!(cursor, value.chars().count());
        assert!(anchor.is_some());
        assert!(capture.is_some());
    }
}
