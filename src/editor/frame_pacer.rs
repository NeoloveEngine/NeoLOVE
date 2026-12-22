//! When an editor window draws its next frame: at the display's refresh rate
//! while something is going on, slower while nothing is.

use std::time::{Duration, Instant};
use winit::window::Window;

/// Used when the display doesn't tell its refresh rate.
const FALLBACK_INTERVAL: Duration = Duration::from_nanos(16_666_667);
/// The frame rate falls back to this once nothing has happened for a while,
/// so an editor left open doesn't keep a processor core busy.
const IDLE_INTERVAL: Duration = FALLBACK_INTERVAL;
const IDLE_AFTER: Duration = Duration::from_millis(1_000);
/// A wake-up this early counts as on time: timers have about this precision,
/// and going back to sleep for less would overshoot.
const TIMER_SLACK: Duration = Duration::from_micros(500);
/// The pause after a frame that took longer than its interval.
const LATE_PAUSE: Duration = Duration::from_micros(100);

/// The highest frame rate an editor window draws at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum FrameLimit {
    #[default]
    Display,
    Fps(u32),
    Unlimited,
}

impl FrameLimit {
    /// The choices of the Editor Settings, and how `editor.json` names them.
    pub(super) const CHOICES: &'static [&'static str] =
        &["Display", "60", "120", "144", "240", "Unlimited"];

    pub(super) fn from_setting(setting: &str) -> Self {
        match setting.trim() {
            "unlimited" => FrameLimit::Unlimited,
            other => other
                .parse()
                .ok()
                .filter(|fps| *fps > 0)
                .map_or(FrameLimit::Display, FrameLimit::Fps),
        }
    }

    pub(super) fn interval(self, refresh_millihertz: Option<u32>) -> Duration {
        match self {
            FrameLimit::Display => refresh_millihertz
                .filter(|rate| *rate > 0)
                .map_or(FALLBACK_INTERVAL, |rate| {
                    Duration::from_secs_f64(1000.0 / rate.clamp(30_000, 1_000_000) as f64)
                }),
            FrameLimit::Fps(fps) => Duration::from_secs_f64(1.0 / fps.clamp(10, 1_000) as f64),
            FrameLimit::Unlimited => Duration::ZERO,
        }
    }
}

pub(super) struct FramePacer {
    interval: Duration,
    /// When the next frame should start.
    next: Instant,
    /// The time the frame being drawn now was scheduled for.
    scheduled: Option<Instant>,
    last_started: Instant,
    busy_until: Instant,
}

impl FramePacer {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            interval: FALLBACK_INTERVAL,
            next: now,
            scheduled: None,
            last_started: now,
            busy_until: now + IDLE_AFTER,
        }
    }

    /// Follow the window's display. Asked for every frame: Wayland only tells
    /// which display a window is on after its first frame, and doesn't tell
    /// when it is dragged to another one.
    pub(super) fn follow_display(&mut self, window: &Window, limit: FrameLimit) {
        let refresh = window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz());
        self.interval = limit.interval(refresh);
    }

    /// Something happened that should show at the full frame rate.
    pub(super) fn wake(&mut self, now: Instant) {
        self.busy_until = now + IDLE_AFTER;
        self.next = self.next.min((self.last_started + self.interval).max(now));
    }

    /// True once when it is time to draw.
    pub(super) fn due(&mut self, now: Instant) -> bool {
        if now + TIMER_SLACK < self.next {
            return false;
        }
        self.scheduled = Some(self.next);
        self.next = now + self.current_interval(now);
        true
    }

    /// A frame started at `started` and has now been drawn.
    pub(super) fn drawn(&mut self, started: Instant, now: Instant, animating: bool) {
        if animating {
            self.busy_until = now + IDLE_AFTER;
        }
        let interval = self.current_interval(now);
        // Count from when the frame was meant to start, so the time it takes
        // to wake up doesn't add up. Missed frames are not made up for.
        let from = self
            .scheduled
            .take()
            .filter(|scheduled| started.saturating_duration_since(*scheduled) < interval)
            .unwrap_or(started);
        self.last_started = started;
        self.next = (from + interval).max(now + LATE_PAUSE);
    }

    pub(super) fn next_frame(&self) -> Instant {
        self.next
    }

    /// Something happened a moment ago, or is still going on.
    pub(super) fn busy(&self, now: Instant) -> bool {
        now < self.busy_until
    }

    fn current_interval(&self, now: Instant) -> Duration {
        if self.busy(now) {
            self.interval
        } else {
            self.interval.max(IDLE_INTERVAL)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: Duration = Duration::from_millis(1);

    fn pacer(now: Instant, refresh: u32) -> FramePacer {
        let mut pacer = FramePacer::new(now);
        pacer.interval = FrameLimit::Display.interval(Some(refresh));
        pacer
    }

    #[test]
    fn the_limit_follows_the_display_or_the_setting() {
        let display = FrameLimit::Display;
        assert_eq!(display.interval(None), FALLBACK_INTERVAL);
        assert_eq!(display.interval(Some(0)), FALLBACK_INTERVAL);
        for rate in [59_940, 144_000, 240_000, 254_870, 360_000, 500_000] {
            let interval = display.interval(Some(rate)).as_secs_f64();
            assert!((interval * rate as f64 - 1000.0).abs() < 0.001, "{rate}");
        }
        let fixed = FrameLimit::from_setting("120").interval(Some(60_000)).as_secs_f64();
        assert!((fixed - 1.0 / 120.0).abs() < 1e-6);
        for name in FrameLimit::CHOICES {
            let limit = FrameLimit::from_setting(&name.to_ascii_lowercase());
            assert_eq!(limit == FrameLimit::Display, *name == "Display");
            assert_eq!(limit == FrameLimit::Unlimited, *name == "Unlimited");
        }
        assert_eq!(FrameLimit::from_setting("nonsense"), FrameLimit::Display);
        assert_eq!(FrameLimit::from_setting("0"), FrameLimit::Display);
    }

    #[test]
    fn waking_up_late_does_not_lower_the_frame_rate() {
        let start = Instant::now();
        let mut pacer = pacer(start, 250_000);
        let mut now = start;
        let mut frames = 0;
        while now < start + 1000 * MS {
            // Every timer fires 0.7 ms late and a frame takes 2 ms.
            now = now.max(pacer.next_frame()) + Duration::from_micros(700);
            assert!(pacer.due(now));
            assert!(!pacer.due(now), "one frame per deadline");
            pacer.drawn(now, now + 2 * MS, true);
            now += 2 * MS;
            frames += 1;
        }
        assert!((249..=251).contains(&frames), "{frames} frames in a second at 250 Hz");
    }

    #[test]
    fn slow_frames_are_not_caught_up_on() {
        let start = Instant::now();
        let mut pacer = pacer(start, 250_000);
        assert!(pacer.due(start));
        pacer.drawn(start, start + 500 * MS, true);
        assert_eq!(pacer.next_frame(), start + 500 * MS + LATE_PAUSE);
        assert!(pacer.due(start + 501 * MS));
        pacer.drawn(start + 501 * MS, start + 502 * MS, true);
        assert!(pacer.next_frame() > start + 503 * MS);
    }

    #[test]
    fn an_idle_window_slows_down_until_something_happens() {
        let start = Instant::now();
        let mut pacer = pacer(start, 250_000);
        let idle = start + IDLE_AFTER + MS;
        assert!(pacer.due(idle));
        pacer.drawn(idle, idle + MS, false);
        assert_eq!(pacer.next_frame(), idle + IDLE_INTERVAL);
        // The pointer moves: draw at the display's rate again, from now on.
        pacer.wake(idle + 2 * MS);
        assert_eq!(pacer.next_frame(), idle + 4 * MS);
        assert!(pacer.due(idle + 4 * MS));
        pacer.drawn(idle + 4 * MS, idle + 5 * MS, false);
        assert_eq!(pacer.next_frame(), idle + 8 * MS);
    }
}
