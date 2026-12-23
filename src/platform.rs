use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The error for using a part that the exporter left out of a game, see
/// `export_features.rs`.
#[allow(dead_code)]
pub(crate) fn left_out(what: &str, feature: &str) -> String {
    format!(
        "this game was exported without {what}; add include = [\"{feature}\"] under [build] in neolove.toml and export it again"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub(crate) const WHITE: Self = Self::rgba(255, 255, 255, 255);

    pub(crate) const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Antialiasing {
    Off,
    Standard,
    #[default]
    High,
    /// 8x MSAA on the GPU (falls back to the best supported count) and 8x
    /// coverage sampling in the software rasterizer.
    Ultra,
}

impl Antialiasing {
    pub(crate) fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" | "pixel" => Self::Off,
            "standard" | "fast" | "normal" | "on" => Self::Standard,
            "ultra" | "max" | "best" | "8x" => Self::Ultra,
            _ => Self::High,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Standard => "standard",
            Self::High => "high",
            Self::Ultra => "ultra",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MouseState {
    pub x: f32,
    pub y: f32,
    pub delta_x: f32,
    pub delta_y: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WindowState {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct InputState {
    // These sets stay tiny, and an ordered tree avoids the hash-table clear/drop path
    // that has been trapping in the web build's end-of-frame input reset.
    pub keys_down: BTreeSet<String>,
    pub keys_pressed: BTreeSet<String>,
    pub keys_released: BTreeSet<String>,
    pub mouse_down: BTreeSet<String>,
    pub mouse_pressed: BTreeSet<String>,
    pub mouse_released: BTreeSet<String>,
    pub wheel_x: f32,
    pub wheel_y: f32,
    pub last_key_pressed: Option<String>,
    pub char_pressed: Option<String>,
    pub mouse_locked: bool,
    /// Player preference applied by MouseLook3D on top of each component's
    /// own `invert_x`/`invert_y` (e.g. from a game's options menu).
    pub invert_mouse_x: bool,
    pub invert_mouse_y: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameState {
    pub clear_color: Color,
    pub antialiasing: Antialiasing,
    pub nearest_neighbor_scaling: bool,
}

impl Default for FrameState {
    fn default() -> Self {
        Self {
            clear_color: Color::WHITE,
            antialiasing: Antialiasing::High,
            nearest_neighbor_scaling: true,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct PlatformState {
    pub(crate) allow_window_movement: bool,
    pub(crate) requested_window_position: Option<(f64, f64)>,
    pub(crate) window_position: Option<(f64, f64)>,
    pub(crate) requested_decorations: Option<bool>,
    /// Borderless fullscreen asked for by `window.setFullscreen`, applied by the desktop loop.
    pub(crate) requested_fullscreen: Option<bool>,
    /// Whether the window is fullscreen right now, as the desktop loop last saw it.
    pub(crate) window_fullscreen: bool,
    pub(crate) transparent_window: bool,
    mouse: MouseState,
    window: WindowState,
    /// Shared, so that everything reading the input of a frame sees one copy.
    input: Arc<InputState>,
    frame: FrameState,
    /// Raw device motion arrived this frame while locked; it then replaces
    /// cursor-position deltas, which stop (or warp) under a locked pointer.
    raw_mouse_frame: bool,
}

impl PlatformState {
    pub(crate) fn mouse(&self) -> MouseState {
        self.mouse
    }

    /// Deltas accumulate across every position update in a frame, so fast
    /// motion split over several cursor events is not lost.
    pub(crate) fn set_mouse_position(&mut self, x: f32, y: f32) {
        if !self.raw_mouse_frame {
            self.mouse.delta_x += x - self.mouse.x;
            self.mouse.delta_y += y - self.mouse.y;
        }
        self.mouse.x = x;
        self.mouse.y = y;
    }

    /// Unaccelerated device motion. Only used while the cursor is locked,
    /// where the OS stops reporting cursor movement.
    pub(crate) fn add_raw_mouse_motion(&mut self, dx: f32, dy: f32) {
        if !self.input.mouse_locked || !dx.is_finite() || !dy.is_finite() {
            return;
        }
        if !self.raw_mouse_frame {
            self.raw_mouse_frame = true;
            self.mouse.delta_x = 0.0;
            self.mouse.delta_y = 0.0;
        }
        self.mouse.delta_x += dx;
        self.mouse.delta_y += dy;
    }

    pub(crate) fn reset_mouse_delta(&mut self) {
        self.mouse.delta_x = 0.0;
        self.mouse.delta_y = 0.0;
        self.raw_mouse_frame = false;
    }

    pub(crate) fn window(&self) -> WindowState {
        self.window
    }

    pub(crate) fn set_window(&mut self, window: WindowState) {
        self.window = window;
    }

    pub(crate) fn input(&self) -> &InputState {
        &self.input
    }

    pub(crate) fn input_mut(&mut self) -> &mut InputState {
        Arc::make_mut(&mut self.input)
    }

    pub(crate) fn shared_input(&self) -> Arc<InputState> {
        self.input.clone()
    }

    pub(crate) fn clear_color(&self) -> Color {
        self.frame.clear_color
    }

    pub(crate) fn set_clear_color(&mut self, color: Color) {
        self.frame.clear_color = color;
    }

    pub(crate) fn antialiasing(&self) -> Antialiasing {
        self.frame.antialiasing
    }

    pub(crate) fn set_antialiasing(&mut self, antialiasing: Antialiasing) {
        self.frame.antialiasing = antialiasing;
    }

    pub(crate) fn nearest_neighbor_scaling(&self) -> bool {
        self.frame.nearest_neighbor_scaling
    }

    pub(crate) fn set_nearest_neighbor_scaling(&mut self, enabled: bool) {
        self.frame.nearest_neighbor_scaling = enabled;
    }

    pub(crate) fn begin_frame(&mut self) {
        let input = Arc::make_mut(&mut self.input);
        input.keys_pressed.clear();
        input.keys_released.clear();
        input.mouse_pressed.clear();
        input.mouse_released.clear();
        input.wheel_x = 0.0;
        input.wheel_y = 0.0;
        input.last_key_pressed = None;
        input.char_pressed = None;
        self.reset_mouse_delta();
    }
}

pub(crate) type SharedPlatformState = Arc<Mutex<PlatformState>>;

pub(crate) fn new_shared_platform_state() -> SharedPlatformState {
    Arc::new(Mutex::new(PlatformState::default()))
}

fn report_poisoned_platform_lock() {
    static REPORTED: AtomicBool = AtomicBool::new(false);
    if !REPORTED.swap(true, Ordering::Relaxed) {
        eprintln!("warning: platform state mutex was poisoned; recovering and continuing");
    }
}

pub(crate) fn lock_platform_state(platform: &SharedPlatformState) -> MutexGuard<'_, PlatformState> {
    match platform.lock() {
        Ok(platform) => platform,
        Err(poisoned) => {
            report_poisoned_platform_lock();
            poisoned.into_inner()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poisoned_platform_lock_is_recovered() {
        let platform = new_shared_platform_state();
        let poisoned = platform.clone();
        let _ = std::panic::catch_unwind(move || {
            let _guard = poisoned
                .lock()
                .expect("fresh platform state lock should not be poisoned");
            panic!("poison platform state");
        });

        let mut guard = lock_platform_state(&platform);
        guard.set_clear_color(Color::rgba(12, 34, 56, 78));

        assert_eq!(guard.clear_color(), Color::rgba(12, 34, 56, 78));
    }

    #[test]
    fn mouse_deltas_accumulate_and_prefer_raw_motion_while_locked() {
        let mut state = PlatformState::default();
        state.set_mouse_position(10.0, 10.0);
        state.reset_mouse_delta();
        // Several cursor events in one frame add up.
        state.set_mouse_position(14.0, 11.0);
        state.set_mouse_position(20.0, 13.0);
        assert_eq!((state.mouse().delta_x, state.mouse().delta_y), (10.0, 3.0));

        // Raw motion is ignored while the cursor is free.
        state.add_raw_mouse_motion(100.0, 100.0);
        assert_eq!((state.mouse().delta_x, state.mouse().delta_y), (10.0, 3.0));

        // Locked: raw motion replaces cursor deltas for the frame.
        state.begin_frame();
        state.input_mut().mouse_locked = true;
        state.set_mouse_position(25.0, 13.0);
        state.add_raw_mouse_motion(3.0, -2.0);
        state.add_raw_mouse_motion(1.0, -1.0);
        state.set_mouse_position(40.0, 40.0);
        assert_eq!((state.mouse().delta_x, state.mouse().delta_y), (4.0, -3.0));
        assert_eq!((state.mouse().x, state.mouse().y), (40.0, 40.0));

        // Without raw events (e.g. editor-streamed input) locked deltas still work.
        state.begin_frame();
        state.set_mouse_position(45.0, 42.0);
        assert_eq!((state.mouse().delta_x, state.mouse().delta_y), (5.0, 2.0));
    }
}
