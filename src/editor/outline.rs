//! The outlines around selected and hovered objects in the 3D Scene view.
//!
//! What is selected is outlined as one shape: where its parts overlap on
//! screen, no line runs across them. Stretches behind other objects are
//! dashed. The lines are the projected edges themselves, so they stay sharp;
//! a small raster of what covers what only decides which of them to draw.

use super::selection_motion::OutlineEdge;
use super::ui::{Painter, Rect, Rgba, with_alpha_scaled};
use super::Viewport3DHit;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

type Point = (f32, f32);

/// The raster gets coarser for large objects, to stay below this many cells.
const MAX_CELLS: f32 = 160_000.0;
/// Something has to be this much nearer to hide an outline.
const NEARER: f32 = 1.004;
/// The line itself, before the display's scale.
pub(super) const SELECTED_WIDTH: f32 = 2.25;
pub(super) const HOVERED_WIDTH: f32 = 1.75;

/// Quick hashing for the many points of a dense mesh.
#[derive(Default)]
struct PointHasher(u64);

impl Hasher for PointHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(23) ^ value).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    fn write_i32(&mut self, value: i32) {
        self.write_u64(value as u64);
    }

    fn write_i64(&mut self, value: i64) {
        self.write_u64(value as u64);
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
}

type PointMap<K, V> = HashMap<K, V, BuildHasherDefault<PointHasher>>;

struct Raster {
    origin: Point,
    cell: f32,
    width: usize,
    height: usize,
    /// The nearest depth of what is outlined, and of everything else.
    own: Vec<f32>,
    others: Vec<f32>,
}

impl Raster {
    fn new(bounds: Rect) -> Self {
        let cell = (bounds.w * bounds.h / MAX_CELLS).sqrt().max(1.0);
        let width = (bounds.w / cell).ceil().max(1.0) as usize;
        let height = (bounds.h / cell).ceil().max(1.0) as usize;
        Self {
            origin: (bounds.x, bounds.y),
            cell,
            width,
            height,
            own: vec![f32::INFINITY; width * height],
            others: vec![f32::INFINITY; width * height],
        }
    }

    fn fill(&mut self, hit: &Viewport3DHit, own: bool) {
        let [a, b, c] = hit
            .points
            .map(|p| ((p.0 - self.origin.0) / self.cell, (p.1 - self.origin.1) / self.cell));
        let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
        if !area.is_finite() || area.abs() < 1.0e-6 {
            return;
        }
        let depths = if own { &mut self.own } else { &mut self.others };
        let row = |value: f32| (value - 0.5).ceil().clamp(0.0, self.height as f32) as usize;
        let column = |value: f32| (value - 0.5).ceil().clamp(0.0, self.width as f32) as usize;
        // Depth changes evenly across the screen.
        let along_x = ((hit.depths[1] - hit.depths[0]) * (c.1 - a.1)
            - (hit.depths[2] - hit.depths[0]) * (b.1 - a.1))
            / area;
        let along_y = ((hit.depths[2] - hit.depths[0]) * (b.0 - a.0)
            - (hit.depths[1] - hit.depths[0]) * (c.0 - a.0))
            / area;
        let top = a.1.min(b.1).min(c.1);
        let bottom = a.1.max(b.1).max(c.1);
        for y in row(top)..row(bottom) {
            let line = y as f32 + 0.5;
            let (mut left, mut right) = (f32::INFINITY, f32::NEG_INFINITY);
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if (p.1 <= line) != (q.1 <= line) {
                    let x = p.0 + (q.0 - p.0) * (line - p.1) / (q.1 - p.1);
                    left = left.min(x);
                    right = right.max(x);
                }
            }
            let (from, to) = (column(left), column(right));
            if from >= to {
                continue;
            }
            let mut depth =
                hit.depths[0] + along_x * (from as f32 + 0.5 - a.0) + along_y * (line - a.1);
            let start = y * self.width;
            for value in &mut depths[start + from..start + to] {
                *value = value.min(depth);
                depth += along_x;
            }
        }
    }

    fn at(&self, point: Point) -> Option<usize> {
        let x = ((point.0 - self.origin.0) / self.cell).floor();
        let y = ((point.1 - self.origin.1) / self.cell).floor();
        (x >= 0.0 && y >= 0.0 && x < self.width as f32 && y < self.height as f32)
            .then(|| y as usize * self.width + x as usize)
    }

    fn covered(&self, point: Point) -> bool {
        self.at(point).is_some_and(|cell| self.own[cell].is_finite())
    }

    fn hidden(&self, point: Point) -> bool {
        self.at(point).is_some_and(|cell| {
            let (own, other) = (self.own[cell], self.others[cell]);
            // Depth crowds towards 1 with distance, so compare what is left.
            own.is_finite() && other < own && (1.0 - other) > (1.0 - own) * NEARER
        })
    }
}

/// The outer edge of the objects in `ids`, taken together. Lines that follow
/// each other come after each other.
pub(super) fn outline(hits: &[Viewport3DHit], ids: &HashSet<u64>, area: Rect) -> Vec<OutlineEdge> {
    let edges = silhouette(hits, ids);
    let mut points = edges.iter().flat_map(|&(a, b)| [a, b]);
    let Some(first) = points.next() else {
        return Vec::new();
    };
    let (min, max) = points.fold((first, first), |(min, max), p| {
        ((min.0.min(p.0), min.1.min(p.1)), (max.0.max(p.0), max.1.max(p.1)))
    });
    const MARGIN: f32 = 4.0;
    let (left, top) = ((min.0 - MARGIN).max(area.x), (min.1 - MARGIN).max(area.y));
    let (right, bottom) =
        ((max.0 + MARGIN).min(area.right()), (max.1 + MARGIN).min(area.bottom()));
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let mut raster = Raster::new(Rect::new(left, top, right - left, bottom - top));
    let outlined = outlined_surfaces(hits, ids);
    // The surfaces of an object come together.
    let mut last = None;
    for hit in hits {
        let own = match last {
            Some((id, own)) if id == hit.id => own,
            _ => ids.contains(&hit.id),
        };
        last = Some((hit.id, own));
        let b = hit.bounds;
        if b.x < right && b.right() > left && b.y < bottom && b.bottom() > top {
            if own {
                if outlined(hit) {
                    raster.fill(hit, true);
                }
            } else if !hit.collider {
                raster.fill(hit, false);
            }
        }
    }

    let mut kept = Vec::with_capacity(edges.len());
    for &(a, b) in &edges {
        split_edge(&raster, a, b, &mut kept);
    }
    chain(kept)
}

/// Which surfaces of the objects in `ids` count. Collider surfaces ride along
/// as placement targets, but only a part with nothing but a collider (an
/// invisible wall, a trigger) is outlined by it.
fn outlined_surfaces(hits: &[Viewport3DHit], ids: &HashSet<u64>) -> impl Fn(&Viewport3DHit) -> bool {
    let has_mesh: HashSet<u64> = hits
        .iter()
        .filter(|hit| !hit.collider && ids.contains(&hit.id))
        .map(|hit| hit.id)
        .collect();
    move |hit| !hit.collider || !has_mesh.contains(&hit.id)
}

/// The edges between surfaces facing the viewer and those facing away, each
/// with the object on the same side.
///
/// An edge shared by two front faces is inside; one whose neighbour faces away
/// (or does not exist) is on the silhouette.
fn silhouette(hits: &[Viewport3DHit], ids: &HashSet<u64>) -> Vec<(Point, Point)> {
    type Key = (u64, i64, i64, i64);
    let mut edges: PointMap<(Key, Key), (bool, bool, Point, Point)> = PointMap::default();
    let outlined = outlined_surfaces(hits, ids);
    for hit in hits.iter().filter(|hit| ids.contains(&hit.id) && outlined(hit)) {
        // Only faces turned towards the viewer: a back face shares every
        // silhouette edge with the front face beside it.
        let [a, b, c] = hit.points;
        if (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0) >= 0.0 {
            continue;
        }
        // Faces of a flat-shaded mesh repeat corner vertices; rounding the
        // world position makes those copies meet.
        let keys = hit.world_points.map(|point| {
            let round = |value: f32| (value * 4096.0).round() as i64;
            (hit.id, round(point.x), round(point.y), round(point.z))
        });
        if keys[0] == keys[1] || keys[1] == keys[2] || keys[2] == keys[0] {
            continue;
        }
        for (from, to) in [(0, 1), (1, 2), (2, 0)] {
            let forward = keys[from] <= keys[to];
            let (low, high) = if forward { (from, to) } else { (to, from) };
            let entry = edges
                .entry((keys[low], keys[high]))
                .or_insert((false, false, hit.points[low], hit.points[high]));
            // Sides rather than counts, because repeated faces would
            // otherwise pair up the outline edges.
            if forward {
                entry.0 = true;
            } else {
                entry.1 = true;
            }
        }
    }
    edges
        .into_values()
        .filter(|(forward, backward, ..)| forward != backward)
        .map(|(forward, _, low, high)| if forward { (low, high) } else { (high, low) })
        .collect()
}

/// Add the stretches of an edge that are on the outside to `kept`.
fn split_edge(raster: &Raster, a: Point, b: Point, kept: &mut Vec<OutlineEdge>) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = dx.hypot(dy);
    if !length.is_finite() || length < 0.01 {
        return;
    }
    let count = ((length / (raster.cell * 2.0)).ceil() as usize).clamp(1, 512);
    let outward = (-dy / length, dx / length);
    let point = |t: f32| (a.0 + dx * t, a.1 + dy * t);
    let beside = |p: Point, by: f32| {
        (p.0 + outward.0 * by * raster.cell, p.1 + outward.1 * by * raster.cell)
    };
    let mut states: Vec<Option<bool>> = (0..count)
        .map(|i| {
            let p = point((i as f32 + 0.5) / count as f32);
            (!raster.covered(beside(p, 1.75))).then(|| raster.hidden(beside(p, -1.25)))
        })
        .collect();
    // One odd sample between two alike is noise.
    for i in 1..count.saturating_sub(1) {
        if states[i - 1] == states[i + 1] {
            states[i] = states[i - 1];
        }
    }
    let mut start = 0;
    while start < count {
        let state = states[start];
        let mut end = start + 1;
        while end < count && states[end] == state {
            end += 1;
        }
        if let Some(hidden) = state {
            // Where the outline turns inwards, both sides of the corner look
            // covered. Reach a little further so that the lines meet.
            let reach = 2.0 * raster.cell / length;
            let cut = |at: usize, other: Option<&Option<bool>>, by: f32| {
                let t = at as f32 / count as f32;
                if other == Some(&None) { (t + by).clamp(0.0, 1.0) } else { t }
            };
            let from = cut(start, start.checked_sub(1).map(|i| &states[i]), -reach);
            let to = cut(end, states.get(end), reach);
            kept.push(OutlineEdge { a: point(from), b: point(to), hidden });
        }
        start = end;
    }
}

/// Order edges so that each starts where the one before it ends.
fn chain(edges: Vec<OutlineEdge>) -> Vec<OutlineEdge> {
    let key = |point: Point, hidden: bool| {
        ((point.0 * 8.0).round() as i32, (point.1 * 8.0).round() as i32, hidden)
    };
    let mut starts: PointMap<_, Vec<usize>> = PointMap::default();
    let mut ends = PointMap::default();
    for (index, edge) in edges.iter().enumerate() {
        starts.entry(key(edge.a, edge.hidden)).or_default().push(index);
        ends.insert(key(edge.b, edge.hidden), ());
    }
    // Lines with a loose start first; what is left after those are loops.
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_by_key(|&index| ends.contains_key(&key(edges[index].a, edges[index].hidden)));
    let mut used = vec![false; edges.len()];
    let mut chained: Vec<OutlineEdge> = Vec::with_capacity(edges.len());
    for first in order {
        let mut next = Some(first).filter(|&index| !used[index]);
        let mut follows = false;
        while let Some(index) = next {
            used[index] = true;
            let mut edge = edges[index];
            if follows && let Some(previous) = chained.last() {
                edge.a = previous.b;
            }
            chained.push(edge);
            follows = true;
            next = starts
                .get_mut(&key(edge.b, edge.hidden))
                .and_then(|from| {
                    while let Some(index) = from.pop() {
                        if !used[index] {
                            return Some(index);
                        }
                    }
                    None
                });
        }
    }
    chained
}

/// The points of each line in `edges`, whether it is hidden, and whether it
/// ends where it started.
fn lines(edges: &[OutlineEdge]) -> Vec<(Vec<Point>, bool, bool)> {
    let mut lines: Vec<(Vec<Point>, bool, bool)> = Vec::new();
    let mut end = None;
    for edge in edges {
        if end != Some((edge.a, edge.hidden)) {
            lines.push((vec![edge.a], edge.hidden, false));
        }
        if let Some((points, ..)) = lines.last_mut() {
            points.push(edge.b);
        }
        end = Some((edge.b, edge.hidden));
    }
    for (points, _, closed) in &mut lines {
        let near = |a: Point, b: Point, by: f32| (a.0 - b.0).hypot(a.1 - b.1) < by;
        *closed = points.len() > 3 && near(points[0], points[points.len() - 1], 0.5);
        // Dense meshes have many corners in every pixel.
        let last = points[points.len() - 1];
        let mut previous = points[0];
        let mut index = 0;
        points.retain(|&point| {
            index += 1;
            let keep = index == 1 || !near(previous, point, 1.0);
            if keep {
                previous = point;
            }
            keep
        });
        if *closed {
            if points.len() > 1 && near(points[0], points[points.len() - 1], 1.0) {
                points.pop();
            }
        } else if points.len() == 1 || points[points.len() - 1] != last {
            points.push(last);
        }
    }
    lines
}

/// Draw an outline. `opacity` is 1 unless it is fading.
pub(super) fn draw(
    painter: &mut Painter<'_>,
    area: Rect,
    edges: &[OutlineEdge],
    width: f32,
    opacity: f32,
    color: Rgba,
    antialias: bool,
) {
    if edges.is_empty() || opacity <= 0.0 {
        return;
    }
    let previous_clip = painter.push_clip(area);
    let lines = lines(edges);
    let color = with_alpha_scaled(color, opacity);
    // A soft dark edge keeps the line readable on bright surfaces.
    for (points, hidden, closed) in &lines {
        if !hidden {
            let shade = with_alpha_scaled([8, 9, 12, 105], opacity);
            stroke(painter, points, *closed, width + 2.0, shade, false);
        }
    }
    // What is hidden goes below what is not.
    for (points, _, closed) in lines.iter().filter(|(_, hidden, _)| *hidden) {
        let dash = (width * 2.5, width * 2.0);
        for piece in dashes(points, *closed, dash) {
            stroke(painter, &piece, false, width * 0.7, color, antialias);
        }
    }
    for (points, _, closed) in lines.iter().filter(|(_, hidden, _)| !*hidden) {
        stroke(painter, points, *closed, width, color, antialias);
    }
    painter.set_clip_raw(previous_clip);
}

fn dashes(points: &[Point], closed: bool, (on, off): (f32, f32)) -> Vec<Vec<Point>> {
    let mut pieces = Vec::new();
    let mut piece = Vec::new();
    let (mut drawing, mut left) = (true, on);
    let ends = points.iter().skip(1).chain(closed.then_some(&points[0]));
    for (&a, &b) in points.iter().zip(ends) {
        let length = (b.0 - a.0).hypot(b.1 - a.1);
        let mut done = 0.0;
        if drawing && piece.is_empty() {
            piece.push(a);
        }
        while length - done > left {
            done += left;
            let t = done / length;
            let point = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            piece.push(point);
            if drawing {
                pieces.push(std::mem::take(&mut piece));
            }
            drawing = !drawing;
            left = if drawing { on } else { off };
            if !drawing {
                piece.clear();
            }
        }
        left -= length - done;
        if drawing {
            piece.push(b);
        }
    }
    if drawing && piece.len() > 1 {
        pieces.push(piece);
    }
    pieces
}

/// Draw a line as one strip, whose pieces meet along the corners instead of
/// overlapping there.
fn stroke(
    painter: &mut Painter<'_>,
    points: &[Point],
    closed: bool,
    width: f32,
    color: Rgba,
    antialias: bool,
) {
    let count = points.len();
    if count < 2 {
        return;
    }
    let direction = |from: Point, to: Point| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        (length > 1.0e-4).then(|| (dx / length, dy / length))
    };
    let half = width * 0.5;
    // The antialiased lines along the sides carry the outermost pixel.
    let core = if antialias { (half - 0.5).max(0.25) } else { half };
    // Which way is sideways at each point, and how far a corner reaches.
    let sides: Vec<Point> = (0..count)
        .map(|i| {
            let before = (closed || i > 0)
                .then(|| direction(points[(i + count - 1) % count], points[i]))
                .flatten();
            let after = (closed || i + 1 < count)
                .then(|| direction(points[i], points[(i + 1) % count]))
                .flatten();
            let (Some(one), Some(two)) = (before.or(after), after.or(before)) else {
                return (0.0, 0.0);
            };
            let sum = (-one.1 - two.1, one.0 + two.0);
            let length = sum.0.hypot(sum.1);
            if length < 0.2 {
                // Turning back on itself.
                return (-two.1, two.0);
            }
            // The corner is further out the sharper it is, up to a limit.
            let reach = (2.0 / length).min(2.0) / length;
            (sum.0 * reach, sum.1 * reach)
        })
        .collect();
    let beside = |i: usize, by: f32| (points[i].0 + sides[i].0 * by, points[i].1 + sides[i].1 * by);
    for i in 0..if closed { count } else { count - 1 } {
        let next = (i + 1) % count;
        let (a0, a1) = (beside(i, core), beside(i, -core));
        let (b0, b1) = (beside(next, core), beside(next, -core));
        painter.fill_triangle(a0, b0, b1, color);
        painter.fill_triangle(a0, b1, a1, color);
        if antialias {
            let rim = (half - 0.5).max(0.0);
            for side in [rim, -rim] {
                let (a, b) = (beside(i, side), beside(next, side));
                painter.stroke_line(a.0, a.1, b.0, b.1, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render3d::Vec3;

    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 200.0, h: 200.0 };

    /// A square facing the viewer, with its middle at `(x, y)`.
    fn square(id: u64, x: f32, y: f32, half: f32, depth: f32) -> Vec<Viewport3DHit> {
        let corner = |sx: f32, sy: f32| (x + sx * half, y - sy * half);
        let corners = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
        [[0, 1, 2], [0, 2, 3]]
            .map(|face| {
                let points = face.map(|i: usize| corners[i]);
                Viewport3DHit {
                    id,
                    points,
                    bounds: super::super::triangle_screen_bounds(points),
                    depths: [depth; 3],
                    world_points: points.map(|p| Vec3::new(p.0, p.1, depth)),
                    world_normals: [Vec3::new(0.0, 0.0, 1.0); 3],
                    world_tangents: [Vec3::ZERO; 3],
                    uvs: [[0.0; 2]; 3],
                    clip_w: [1.0; 3],
                    pickable: true,
                    collider: false,
                }
            })
            .to_vec()
    }

    fn length(edges: &[OutlineEdge], hidden: bool) -> f32 {
        edges
            .iter()
            .filter(|edge| edge.hidden == hidden)
            .map(|edge| (edge.a.0 - edge.b.0).hypot(edge.a.1 - edge.b.1))
            .sum()
    }

    #[test]
    fn overlapping_parts_share_one_outline() {
        let mut hits = square(1, 80.0, 100.0, 40.0, 0.5);
        hits.extend(square(2, 120.0, 120.0, 40.0, 0.4));
        let edges = outline(&hits, &HashSet::from([1, 2]), AREA);
        // Each is 320 around, and 100 of each lies inside the other.
        let around = length(&edges, false);
        assert!((around - 440.0).abs() < 16.0, "{around}");
        for edge in &edges {
            let middle = ((edge.a.0 + edge.b.0) * 0.5, (edge.a.1 + edge.b.1) * 0.5);
            let inside = |x: f32, y: f32| {
                (middle.0 - x).abs() < 36.0 && (middle.1 - y).abs() < 36.0
            };
            assert!(!inside(80.0, 100.0) && !inside(120.0, 120.0), "{edge:?} crosses a part");
        }
    }

    #[test]
    fn only_what_is_behind_something_is_hidden() {
        let mut hits = square(1, 100.0, 100.0, 40.0, 0.6);
        hits.extend(square(2, 60.0, 100.0, 40.0, 0.3));
        let edges = outline(&hits, &HashSet::from([1]), AREA);
        // Its left side and half of the top and bottom are covered.
        assert!((length(&edges, true) - 160.0).abs() < 16.0, "{edges:?}");
        assert!((length(&edges, false) - 160.0).abs() < 16.0, "{edges:?}");
        // Nothing hides what is in front.
        assert_eq!(length(&outline(&hits, &HashSet::from([2]), AREA), true), 0.0);
    }

    #[test]
    fn a_shape_is_one_closed_line_and_dashes_leave_gaps() {
        let edges = outline(&square(1, 100.0, 100.0, 40.0, 0.5), &HashSet::from([1]), AREA);
        let lines = lines(&edges);
        let [(points, false, true)] = &lines[..] else {
            panic!("{lines:?}");
        };
        assert_eq!(points.len(), 4);
        let drawn: f32 = dashes(points, true, (6.0, 4.0))
            .iter()
            .flat_map(|piece| piece.windows(2))
            .map(|two| (two[0].0 - two[1].0).hypot(two[0].1 - two[1].1))
            .sum();
        assert!((drawn - 192.0).abs() < 8.0, "{drawn}");
        assert!(outline(&[], &HashSet::from([1]), AREA).is_empty());
    }

    #[test]
    #[ignore = "prints how long outlines take; run in release mode with --ignored --nocapture"]
    fn benchmark_outline() {
        let area = Rect::new(0.0, 0.0, 1600.0, 900.0);
        // A bumpy sheet of 60,000 triangles, a tenth of it selected.
        let mut hits = Vec::new();
        for i in 0..30_000u64 {
            let (x, y) = ((i % 200) as f32 * 8.0 + 4.0, (i / 200) as f32 * 6.0 + 3.0);
            hits.extend(square(i / 200 % 10, x, y, 4.0, 0.5 + (i % 7) as f32 * 0.01));
        }
        let ids = HashSet::from([3]);
        let time = |work: &dyn Fn() -> usize| {
            let started = std::time::Instant::now();
            for _ in 0..50 {
                std::hint::black_box(work());
            }
            started.elapsed().as_secs_f64() * 20.0
        };
        println!("silhouette alone: {:.2} ms", time(&|| silhouette(&hits, &ids).len()));
        println!("whole outline: {:.2} ms", time(&|| outline(&hits, &ids, area).len()));
        let all = (0..10).collect();
        println!("everything selected, silhouette: {:.2} ms", time(&|| silhouette(&hits, &all).len()));
        println!("everything selected, outline: {:.2} ms", time(&|| outline(&hits, &all, area).len()));
    }
}
