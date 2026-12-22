//! The live runtime panel shown in the editor's Runtime tab while a scene
//! runs (and after it stops, until the next run).
//!
//! It renders three regions fed by [`LoggerState`] (updated over IPC by the
//! running game): a live hierarchy of the running scene, an inspector for the
//! selected entity, and a streaming console of the game's `print`/log output.
//! Console lines can be selected (click, Shift+click or drag) and copied with
//! Ctrl+C or the Copy button; the filter field accepts typing and pasting.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::editor_ipc::LoggerState;
use crate::window::EntitySnapshot;

use super::ui::{Rect, Ui};

const HEADER_H: f32 = 30.0;
const ROW_H: f32 = 20.0;
const LINE_H: f32 = 16.0;
const PAD: f32 = 8.0;
const TEXT: f32 = 13.0;

/// Panel UI state. The live data lives behind `state`.
pub struct LoggerWindow {
    state: Arc<Mutex<LoggerState>>,
    selected: Option<usize>,
    tree_scroll: f32,
    inspector_scroll: f32,
    log_scroll: f32,
    /// Keep the console pinned to the newest line until the user scrolls up.
    log_follow: bool,
    /// Selected console lines as (anchor, end) indices into the filtered list.
    line_selection: Option<(usize, usize)>,
    selecting_lines: bool,
    filter: String,
}

/// Keyboard requests the editor routes to the panel.
#[derive(Clone, Copy, Debug, Default)]
pub struct PanelKeys {
    pub copy: bool,
    pub select_all: bool,
}

impl LoggerWindow {
    pub fn new(state: Arc<Mutex<LoggerState>>) -> Self {
        Self {
            state,
            selected: None,
            tree_scroll: 0.0,
            inspector_scroll: 0.0,
            log_scroll: 0.0,
            log_follow: true,
            line_selection: None,
            selecting_lines: false,
            filter: String::new(),
        }
    }

    /// The number of error lines logged so far, for the tab's badge.
    pub fn error_count(&self) -> usize {
        self.state
            .lock()
            .map(|guard| guard.logs.iter().filter(|line| line.level == "error").count())
            .unwrap_or(0)
    }

    /// Draw the panel into `area`. Returns text the user asked to copy.
    pub fn frame_in(&mut self, ui: &mut Ui, area: Rect, keys: PanelKeys) -> Option<String> {
        ui.painter.fill_rect(area, ui.theme.viewport_bg);

        // Snapshot the shared state for this frame to keep the lock brief.
        let (logs, entities, connected, finished) = {
            let guard = self.state.lock().expect("logger state poisoned");
            (
                guard
                    .logs
                    .iter()
                    .map(|line| (line.level.clone(), line.message.clone()))
                    .collect::<Vec<_>>(),
                guard.entities.clone(),
                guard.connected,
                guard.finished,
            )
        };
        let needle = self.filter.trim().to_lowercase();
        let logs: Vec<(String, String)> = if needle.is_empty() {
            logs
        } else {
            logs.into_iter()
                .filter(|(_, message)| message.to_lowercase().contains(&needle))
                .collect()
        };
        if self
            .line_selection
            .is_some_and(|(a, b)| a.max(b) >= logs.len())
        {
            self.line_selection = None;
        }

        let mut copied = self.draw_header(ui, area, connected, finished, entities.len(), &logs);

        let body_top = area.y + HEADER_H;
        let body_h = (area.bottom() - body_top).max(0.0);
        // The console is what people read most, so it takes the larger share.
        let log_h = (body_h * 0.5).clamp(90.0_f32.min(body_h), (body_h - 80.0).max(90.0));
        let main_bottom = area.bottom() - log_h;
        let split = (area.x + area.w * 0.42).round();

        let tree_rect = Rect::new(area.x, body_top, split - area.x, main_bottom - body_top);
        let inspector_rect = Rect::new(
            split + 1.0,
            body_top,
            area.right() - split - 1.0,
            main_bottom - body_top,
        );
        let log_rect = Rect::new(area.x, main_bottom, area.w, log_h);

        self.draw_hierarchy(ui, tree_rect, &entities);
        self.draw_inspector(ui, inspector_rect, &entities);
        if let Some(text) = self.draw_console(ui, log_rect, &logs, keys) {
            copied = Some(text);
        }
        copied
    }

    fn draw_header(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        connected: bool,
        finished: bool,
        count: usize,
        logs: &[(String, String)],
    ) -> Option<String> {
        let bar = Rect::new(area.x, area.y, area.w, HEADER_H);
        ui.painter.fill_rect(bar, ui.theme.toolbar);
        let (status, color) = if finished {
            ("Game exited", ui.theme.text_dim)
        } else if connected {
            ("Connected", ui.theme.accent)
        } else {
            ("Waiting for game…", ui.theme.text_dim)
        };
        ui.painter
            .text_clipped(area.x + PAD, area.y + 8.0, status, TEXT, color, 130.0);
        ui.painter.text_clipped(
            area.x + 150.0,
            area.y + 8.0,
            &format!("{count} entities"),
            TEXT,
            ui.theme.text_dim,
            90.0,
        );

        let mut copied = None;
        let clear = Rect::new(area.right() - 76.0, area.y + 5.0, 68.0, HEADER_H - 10.0);
        if ui.button(clear, "Clear") {
            if let Ok(mut guard) = self.state.lock() {
                guard.clear_logs();
            }
            self.log_scroll = 0.0;
            self.log_follow = true;
            self.line_selection = None;
        }
        ui.tooltip(clear, "Clear the console");
        let copy = Rect::new(clear.x - 98.0, clear.y, 92.0, clear.h);
        let has_selection = self.line_selection.is_some();
        if ui.button(copy, if has_selection { "Copy lines" } else { "Copy all" }) {
            copied = Some(self.selected_text(logs).unwrap_or_else(|| join_lines(logs)));
        }
        ui.tooltip(copy, "Copy console text (Ctrl+C copies the selected lines)");
        let filter_w = (copy.x - area.x - 260.0).clamp(0.0, 260.0);
        if filter_w >= 80.0 {
            let filter = Rect::new(copy.x - filter_w - 6.0, clear.y, filter_w, clear.h);
            let response = ui.text_field("runtime_console_filter", filter, &self.filter);
            if response.changed {
                self.filter = response.text;
                self.line_selection = None;
                self.log_follow = true;
            }
            if self.filter.is_empty() && !ui.has_focus() {
                ui.painter.text_clipped(
                    filter.x + 6.0,
                    filter.y + 2.0,
                    "Filter console…",
                    TEXT,
                    ui.theme.text_dim,
                    filter.w - 12.0,
                );
            }
        }
        copied
    }

    fn selected_text(&self, logs: &[(String, String)]) -> Option<String> {
        let (a, b) = self.line_selection?;
        let (first, last) = (a.min(b), a.max(b));
        logs.get(first..=last).map(join_lines)
    }

    fn draw_hierarchy(&mut self, ui: &mut Ui, rect: Rect, entities: &[EntitySnapshot]) {
        ui.painter.fill_rect(rect, ui.theme.panel);
        ui.painter
            .fill_rect(Rect::new(rect.x, rect.y, rect.w, ROW_H), ui.theme.header);
        ui.label(rect.x + PAD, rect.y + 4.0, "Hierarchy", ui.theme.text_dim);

        let body = Rect::new(rect.x, rect.y + ROW_H, rect.w, (rect.h - ROW_H).max(0.0));
        let ordered = ordered_with_depth(entities);
        let content_h = ordered.len() as f32 * ROW_H;
        self.tree_scroll = apply_scroll(ui, body, self.tree_scroll, content_h);

        let clip = ui.painter.push_clip(body);
        let mut y = body.y - self.tree_scroll;
        for (index, depth) in ordered {
            let entity = &entities[index];
            if y + ROW_H >= body.y && y <= body.bottom() {
                let row = Rect::new(body.x, y, body.w, ROW_H);
                let label = if entity.name.is_empty() {
                    format!("Entity {}", entity.id)
                } else {
                    entity.name.clone()
                };
                let selected = self.selected == Some(entity.id);
                if ui.list_row(row, &label, selected, depth as f32 * 14.0) {
                    self.selected = Some(entity.id);
                }
            }
            y += ROW_H;
        }
        ui.painter.set_clip_raw(clip);
    }

    fn draw_inspector(&mut self, ui: &mut Ui, rect: Rect, entities: &[EntitySnapshot]) {
        ui.painter.fill_rect(rect, ui.theme.panel_alt);
        ui.painter
            .fill_rect(Rect::new(rect.x, rect.y, rect.w, ROW_H), ui.theme.header);
        ui.label(rect.x + PAD, rect.y + 4.0, "Inspector", ui.theme.text_dim);

        let body = Rect::new(rect.x, rect.y + ROW_H, rect.w, (rect.h - ROW_H).max(0.0));
        let Some(entity) = self
            .selected
            .and_then(|id| entities.iter().find(|e| e.id == id))
        else {
            ui.painter.text_clipped(
                body.x + PAD,
                body.y + 6.0,
                "Select an entity to inspect.",
                TEXT,
                ui.theme.text_dim,
                (body.w - PAD * 2.0).max(0.0),
            );
            return;
        };

        // Lay the inspector out into flat lines, then scroll/clip them.
        let mut lines: Vec<(String, bool)> = Vec::new();
        lines.push((
            if entity.name.is_empty() {
                format!("Entity {}", entity.id)
            } else {
                format!("{}  (id {})", entity.name, entity.id)
            },
            true,
        ));
        if entity.fields.is_empty() {
            // Compatibility with snapshots produced by older runtimes.
            lines.push((format!("x = {:.2}    y = {:.2}", entity.x, entity.y), false));
            lines.push((
                format!(
                    "rotation = {:.3}    scale = {:.3}",
                    entity.rotation, entity.scale
                ),
                false,
            ));
            lines.push((format!("enabled = {}", entity.enabled), false));
        } else {
            for (key, value) in &entity.fields {
                lines.push((format!("{key} = {value}"), false));
            }
        }
        for component in &entity.components {
            lines.push((String::new(), false));
            lines.push((component.name.clone(), true));
            for (key, value) in &component.fields {
                lines.push((format!("    {key} = {value}"), false));
            }
        }

        let content_h = lines.len() as f32 * ROW_H;
        self.inspector_scroll = apply_scroll(ui, body, self.inspector_scroll, content_h);
        let clip = ui.painter.push_clip(body);
        let mut y = body.y + 4.0 - self.inspector_scroll;
        for (text, header) in &lines {
            if y + ROW_H >= body.y && y <= body.bottom() && !text.is_empty() {
                let color = if *header {
                    ui.theme.text
                } else {
                    ui.theme.text_dim
                };
                ui.painter
                    .text_clipped(body.x + PAD, y, text, TEXT, color, body.w - PAD * 2.0);
            }
            y += ROW_H;
        }
        ui.painter.set_clip_raw(clip);
    }

    fn draw_console(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        logs: &[(String, String)],
        keys: PanelKeys,
    ) -> Option<String> {
        ui.painter.fill_rect(rect, ui.theme.panel);
        ui.painter
            .fill_rect(Rect::new(rect.x, rect.y, rect.w, ROW_H), ui.theme.header);
        ui.label(rect.x + PAD, rect.y + 4.0, "Console", ui.theme.text_dim);

        let body = Rect::new(rect.x, rect.y + ROW_H, rect.w, (rect.h - ROW_H).max(0.0));
        let content_h = logs.len() as f32 * LINE_H;
        let max_scroll = (content_h - body.h + 4.0).max(0.0);

        // Follow the tail unless the user scrolled up; any wheel input releases.
        if hovered(ui, body) && ui.input.scroll != 0.0 {
            self.log_scroll -= ui.input.scroll * LINE_H * 3.0;
            self.log_follow = false;
        }
        if self.log_follow {
            self.log_scroll = max_scroll;
        }
        self.log_scroll = self.log_scroll.clamp(0.0, max_scroll);
        if (self.log_scroll - max_scroll).abs() < 0.5 {
            self.log_follow = true;
        }

        // Line selection: click, Shift+click to extend, or drag across lines.
        let top = body.y + 2.0 - self.log_scroll;
        let line_at = |y: f32| {
            (!logs.is_empty()).then(|| (((y - top) / LINE_H).floor().max(0.0) as usize).min(logs.len() - 1))
        };
        if ui.input.mouse_pressed && hovered(ui, body) {
            if let Some(line) = line_at(ui.input.mouse_y) {
                self.line_selection = match self.line_selection {
                    Some((anchor, _)) if ui.input.shift => Some((anchor, line)),
                    _ => Some((line, line)),
                };
                self.selecting_lines = true;
            } else {
                self.line_selection = None;
            }
        }
        if self.selecting_lines {
            if ui.input.mouse_down {
                if let (Some((anchor, _)), Some(line)) = (self.line_selection, line_at(ui.input.mouse_y)) {
                    self.line_selection = Some((anchor, line));
                }
                ui.wants_redraw = true;
            } else {
                self.selecting_lines = false;
            }
        }
        if keys.select_all && !logs.is_empty() {
            self.line_selection = Some((0, logs.len() - 1));
        }

        let selection = self.line_selection.map(|(a, b)| (a.min(b), a.max(b)));
        let clip = ui.painter.push_clip(body);
        let mut y = top;
        for (index, (level, message)) in logs.iter().enumerate() {
            if y + LINE_H >= body.y && y <= body.bottom() {
                if selection.is_some_and(|(first, last)| (first..=last).contains(&index)) {
                    let accent = ui.theme.accent;
                    ui.painter.fill_rect(
                        Rect::new(body.x, y, body.w, LINE_H),
                        [accent[0], accent[1], accent[2], 70],
                    );
                }
                let color = match level.as_str() {
                    "error" => ui.theme.danger,
                    "warn" | "warning" => [230, 190, 90, 255],
                    _ => ui.theme.text,
                };
                ui.painter
                    .text_clipped(body.x + PAD, y, message, TEXT, color, body.w - PAD * 2.0);
            }
            y += LINE_H;
        }
        ui.painter.set_clip_raw(clip);

        if keys.copy {
            return Some(self.selected_text(logs).unwrap_or_else(|| join_lines(logs)));
        }
        None
    }
}

fn join_lines(logs: &[(String, String)]) -> String {
    logs.iter()
        .map(|(_, message)| message.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// True if the pointer is within `rect` this frame.
fn hovered(ui: &Ui, rect: Rect) -> bool {
    rect.contains(ui.input.mouse_x, ui.input.mouse_y)
}

/// Apply wheel scrolling to a panel and return the clamped offset.
fn apply_scroll(ui: &Ui, body: Rect, mut scroll: f32, content_h: f32) -> f32 {
    let max_scroll = (content_h - body.h).max(0.0);
    if hovered(ui, body) {
        scroll -= ui.input.scroll * ROW_H * 3.0;
    }
    scroll.clamp(0.0, max_scroll)
}

/// Flatten the snapshot into display order (`depth`-first from the roots) so the
/// hierarchy reads like a tree. Entities parented to the implicit root (`0`) or
/// to a missing parent are treated as top level.
fn ordered_with_depth(entities: &[EntitySnapshot]) -> Vec<(usize, usize)> {
    let index_by_id: HashMap<usize, usize> = entities
        .iter()
        .enumerate()
        .map(|(index, entity)| (entity.id, index))
        .collect();
    let mut children: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut roots: Vec<usize> = Vec::new();
    for (index, entity) in entities.iter().enumerate() {
        match entity.parent {
            Some(parent) if parent != 0 && index_by_id.contains_key(&parent) => {
                children.entry(parent).or_default().push(index);
            }
            _ => roots.push(index),
        }
    }

    let mut out = Vec::with_capacity(entities.len());
    let mut stack: Vec<(usize, usize)> = roots.into_iter().rev().map(|index| (index, 0)).collect();
    while let Some((index, depth)) = stack.pop() {
        out.push((index, depth));
        if let Some(kids) = children.get(&entities[index].id) {
            for &child in kids.iter().rev() {
                stack.push((child, depth + 1));
            }
        }
    }
    out
}
