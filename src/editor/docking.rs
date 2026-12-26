//! Where the Hierarchy, Inspector and Project panels are: docked at a side of
//! the window, floating over the scene, or in windows of their own.
//!
//! Panels are moved by their headers. [`arrange`] alone decides where docked
//! panels go, so the preview shown while one is dragged is where it lands.

use super::*;

/// Around the whole body, how close to an edge without panels docks one there.
const DOCK_EDGE: f32 = 56.0;
/// How far a header is dragged before its panel comes loose.
const TEAR_DISTANCE: f32 = 6.0;
const MIN_FLOAT: (f32, f32) = (180.0, 120.0);
/// How far outside and inside a floating panel its edges can be grabbed.
const EDGE_OUT: f32 = 5.0;
const EDGE_IN: f32 = 4.0;
const CORNER: f32 = 16.0;
/// The least a panel gets when it shares a dock.
const MIN_SHARED: f32 = 60.0;
const MIN_WINDOW: f32 = 200.0;
/// Below this width, the Project panel's buttons get a row of their own.
pub(super) const PROJECT_WIDE: f32 = 420.0;
/// Where the pointer is told to be for panels it isn't on.
const ELSEWHERE: f32 = -100_000.0;

/// A side of the window that panels dock at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Left,
    Right,
    Bottom,
}

impl Side {
    pub(super) const ALL: [Self; 3] = [Self::Left, Self::Right, Self::Bottom];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Panel {
    Hierarchy,
    Inspector,
    Project,
}

impl Panel {
    pub(super) const ALL: [Self; 3] = [Self::Hierarchy, Self::Inspector, Self::Project];

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Hierarchy => "Hierarchy",
            Self::Inspector => "Inspector",
            Self::Project => "Project",
        }
    }

    fn glyph(self) -> char {
        match self {
            Self::Hierarchy => icon::ACCOUNT_TREE,
            Self::Inspector => icon::TUNE,
            Self::Project => icon::FOLDER_OPEN,
        }
    }

    fn default_float(self) -> (f32, f32) {
        match self {
            Self::Hierarchy => (280.0, 420.0),
            Self::Inspector => (340.0, 480.0),
            Self::Project => (560.0, 300.0),
        }
    }
}

impl EditorWidget {
    pub(super) fn panel(self) -> Option<Panel> {
        match self {
            Self::Docs | Self::Plugin(_) => None,
            Self::Hierarchy => Some(Panel::Hierarchy),
            Self::Inspector => Some(Panel::Inspector),
            Self::Project => Some(Panel::Project),
        }
    }
}

/// What the layout remembers about one panel besides its side.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelPlace {
    pub floating: bool,
    /// Position and size while floating. No width means never floated.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Size relative to the panels docked at the same side.
    pub share: f32,
    /// Size of the panel's own window. No width means never opened.
    pub window_w: f32,
    pub window_h: f32,
}

impl Default for PanelPlace {
    fn default() -> Self {
        Self {
            floating: false,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            share: 1.0,
            window_w: 0.0,
            window_h: 0.0,
        }
    }
}

impl Layout {
    pub(super) fn place(&self, panel: Panel) -> &PanelPlace {
        match panel {
            Panel::Hierarchy => &self.hierarchy_place,
            Panel::Inspector => &self.inspector_place,
            Panel::Project => &self.project_place,
        }
    }

    pub(super) fn place_mut(&mut self, panel: Panel) -> &mut PanelPlace {
        match panel {
            Panel::Hierarchy => &mut self.hierarchy_place,
            Panel::Inspector => &mut self.inspector_place,
            Panel::Project => &mut self.project_place,
        }
    }

    pub(super) fn side(&self, panel: Panel) -> Side {
        match panel {
            Panel::Hierarchy => self.hierarchy_side,
            Panel::Inspector => self.inspector_side,
            Panel::Project => self.project_side,
        }
    }

    fn side_mut(&mut self, panel: Panel) -> &mut Side {
        match panel {
            Panel::Hierarchy => &mut self.hierarchy_side,
            Panel::Inspector => &mut self.inspector_side,
            Panel::Project => &mut self.project_side,
        }
    }

    pub(super) fn shown(&self, panel: Panel) -> bool {
        match panel {
            Panel::Hierarchy => self.show_hierarchy,
            Panel::Inspector => self.show_inspector,
            Panel::Project => self.show_project,
        }
    }

    pub(super) fn set_shown(&mut self, panel: Panel, shown: bool) {
        *match panel {
            Panel::Hierarchy => &mut self.show_hierarchy,
            Panel::Inspector => &mut self.show_inspector,
            Panel::Project => &mut self.show_project,
        } = shown;
    }

    /// In a window of its own.
    pub(super) fn undocked(&self, panel: Panel) -> bool {
        match panel {
            Panel::Hierarchy => self.undock_hierarchy,
            Panel::Inspector => self.undock_inspector,
            Panel::Project => self.undock_project,
        }
    }

    pub(super) fn set_undocked(&mut self, panel: Panel, undocked: bool) {
        *match panel {
            Panel::Hierarchy => &mut self.undock_hierarchy,
            Panel::Inspector => &mut self.undock_inspector,
            Panel::Project => &mut self.undock_project,
        } = undocked;
    }

    /// Panels docked at `side`, first to last.
    pub(super) fn docked_at(&self, side: Side) -> Vec<Panel> {
        let mut panels = Panel::ALL.to_vec();
        panels.retain(|&panel| {
            self.shown(panel)
                && !self.undocked(panel)
                && !self.place(panel).floating
                && self.side(panel) == side
        });
        panels.sort_by_key(|&panel| self.panel_order.iter().position(|&other| other == panel));
        panels
    }

    fn floats(&self, panel: Panel) -> bool {
        self.shown(panel) && !self.undocked(panel) && self.place(panel).floating
    }

    /// Dock `panel` at `side`, before the panel that is at `index` there.
    pub(super) fn dock(&mut self, panel: Panel, side: Side, index: usize) {
        self.set_shown(panel, true);
        self.set_undocked(panel, false);
        // Out of its old dock before looking at the new one.
        self.place_mut(panel).floating = true;
        let others = self.docked_at(side);
        let shares: f32 = others.iter().map(|&other| self.share(other)).sum();
        let share = if others.is_empty() { 1.0 } else { shares / others.len() as f32 };
        let mut order = Vec::new();
        for &known in self.panel_order.iter().chain(&Panel::ALL) {
            if known != panel && !order.contains(&known) {
                order.push(known);
            }
        }
        let at = match others.get(index) {
            Some(next) => order.iter().position(|other| other == next),
            None => others
                .last()
                .and_then(|last| order.iter().position(|other| other == last))
                .map(|at| at + 1),
        };
        order.insert(at.unwrap_or(order.len()), panel);
        self.panel_order = order;
        *self.side_mut(panel) = side;
        let place = self.place_mut(panel);
        place.floating = false;
        place.share = share;
    }

    fn share(&self, panel: Panel) -> f32 {
        let share = self.place(panel).share;
        if share.is_finite() { share.clamp(0.01, 100.0) } else { 1.0 }
    }

    /// Panels, their sides and sizes as they were at first.
    pub(super) fn reset_panels(&mut self) {
        let fresh = Layout::default();
        self.left_w = fresh.left_w;
        self.right_w = fresh.right_w;
        self.bin_h = fresh.bin_h;
        self.panel_order = fresh.panel_order.clone();
        for panel in Panel::ALL {
            *self.side_mut(panel) = fresh.side(panel);
            *self.place_mut(panel) = fresh.place(panel).clone();
            self.set_shown(panel, true);
            self.set_undocked(panel, false);
        }
    }
}

/// Where docked panels and the scene view are in the window.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Docks {
    pub(super) body: Rect,
    pub(super) left: Rect,
    pub(super) right: Rect,
    pub(super) bottom: Rect,
    pub(super) viewport: Rect,
    pub(super) panels: Vec<(Side, Panel, Rect)>,
}

impl Docks {
    pub(super) fn area(&self, side: Side) -> Rect {
        match side {
            Side::Left => self.left,
            Side::Right => self.right,
            Side::Bottom => self.bottom,
        }
    }

    pub(super) fn at(&self, side: Side) -> impl Iterator<Item = (Panel, Rect)> + '_ {
        self.panels
            .iter()
            .filter(move |(at, ..)| *at == side)
            .map(|&(_, panel, rect)| (panel, rect))
    }

    fn rect(&self, panel: Panel) -> Option<Rect> {
        self.panels.iter().find(|(_, other, _)| *other == panel).map(|&(.., rect)| rect)
    }
}

/// Lay out the docked panels in `body`. `reveal` is how far open the left,
/// right and bottom docks are.
pub(super) fn arrange(layout: &Layout, body: Rect, reveal: [f32; 3]) -> Docks {
    let docked = Side::ALL.map(|side| layout.docked_at(side));
    let gap = SPLIT_HALF * 2.0;
    let mut bottom_h = 0.0;
    if !docked[2].is_empty() {
        bottom_h = clamp_range(layout.bin_h, HEADER_H, (body.h - 120.0).max(0.0)) * reveal[2];
    }
    let bottom_gap = if bottom_h > 0.0 { gap } else { 0.0 };
    let upper_h = (body.h - bottom_h - bottom_gap).max(0.0);

    let max_col = (body.w - MIN_VIEWPORT_W).max(0.0);
    let width = |wanted: f32, panels: &[Panel]| {
        if panels.is_empty() {
            0.0
        } else {
            clamp_range(wanted, MIN_PANEL_W.min(max_col), (max_col * 0.6).max(0.0))
        }
    };
    let mut left_w = width(layout.left_w, &docked[0]);
    let mut right_w = width(layout.right_w, &docked[1]);
    if left_w + right_w > max_col {
        let scale = max_col / (left_w + right_w);
        left_w *= scale;
        right_w *= scale;
    }
    left_w *= reveal[0];
    right_w *= reveal[1];

    let mut docks = Docks {
        body,
        left: Rect::new(body.x, body.y, left_w, upper_h),
        right: Rect::new(body.right() - right_w, body.y, right_w, upper_h),
        bottom: Rect::new(body.x, body.y + upper_h + bottom_gap, body.w, bottom_h),
        viewport: Rect::new(body.x + left_w, body.y, (body.w - left_w - right_w).max(0.0), upper_h),
        panels: Vec::new(),
    };
    for (side, panels) in Side::ALL.into_iter().zip(&docked) {
        let area = docks.area(side);
        let sideways = side == Side::Bottom;
        let length = if sideways { area.w } else { area.h };
        let room = (length - gap * panels.len().saturating_sub(1) as f32).max(0.0);
        let total: f32 = panels.iter().map(|&panel| layout.share(panel)).sum();
        // Every panel keeps a usable piece, and shares divide the rest.
        let least = MIN_SHARED.min(room / panels.len().max(1) as f32);
        let wanted: Vec<f32> = panels.iter().map(|&p| (room * layout.share(p) / total).max(least)).collect();
        let over: f32 = wanted.iter().sum::<f32>() - room;
        let spare: f32 = wanted.iter().map(|size| size - least).sum();
        let mut from = 0.0f32;
        for (index, &panel) in panels.iter().enumerate() {
            let cut = if spare > 0.0 { over * (wanted[index] - least) / spare } else { 0.0 };
            let start = from.round();
            let end = if index + 1 == panels.len() { length } else { (from + wanted[index] - cut).round() };
            from += wanted[index] - cut + gap;
            let size = (end - start).max(0.0);
            let rect = if sideways {
                Rect::new(area.x + start, area.y, size, area.h)
            } else {
                Rect::new(area.x, area.y + start, area.w, size)
            };
            docks.panels.push((side, panel, rect));
        }
    }
    docks
}

/// Which dock, and which place in it, a panel let go at `pointer` goes to.
fn dock_target(docks: &Docks, pointer: (f32, f32)) -> Option<(Side, usize)> {
    let (x, y) = pointer;
    for side in Side::ALL {
        if !docks.area(side).contains(x, y) || docks.at(side).next().is_none() {
            continue;
        }
        let index = docks
            .at(side)
            .filter(|(_, rect)| match side {
                Side::Bottom => x > rect.x + rect.w * 0.5,
                _ => y > rect.y + rect.h * 0.5,
            })
            .count();
        return Some((side, index));
    }
    let body = docks.body;
    // The toolbar and status bar count as past the edge.
    let from_edge = [x - body.x, body.right() - x, body.bottom() - y];
    Side::ALL
        .into_iter()
        .zip(from_edge)
        .filter(|&(side, distance)| distance < DOCK_EDGE && docks.at(side).next().is_none())
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(side, _)| (side, 0))
}

/// A boundary that can be dragged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Splitter {
    Dock(Side),
    /// After the panel with this index at a side.
    Between(Side, usize),
}

/// What the pointer holds.
#[derive(Clone, Debug)]
enum Held {
    /// Pressed on a header, maybe about to be dragged.
    Header { panel: Panel, from: (f32, f32), offset: (f32, f32) },
    Moving { panel: Panel, offset: (f32, f32), before: Box<Layout> },
    /// Resizing a floating panel. `edges` are -1, 0 or 1 across and down.
    Resizing { panel: Panel, edges: (i8, i8), from: (f32, f32), rect: Rect, before: Box<Layout> },
    /// One boundary, or two where they meet, with the pointer's offsets.
    Splitters(Vec<(Splitter, f32)>),
}

/// The docking state that isn't saved.
#[derive(Default)]
pub(super) struct Docking {
    held: Option<Held>,
    /// Floating panels, front last.
    stack: Vec<Panel>,
    /// The layer that a held button belongs to; `None` inside is the docks.
    captured: Option<Option<Panel>>,
    target: Option<(Side, usize)>,
    pub(super) cursor: winit::window::CursorIcon,
    /// The window without its bars.
    body: Rect,
    /// Where the pointer really is, also for panels it isn't on.
    pub(super) pointer: (f32, f32),
}

impl EditorApp {
    pub(crate) fn cursor_icon(&self) -> winit::window::CursorIcon {
        self.docking.cursor
    }

    /// The size a panel's own window opens with.
    pub(crate) fn widget_window_size(&self, widget: EditorWidget) -> (f32, f32) {
        if let EditorWidget::Plugin(id) = widget {
            return self.plugin_panel_size(id);
        }
        let saved = widget.panel().map(|panel| self.config.layout.place(panel));
        saved.filter(|place| place.window_w >= 1.0 && place.window_h >= 1.0).map_or((420.0, 620.0), |place| {
            (place.window_w.clamp(MIN_WINDOW, 8192.0), place.window_h.clamp(MIN_WINDOW, 8192.0))
        })
    }

    pub(crate) fn widget_window_resized(&mut self, widget: EditorWidget, w: f32, h: f32) {
        if let EditorWidget::Plugin(id) = widget {
            self.plugin_panel_resized(id, w, h);
            return;
        }
        let Some(panel) = widget.panel() else {
            return;
        };
        let place = self.config.layout.place_mut(panel);
        if w >= 1.0 && h >= 1.0 && (place.window_w, place.window_h) != (w, h) {
            (place.window_w, place.window_h) = (w, h);
            self.dirty = true;
        }
    }

    /// Follow what the pointer holds. Runs before the frame's shortcuts, so
    /// Escape puts a dragged panel back instead of clearing the selection.
    pub(super) fn follow_docking(&mut self, ui: &mut Ui, body: Rect) {
        let pointer = (ui.input.mouse_x, ui.input.mouse_y);
        self.docking.pointer = pointer;
        self.docking.body = body;
        self.docking.cursor = Default::default();
        self.docking.target = None;
        let Some(held) = self.docking.held.take() else {
            return;
        };
        ui.wants_redraw = true;
        if ui.input.escape
            && let Held::Moving { before, .. } | Held::Resizing { before, .. } = held
        {
            self.config.layout = *before;
            ui.input.escape = false;
            return;
        }
        let down = ui.input.mouse_down;
        match held {
            Held::Header { panel, from, offset } => {
                let far = (pointer.0 - from.0).hypot(pointer.1 - from.1) >= TEAR_DISTANCE;
                if far && down {
                    let before = Box::new(self.config.layout.clone());
                    let mut offset = offset;
                    if !self.config.layout.place(panel).floating {
                        let (w, _) = self.float_size(panel, body);
                        // Held by the title, whatever the new width.
                        offset.0 = offset.0.min(w - 90.0).max(8.0);
                        self.float_panel(panel);
                    }
                    self.move_float(panel, pointer, offset, body);
                    self.docking.held = Some(Held::Moving { panel, offset, before });
                } else if down {
                    self.docking.held = Some(Held::Header { panel, from, offset });
                }
            }
            Held::Moving { panel, offset, before } => {
                self.move_float(panel, pointer, offset, body);
                let docks = arrange(&self.config.layout, body, [1.0; 3]);
                // Ctrl keeps the panel floating anywhere.
                let target = dock_target(&docks, pointer).filter(|_| !ui.input.ctrl);
                if down {
                    self.docking.cursor = winit::window::CursorIcon::Grabbing;
                    self.docking.target = target;
                    self.docking.held = Some(Held::Moving { panel, offset, before });
                } else {
                    if let Some((side, index)) = target {
                        self.config.layout.dock(panel, side, index);
                    }
                    self.dirty = true;
                }
            }
            Held::Resizing { panel, edges, from, rect, before } => {
                let mut next = rect;
                let (dx, dy) = (pointer.0 - from.0, pointer.1 - from.1);
                let least = (MIN_FLOAT.0.min(body.w), MIN_FLOAT.1.min(body.h));
                match edges.0 {
                    -1 => {
                        next.x = clamp_range(rect.x + dx, body.x, rect.right() - least.0);
                        next.w = rect.right() - next.x;
                    }
                    1 => next.w = clamp_range(rect.w + dx, least.0, body.right() - rect.x),
                    _ => {}
                }
                match edges.1 {
                    -1 => {
                        next.y = clamp_range(rect.y + dy, body.y, rect.bottom() - least.1);
                        next.h = rect.bottom() - next.y;
                    }
                    1 => next.h = clamp_range(rect.h + dy, least.1, body.bottom() - rect.y),
                    _ => {}
                }
                self.set_float_rect(panel, next);
                self.docking.cursor = edge_cursor(edges);
                if down {
                    self.docking.held = Some(Held::Resizing { panel, edges, from, rect, before });
                } else {
                    self.dirty = true;
                }
            }
            Held::Splitters(held) => {
                for &(splitter, offset) in &held {
                    self.drag_splitter(splitter, pointer, offset, body);
                }
                self.docking.cursor = splitter_cursor(held.iter().map(|(splitter, _)| *splitter));
                if down {
                    self.docking.held = Some(Held::Splitters(held));
                } else {
                    self.dirty = true;
                }
            }
        }
    }

    fn set_float_rect(&mut self, panel: Panel, rect: Rect) {
        let place = self.config.layout.place_mut(panel);
        (place.x, place.y, place.w, place.h) = (rect.x, rect.y, rect.w, rect.h);
    }

    fn move_float(&mut self, panel: Panel, pointer: (f32, f32), offset: (f32, f32), body: Rect) {
        let place = self.config.layout.place_mut(panel);
        place.x = pointer.0 - offset.0;
        place.y = pointer.1 - offset.1;
        let rect = self.float_rect(panel, body);
        self.set_float_rect(panel, rect);
    }

    fn float_size(&self, panel: Panel, body: Rect) -> (f32, f32) {
        let place = self.config.layout.place(panel);
        let (w, h) = if place.w >= 1.0 && place.h >= 1.0 { (place.w, place.h) } else { panel.default_float() };
        (
            clamp_range(w, MIN_FLOAT.0.min(body.w), body.w),
            clamp_range(h, MIN_FLOAT.1.min(body.h), body.h),
        )
    }

    /// Where a floating panel is drawn: always fully inside the window.
    pub(super) fn float_rect(&self, panel: Panel, body: Rect) -> Rect {
        let place = self.config.layout.place(panel);
        let (w, h) = self.float_size(panel, body);
        Rect::new(
            clamp_range(place.x, body.x, body.right() - w).round(),
            clamp_range(place.y, body.y, body.bottom() - h).round(),
            w,
            h,
        )
    }

    /// Lift `panel` out of its dock, over the scene.
    pub(super) fn float_panel(&mut self, panel: Panel) {
        let body = self.docking.body;
        let docks = arrange(&self.config.layout, body, [1.0; 3]);
        let (w, h) = self.float_size(panel, body);
        let place = self.config.layout.place(panel);
        // Back where it last floated, or beside its dock the first time.
        let (x, y) = if place.w >= 1.0 {
            (place.x, place.y)
        } else {
            let view = docks.viewport;
            let step = 24.0 * (1.0 + Panel::ALL.iter().filter(|&&other| self.config.layout.floats(other)).count() as f32);
            match self.config.layout.side(panel) {
                Side::Left => (view.x + step, view.y + step),
                Side::Right => (view.right() - w - step, view.y + step),
                Side::Bottom => (view.x + (view.w - w) * 0.5, view.bottom() - h - step),
            }
        };
        let layout = &mut self.config.layout;
        layout.set_shown(panel, true);
        layout.set_undocked(panel, false);
        layout.place_mut(panel).floating = true;
        self.set_float_rect(panel, Rect::new(x, y, w, h));
        let rect = self.float_rect(panel, body);
        self.set_float_rect(panel, rect);
        self.raise(panel);
        self.dirty = true;
    }

    /// Float a docked panel, or dock a floating one where it was docked.
    pub(super) fn toggle_float(&mut self, panel: Panel) {
        if self.config.layout.place(panel).floating {
            let side = self.config.layout.side(panel);
            self.dock_panel(panel, side);
        } else {
            self.float_panel(panel);
        }
    }

    pub(super) fn dock_panel(&mut self, panel: Panel, side: Side) {
        self.config.layout.dock(panel, side, usize::MAX);
        self.dirty = true;
    }

    fn raise(&mut self, panel: Panel) {
        self.docking.stack.retain(|&other| other != panel);
        self.docking.stack.push(panel);
    }

    /// Floating panels and where they are, front last.
    fn floating_panels(&self, body: Rect) -> Vec<(Panel, Rect)> {
        if self.maximize_view {
            return Vec::new();
        }
        let mut panels = Panel::ALL.to_vec();
        panels.retain(|&panel| self.config.layout.floats(panel));
        panels.sort_by_key(|&panel| self.docking.stack.iter().position(|&other| other == panel));
        panels.into_iter().map(|panel| (panel, self.float_rect(panel, body))).collect()
    }

    /// The floating panel that gets the pointer, or none when the docks and
    /// the scene do. A held button stays with where it was pressed, unless it
    /// carries something to drop.
    fn pointer_layer(&mut self, ui: &Ui, floats: &[(Panel, Rect)]) -> Option<Panel> {
        if let Some(Held::Moving { panel, .. } | Held::Resizing { panel, .. }) = self.docking.held {
            return Some(panel);
        }
        let input = &ui.input;
        let under = floats
            .iter()
            .rev()
            .find(|(_, rect)| rect.shrink(-EDGE_OUT).contains(input.mouse_x, input.mouse_y))
            .map(|&(panel, _)| panel);
        if self.is_dragging_item() {
            self.docking.captured = None;
            return under;
        }
        let held = input.mouse_down || input.right_down || input.middle_down;
        let layer = match self.docking.captured {
            // A layer that was closed while held can't keep the pointer.
            Some(layer) if layer.is_none_or(|panel| floats.iter().any(|&(other, _)| other == panel)) => layer,
            _ => under,
        };
        self.docking.captured = held.then_some(layer);
        layer
    }

    /// Draw the scene view and every panel in this window.
    pub(super) fn draw_docks(&mut self, ui: &mut Ui, body: Rect) {
        // Shown sides slide open; maximizing hides all of them.
        let hidden = self.maximize_view.then(|| {
            let mut layout = self.config.layout.clone();
            for panel in Panel::ALL {
                layout.set_shown(panel, false);
            }
            layout
        });
        let layout = hidden.as_ref().unwrap_or(&self.config.layout);
        let open = Side::ALL.map(|side| !layout.docked_at(side).is_empty());
        let reveal = [0, 1, 2].map(|slot| self.panel_reveal_factor(ui, slot, open[slot]));
        self.panels_shown = Some(self.panels_shown_next);
        let layout = hidden.as_ref().unwrap_or(&self.config.layout);
        let docks = arrange(layout, body, reveal);
        let floats = self.floating_panels(body);

        let pointer = (ui.input.mouse_x, ui.input.mouse_y);
        let (scroll, trackpad, pinch) = (ui.input.scroll, ui.input.trackpad, ui.input.pinch);
        let pressed = ui.input.mouse_pressed;
        let layer = self.pointer_layer(ui, &floats);
        let point = |ui: &mut Ui, here: bool| {
            (ui.input.mouse_x, ui.input.mouse_y) = if here { pointer } else { (ELSEWHERE, ELSEWHERE) };
            (ui.input.scroll, ui.input.trackpad, ui.input.pinch) = (scroll, trackpad, pinch);
            if !here {
                ui.input.clear_scroll();
            }
        };

        point(ui, layer.is_none());
        // Boundaries first, so a press on one never reaches the panels.
        if self.splitters(ui, &docks) {
            ui.input.mouse_pressed = false;
        }
        self.viewport(ui, docks.viewport);
        for &(_, panel, rect) in &docks.panels {
            self.render_panel(ui, rect, panel);
        }
        self.draw_splitters(ui, &docks);
        ui.input.mouse_pressed = pressed;

        for (panel, rect) in floats {
            let here = layer == Some(panel);
            point(ui, here);
            if here && (ui.input.mouse_pressed || ui.input.right_pressed) {
                self.raise(panel);
            }
            if here && self.docking.held.is_none() {
                self.grab_float_edge(ui, panel, rect);
            }
            for (grow, alpha) in [(5.0, 24), (3.0, 34), (1.0, 60)] {
                ui.painter.fill_round_rect(
                    Rect::new(rect.x - grow, rect.y - grow + 3.0, rect.w + grow * 2.0, rect.h + grow * 2.0),
                    5.0 + grow,
                    [0, 0, 0, alpha],
                );
            }
            // See through a panel to where it is about to dock.
            let moving = matches!(self.docking.held, Some(Held::Moving { panel: held, .. }) if held == panel);
            let fade = ui.painter.fade();
            if moving && self.docking.target.is_some() {
                ui.painter.set_fade(fade * 0.6);
            }
            self.render_panel(ui, rect, panel);
            ui.painter.set_fade(fade);
            if here || moving {
                ui.painter.stroke_rect(rect, ui::mix_rgba(self.config.theme.border, self.config.theme.accent, 0.7));
            }
            ui.input.mouse_pressed = pressed;
        }
        point(ui, true);

        // On top, since the dragged panel covers most of where it goes.
        if let Some(preview) = self.dock_preview(body) {
            let accent = self.config.theme.accent;
            ui.painter.fill_round_rect(preview.shrink(2.0), 5.0, ui::with_alpha_scaled(accent, 0.28));
            ui.painter.stroke_round_rect(preview.shrink(2.0), 5.0, accent);
        }
    }

    fn dock_preview(&self, body: Rect) -> Option<Rect> {
        let (side, index) = self.docking.target?;
        let Some(Held::Moving { panel, .. }) = self.docking.held else {
            return None;
        };
        let mut layout = self.config.layout.clone();
        layout.dock(panel, side, index);
        arrange(&layout, body, [1.0; 3]).rect(panel)
    }

    /// Show the pointer over a floating panel's edge, and start a resize.
    fn grab_float_edge(&mut self, ui: &mut Ui, panel: Panel, rect: Rect) {
        let (x, y) = (ui.input.mouse_x, ui.input.mouse_y);
        if self.popup.is_some() || rect.shrink(EDGE_IN).contains(x, y) || ui.input.right_down || ui.input.middle_down {
            return;
        }
        let near = |at: f32, from: f32, to: f32, reach: f32| -> i8 {
            if at < from + reach {
                -1
            } else if at > to - reach {
                1
            } else {
                0
            }
        };
        let mut edges = (near(x, rect.x, rect.right(), EDGE_IN), near(y, rect.y, rect.bottom(), EDGE_IN));
        // Corners reach further along both edges.
        if edges.1 != 0 && edges.0 == 0 {
            edges.0 = near(x, rect.x, rect.right(), CORNER);
        } else if edges.0 != 0 && edges.1 == 0 {
            edges.1 = near(y, rect.y, rect.bottom(), CORNER);
        }
        if ui.input.mouse_pressed {
            let before = Box::new(self.config.layout.clone());
            self.docking.held = Some(Held::Resizing { panel, edges, from: (x, y), rect, before });
            ui.input.mouse_pressed = false;
        }
        if !ui.input.mouse_down || self.docking.held.is_some() {
            self.docking.cursor = edge_cursor(edges);
        }
    }

    // ---- Splitters ---------------------------------------------------------

    /// The area that grabs each boundary, and the position it is at.
    fn splitter_areas(docks: &Docks) -> Vec<(Splitter, Rect, f32)> {
        let mut areas = Vec::new();
        for side in Side::ALL {
            let area = docks.area(side);
            if docks.at(side).next().is_none() {
                continue;
            }
            // Wider towards the scene, clear of the panel's scroll bar.
            areas.push(match side {
                Side::Left => (Splitter::Dock(side), Rect::new(area.right() - 3.0, area.y, 11.0, area.h), area.right()),
                Side::Right => (Splitter::Dock(side), Rect::new(area.x - 8.0, area.y, 11.0, area.h), area.x),
                Side::Bottom => {
                    let y = area.y - SPLIT_HALF * 2.0;
                    (Splitter::Dock(side), Rect::new(area.x, y - 3.0, area.w, SPLIT_HALF * 2.0 + 4.0), y)
                }
            });
            let rects: Vec<Rect> = docks.at(side).map(|(_, rect)| rect).collect();
            for (index, pair) in rects.windows(2).enumerate() {
                let gap = if side == Side::Bottom {
                    (Rect::new(pair[0].right() - 1.0, area.y, pair[1].x - pair[0].right() + 2.0, area.h), pair[0].right())
                } else {
                    (Rect::new(area.x, pair[0].bottom() - 1.0, area.w, pair[1].y - pair[0].bottom() + 2.0), pair[0].bottom())
                };
                areas.push((Splitter::Between(side, index), gap.0, gap.1));
            }
        }
        areas
    }

    fn splitter_upright(splitter: Splitter) -> bool {
        matches!(
            splitter,
            Splitter::Dock(Side::Left | Side::Right) | Splitter::Between(Side::Bottom, _)
        )
    }

    /// Boundaries under the pointer: two where an upright one meets a level one.
    fn hot_splitters(docks: &Docks, x: f32, y: f32) -> Vec<(Splitter, f32)> {
        let areas = Self::splitter_areas(docks);
        if !areas.iter().any(|(_, area, _)| area.contains(x, y)) {
            return Vec::new();
        }
        let mut hot: Vec<(Splitter, f32)> = Vec::new();
        for (splitter, area, at) in areas {
            let upright = Self::splitter_upright(splitter);
            // Lines reach a little past their ends, to where they meet.
            let reach = if upright {
                Rect::new(area.x, area.y - 8.0, area.w, area.h + 16.0)
            } else {
                Rect::new(area.x - 8.0, area.y, area.w + 16.0, area.h)
            };
            if reach.contains(x, y) && !hot.iter().any(|&(other, _)| Self::splitter_upright(other) == upright) {
                hot.push((splitter, if upright { x - at } else { y - at }));
            }
        }
        hot
    }

    /// Returns whether a boundary has the pointer's press.
    fn splitters(&mut self, ui: &mut Ui, docks: &Docks) -> bool {
        if self.docking.held.is_some() {
            return matches!(self.docking.held, Some(Held::Splitters(_)));
        }
        let busy = ui.input.mouse_down && !ui.input.mouse_pressed || ui.input.right_down || ui.input.middle_down;
        if busy || self.popup.is_some() {
            return false;
        }
        let hot = Self::hot_splitters(docks, ui.input.mouse_x, ui.input.mouse_y);
        if hot.is_empty() {
            return false;
        }
        self.docking.cursor = splitter_cursor(hot.iter().map(|(splitter, _)| *splitter));
        if !ui.input.mouse_pressed {
            return false;
        }
        if ui.input.double_click {
            for (splitter, _) in hot {
                self.reset_splitter(splitter);
            }
            self.dirty = true;
        } else {
            // Start from what is on screen: a small window may show less than
            // the saved sizes.
            let layout = &mut self.config.layout;
            if docks.left.w > 0.0 {
                layout.left_w = docks.left.w;
            }
            if docks.right.w > 0.0 {
                layout.right_w = docks.right.w;
            }
            if docks.bottom.h > 0.0 {
                layout.bin_h = docks.bottom.h;
            }
            self.docking.held = Some(Held::Splitters(hot));
        }
        ui.wants_redraw = true;
        true
    }

    fn reset_splitter(&mut self, splitter: Splitter) {
        let fresh = Layout::default();
        let layout = &mut self.config.layout;
        match splitter {
            Splitter::Dock(Side::Left) => layout.left_w = fresh.left_w,
            Splitter::Dock(Side::Right) => layout.right_w = fresh.right_w,
            Splitter::Dock(Side::Bottom) => layout.bin_h = fresh.bin_h,
            Splitter::Between(side, _) => {
                for panel in layout.docked_at(side) {
                    layout.place_mut(panel).share = 1.0;
                }
            }
        }
    }

    fn drag_splitter(&mut self, splitter: Splitter, pointer: (f32, f32), offset: f32, body: Rect) {
        let docks = arrange(&self.config.layout, body, [1.0; 3]);
        let layout = &mut self.config.layout;
        let max_col = (body.w - MIN_VIEWPORT_W).max(0.0);
        // The other column keeps its width.
        let widest = |other: f32| (max_col * 0.6).min(max_col - other).max(MIN_PANEL_W);
        let (x, y) = (pointer.0 - offset, pointer.1 - offset);
        match splitter {
            Splitter::Dock(Side::Left) => {
                layout.left_w = clamp_range(x - body.x, MIN_PANEL_W, widest(docks.right.w));
            }
            Splitter::Dock(Side::Right) => {
                layout.right_w = clamp_range(body.right() - x, MIN_PANEL_W, widest(docks.left.w));
            }
            Splitter::Dock(Side::Bottom) => {
                let height = body.bottom() - y - SPLIT_HALF * 2.0;
                layout.bin_h = clamp_range(height, HEADER_H, (body.h - 120.0).max(HEADER_H));
            }
            Splitter::Between(side, index) => {
                let panels: Vec<(Panel, Rect)> = docks.at(side).collect();
                let Some(&[(_, before), (_, after)]) = panels.get(index..index + 2) else {
                    return;
                };
                let sideways = side == Side::Bottom;
                let size = |rect: Rect| if sideways { rect.w } else { rect.h };
                let both = size(before) + size(after);
                let first = if sideways { x - before.x } else { y - before.y };
                let first = clamp_range(first, MIN_SHARED.min(both * 0.5), (both - MIN_SHARED).max(both * 0.5));
                // Shares become sizes, so panels further along stay put.
                for (at, &(panel, rect)) in panels.iter().enumerate() {
                    let new = if at == index {
                        first
                    } else if at == index + 1 {
                        both - first
                    } else {
                        size(rect)
                    };
                    let length: f32 = panels.iter().map(|&(_, rect)| size(rect)).sum();
                    layout.place_mut(panel).share = new / length.max(1.0) * panels.len() as f32;
                }
            }
        }
    }

    /// Boundaries glow in as the pointer reaches them and widen while held.
    fn draw_splitters(&mut self, ui: &mut Ui, docks: &Docks) {
        let theme = self.config.theme.clone();
        let held: Vec<Splitter> = match &self.docking.held {
            Some(Held::Splitters(held)) => held.iter().map(|(splitter, _)| *splitter).collect(),
            _ => Vec::new(),
        };
        let free = self.docking.held.is_none() && self.popup.is_none() && !ui.input.mouse_down;
        let hot: Vec<Splitter> = Self::hot_splitters(docks, ui.input.mouse_x, ui.input.mouse_y)
            .into_iter()
            .map(|(splitter, _)| splitter)
            .filter(|_| free)
            .collect();
        for (splitter, area, at) in Self::splitter_areas(docks) {
            let active = held.contains(&splitter);
            let key = ui::motion::key("splitter", &format!("{splitter:?}"), 0.0, 0.0);
            let lit = ui.animate(key, (active || hot.contains(&splitter)) as u8 as f32, 0.0);
            let grow = 1.0 + ui.animate(key ^ 1, active as u8 as f32, 0.0);
            let color = ui::mix_rgba(theme.splitter, theme.splitter_hover, lit);
            // Between two panels the line runs down the middle of the gap.
            let at = match splitter {
                Splitter::Dock(Side::Left | Side::Right) => at,
                _ => at + SPLIT_HALF,
            };
            let upright = Self::splitter_upright(splitter);
            let line = if upright {
                Rect::new(at - grow, area.y, grow * 2.0, area.h)
            } else {
                Rect::new(area.x, at - grow, area.w, grow * 2.0)
            };
            ui.painter.fill_rect(line, color);
            // A handle in the middle shows that the line can be dragged.
            let (cx, cy) = (line.x + line.w * 0.5, line.y + line.h * 0.5);
            let (long, thick) = (28.0 + 12.0 * lit, 4.0 + grow - 1.0);
            let grip = if upright {
                Rect::new(cx - thick * 0.5, cy - long * 0.5, thick, long)
            } else {
                Rect::new(cx - long * 0.5, cy - thick * 0.5, long, thick)
            };
            let idle = ui::mix_rgba(theme.splitter, theme.text_dim, 0.45);
            ui.painter.fill_round_rect(grip, 2.0, ui::mix_rgba(idle, theme.splitter_hover, lit));
        }
    }

    // ---- Headers -----------------------------------------------------------

    /// Draw a panel's header, whose empty part moves the panel. `tools_w` is
    /// kept clear for the panel's own buttons, left of the usual ones. Returns
    /// where those start.
    pub(super) fn panel_header(&mut self, ui: &mut Ui, area: Rect, panel: Panel, title_w: f32, tools_w: f32) -> f32 {
        let theme = self.config.theme.clone();
        let header = Rect::new(area.x, area.y, area.w, HEADER_H);
        ui.painter.fill_rect(header, theme.header);
        let mid = area.y + HEADER_H / 2.0;
        ui.icon(area.x + 16.0, mid, panel.glyph(), 16.0, theme.text);
        let name = panel.title();
        ui.painter.text_clipped(area.x + 30.0, mid - 7.0, name, 14.0, theme.text, title_w.max(0.0));

        let own_window = self.config.layout.undocked(panel);
        let floating = self.config.layout.place(panel).floating;
        let mut x = area.right() - 2.0;
        let mut button = |ui: &mut Ui, glyph: char, tip: &str| {
            x -= 24.0;
            let rect = Rect::new(x, area.y + 3.0, 20.0, HEADER_H - 6.0);
            ui.tooltip(rect, tip);
            ui.icon_toggle(rect, glyph, false, theme.text_dim)
        };
        if own_window {
            // The window has its own close button and title bar.
            if button(ui, icon::DOCK, "Put back in the main window") {
                self.config.layout.set_undocked(panel, false);
                self.dirty = true;
            }
            return x;
        }
        let mut action = None;
        if button(ui, icon::CLOSE, "Close panel") {
            action = Some(Action::ClosePanel(panel));
        }
        if button(ui, icon::OPEN_IN_NEW, "Open in its own window") {
            action = Some(Action::OpenPanelWindow(panel));
        }
        let (glyph, tip) = if floating {
            (icon::DOCK, "Dock panel")
        } else {
            (icon::FLOAT, "Float over the scene")
        };
        if button(ui, glyph, tip) {
            action = Some(Action::ToggleFloat(panel));
        }
        if let Some(action) = action {
            self.perform(action);
            return x;
        }

        let grip = Rect::new(area.x, area.y, (x - tools_w - area.x).max(0.0), HEADER_H);
        if self.popup.is_some() || self.docking.held.is_some() || !ui.hovered(grip) || self.is_dragging_item() {
            return x;
        }
        if !ui.input.mouse_down {
            self.docking.cursor = winit::window::CursorIcon::Grab;
        }
        if ui.input.right_pressed {
            self.open_panel_menu(panel, ui.input.mouse_x, ui.input.mouse_y);
        } else if ui.input.mouse_pressed && ui.input.double_click {
            self.perform(Action::ToggleFloat(panel));
        } else if ui.input.mouse_pressed {
            let from = (ui.input.mouse_x, ui.input.mouse_y);
            self.docking.held = Some(Held::Header {
                panel,
                from,
                offset: (from.0 - area.x, from.1 - area.y),
            });
        }
        x
    }

    fn open_panel_menu(&mut self, panel: Panel, x: f32, y: f32) {
        let floating = self.config.layout.place(panel).floating;
        let side = self.config.layout.side(panel);
        let item = |action, glyph, label: &str| MenuItem { action, glyph, label: label.into(), danger: false };
        let mut items = Vec::new();
        if !floating {
            items.push(item(Action::ToggleFloat(panel), icon::FLOAT, "Float"));
        }
        for (at, label) in [(Side::Left, "Dock Left"), (Side::Right, "Dock Right"), (Side::Bottom, "Dock at the Bottom")] {
            if floating || side != at {
                items.push(item(Action::DockPanel(panel, at), icon::DOCK, label));
            }
        }
        items.push(item(Action::OpenPanelWindow(panel), icon::OPEN_IN_NEW, "Open in Its Own Window"));
        items.push(item(Action::ClosePanel(panel), icon::CLOSE, "Close"));
        items.push(item(Action::ResetPanels, icon::RESTART_ALT, "Reset Panel Layout"));
        self.popup = Some(Popup::Menu { x, y, items });
    }
}

fn edge_cursor(edges: (i8, i8)) -> winit::window::CursorIcon {
    use winit::window::CursorIcon;
    match edges {
        (0, _) => CursorIcon::NsResize,
        (_, 0) => CursorIcon::EwResize,
        (across, down) if across == down => CursorIcon::NwseResize,
        _ => CursorIcon::NeswResize,
    }
}

fn splitter_cursor(mut splitters: impl Iterator<Item = Splitter>) -> winit::window::CursorIcon {
    use winit::window::CursorIcon;
    match (splitters.next(), splitters.next()) {
        (_, Some(_)) => CursorIcon::Move,
        (Some(splitter), None) if !EditorApp::splitter_upright(splitter) => CursorIcon::NsResize,
        _ => CursorIcon::EwResize,
    }
}
