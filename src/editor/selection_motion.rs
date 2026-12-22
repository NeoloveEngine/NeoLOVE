//! How the outlines around hovered and selected objects move: they grow from
//! a hairline as they appear, glide from one object to the next, and shrink
//! away afterwards.

use super::ui::Rect;
use super::ui::motion;
use std::time::{Duration, Instant};

/// A piece of an outline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct OutlineEdge {
    pub a: (f32, f32),
    pub b: (f32, f32),
    /// Something else is in front of it.
    pub hidden: bool,
}

const APPEAR: Duration = Duration::from_millis(140);
const GLIDE: Duration = Duration::from_millis(190);
const LEAVE: Duration = Duration::from_millis(110);
/// An outline not drawn for this long is gone, whatever it was around.
const FORGOTTEN: Duration = Duration::from_millis(250);
/// How much larger than the object an outline starts.
const APPEAR_SCALE: f32 = 1.05;

fn progress(since: Instant, now: Instant, length: Duration) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / length.as_secs_f32()).min(1.0)
}

fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

fn mix_rect(from: Rect, to: Rect, t: f32) -> Rect {
    Rect::new(
        mix(from.x, to.x, t),
        mix(from.y, to.y, t),
        mix(from.w, to.w, t),
        mix(from.h, to.h, t),
    )
}

fn grown(rect: Rect, by: f32) -> Rect {
    let (w, h) = (rect.w * by, rect.h * by);
    Rect::new(rect.x - (w - rect.w) * 0.5, rect.y - (h - rect.h) * 0.5, w, h)
}

fn bounds(edges: &[OutlineEdge]) -> Option<Rect> {
    let mut points = edges.iter().flat_map(|edge| [edge.a, edge.b]);
    let first = points.next()?;
    let (mut min, mut max) = (first, first);
    for point in points {
        min = (min.0.min(point.0), min.1.min(point.1));
        max = (max.0.max(point.0), max.1.max(point.1));
    }
    Some(Rect::new(min.0, min.1, max.0 - min.0, max.1 - min.1))
}

/// Move `edges` from filling `from` to filling `to`.
fn fit(edges: &mut [OutlineEdge], from: Rect, to: Rect) {
    let scale = |length: f32, target: f32| if length > 0.01 { target / length } else { 1.0 };
    let (sx, sy) = (scale(from.w, to.w), scale(from.h, to.h));
    let place = |point: (f32, f32)| {
        (to.x + (point.0 - from.x) * sx, to.y + (point.1 - from.y) * sy)
    };
    for edge in edges {
        (edge.a, edge.b) = (place(edge.a), place(edge.b));
    }
}

/// An outline to draw, `thickness` of its full width.
pub(super) struct MovingOutline {
    pub edges: Vec<OutlineEdge>,
    pub thickness: f32,
}

/// The outline around one thing at a time in the 3D Scene view.
#[derive(Default)]
pub(super) struct OutlineMotion {
    /// What the outline is around, and since when.
    target: Option<(u64, Instant)>,
    /// Where it came from, if it came from another object.
    from: Option<Rect>,
    /// What was drawn last.
    shown: Vec<OutlineEdge>,
    seen: Option<Instant>,
    leaving: Option<(Vec<OutlineEdge>, Instant)>,
}

impl OutlineMotion {
    /// The outlines to draw now that `edges` are around `key`. With `glide`,
    /// an outline moves over from what it was around before. Also returns
    /// whether anything is still moving.
    pub(super) fn step(
        &mut self,
        key: Option<u64>,
        mut edges: Vec<OutlineEdge>,
        glide: bool,
        now: Instant,
    ) -> (Vec<MovingOutline>, bool) {
        if motion::reduced() {
            let whole = MovingOutline { edges, thickness: 1.0 };
            return (vec![whole], false);
        }
        if self.seen.is_some_and(|seen| now.saturating_duration_since(seen) > FORGOTTEN) {
            // Out of view, or frames are slow: nothing to move from.
            self.from = None;
            self.leaving = None;
            self.shown.clear();
        }
        self.seen = Some(now);
        let area = bounds(&edges);
        let key = key.filter(|_| area.is_some());
        if key != self.target.map(|(key, _)| key) {
            let previous = std::mem::take(&mut self.shown);
            self.from = bounds(&previous).filter(|_| glide && key.is_some());
            if self.from.is_none() && !previous.is_empty() {
                self.leaving = Some((previous, now));
            }
            self.target = key.map(|key| (key, now));
        }

        let mut outlines = Vec::new();
        let mut moving = false;
        if let Some((left, since)) = &self.leaving {
            let t = progress(*since, now, LEAVE);
            if t < 1.0 {
                moving = true;
                outlines.push(MovingOutline { edges: left.clone(), thickness: 1.0 - t * t });
            } else {
                self.leaving = None;
            }
        }
        if let (Some((_, since)), Some(area)) = (self.target, area) {
            let t = progress(since, now, if self.from.is_some() { GLIDE } else { APPEAR });
            let eased = motion::ease_out_cubic(t);
            moving |= t < 1.0;
            let from = self.from.unwrap_or_else(|| grown(area, APPEAR_SCALE));
            if t < 1.0 {
                fit(&mut edges, area, mix_rect(from, area, eased));
            }
            let thickness = if self.from.is_some() { 1.0 } else { eased };
            self.shown.clone_from(&edges);
            outlines.push(MovingOutline { edges, thickness });
        }
        (outlines, moving)
    }
}

/// The outline of the primary selected object in the 2D Scene view.
#[derive(Default)]
pub(super) struct BoxMotion {
    target: Option<(u64, Instant)>,
    from: Option<(Rect, f32)>,
    shown: Option<(Rect, f32)>,
    seen: Option<Instant>,
}

impl BoxMotion {
    /// The box to draw around `key`, turned by `angle` radians about its top
    /// left corner, how opaque it is, and whether it is still moving.
    pub(super) fn step(&mut self, key: u64, rect: Rect, angle: f32, now: Instant) -> (Rect, f32, f32, bool) {
        if motion::reduced() {
            return (rect, angle, 1.0, false);
        }
        if self.seen.is_some_and(|seen| now.saturating_duration_since(seen) > FORGOTTEN) {
            self.from = None;
            self.shown = None;
        }
        self.seen = Some(now);
        if self.target.map(|(key, _)| key) != Some(key) {
            self.from = self.shown;
            self.target = Some((key, now));
        }
        let since = self.target.map_or(now, |(_, since)| since);
        let t = progress(since, now, if self.from.is_some() { GLIDE } else { APPEAR });
        let eased = motion::ease_out_cubic(t);
        let (from, from_angle) = self.from.unwrap_or((rect, angle));
        let turn = std::f32::consts::TAU;
        // The short way round.
        let difference = (angle - from_angle + turn * 0.5).rem_euclid(turn) - turn * 0.5;
        let (shown, shown_angle) = if t < 1.0 {
            (mix_rect(from, rect, eased), angle - difference * (1.0 - eased))
        } else {
            (rect, angle)
        };
        self.shown = Some((shown, shown_angle));
        let opacity = if self.from.is_some() { 1.0 } else { eased };
        (shown, shown_angle, opacity, t < 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, y: f32, size: f32) -> Vec<OutlineEdge> {
        let corners = [(x, y), (x + size, y), (x + size, y + size), (x, y + size)];
        (0..4).map(|i| OutlineEdge { a: corners[i], b: corners[(i + 1) % 4], hidden: false }).collect()
    }

    fn area(outline: &MovingOutline) -> Rect {
        bounds(&outline.edges).unwrap()
    }

    #[test]
    fn outlines_appear_glide_and_leave() {
        motion::enable_for_test(true);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut outline = OutlineMotion::default();

        let (drawn, moving) = outline.step(Some(1), square(0.0, 0.0, 100.0), true, at(0));
        assert!(moving && drawn.len() == 1 && drawn[0].thickness == 0.0);
        let (drawn, _) = outline.step(Some(1), square(0.0, 0.0, 100.0), true, at(60));
        assert!((0.1..0.99).contains(&drawn[0].thickness));
        assert!(area(&drawn[0]).w > 100.0);
        // Settled, it follows its object exactly.
        let (drawn, moving) = outline.step(Some(1), square(3.25, 0.0, 100.0), true, at(200));
        assert!(!moving && drawn[0].thickness == 1.0);
        assert_eq!(drawn[0].edges, square(3.25, 0.0, 100.0));

        // Another object: the outline moves over at full thickness, starting
        // where it was.
        let (drawn, _) = outline.step(Some(2), square(500.0, 200.0, 50.0), true, at(210));
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].thickness, 1.0);
        let first = area(&drawn[0]);
        assert!((first.x - 3.25).abs() < 0.01 && (first.w - 100.0).abs() < 0.01);
        let mut last = first.x;
        for step in 1..=19 {
            let (drawn, _) = outline.step(Some(2), square(500.0, 200.0, 50.0), true, at(210 + step * 10));
            let x = area(&drawn[0]).x;
            assert!(x > last && x <= 500.0, "{last} to {x}");
            last = x;
        }
        assert_eq!(last, 500.0);

        // Nothing selected: it shrinks away where it was, then is gone.
        let (drawn, moving) = outline.step(None, Vec::new(), true, at(410));
        assert!(moving && drawn.len() == 1);
        assert_eq!(area(&drawn[0]).x, 500.0);
        let (drawn, moving) = outline.step(None, Vec::new(), true, at(530));
        assert!(!moving && drawn.is_empty());
        motion::enable_for_test(false);
    }

    #[test]
    fn outlines_that_do_not_glide_swap_and_forgotten_ones_start_over() {
        motion::enable_for_test(true);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut outline = OutlineMotion::default();
        outline.step(Some(1), square(0.0, 0.0, 100.0), false, at(0));
        outline.step(Some(1), square(0.0, 0.0, 100.0), false, at(150));
        let (drawn, _) = outline.step(Some(2), square(300.0, 0.0, 100.0), false, at(160));
        assert_eq!(drawn.len(), 2, "the old one leaves while the new one appears");
        let (drawn, _) = outline.step(Some(3), square(900.0, 0.0, 100.0), true, at(1_000));
        assert_eq!(drawn.len(), 1);
        assert!(area(&drawn[0]).x > 890.0, "nothing to glide from after a break");
        // At three frames per second, it still ends up drawn.
        let (drawn, moving) = outline.step(Some(3), square(900.0, 0.0, 100.0), true, at(1_300));
        assert!(!moving && drawn[0].thickness == 1.0);
        motion::enable_for_test(false);
    }

    #[test]
    fn boxes_glide_and_turn_the_short_way() {
        motion::enable_for_test(true);
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut outline = BoxMotion::default();
        let (a, b) = (Rect::new(0.0, 0.0, 40.0, 40.0), Rect::new(200.0, 100.0, 80.0, 20.0));
        outline.step(1, a, 0.1, at(0));
        let (rect, angle, opacity, moving) = outline.step(1, a, 0.1, at(200));
        assert_eq!((rect.x, angle, opacity, moving), (0.0, 0.1, 1.0, false));
        let (rect, angle, ..) = outline.step(2, b, std::f32::consts::TAU - 0.1, at(210));
        assert_eq!(rect.x, 0.0);
        assert!((angle.sin() - 0.1f32.sin()).abs() < 0.001);
        for ms in (220..400).step_by(20) {
            let (rect, angle, _, moving) = outline.step(2, b, std::f32::consts::TAU - 0.1, at(ms));
            assert!(moving && rect.x > 0.0 && rect.x < 200.0);
            assert!(angle.cos() > 0.99, "turned the long way round: {angle}");
        }
        let (rect, ..) = outline.step(2, b, std::f32::consts::TAU - 0.1, at(410));
        assert_eq!((rect.x, rect.w), (200.0, 80.0));
        motion::enable_for_test(false);
    }
}
