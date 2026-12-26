//! Two-finger scrolling and pinching.
//!
//! Systems tell trackpads and mouse wheels apart in different ways. macOS and
//! Wayland report a trackpad's movement in pixels. X11 and Windows report lines
//! for both, but a trackpad's are fractions of one. A pinch arrives as an event
//! on macOS and as a turn of the wheel with Ctrl on Windows. Winit reports none
//! on Linux, where Ctrl and a two-finger scroll zooms instead.

use std::time::{Duration, Instant};

use winit::event::MouseScrollDelta;
use winit::event_loop::EventLoop;

use super::ui::FrameInput;

/// Points a trackpad moves for as much scrolling as one step of a wheel.
pub(super) const POINTS_PER_STEP: f32 = 32.0;
/// How much a wheel step zooms, as the logarithm of the scale.
pub(super) const ZOOM_PER_STEP: f32 = 0.12;
/// Scrolling after a longer pause than this is a new gesture.
const GESTURE_GAP: Duration = Duration::from_millis(200);

/// Trackpad movement since the last frame.
#[derive(Default)]
pub(super) struct Trackpad {
    moved: [f32; 2],
    pinch: f32,
    /// Ctrl or Command was down when the gesture began. Letting go of it, or
    /// pressing it for a shortcut, doesn't change what the fingers' momentum
    /// is still doing.
    zooming: bool,
    last: Option<Instant>,
}

impl Trackpad {
    /// Take a scroll event if it came from a trackpad.
    pub fn scroll(&mut self, delta: MouseScrollDelta, scale: f64, ctrl: bool, now: Instant) -> bool {
        let continues = self
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < GESTURE_GAP);
        let moved = match delta {
            MouseScrollDelta::PixelDelta(position) => {
                let position = position.to_logical::<f32>(scale.max(1.0));
                [position.x, position.y]
            }
            MouseScrollDelta::LineDelta(x, y) => {
                let whole = |lines: f32| (lines - lines.round()).abs() < 1.0e-3;
                if !continues && whole(x) && whole(y) {
                    return false;
                }
                [x * POINTS_PER_STEP, y * POINTS_PER_STEP]
            }
        };
        if !continues {
            self.zooming = ctrl;
        }
        self.last = Some(now);
        self.moved[0] += moved[0];
        self.moved[1] += moved[1];
        true
    }

    /// Fingers moved apart by this share of their distance, or together if it
    /// is negative.
    pub fn magnify(&mut self, amount: f64) {
        // Winit warns that this can be NaN.
        if amount.is_finite() {
            self.pinch += (amount as f32).max(-0.9).ln_1p();
        }
    }

    /// A pinch that Windows reports as steps of the wheel.
    fn pinch_steps(&mut self, steps: f32) {
        self.pinch += steps * ZOOM_PER_STEP;
    }

    /// Take a wheel event if Windows made it from a pinch.
    pub fn pinched_wheel(&mut self, delta: MouseScrollDelta) -> bool {
        match delta {
            MouseScrollDelta::LineDelta(_, y) if wheel_is_pinch() => {
                self.pinch_steps(y);
                true
            }
            _ => false,
        }
    }

    /// Hand this frame's movement to `frame`.
    pub fn drain_into(&mut self, frame: &mut FrameInput) {
        frame.trackpad = std::mem::take(&mut self.moved);
        frame.trackpad_zooms = self.zooming;
        frame.pinch = std::mem::take(&mut self.pinch);
        let steps = frame.trackpad.map(|points| points / POINTS_PER_STEP);
        frame.scroll += steps[1];
        frame.wheel[0] += steps[0];
        frame.wheel[1] += steps[1];
    }
}

/// What scrolling and pinching over a view does to it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct ViewGesture {
    /// Points to move what is in view by.
    pub pan: [f32; 2],
    /// Wheel steps to zoom in by.
    pub steps: f32,
    /// Logarithm of the scale a pinch zooms in by.
    pub pinch: f32,
}

impl FrameInput {
    /// The wheel and pinches zoom a view. A two-finger scroll moves it if
    /// `trackpad_moves`, unless Ctrl or Command is held.
    pub(super) fn view_gesture(&self, trackpad_moves: bool) -> ViewGesture {
        let moves = trackpad_moves && !self.trackpad_zooms && self.trackpad != [0.0; 2];
        ViewGesture {
            pan: if moves { self.trackpad } else { [0.0; 2] },
            steps: if moves {
                self.scroll - self.trackpad[1] / POINTS_PER_STEP
            } else {
                self.scroll
            },
            pinch: self.pinch,
        }
    }

    /// Forget the scrolling and pinching, for what is covered by something else.
    pub(super) fn clear_scroll(&mut self) {
        self.scroll = 0.0;
        self.trackpad = [0.0; 2];
        self.pinch = 0.0;
    }
}

/// An event loop that lets [`Trackpad::pinched_wheel`] recognize pinches.
pub(super) fn event_loop() -> EventLoop<()> {
    #[cfg(target_os = "windows")]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        winit::event_loop::EventLoopBuilder::new()
            .with_msg_hook(windows::watch_wheel)
            .build()
    }
    #[cfg(not(target_os = "windows"))]
    EventLoop::new()
}

#[cfg(not(target_os = "windows"))]
fn wheel_is_pinch() -> bool {
    false
}

#[cfg(target_os = "windows")]
use windows::wheel_is_pinch;

/// Windows turns a pinch into wheel messages that say Ctrl is down while the
/// key is up. Winit only looks at the key.
#[cfg(target_os = "windows")]
mod windows {
    use std::cell::Cell;
    use std::ffi::c_void;

    const WM_MOUSEWHEEL: u32 = 0x020A;
    const MK_CONTROL: usize = 0x0008;
    const VK_CONTROL: i32 = 0x11;

    /// The start of Windows' `MSG`.
    #[repr(C)]
    struct Message {
        window: *mut c_void,
        message: u32,
        wparam: usize,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetKeyState(key: i32) -> i16;
    }

    thread_local! {
        static PINCH: Cell<bool> = const { Cell::new(false) };
    }

    /// Sees each message before winit does, and leaves it to winit.
    pub(super) fn watch_wheel(message: *const c_void) -> bool {
        // SAFETY: winit passes the `MSG` it just received.
        let message = unsafe { &*message.cast::<Message>() };
        if message.message == WM_MOUSEWHEEL {
            // SAFETY: GetKeyState has no preconditions.
            let key_down = unsafe { GetKeyState(VK_CONTROL) } < 0;
            PINCH.set(message.wparam & MK_CONTROL != 0 && !key_down);
        }
        false
    }

    pub(super) fn wheel_is_pinch() -> bool {
        PINCH.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winit::dpi::PhysicalPosition;

    fn drained(trackpad: &mut Trackpad) -> FrameInput {
        let mut frame = FrameInput::default();
        trackpad.drain_into(&mut frame);
        frame
    }

    #[test]
    fn whole_lines_are_a_wheel_and_fractions_are_a_trackpad() {
        let mut trackpad = Trackpad::default();
        let start = Instant::now();
        assert!(!trackpad.scroll(MouseScrollDelta::LineDelta(0.0, -2.0), 1.0, false, start));
        assert_eq!(drained(&mut trackpad).trackpad, [0.0; 2]);
        assert!(trackpad.scroll(MouseScrollDelta::LineDelta(0.25, 0.0), 1.0, false, start));
        // A fast swipe can cover exactly one line.
        let soon = start + Duration::from_millis(50);
        assert!(trackpad.scroll(MouseScrollDelta::LineDelta(0.0, 1.0), 1.0, false, soon));
        let frame = drained(&mut trackpad);
        assert_eq!(frame.trackpad, [8.0, 32.0]);
        assert_eq!((frame.scroll, frame.wheel), (1.0, [0.25, 1.0]));
        let later = soon + Duration::from_secs(1);
        assert!(!trackpad.scroll(MouseScrollDelta::LineDelta(0.0, 1.0), 1.0, false, later));
    }

    #[test]
    fn pixels_are_a_trackpad_at_any_display_scale() {
        let mut trackpad = Trackpad::default();
        let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(20.0, -64.0));
        assert!(trackpad.scroll(delta, 2.0, false, Instant::now()));
        let frame = drained(&mut trackpad);
        assert_eq!(frame.trackpad, [10.0, -32.0]);
        assert_eq!(frame.scroll, -1.0);
        assert_eq!(drained(&mut trackpad).trackpad, [0.0; 2]);
    }

    #[test]
    fn a_gesture_keeps_the_modifier_it_began_with() {
        let mut trackpad = Trackpad::default();
        let start = Instant::now();
        let delta = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 32.0));
        let mut at = |millis, ctrl| {
            trackpad.scroll(delta, 1.0, ctrl, start + Duration::from_millis(millis));
            drained(&mut trackpad).view_gesture(true)
        };
        let moves = ViewGesture { pan: [0.0, 32.0], ..Default::default() };
        let zooms = ViewGesture { steps: 1.0, ..Default::default() };
        assert_eq!(at(0, false), moves);
        assert_eq!(at(100, true), moves);
        assert_eq!(at(1000, true), zooms);
        assert_eq!(at(1100, false), zooms);
    }

    #[test]
    fn the_wheel_zooms_and_the_trackpad_does_when_asked() {
        let wheel = FrameInput { scroll: 1.0, ..Default::default() };
        assert_eq!(wheel.view_gesture(true).steps, 1.0);
        let fingers = FrameInput { scroll: 1.0, trackpad: [5.0, 32.0], ..Default::default() };
        assert_eq!(fingers.view_gesture(false), ViewGesture { steps: 1.0, ..Default::default() });
    }

    #[test]
    fn pinching_out_and_back_cancels() {
        let mut trackpad = Trackpad::default();
        trackpad.magnify(1.0);
        trackpad.magnify(-0.5);
        trackpad.magnify(f64::NAN);
        assert!(drained(&mut trackpad).pinch.abs() < 1e-6);
        trackpad.magnify(0.25);
        assert!((drained(&mut trackpad).pinch.exp() - 1.25).abs() < 1e-6);
    }
}
