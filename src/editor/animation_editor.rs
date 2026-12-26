//! The editor for `.neoanim` clips: tracks at the left, and the curve of the
//! selected track, whose keys can be dragged.

use super::*;
use crate::editor::dialog::{Dialog, Role, Tone, buttons};
use crate::editor::ui::with_alpha_scaled;

const MODES: [&str; 3] = ["linear", "bezier", "step"];
/// Properties that most components have.
const COMMON: [&str; 6] = ["x", "y", "rotation", "scale", "alpha", "width"];
const UNDO_STEPS: usize = 100;

/// What the open clip needs besides its data.
#[derive(Default)]
pub(super) struct AnimationEditing {
    path: PathBuf,
    /// The clip as it was last saved or opened.
    saved: Option<AnimationClipAsset>,
    undo: Vec<AnimationClipAsset>,
    redo: Vec<AnimationClipAsset>,
    /// The clip from before the drag or typing that is going on.
    before: Option<AnimationClipAsset>,
    playhead: f32,
    playing: Option<Instant>,
    /// The values the graph shows, which stay put during a drag.
    range: (f32, f32),
    grab: Option<Grab>,
    /// The user has to say what happens to unsaved changes.
    asking: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Grab {
    Key(usize),
    /// The handle that shapes the curve after a key.
    Out(usize),
    /// The handle that shapes the curve before a key.
    In(usize),
    Playhead,
}

/// The value of a track at a time, as the runtime computes it.
fn value_at(track: &AnimationTrackAsset, time: f32) -> f32 {
    let (Some(first), Some(last)) = (track.keys.first(), track.keys.last()) else {
        return 0.0;
    };
    if time <= first.time {
        return first.value;
    }
    if time >= last.time {
        return last.value;
    }
    let upper = track.keys.partition_point(|key| key.time < time).max(1);
    let (from, to) = (&track.keys[upper - 1], &track.keys[upper]);
    let part = ((time - from.time) / (to.time - from.time).max(f32::EPSILON)).clamp(0.0, 1.0);
    let part = match track.interpolation.as_str() {
        "step" | "hold" => return from.value,
        "bezier" => {
            let (mut low, mut high) = (0.0, 1.0);
            for _ in 0..16 {
                let middle = (low + high) * 0.5;
                if bezier(from.out_x, to.in_x, middle) < part {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            bezier(from.out_y, to.in_y, (low + high) * 0.5)
        }
        _ => part,
    };
    from.value + (to.value - from.value) * part
}

fn bezier(b: f32, c: f32, t: f32) -> f32 {
    let rest = 1.0 - t;
    3.0 * rest * rest * t * b + 3.0 * rest * t * t * c + t * t * t
}

/// The lowest and highest value to show, with some room around the curve.
fn value_range(track: &AnimationTrackAsset, duration: f32) -> (f32, f32) {
    let samples = (0..=64).map(|step| value_at(track, duration * step as f32 / 64.0));
    let (low, high) = track
        .keys
        .iter()
        .map(|key| key.value)
        .chain(samples)
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), value| {
            (low.min(value), high.max(value))
        });
    if !low.is_finite() || !high.is_finite() {
        return (0.0, 1.0);
    }
    let room = if high - low < 1.0e-4 {
        high.abs().max(1.0) * 0.5
    } else {
        (high - low) * 0.12
    };
    (low - room, high + room)
}

/// A step of 1, 2 or 5 times a power of ten, with about `count` in `span`.
fn grid_step(span: f32, count: f32) -> f32 {
    let rough = (span / count).max(1.0e-6);
    let power = 10.0_f32.powf(rough.log10().floor());
    [1.0, 2.0, 5.0]
        .map(|factor| factor * power)
        .into_iter()
        .find(|step| *step >= rough)
        .unwrap_or(power * 10.0)
}

/// Rounded to what can be told apart at this step of the grid.
fn snap(value: f32, step: f32) -> f32 {
    let fine = step / 20.0;
    let snapped = (value / fine).round() as f64 * fine as f64;
    // Without the noise of binary fractions.
    ((snapped * 10_000.0).round() / 10_000.0) as f32
}

struct Graph {
    rect: Rect,
    duration: f32,
    low: f32,
    high: f32,
}

impl Graph {
    fn x(&self, time: f32) -> f32 {
        self.rect.x + self.rect.w * time / self.duration
    }
    fn y(&self, value: f32) -> f32 {
        self.rect.bottom() - self.rect.h * (value - self.low) / (self.high - self.low)
    }
    fn time(&self, x: f32) -> f32 {
        ((x - self.rect.x) / self.rect.w).clamp(0.0, 1.0) * self.duration
    }
    fn value(&self, y: f32) -> f32 {
        self.low + (self.rect.bottom() - y) / self.rect.h * (self.high - self.low)
    }
    /// Where the handles of the segment after a key are.
    fn handles(&self, keys: &[AnimationKeyAsset], from: usize) -> Option<[(f32, f32); 2]> {
        let (a, b) = (keys.get(from)?, keys.get(from + 1)?);
        let at = |x: f32, y: f32| {
            (
                self.x(a.time + (b.time - a.time) * x),
                self.y(a.value + (b.value - a.value) * y),
            )
        };
        Some([at(a.out_x, a.out_y), at(b.in_x, b.in_y)])
    }
}

fn number_field(ui: &mut Ui, id: &str, rect: Rect, value: &mut f32, low: f32, high: f32) -> bool {
    let response = ui.text_field(id, rect, &format_num(*value));
    if response.changed
        && let Ok(next) = response.text.trim().parse::<f32>()
        && next.is_finite()
    {
        *value = next.clamp(low, high);
        return true;
    }
    false
}

impl EditorApp {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_animation_editor(
        &mut self,
        ui: &mut Ui,
        path: PathBuf,
        mut clip: AnimationClipAsset,
        mut selected_track: usize,
        mut selected_key: usize,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        normalize_animation_clip(&mut clip);
        let mut state = std::mem::take(&mut self.animation_editing);
        if !interactive || state.path != path {
            state = AnimationEditing {
                path: path.clone(),
                // What is on disk, which an older clip may differ from.
                saved: Some(clip.clone()),
                ..Default::default()
            };
        }
        // Another program changed the file, and it was read again.
        if let Some((_, on_disk)) = &self.animation_disk_baseline
            && state.saved.as_ref() != Some(&clip)
            && serde_json::to_value(&clip).ok().as_ref() == Some(on_disk)
        {
            state.saved = Some(clip.clone());
        }
        let start = clip.clone();
        let typing = ui.has_focus();
        let dirty = state.saved.as_ref() != Some(&clip);
        selected_track = selected_track.min(clip.tracks.len() - 1);
        selected_key = selected_key.min(clip.tracks[selected_track].keys.len() - 1);

        let shown = path
            .strip_prefix(&self.project_root)
            .unwrap_or(&path)
            .to_string_lossy();
        let title = format!("{shown}{}", if dirty { " *" } else { "" });
        let area = Dialog {
            glyph: icon::PLAY,
            title: &title,
            subtitle: "Double-click the graph to add a key, and drag keys to move them.",
            tone: Tone::Normal,
            body: (820.0, 430.0),
            footer: true,
        }
        .begin(ui, w, h, interactive);
        let body = area.body;
        let theme = ui.theme.clone();

        if interactive && !typing && state.grab.is_none() {
            let (from, to) = if ui.input.undo {
                (&mut state.undo, &mut state.redo)
            } else {
                (&mut state.redo, &mut state.undo)
            };
            if (ui.input.undo || ui.input.redo)
                && let Some(clip_then) = from.pop()
            {
                to.push(std::mem::replace(&mut clip, clip_then));
                selected_track = selected_track.min(clip.tracks.len() - 1);
                selected_key = selected_key.min(clip.tracks[selected_track].keys.len() - 1);
            }
        }
        let undone = clip != start;

        // ---- The clip ------------------------------------------------------
        let top = body.y + 4.0;
        let play = Rect::new(body.x, top, 84.0, 26.0);
        let playing = state.playing.is_some();
        let (glyph, label) = if playing {
            (icon::STOP, "Stop")
        } else {
            (icon::PLAY, "Play")
        };
        let space = !typing && ui.input.typed == " ";
        if (ui.quiet_icon_button(play, glyph, label) || space) && interactive {
            state.playing = (!playing).then(Instant::now);
            if !playing {
                state.playhead = 0.0;
            }
        }
        ui.tooltip(play, "Space");
        if let Some(since) = state.playing {
            let time = since.elapsed().as_secs_f32();
            state.playhead = if clip.looping {
                time % clip.duration
            } else {
                time.min(clip.duration)
            };
            if !clip.looping && time >= clip.duration {
                state.playing = None;
            }
            ui.wants_redraw = true;
        }
        let time = format!("{:.2} s", state.playhead);
        ui.painter
            .text(play.right() + 12.0, top + 6.0, &time, 13.0, theme.text_dim);
        let right = body.right();
        ui.painter
            .text(right - 268.0, top + 6.0, "Duration", 13.0, theme.text_dim);
        let field = Rect::new(right - 208.0, top, 64.0, 26.0);
        number_field(
            ui,
            "anim_duration",
            field,
            &mut clip.duration,
            0.001,
            86_400.0,
        );
        ui.painter
            .text(field.right() + 6.0, top + 6.0, "s", 13.0, theme.text_dim);
        ui.painter
            .text(right - 100.0, top + 6.0, "Repeat", 13.0, theme.text_dim);
        if let Some(next) = ui.switch(Rect::new(right - 40.0, top + 3.0, 38.0, 20.0), clip.looping)
        {
            clip.looping = next;
        }

        // ---- Tracks --------------------------------------------------------
        let list = Rect::new(body.x, top + 38.0, 170.0, body.bottom() - top - 38.0);
        ui.painter
            .fill_round_rect(list, INSET_RADIUS, theme.panel_alt);
        ui.painter
            .stroke_round_rect(list, INSET_RADIUS, theme.border);
        ui.painter
            .text(list.x + 10.0, list.y + 9.0, "Tracks", 12.0, theme.text_dim);
        let rows = Rect::new(list.x + 4.0, list.y + 30.0, list.w - 8.0, list.h - 70.0);
        let content = clip.tracks.len() as f32 * 26.0;
        if ui.hovered(rows) {
            self.popup_scroll -= ui.input.scroll * 26.0;
        }
        self.popup_scroll = self.popup_scroll.clamp(0.0, (content - rows.h).max(0.0));
        let clipped = ui.painter.push_clip(rows);
        ui.set_input_clip(rows);
        let mut remove = None;
        for index in 0..clip.tracks.len() {
            let row = Rect::new(
                rows.x,
                rows.y + index as f32 * 26.0 - self.popup_scroll,
                rows.w,
                25.0,
            );
            let delete = Rect::new(row.right() - 24.0, row.y + 1.0, 22.0, 22.0);
            let over_delete = clip.tracks.len() > 1 && ui.hovered(row) && ui.hovered(delete);
            let selected = index == selected_track;
            if ui.list_row(row, &clip.tracks[index].property, selected, 8.0) && !over_delete {
                selected_track = index;
                selected_key = 0;
                ui.clear_focus();
            }
            if clip.tracks.len() > 1 && ui.hovered(row) {
                if ui.icon_toggle(delete, icon::DELETE, false, theme.text_dim) {
                    remove = Some(index);
                }
                ui.tooltip(delete, "Delete this track");
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clipped);
        ui.scroll_thumb(rows, content, self.popup_scroll);
        let add = Rect::new(list.x + 8.0, list.bottom() - 34.0, list.w - 16.0, 26.0);
        if ui.quiet_icon_button(add, icon::ADD, "Add track") && interactive {
            // The next property that has no track yet.
            let free = COMMON
                .iter()
                .find(|name| clip.tracks.iter().all(|track| track.property != **name))
                .unwrap_or(&COMMON[0]);
            let end = clip.duration;
            clip.tracks.push(AnimationTrackAsset {
                property: free.to_string(),
                keys: vec![
                    AnimationKeyAsset::new(0.0, 0.0),
                    AnimationKeyAsset::new(end, 1.0),
                ],
                ..Default::default()
            });
            selected_track = clip.tracks.len() - 1;
            selected_key = 0;
            ui.clear_focus();
        }
        if let Some(index) = remove.filter(|_| interactive) {
            clip.tracks.remove(index);
            selected_track = selected_track.saturating_sub(usize::from(index <= selected_track));
            selected_key = 0;
            ui.clear_focus();
        }

        // ---- The selected track --------------------------------------------
        let duration = clip.duration;
        let edit = Rect::new(
            list.right() + 14.0,
            list.y,
            right - list.right() - 14.0,
            list.h,
        );
        let track = &mut clip.tracks[selected_track];
        ui.painter
            .text(edit.x, edit.y + 6.0, "Property", 13.0, theme.text_dim);
        let field = Rect::new(
            edit.x + 62.0,
            edit.y,
            (edit.w - 62.0 - 214.0).max(60.0),
            26.0,
        );
        let property = ui.text_field_with("anim_property", field, &track.property, "x", 0.0);
        ui.tooltip(
            field,
            "The field of the target that this track sets, such as x or alpha",
        );
        if property.changed && !property.text.trim().is_empty() {
            track.property = property.text;
        }
        let modes = Rect::new(edit.right() - 204.0, edit.y, 204.0, 26.0);
        let mode = MODES
            .iter()
            .position(|mode| *mode == track.interpolation)
            .unwrap_or(2);
        if let Some(index) = ui.segmented(modes, &["Straight", "Curved", "Steps"], mode) {
            track.interpolation = MODES[index].to_string();
        }
        ui.tooltip(modes, "How values between two keys are found");

        let frame = Rect::new(edit.x, edit.y + 36.0, edit.w, edit.h - 76.0);
        ui.painter.fill_round_rect(frame, INSET_RADIUS, theme.field);
        ui.painter
            .stroke_round_rect(frame, INSET_RADIUS, theme.border);
        if state.grab.is_none() {
            state.range = value_range(track, duration);
        }
        let graph = Graph {
            rect: Rect::new(
                frame.x + 48.0,
                frame.y + 12.0,
                frame.w - 64.0,
                frame.h - 36.0,
            ),
            duration,
            low: state.range.0,
            high: state.range.1,
        };
        let line = with_alpha_scaled(theme.border, 0.7);
        let (time_step, value_step) = (
            grid_step(duration, graph.rect.w / 70.0),
            grid_step(graph.high - graph.low, graph.rect.h / 40.0),
        );
        for index in 0..=(duration / time_step) as usize {
            let time = index as f32 * time_step;
            let x = graph.x(time).round();
            ui.painter
                .fill_rect(Rect::new(x, graph.rect.y, 1.0, graph.rect.h), line);
            let text = format_num(snap(time, time_step));
            let text_w = ui.painter.text_width(&text, 10.0);
            ui.painter.text(
                x - text_w * 0.5,
                graph.rect.bottom() + 7.0,
                &text,
                10.0,
                theme.text_dim,
            );
        }
        let first = (graph.low / value_step).ceil() as i64;
        for index in 0..=(graph.rect.h / 20.0) as i64 {
            let value = (first + index) as f32 * value_step;
            if value > graph.high {
                break;
            }
            let y = graph.y(value).round();
            ui.painter
                .fill_rect(Rect::new(graph.rect.x, y, graph.rect.w, 1.0), line);
            let text = format_num(snap(value, value_step));
            let text_w = ui.painter.text_width(&text, 10.0);
            ui.painter.text(
                graph.rect.x - 13.0 - text_w,
                y - 6.0,
                &text,
                10.0,
                theme.text_dim,
            );
        }

        // Press: take what is under the pointer. The keys come before the
        // handles, which can lie on them.
        let (mouse_x, mouse_y) = (ui.input.mouse_x, ui.input.mouse_y);
        let near = |(x, y): (f32, f32), reach: f32| (mouse_x - x).hypot(mouse_y - y) <= reach;
        let curved = track.interpolation == "bezier";
        let over_key = (0..track.keys.len()).find(|index| {
            near(
                (
                    graph.x(track.keys[*index].time),
                    graph.y(track.keys[*index].value),
                ),
                9.0,
            )
        });
        if interactive && ui.input.mouse_pressed && ui.hovered(frame) {
            ui.clear_focus();
            state.playing = None;
            let handle = |from: usize, which: usize| {
                curved
                    && graph
                        .handles(&track.keys, from)
                        .is_some_and(|at| near(at[which], 8.0))
            };
            if let Some(index) = over_key {
                state.grab = Some(Grab::Key(index));
                selected_key = index;
            } else if handle(selected_key, 0) {
                state.grab = Some(Grab::Out(selected_key));
            } else if selected_key > 0 && handle(selected_key - 1, 1) {
                state.grab = Some(Grab::In(selected_key));
            } else if ui.input.double_click {
                let time = snap(graph.time(mouse_x), time_step);
                let value = snap(graph.value(mouse_y), value_step);
                track.keys.push(AnimationKeyAsset::new(time, value));
                track.keys.sort_by(|a, b| a.time.total_cmp(&b.time));
                selected_key = nearest_animation_key(&track.keys, time);
            } else {
                state.grab = Some(Grab::Playhead);
            }
        }
        if !ui.input.mouse_down {
            state.grab = None;
        }
        match state.grab {
            Some(Grab::Key(index)) if index < track.keys.len() && interactive => {
                // A key stays between its neighbors.
                let low = index
                    .checked_sub(1)
                    .map_or(0.0, |before| track.keys[before].time);
                let high = track
                    .keys
                    .get(index + 1)
                    .map_or(duration, |after| after.time);
                let key = &mut track.keys[index];
                let at = (graph.x(key.time), graph.y(key.value));
                // A click alone moves nothing.
                if !ui.input.mouse_pressed && !near(at, 1.5) {
                    key.time = snap(graph.time(mouse_x), time_step).clamp(low, high);
                    key.value = snap(
                        graph.value(mouse_y.clamp(graph.rect.y, graph.rect.bottom())),
                        value_step,
                    );
                }
            }
            Some(grab @ (Grab::Out(index) | Grab::In(index))) if interactive => {
                let from = if matches!(grab, Grab::Out(_)) {
                    index
                } else {
                    index - 1
                };
                if let [a, b, ..] = &mut track.keys[from..] {
                    let (span, rise) = (b.time - a.time, b.value - a.value);
                    let x = if span > 0.0 {
                        (graph.time(mouse_x) - a.time) / span
                    } else {
                        0.5
                    };
                    let x = (x.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    // Between equal values, the height has no effect.
                    let y = (rise.abs() > 1.0e-6).then(|| {
                        ((graph.value(mouse_y) - a.value) / rise * 1000.0).round() / 1000.0
                    });
                    if let Grab::Out(_) = grab {
                        (a.out_x, a.out_y) = (x, y.unwrap_or(a.out_y));
                    } else {
                        (b.in_x, b.in_y) = (x, y.unwrap_or(b.in_y));
                    }
                }
            }
            Some(Grab::Playhead) => state.playhead = graph.time(mouse_x),
            _ => {}
        }
        if interactive && !typing && ui.input.delete && track.keys.len() > 1 {
            track.keys.remove(selected_key);
            selected_key = selected_key.min(track.keys.len() - 1);
        }

        // The curve.
        let clipped = ui.painter.push_clip(frame.shrink(1.0));
        let steps = matches!(track.interpolation.as_str(), "step" | "hold");
        let mut points = vec![(graph.rect.x, graph.y(track.keys[0].value))];
        for (index, key) in track.keys.iter().enumerate() {
            let at = (graph.x(key.time), graph.y(key.value));
            if steps && let Some((_, y)) = points.last().copied() {
                points.push((at.0, y));
            }
            points.push(at);
            if curved && let Some(next) = track.keys.get(index + 1) {
                points.extend((1..24).map(|step| {
                    let time = key.time + (next.time - key.time) * step as f32 / 24.0;
                    (graph.x(time), graph.y(value_at(track, time)))
                }));
            }
        }
        if let Some((_, y)) = points.last().copied() {
            points.push((graph.rect.right(), y));
        }
        for pair in points.windows(2) {
            for offset in [0.0, 1.0] {
                ui.painter.stroke_line(
                    pair[0].0,
                    pair[0].1 + offset,
                    pair[1].0,
                    pair[1].1 + offset,
                    theme.accent,
                );
            }
        }
        if curved {
            let after = graph
                .handles(&track.keys, selected_key)
                .map(|at| (selected_key, at[0]));
            let before = selected_key
                .checked_sub(1)
                .and_then(|from| graph.handles(&track.keys, from))
                .map(|at| (selected_key, at[1]));
            for (key, (x, y)) in [after, before].into_iter().flatten() {
                let key = &track.keys[key];
                ui.painter
                    .stroke_line(graph.x(key.time), graph.y(key.value), x, y, theme.text_dim);
                ui.painter.fill_circle(x, y, 4.5, theme.field);
                ui.painter.fill_circle(x, y, 3.5, theme.text_dim);
                ui.tooltip(
                    Rect::new(x - 6.0, y - 6.0, 12.0, 12.0),
                    "Drag to shape the curve",
                );
            }
        }
        for (index, key) in track.keys.iter().enumerate() {
            let (x, y) = (graph.x(key.time), graph.y(key.value));
            let selected = index == selected_key;
            let radius = if selected || over_key == Some(index) {
                6.5
            } else {
                5.0
            };
            ui.painter.fill_circle(x, y, radius + 1.5, theme.field);
            ui.painter.fill_circle(
                x,
                y,
                radius,
                if selected {
                    theme.selection
                } else {
                    theme.accent
                },
            );
        }
        let x = graph.x(state.playhead.min(duration)).round();
        ui.painter
            .fill_rect(Rect::new(x, graph.rect.y, 1.0, graph.rect.h), theme.danger);
        let value = value_at(track, state.playhead);
        let text = format!(
            "{} = {}",
            track.property,
            format_num((value * 1000.0).round() / 1000.0)
        );
        let text_w = ui.painter.text_width(&text, 11.0).min(200.0);
        let left = if x + text_w + 12.0 > graph.rect.right() {
            x - text_w - 8.0
        } else {
            x + 6.0
        };
        ui.painter
            .text_clipped(left, graph.rect.y - 8.0, &text, 11.0, theme.danger, 200.0);
        ui.painter.set_clip_raw(clipped);

        // ---- The selected key ----------------------------------------------
        let y = edit.bottom() - 28.0;
        let count = track.keys.len();
        let label = format!("Key {} of {count}", selected_key + 1);
        ui.painter.text(edit.x, y + 6.0, &label, 13.0, theme.text);
        let key = &mut track.keys[selected_key];
        let (mut time, mut value) = (key.time, key.value);
        ui.painter
            .text(edit.x + 88.0, y + 6.0, "Time", 13.0, theme.text_dim);
        let moved = number_field(
            ui,
            "anim_key_time",
            Rect::new(edit.x + 122.0, y, 66.0, 26.0),
            &mut time,
            0.0,
            duration,
        );
        ui.painter
            .text(edit.x + 202.0, y + 6.0, "Value", 13.0, theme.text_dim);
        let field = Rect::new(edit.x + 242.0, y, 76.0, 26.0);
        number_field(ui, "anim_key_value", field, &mut value, -1.0e9, 1.0e9);
        (key.time, key.value) = (time, value);
        if moved {
            // It can go past other keys, and stays selected.
            let moved = track.keys.remove(selected_key);
            selected_key = track.keys.partition_point(|key| key.time <= time);
            track.keys.insert(selected_key, moved);
        }
        let add = Rect::new(edit.right() - 184.0, y, 88.0, 26.0);
        if ui.quiet_icon_button(add, icon::ADD, "Key") && interactive {
            // On the curve at the red line, so that nothing moves.
            let time = snap(state.playhead.min(duration), time_step);
            let value = value_at(track, time);
            selected_key = track.keys.partition_point(|key| key.time <= time);
            track
                .keys
                .insert(selected_key, AnimationKeyAsset::new(time, value));
            ui.clear_focus();
        }
        ui.tooltip(add, "Add a key at the red line");
        let delete = Rect::new(edit.right() - 88.0, y, 88.0, 26.0);
        if track.keys.len() < 2 {
            ui.disabled_button(delete, "Delete", "A track needs at least one key");
        } else if ui.quiet_icon_button(delete, icon::DELETE, "Key") && interactive {
            track.keys.remove(selected_key);
            selected_key = selected_key.min(track.keys.len() - 1);
            ui.clear_focus();
        }

        // ---- Undo, saving and closing --------------------------------------
        let busy = state.grab.is_some() || ui.has_focus();
        if undone {
            state.before = None;
        } else if clip != start {
            state.before.get_or_insert(start);
            state.redo.clear();
        }
        if !busy
            && let Some(before) = state.before.take()
            && before != clip
        {
            state.undo.push(before);
            if state.undo.len() > UNDO_STEPS {
                state.undo.remove(0);
            }
        }
        if typing {
            // Enter ends typing in a field.
            ui.input.enter = false;
        }
        let dirty = state.saved.as_ref() != Some(&clip);
        let mut close = false;
        let mut save = false;
        if state.asking && dirty {
            let question = "Save the changes?";
            ui.painter.text(
                area.footer.x,
                area.footer.y + 7.0,
                question,
                14.0,
                theme.text,
            );
            let options = [
                ("Go back", Role::Other),
                ("Discard", Role::Danger),
                ("Save", Role::Primary),
            ];
            match buttons(ui, area.footer, interactive, &options) {
                Some(0) => state.asking = false,
                Some(1) => close = true,
                Some(_) => (save, close) = (true, true),
                None => {}
            }
            if area.dismissed {
                state.asking = false;
            }
        } else if dirty {
            match buttons(
                ui,
                area.footer,
                interactive,
                &[("Close", Role::Other), ("Save", Role::Primary)],
            ) {
                Some(0) => state.asking = true,
                Some(_) => save = true,
                None => state.asking = area.dismissed && !typing,
            }
        } else {
            let pressed = buttons(ui, area.footer, interactive, &[("Close", Role::Primary)]);
            close = pressed.is_some() || area.dismissed && !typing;
        }
        if save {
            normalize_animation_clip(&mut clip);
            let written = serde_json::to_string_pretty(&clip)
                .map_err(|error| error.to_string())
                .and_then(|json| std::fs::write(&path, json).map_err(|error| error.to_string()));
            match written {
                Ok(()) => {
                    self.status = format!("Saved {shown}");
                    state.saved = Some(clip.clone());
                }
                Err(error) => {
                    self.status = format!("Animation save failed: {error}");
                    close = false;
                }
            }
        }
        if close {
            ui.clear_focus();
        } else {
            self.animation_editing = state;
            self.popup = Some(Popup::AnimationEditor {
                path,
                clip,
                selected_track,
                selected_key,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_pass_through_their_keys() {
        let mut track = AnimationTrackAsset::default();
        track.keys.push(AnimationKeyAsset::new(2.0, 50.0));
        for (mode, middle) in [("linear", 50.0), ("bezier", 50.0), ("step", 0.0)] {
            track.interpolation = mode.to_string();
            assert!((value_at(&track, 0.5) - middle).abs() < 0.1, "{mode}");
            assert_eq!(value_at(&track, -1.0), 0.0);
            assert_eq!(value_at(&track, 9.0), 50.0);
        }
        let (low, high) = value_range(&track, 2.0);
        assert!(low < 0.0 && high > 100.0);
        // A flat curve is still somewhere in the middle.
        track.keys.truncate(1);
        let (low, high) = value_range(&track, 2.0);
        assert!(low < 0.0 && high > 0.0);
    }

    #[test]
    fn grids_have_round_steps() {
        assert_eq!(grid_step(1.0, 10.0), 0.1);
        assert_eq!(grid_step(100.0, 6.0), 20.0);
        assert_eq!(snap(0.30001, 0.1), 0.3);
        assert_eq!(snap(47.0, 20.0), 47.0);
    }
}
