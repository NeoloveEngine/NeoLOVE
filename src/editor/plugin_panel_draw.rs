//! Lays out and paints what the script of a plugin's window drew, and notes what
//! the person does with it.
//!
//! Parts go below each other. Grids and scrolling parts share the height that is
//! left; if the rest does not fit either, the window itself scrolls.

use super::*;

const LINE: f32 = 26.0;
const GAP: f32 = 8.0;
const MARGIN: f32 = 12.0;
/// The least height of a part that takes what is left.
const LEAST: f32 = 80.0;
const TILE_W: f32 = 124.0;
const ROW: f32 = 26.0;
const WHITE: Rgba = [255, 255, 255, 255];

/// What the person did and how things are scrolled and folded, which the script
/// does not need to know.
#[derive(Default)]
pub(super) struct View {
    pub(super) events: Vec<(String, Json)>,
    /// New values, shown until the script answers the drawing with that number.
    values: HashMap<String, (Json, u64)>,
    /// A text that is being typed and does not count yet.
    typing: Option<(String, String)>,
    scrolls: HashMap<String, f32>,
    folded: HashMap<String, bool>,
    menu: Option<Menu>,
    /// How many items a grid had when it asked for more.
    asked_more: HashMap<String, usize>,
    clip: Rect,
    next: u64,
    seen: u64,
}

/// The choices of a dropdown that is open.
struct Menu {
    id: String,
    anchor: Rect,
    scroll: f32,
    /// The click that opened it is over.
    ready: bool,
}

/// Names of icons for scripts.
pub(super) fn glyph(name: &str) -> Option<char> {
    Some(match name {
        "add" => icon::ADD,
        "back" => icon::CHEVRON_LEFT,
        "bolt" => icon::BOLT,
        "build" => icon::BUILD,
        "check" => icon::CHECK,
        "close" => icon::CLOSE,
        "cloud" => icon::CLOUD_DOWNLOAD,
        "code" => icon::CODE,
        "color" => icon::PALETTE,
        "copy" => icon::CONTENT_COPY,
        "cube" => icon::VIEW_IN_AR,
        "delete" => icon::DELETE,
        "dice" => icon::CASINO,
        "down" => icon::ARROW_DOWNWARD,
        "download" => icon::DOWNLOAD,
        "edit" => icon::EDIT,
        "error" => icon::ERROR,
        "extension" => icon::EXTENSION,
        "file" => icon::INSERT_DRIVE_FILE,
        "folder" => icon::FOLDER_OPEN,
        "font" => icon::FONT_DOWNLOAD,
        "globe" => icon::GLOBE,
        "grid" => icon::GRID_ON,
        "help" => icon::HELP,
        "history" => icon::HISTORY,
        "image" => icon::IMAGE,
        "light" => icon::LIGHTBULB,
        "link" => icon::OPEN_IN_NEW,
        "list" => icon::FORMAT_LIST_BULLETED,
        "lock" => icon::LOCK,
        "magic" => icon::AUTO_FIX,
        "music" => icon::AUDIOTRACK,
        "next" => icon::CHEVRON_RIGHT,
        "pause" => icon::PAUSE,
        "play" => icon::PLAY,
        "refresh" => icon::REPLAY,
        "save" => icon::SAVE,
        "search" => icon::SEARCH,
        "settings" => icon::SETTINGS,
        "sound" => icon::VOLUME_UP,
        "stop" => icon::STOP,
        "sun" => icon::WB_SUNNY,
        "text" => icon::ARTICLE,
        "texture" => icon::TEXTURE,
        "tree" => icon::ACCOUNT_TREE,
        "tune" => icon::TUNE,
        "up" => icon::ARROW_UPWARD,
        "view" => icon::VISIBILITY,
        "warning" => icon::WARNING,
        _ => return None,
    })
}

/// `good`, `#ff8000`, and others.
fn color(name: &str, theme: &Theme) -> Option<Rgba> {
    Some(match name {
        "good" => [92, 200, 120, 255],
        "info" => [104, 172, 245, 255],
        "warning" => [240, 184, 72, 255],
        "bad" => [240, 98, 90, 255],
        "dim" => theme.text_dim,
        "accent" => theme.accent,
        _ => {
            let digits = name.strip_prefix('#').filter(|digits| digits.len() == 6)?;
            let value = u32::from_str_radix(digits, 16).ok()?;
            [(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]
        }
    })
}

/// Whether one of the parts can play this sound.
pub(super) fn plays(nodes: &[Node], url: &str) -> bool {
    nodes.iter().any(|node| match node {
        Node::Listen(source, _) => source == url || url.ends_with(source.as_str()),
        Node::Row(children, _)
        | Node::Column(children, _)
        | Node::Box(children, _)
        | Node::Scroll(children, _)
        | Node::Section(_, children, _) => plays(children, url),
        _ => false,
    })
}

pub(super) fn waiting(ui: &mut Ui, text: &str) {
    let (w, h) = (ui.painter.width(), ui.painter.height());
    let color = ui.theme.text_dim;
    let x = (w - ui.painter.text_width(text, 14.0)) * 0.5;
    ui.painter.text(x, h * 0.45, text, 14.0, color);
    ui.wants_redraw = true;
}

/// `image` in the middle of `place`, as large as it can be.
fn fit(place: Rect, image: &image::RgbaImage) -> Rect {
    let (w, h) = (image.width().max(1) as f32, image.height().max(1) as f32);
    // Pixel art should not become a blur.
    let scale = (place.w / w).min(place.h / h).min(4.0);
    let (w, h) = (w * scale, h * scale);
    Rect::new(place.x + (place.w - w) * 0.5, place.y + (place.h - h) * 0.5, w, h)
}

fn overlap(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect::new(x, y, (a.right().min(b.right()) - x).max(0.0), (a.bottom().min(b.bottom()) - y).max(0.0))
}

/// The size of a text, and the height of its lines.
fn font(size: TextSize) -> (f32, f32) {
    match size {
        TextSize::Small => (12.0, 16.0),
        TextSize::Normal => (14.0, 19.0),
        TextSize::Large => (16.0, 22.0),
        TextSize::Title => (20.0, 27.0),
    }
}

/// Whether a part takes the height that is left.
fn fills(node: &Node) -> bool {
    match node {
        Node::Grid(_, options) => options.height.is_none(),
        Node::Scroll(_, options) => options.height.is_none(),
        Node::Notice(..) => true,
        Node::Row(children, options) | Node::Column(children, options) | Node::Box(children, options) => {
            options.height.is_none() && children.iter().any(fills)
        }
        _ => false,
    }
}

fn wanted_width(node: &Node) -> Option<f32> {
    match node {
        Node::Text(_, options) => options.width,
        Node::Button(_, options) => options.width,
        Node::Input(_, options)
        | Node::Search(_, options)
        | Node::Number(_, options)
        | Node::Slider(_, options)
        | Node::Checkbox(_, options)
        | Node::Dropdown(_, _, options) => options.width,
        Node::Tabs(_, _, options) => options.width,
        Node::Image(_, options) => options.width,
        Node::Badge(_, options) => options.width,
        Node::Link(_, _, options) | Node::Listen(_, options) => options.width,
        Node::Progress(_, options) => options.width,
        Node::Grid(_, options) | Node::List(_, options) => options.width,
        Node::Row(_, options)
        | Node::Column(_, options)
        | Node::Box(_, options)
        | Node::Scroll(_, options)
        | Node::Section(_, _, options) => options.width,
        Node::Notice(..) | Node::Separator | Node::Space(_) => None,
    }
}

/// How wide a part is in a row. `None` shares what is left.
fn own_width(ui: &Ui, node: &Node) -> Option<f32> {
    if let Some(width) = wanted_width(node) {
        return Some(width.max(0.0));
    }
    let text = |text: &str, size| ui.painter.text_width(text, size);
    Some(match node {
        Node::Text(content, options) => text(content, font(options.size).0) + 2.0,
        Node::Button(label, options) => match (glyph(&options.icon), options.compact) {
            (Some(_), true) => 28.0,
            (Some(_), false) => text(label, 14.0) + 44.0,
            (None, _) => text(label, 14.0) + 24.0,
        },
        Node::Checkbox(_, options) => text(&options.label, 14.0) + 28.0,
        Node::Badge(content, _) => text(content, 11.0) + 26.0,
        Node::Link(label, _, options) => text(label, 14.0) + if options.icon.is_empty() { 2.0 } else { 22.0 },
        Node::Listen(..) => 92.0,
        Node::Image(_, options) => options.height.unwrap_or(64.0),
        Node::Space(size) => *size,
        Node::Separator => 1.0,
        _ => return None,
    })
}

/// The widths of the parts of a row.
fn widths(ui: &Ui, children: &[Node], gap: f32, width: f32) -> Vec<f32> {
    let own: Vec<_> = children.iter().map(|node| own_width(ui, node)).collect();
    let free = width - gap * children.len().saturating_sub(1) as f32 - own.iter().flatten().sum::<f32>();
    let sharing = own.iter().filter(|width| width.is_none()).count();
    let least = 40.0 * sharing as f32;
    // Texts give way when there is too little room.
    let texts: f32 = children
        .iter()
        .zip(&own)
        .filter(|(node, _)| matches!(node, Node::Text(..)) && wanted_width(node).is_none())
        .filter_map(|(_, width)| *width)
        .sum();
    let missing = (least - free).max(0.0);
    let shrink = if texts > 0.0 { (1.0 - missing / texts).max(0.0) } else { 1.0 };
    let share = (free.max(least) / sharing.max(1) as f32).max(0.0);
    children
        .iter()
        .zip(own)
        .map(|(node, own)| match own {
            Some(own) if matches!(node, Node::Text(..)) && wanted_width(node).is_none() => own * shrink,
            Some(own) => own,
            None => share,
        })
        .collect()
}

/// Columns, and the size of a tile.
fn tiles(options: &GridOptions, width: f32) -> (usize, f32, f32) {
    let wanted = options.size.unwrap_or(TILE_W).clamp(48.0, 512.0);
    let columns = ((width - 8.0 + GAP) / (wanted + GAP)).floor().max(1.0);
    let tile_w = ((width - 8.0 + GAP) / columns - GAP).min(wanted * 1.5).max(20.0);
    (columns as usize, tile_w, tile_w * 0.78 + 28.0)
}

fn text_lines(ui: &Ui, content: &str, size: f32, most: usize, width: f32) -> usize {
    let lines = ui.painter.wrapped_lines(content, size, width.max(1.0)).len().max(1);
    if most == 0 { lines } else { lines.min(most) }
}

impl View {
    /// The window was closed.
    pub(super) fn forget_input(&mut self) {
        self.menu = None;
        self.typing = None;
        self.events.clear();
        self.values.clear();
    }

    /// The script knows everything up to this drawing.
    pub(super) fn answered(&mut self, number: u64) {
        self.values.retain(|_, (_, from)| *from > number);
    }

    fn event(&mut self, id: &str, value: impl Into<Json>) {
        let value = value.into();
        self.values.insert(id.to_owned(), (value.clone(), self.next));
        // Of a text that is typed, only the last one counts.
        self.events.retain(|(other, old)| other != id || old.is_boolean());
        self.events.push((id.to_owned(), value));
    }

    /// The newest value of a part: what the person chose, or what the script says.
    fn value(&self, id: &str, said: impl Into<Json>) -> Json {
        self.values.get(id).filter(|(_, from)| *from > self.seen).map_or_else(|| said.into(), |(value, _)| value.clone())
    }

    /// Draws the whole window. `number` is the last drawing that was asked for, and
    /// `seen` the last one that was answered.
    pub(super) fn frame(&mut self, app: &mut EditorApp, ui: &mut Ui, nodes: &[Node], number: u64, seen: u64) {
        (self.next, self.seen) = (number + 1, seen);
        let window = Rect::new(0.0, 0.0, ui.painter.width(), ui.painter.height());
        self.clip = window;
        // An open menu covers the rest.
        ui.input_block = self.menu.is_some().then_some(window);
        let width = (window.w - MARGIN * 2.0).max(20.0);
        let needed = self.column_height(ui, nodes, GAP, width, true);
        let room = window.h - MARGIN * 2.0;
        self.scrolled(app, ui, "\nwindow", window, needed + MARGIN * 2.0, |view, app, ui, scroll| {
            let place = Rect::new(MARGIN, MARGIN - scroll, width, needed.max(room));
            view.column(app, ui, nodes, GAP, place);
        });
        ui.input_block = None;
        self.draw_menu(ui, nodes, window);
    }

    // ---- Heights --------------------------------------------------------------------

    /// How high parts below each other are. With `least`, those that take what is
    /// left count with the least they need; otherwise with everything in them.
    fn column_height(&self, ui: &Ui, nodes: &[Node], gap: f32, width: f32, least: bool) -> f32 {
        let gaps = gap * nodes.len().saturating_sub(1) as f32;
        nodes.iter().map(|node| self.height(ui, node, width, least)).sum::<f32>() + gaps
    }

    fn height(&self, ui: &Ui, node: &Node, width: f32, least: bool) -> f32 {
        match node {
            Node::Text(content, options) => {
                let (size, line) = font(options.size);
                text_lines(ui, content, size, options.lines, width) as f32 * line
            }
            Node::Image(_, options) => options.height.unwrap_or((width * 0.62).min(180.0)),
            Node::Badge(..) => 18.0,
            Node::Link(..) => 20.0,
            Node::Progress(_, options) => if options.text.is_empty() { 8.0 } else { 26.0 },
            Node::Notice(title, options, _) => {
                let width = (width - 24.0).min(420.0);
                let title = text_lines(ui, title, 16.0, 0, width) as f32 * 22.0;
                let text = if options.text.is_empty() { 0 } else { text_lines(ui, &options.text, 13.0, 0, width) };
                78.0 + title + text as f32 * 18.0
            }
            Node::Separator => 1.0,
            Node::Space(size) => *size,
            Node::Tabs(_, items, options) if options.vertical => items.len() as f32 * 30.0,
            Node::Grid(items, options) => options.height.unwrap_or_else(|| {
                if least {
                    return LEAST;
                }
                let (columns, _, tile_h) = tiles(options, width);
                (items.len().div_ceil(columns) as f32 * (tile_h + GAP) - GAP).max(0.0)
            }),
            Node::List(items, options) => options.height.unwrap_or(items.len() as f32 * ROW),
            Node::Row(children, options) => options.height.unwrap_or_else(|| {
                let gap = options.gap.unwrap_or(GAP);
                let widths = widths(ui, children, gap, width);
                let heights = children.iter().zip(widths).map(|(node, width)| self.height(ui, node, width, least));
                heights.fold(0.0, f32::max)
            }),
            Node::Column(children, options) => options
                .height
                .unwrap_or_else(|| self.column_height(ui, children, options.gap.unwrap_or(GAP), width, least)),
            Node::Box(children, options) => options.height.unwrap_or_else(|| {
                self.column_height(ui, children, options.gap.unwrap_or(GAP), width - 20.0, least) + 20.0
            }),
            Node::Scroll(children, options) => options.height.unwrap_or_else(|| {
                if least {
                    LEAST
                } else {
                    self.column_height(ui, children, options.gap.unwrap_or(GAP), width - 8.0, false)
                }
            }),
            Node::Section(_, children, options) => {
                if self.is_open(options) && !children.is_empty() {
                    let gap = options.gap.unwrap_or(GAP);
                    LINE + GAP + self.column_height(ui, children, gap, width - 10.0, least)
                } else {
                    LINE
                }
            }
            _ => LINE,
        }
    }

    fn is_open(&self, options: &GroupOptions) -> bool {
        self.folded.get(&options.id).map_or(options.open.unwrap_or(true), |folded| !folded)
    }

    // ---- Drawing --------------------------------------------------------------------

    /// Draws only inside `area`.
    fn inside<R>(&mut self, ui: &mut Ui, area: Rect, draw: impl FnOnce(&mut Self, &mut Ui) -> R) -> R {
        let (old, input) = (self.clip, ui.input_clip());
        self.clip = overlap(old, area);
        let painter = ui.painter.push_clip(self.clip);
        ui.set_input_clip(self.clip);
        let result = draw(self, ui);
        ui.restore_input_clip(input);
        ui.painter.set_clip_raw(painter);
        self.clip = old;
        result
    }

    /// Draws `content` pixels of height in `area`, moved up by what `draw` gets.
    fn scrolled<R>(
        &mut self,
        app: &mut EditorApp,
        ui: &mut Ui,
        id: &str,
        area: Rect,
        content: f32,
        draw: impl FnOnce(&mut Self, &mut EditorApp, &mut Ui, f32) -> R,
    ) -> R {
        let most = (content - area.h).max(0.0);
        let scroll = self.scrolls.get(id).copied().unwrap_or(0.0).clamp(0.0, most);
        let result = self.inside(ui, area, |view, ui| draw(view, app, ui, scroll));
        // After what is inside, which scrolls first.
        let mut new = scroll;
        if most > 0.0 && ui.input.scroll != 0.0 && ui.hovered(area) {
            new = (scroll - ui.input.scroll * 48.0).clamp(0.0, most);
            if new != scroll {
                ui.input.clear_scroll();
                ui.wants_redraw = true;
            }
        }
        self.scrolls.insert(id.to_owned(), new);
        if most > 0.0 {
            ui.scroll_thumb(area, content, scroll);
        }
        result
    }

    fn column(&mut self, app: &mut EditorApp, ui: &mut Ui, nodes: &[Node], gap: f32, place: Rect) {
        let count = nodes.iter().filter(|node| fills(node)).count();
        let extra = place.h - self.column_height(ui, nodes, gap, place.w, true);
        let share = extra.max(0.0) / count.max(1) as f32;
        let mut y = place.y;
        for node in nodes {
            let mut height = self.height(ui, node, place.w, true);
            if fills(node) {
                height += share;
            }
            self.node(app, ui, node, Rect::new(place.x, y, place.w, height));
            y += height + gap;
        }
    }

    fn node(&mut self, app: &mut EditorApp, ui: &mut Ui, node: &Node, place: Rect) {
        let theme = ui.theme.clone();
        // What is scrolled away needs no drawing. Texts that are typed must know it.
        let hidden = place.bottom() < self.clip.y || place.y > self.clip.bottom();
        if hidden && !matches!(node, Node::Input(..) | Node::Search(..) | Node::Number(..)) {
            return;
        }
        match node {
            Node::Text(content, options) => {
                let (size, line) = font(options.size);
                let color = color(&options.color, &theme).unwrap_or(theme.text);
                if place.h <= line + 1.0 {
                    ui.painter.text_clipped(place.x, place.y, content, size, color, place.w);
                } else {
                    let area = Rect::new(place.x, place.y, place.w, place.h + 1.0);
                    ui.painter.text_wrapped(area, content, size, line, color);
                }
            }
            Node::Button(label, options) => {
                let glyph = glyph(&options.icon);
                if let Some(why) = &options.disabled {
                    ui.disabled_button(place, if options.compact { "" } else { label }, why);
                    if let (true, Some(glyph)) = (options.compact, glyph) {
                        let faint = ui::with_alpha_scaled(theme.text_dim, 0.6);
                        ui.icon(place.x + place.w * 0.5, place.y + place.h * 0.5, glyph, 16.0, faint);
                    }
                    return;
                }
                let clicked = match glyph {
                    Some(glyph) if options.compact => ui.icon_toggle(place, glyph, options.active, theme.text),
                    _ if options.active => ui.strip_pill(place, glyph.unwrap_or(icon::CHECK), label, true),
                    Some(glyph) if options.primary => {
                        let clicked = ui.button_colored(place, "", theme.accent, WHITE);
                        let ink = ui::readable_text_color(theme.accent, WHITE);
                        let start = place.x + (place.w - ui.painter.text_width(label, 14.0) - 20.0).max(8.0) * 0.5;
                        ui.icon(start + 8.0, place.y + place.h * 0.5, glyph, 16.0, ink);
                        let y = place.y + place.h * 0.5 - 8.0;
                        ui.painter.text_clipped(start + 20.0, y, label, 14.0, ink, place.right() - start - 24.0);
                        clicked
                    }
                    None if options.primary => {
                        let ink = ui::readable_text_color(theme.accent, WHITE);
                        ui.button_colored(place, label, theme.accent, ink)
                    }
                    Some(glyph) => ui.quiet_icon_button(place, glyph, label),
                    None => ui.button(place, label),
                };
                let tip = if options.tooltip.is_empty() && options.compact { label } else { &options.tooltip };
                if !tip.is_empty() {
                    ui.tooltip(place, tip);
                }
                if clicked {
                    self.event(&options.id, true);
                }
            }
            Node::Input(said, options) => {
                let place = self.labelled(ui, place, options);
                let value = self.value(&options.id, said.as_str());
                let value = value.as_str().unwrap_or_default();
                let edit = ui.text_field_with(&options.id, place, value, &options.hint, 0.0);
                if edit.changed {
                    self.event(&options.id, edit.text);
                }
            }
            Node::Search(said, options) => {
                let value = self.value(&options.id, said.as_str());
                let typed = self.typed(&options.id).unwrap_or_else(|| value.as_str().unwrap_or_default().to_owned());
                let hint = if options.hint.is_empty() { &options.label } else { &options.hint };
                let edit = ui.search_field(&options.id, place, &typed, hint);
                // Clearing it counts at once.
                let clear = edit.changed && edit.text.is_empty();
                if let Some(text) = self.finished(ui, &options.id, edit, clear)
                    && Some(text.as_str()) != value.as_str()
                {
                    self.event(&options.id, text);
                }
            }
            Node::Number(said, options) => {
                let place = self.labelled(ui, place, options);
                let value = self.value(&options.id, *said).as_f64().unwrap_or(*said);
                let shown = |value: f64| ((value * 1e6).round() / 1e6).to_string();
                let typed = self.typed(&options.id).unwrap_or_else(|| shown(value));
                let edit = ui.text_field(&options.id, place, &typed);
                if let Some(text) = self.finished(ui, &options.id, edit, false)
                    && let Ok(number) = text.trim().replace(',', ".").parse::<f64>()
                    && number.is_finite()
                {
                    let number = limited(number, options);
                    if number != value {
                        self.event(&options.id, number);
                    }
                }
            }
            Node::Slider(said, options) => {
                let mut place = self.labelled(ui, place, options);
                let value = self.value(&options.id, *said).as_f64().unwrap_or(*said);
                let (min, max) = (options.min.unwrap_or(0.0), options.max.unwrap_or(1.0));
                let digits = if max - min >= 20.0 || options.step.is_some_and(|step| step.fract() == 0.0) { 0 } else { 2 };
                let text = format!("{value:.digits$}");
                let text_w = 44.0;
                let x = place.right() - ui.painter.text_width(&text, 13.0);
                ui.painter.text(x, place.y + 5.0, &text, 13.0, theme.text_dim);
                place.w = (place.w - text_w).max(20.0);
                if let Some(new) = ui.slider(place, value as f32, min as f32, max as f32) {
                    let new = limited(f64::from(new), options);
                    if new != value {
                        self.event(&options.id, new);
                    }
                }
            }
            Node::Checkbox(said, options) => {
                let value = self.value(&options.id, *said).as_bool().unwrap_or(*said);
                let mark = Rect::new(place.x, place.y + (place.h - 18.0) * 0.5, 18.0, 18.0);
                let clicked = ui.checkbox(mark, value).is_some()
                    || ui.input.mouse_pressed && ui.hovered(place) && !mark.contains(ui.input.mouse_x, ui.input.mouse_y);
                ui.painter.text_clipped(place.x + 26.0, place.y + 5.0, &options.label, 14.0, theme.text, place.w - 26.0);
                if !options.tooltip.is_empty() {
                    ui.tooltip(place, &options.tooltip);
                }
                if clicked {
                    // Every click counts, so the script gets the value rather than a click.
                    self.events.retain(|(id, _)| *id != options.id);
                    self.event(&options.id, !value);
                }
            }
            Node::Dropdown(said, items, options) => {
                let place = self.labelled(ui, place, options);
                let value = self.value(&options.id, said.as_str());
                let name = items.iter().find(|item| Some(item.id.as_str()) == value.as_str());
                let name = name.map_or(options.hint.as_str(), |item| item.name.as_str());
                if ui.dropdown_button(place, name) && !items.is_empty() {
                    self.menu = Some(Menu { id: options.id.clone(), anchor: place, scroll: 0.0, ready: false });
                    ui.wants_redraw = true;
                }
                if !options.tooltip.is_empty() {
                    ui.tooltip(place, &options.tooltip);
                }
            }
            Node::Tabs(said, items, options) => {
                let value = self.value(&options.id, said.as_str());
                let count = items.len().max(1) as f32;
                let step = ((place.w + 4.0) / count).min(if options.compact { 36.0 } else { 134.0 });
                for (index, item) in items.iter().enumerate() {
                    let at = index as f32;
                    let tab = if options.vertical {
                        Rect::new(place.x, place.y + at * 30.0, place.w, 28.0)
                    } else {
                        Rect::new(place.x + at * step, place.y, step - 4.0, place.h)
                    };
                    let chosen = Some(item.id.as_str()) == value.as_str();
                    let glyph = glyph(&item.icon);
                    let clicked = match glyph {
                        Some(glyph) if options.compact => ui.icon_toggle(tab, glyph, chosen, theme.text_dim),
                        _ => {
                            let clicked = ui.list_row(tab, &item.name, chosen, if glyph.is_some() { 22.0 } else { 0.0 });
                            if let Some(glyph) = glyph {
                                let ink = if chosen { theme.text } else { theme.text_dim };
                                ui.icon(tab.x + 16.0, tab.y + tab.h * 0.5, glyph, 16.0, ink);
                            }
                            clicked
                        }
                    };
                    let tip = if item.tooltip.is_empty() && options.compact { &item.name } else { &item.tooltip };
                    if !tip.is_empty() {
                        ui.tooltip(tab, tip);
                    }
                    if clicked && !chosen {
                        self.event(&options.id, item.id.as_str());
                    }
                }
            }
            Node::Image(source, options) => self.picture(app, ui, place, source, &options.icon, true),
            Node::Badge(content, options) => {
                badge(ui, place, content, color(&options.color, &theme));
            }
            Node::Link(label, address, options) => {
                let hovered = ui.hovered(place);
                let ink = if hovered { ui::mix_rgba(theme.accent, theme.text, 0.35) } else { theme.accent };
                let mut x = place.x;
                if let Some(glyph) = glyph(&options.icon) {
                    ui.icon(x + 8.0, place.y + place.h * 0.5, glyph, 15.0, ink);
                    x += 20.0;
                }
                let y = place.y + (place.h - 17.0) * 0.5;
                ui.painter.text_clipped(x, y, label, 14.0, ink, place.right() - x);
                if hovered {
                    let line = ui.painter.text_width(label, 14.0).min(place.right() - x);
                    ui.painter.fill_rect(Rect::new(x, y + 17.0, line, 1.0), ink);
                }
                ui.tooltip(place, if options.tooltip.is_empty() { address } else { &options.tooltip });
                let page = address.starts_with("https://") || address.starts_with("http://");
                if hovered && ui.input.mouse_pressed && page {
                    crate::editor::docs::open_url(address);
                }
            }
            Node::Listen(source, options) => {
                let sound = if source.starts_with("http://") || source.starts_with("https://") {
                    source.clone()
                } else {
                    app.project_root.join(source).to_string_lossy().into_owned()
                };
                let plays = app.panels.playing.as_ref().is_some_and(|playing| playing.url == sound);
                ui.wants_redraw |= plays;
                let (glyph, label) = if plays { (icon::STOP, "Stop") } else { (icon::PLAY, "Listen") };
                let clicked = if place.w < 60.0 {
                    ui.icon_toggle(place, glyph, plays, theme.text)
                } else {
                    let place = Rect::new(place.x, place.y, place.w.min(120.0), place.h);
                    ui.quiet_icon_button(place, glyph, label)
                };
                if !options.tooltip.is_empty() {
                    ui.tooltip(place, &options.tooltip);
                }
                if clicked {
                    app.panels.toggle_sound(&sound);
                }
            }
            Node::Progress(part, options) => {
                let mut bar = place;
                if !options.text.is_empty() {
                    ui.painter.text_clipped(place.x, place.y, &options.text, 12.0, theme.text_dim, place.w);
                    bar = Rect::new(place.x, place.y + 19.0, place.w, 6.0);
                }
                progress(ui, bar, *part, color(&options.color, &theme).unwrap_or(theme.accent));
            }
            Node::Notice(title, options, name) => {
                let middle = place.x + place.w * 0.5;
                let free = place.h - self.height(ui, node, place.w, true);
                let mut y = place.y + 28.0 + (free * 0.4).max(0.0);
                ui.icon(middle, y, glyph(name).unwrap_or(icon::LIGHTBULB), 34.0, theme.text_dim);
                y += 30.0;
                let width = (place.w - 24.0).min(420.0);
                for (text, size, line, ink) in [(title, 16.0, 22.0, theme.text), (&options.text, 13.0, 18.0, theme.text_dim)] {
                    for text in ui.painter.wrapped_lines(text, size, width).iter().filter(|text| !text.is_empty()) {
                        let x = middle - ui.painter.text_width(text, size) * 0.5;
                        ui.painter.text(x, y, text, size, ink);
                        y += line;
                    }
                }
            }
            Node::Separator => ui.painter.fill_rect(place, theme.border),
            Node::Space(_) => {}
            Node::Grid(items, options) => self.grid(app, ui, items, options, place),
            Node::List(items, options) => {
                let content = items.len() as f32 * ROW;
                self.scrolled(app, ui, &options.id, place, content, |view, app, ui, scroll| {
                    for (index, item) in items.iter().enumerate() {
                        let y = place.y + index as f32 * ROW - scroll;
                        let row = Rect::new(place.x, y, place.w, ROW - 2.0);
                        if row.bottom() >= view.clip.y && row.y <= view.clip.bottom() {
                            view.list_item(app, ui, item, options, row);
                        }
                    }
                });
            }
            Node::Row(children, options) => {
                let gap = options.gap.unwrap_or(GAP);
                let mut x = place.x;
                for (child, width) in children.iter().zip(widths(ui, children, gap, place.w)) {
                    let mut spot = Rect::new(x, place.y, width, place.h);
                    let group = matches!(
                        child,
                        Node::Row(..) | Node::Column(..) | Node::Box(..) | Node::Scroll(..) | Node::Section(..) | Node::Separator
                    );
                    if !(fills(child) || group) {
                        let height = self.height(ui, child, width, true).min(place.h.max(LINE));
                        // Small things in the middle; next to something high, at the top.
                        if place.h <= LINE * 2.0 {
                            spot.y += ((place.h - height) * 0.5).max(0.0);
                        }
                        spot.h = height;
                    }
                    self.node(app, ui, child, spot);
                    x += width + gap;
                }
            }
            Node::Column(children, options) => {
                self.column(app, ui, children, options.gap.unwrap_or(GAP), place);
            }
            Node::Box(children, options) => {
                ui.painter.fill_round_rect(place, 6.0, theme.header);
                self.column(app, ui, children, options.gap.unwrap_or(GAP), place.shrink(10.0));
            }
            Node::Scroll(children, options) => {
                let gap = options.gap.unwrap_or(GAP);
                let width = place.w - 8.0;
                let content = self.column_height(ui, children, gap, width, false);
                self.scrolled(app, ui, &options.id, place, content, |view, app, ui, scroll| {
                    let area = Rect::new(place.x, place.y - scroll, width, content);
                    view.column(app, ui, children, gap, area);
                });
            }
            Node::Section(title, children, options) => {
                let open = self.is_open(options);
                let header = Rect::new(place.x, place.y, place.w, LINE);
                let now = ui.collapsing_header(header, title, open);
                if now != open {
                    self.folded.insert(options.id.clone(), !now);
                    ui.wants_redraw = true;
                }
                if open {
                    let y = header.bottom() + GAP;
                    let inner = Rect::new(place.x + 10.0, y, place.w - 10.0, place.bottom() - y);
                    self.column(app, ui, children, options.gap.unwrap_or(GAP), inner);
                }
            }
        }
    }

    /// Writes the label at the left, and returns where the field goes.
    fn labelled(&self, ui: &mut Ui, place: Rect, options: &FieldOptions) -> Rect {
        if options.label.is_empty() {
            return place;
        }
        let width = (place.w * 0.42).min(150.0);
        let color = ui.theme.text;
        ui.painter.text_clipped(place.x, place.y + 5.0, &options.label, 14.0, color, width - 8.0);
        if !options.tooltip.is_empty() {
            ui.tooltip(Rect::new(place.x, place.y, width, place.h), &options.tooltip);
        }
        Rect::new(place.x + width, place.y, place.w - width, place.h)
    }

    fn typed(&self, id: &str) -> Option<String> {
        self.typing.as_ref().filter(|(typing, _)| typing == id).map(|(_, text)| text.clone())
    }

    /// The text of a field once it counts: when Enter is pressed or something else
    /// is clicked.
    fn finished(&mut self, ui: &Ui, id: &str, edit: ui::TextFieldResponse, now: bool) -> Option<String> {
        let was = self.typed(id).is_some();
        if ui.is_focused(id) {
            self.typing = Some((id.to_owned(), edit.text.clone()));
            return (now || ui.input.enter).then_some(edit.text);
        }
        if was {
            self.typing = None;
        }
        (was || now).then_some(edit.text)
    }

    fn grid(&mut self, app: &mut EditorApp, ui: &mut Ui, items: &[Item], options: &GridOptions, place: Rect) {
        let (columns, tile_w, tile_h) = tiles(options, place.w);
        let content = (items.len().div_ceil(columns) as f32 * (tile_h + GAP) - GAP).max(0.0);
        // Other items start at the top.
        if items.is_empty() {
            self.scrolls.remove(&options.id);
        }
        let end = self.scrolled(app, ui, &options.id, place, content, |view, app, ui, scroll| {
            // Backwards, because the picture that was wanted last loads first.
            for (index, item) in items.iter().enumerate().rev() {
                let tile = Rect::new(
                    place.x + (index % columns) as f32 * (tile_w + GAP),
                    place.y + (index / columns) as f32 * (tile_h + GAP) - scroll,
                    tile_w,
                    tile_h,
                );
                if tile.bottom() >= view.clip.y && tile.y <= view.clip.bottom() {
                    view.tile(app, ui, item, options, tile);
                }
            }
            place.y + content - scroll
        });
        if !options.more {
            self.asked_more.remove(&options.id);
        } else if end - tile_h <= self.clip.bottom() && self.asked_more.get(&options.id) != Some(&items.len()) {
            self.asked_more.insert(options.id.clone(), items.len());
            self.events.push((format!("{}\nmore", options.id), true.into()));
        }
    }

    fn tile(&mut self, app: &mut EditorApp, ui: &mut Ui, item: &Item, options: &GridOptions, tile: Rect) {
        let theme = ui.theme.clone();
        let hovered = ui.hovered(tile);
        let chosen = !options.selected.is_empty() && options.selected == item.id;
        let key = ui::motion::key("plugin_tile", &format!("{}{}", options.id, item.id), 0.0, 0.0);
        let lit = ui.animate(key, if hovered || chosen { 1.0 } else { 0.0 }, 0.0);
        ui.painter.fill_round_rect(tile, 6.0, ui::mix_rgba(theme.header, theme.panel_alt, lit));
        if chosen {
            ui.painter.stroke_round_rect(tile, 6.0, theme.accent);
        }
        let thumb = Rect::new(tile.x + 5.0, tile.y + 5.0, tile.w - 10.0, tile.h - 29.0);
        self.picture(app, ui, thumb, &item.image, &item.icon, false);
        if !item.badge.is_empty() {
            let place = Rect::new(thumb.x + 4.0, thumb.bottom() - 20.0, thumb.w - 8.0, 16.0);
            badge(ui, place, &item.badge, color(&item.badge_color, &theme));
        }
        if item.progress.is_some() {
            let bar = Rect::new(thumb.x + 4.0, thumb.y + 4.0, thumb.w - 8.0, 5.0);
            progress(ui, bar, item.progress, theme.accent);
        } else if item.check {
            let (x, y) = (thumb.right() - 12.0, thumb.y + 12.0);
            ui.painter.fill_circle(x, y, 9.0, [40, 140, 75, 255]);
            ui.icon(x, y, icon::CHECK, 13.0, WHITE);
        }
        ui.painter.text_clipped(tile.x + 7.0, thumb.bottom() + 4.0, &item.name, 12.5, theme.text, tile.w - 14.0);
        ui.tooltip(tile, if item.tooltip.is_empty() { &item.name } else { &item.tooltip });
        if hovered && ui.input.mouse_pressed {
            self.event(&options.id, item.id.as_str());
        }
    }

    fn list_item(&mut self, app: &mut EditorApp, ui: &mut Ui, item: &Item, options: &GridOptions, row: Rect) {
        let theme = ui.theme.clone();
        let chosen = !options.selected.is_empty() && options.selected == item.id;
        let has_sign = !item.icon.is_empty() || !item.image.is_empty();
        let clicked = ui.list_row(row, &item.name, chosen, if has_sign { 20.0 } else { 0.0 });
        let sign = Rect::new(row.x + 5.0, row.y + 3.0, 18.0, row.h - 6.0);
        if !item.image.is_empty() {
            self.picture(app, ui, sign, &item.image, &item.icon, false);
        } else if let Some(glyph) = glyph(&item.icon) {
            ui.icon(sign.x + 9.0, sign.y + sign.h * 0.5, glyph, 15.0, theme.text_dim);
        }
        let end = row.right() - 8.0;
        if !item.badge.is_empty() {
            let width = ui.painter.text_width(&item.badge, 11.0) + 24.0;
            badge(ui, Rect::new(end - width, row.y + 4.0, width, 16.0), &item.badge, color(&item.badge_color, &theme));
        } else if item.check {
            ui.icon(end - 6.0, row.y + row.h * 0.5, icon::CHECK, 15.0, theme.accent);
        }
        if item.progress.is_some() {
            progress(ui, Rect::new(row.x + 4.0, row.bottom() - 3.0, row.w - 8.0, 3.0), item.progress, theme.accent);
        }
        if !item.tooltip.is_empty() {
            ui.tooltip(row, &item.tooltip);
        }
        if clicked {
            self.event(&options.id, item.id.as_str());
        }
    }

    /// A picture from the internet or the project, or an icon in its place.
    fn picture(&mut self, app: &mut EditorApp, ui: &mut Ui, place: Rect, source: &str, name: &str, large: bool) {
        if !name.is_empty() || large || place.w > 40.0 {
            ui.painter.fill_round_rect(place, 4.0, [38, 39, 44, 255]);
        }
        let remote = source.starts_with("https://") || source.starts_with("http://");
        let image = match source {
            "" => None,
            url if remote => app.panels.picture(url),
            path => app.load_image(path),
        };
        // Pictures fade in as they arrive.
        let slot = ui::motion::key("plugin_picture", source, place.w, 0.0);
        let shown = ui.since_change(slot, u64::from(image.is_some()), 0.25);
        match image {
            Some(image) => {
                let tint = ui::with_alpha_scaled(WHITE, shown);
                let margin = if place.w > 40.0 { 2.0 } else { 0.0 };
                let place = fit(place.shrink(margin), &image);
                ui.painter.draw_image(image.as_ref(), place, None, tint);
            }
            None => {
                let (x, y) = (place.x + place.w * 0.5, place.y + place.h * 0.45);
                let size = (place.h * 0.4).clamp(13.0, 30.0);
                ui.icon(x, y, glyph(name).unwrap_or(icon::IMAGE), size, [120, 122, 132, 255]);
            }
        }
    }

    fn draw_menu(&mut self, ui: &mut Ui, nodes: &[Node], window: Rect) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        ui.wants_redraw = true;
        // The click that opened it is not for the menu.
        if !std::mem::replace(&mut menu.ready, true) {
            self.menu = Some(menu);
            return;
        }
        let Some((said, items)) = dropdown(nodes, &menu.id) else {
            return;
        };
        let theme = ui.theme.clone();
        let content = items.len() as f32 * 28.0;
        let widest = items.iter().map(|item| ui.painter.text_width(&item.name, 14.0)).fold(0.0, f32::max);
        let width = (widest + 44.0).max(menu.anchor.w).min(window.w - 16.0);
        let below = window.bottom() - menu.anchor.bottom() - 12.0;
        let above = menu.anchor.y - 12.0;
        let up = below < (content + 8.0).min(140.0) && above > below;
        let height = (content + 8.0).min(if up { above } else { below }).max(36.0);
        let y = if up { menu.anchor.y - height - 3.0 } else { menu.anchor.bottom() + 3.0 };
        let x = menu.anchor.x.min(window.w - width - 8.0).max(8.0);
        let list = Rect::new(x, y, width, height);
        ui.shadow(list);
        ui.painter.fill_round_rect(list, 5.0, theme.panel_alt);
        ui.painter.stroke_round_rect(list, 5.0, theme.border);
        let most = (content + 8.0 - height).max(0.0);
        menu.scroll = (menu.scroll - ui.input.scroll * 48.0).clamp(0.0, most);
        ui.input.clear_scroll();
        let value = self.value(&menu.id, said);
        let inner = list.shrink(4.0);
        let chosen = self.inside(ui, inner, |view, ui| {
            let mut chosen = None;
            for (index, item) in items.iter().enumerate() {
                let row = Rect::new(inner.x, inner.y + index as f32 * 28.0 - menu.scroll, inner.w, 28.0);
                if row.bottom() < view.clip.y || row.y > view.clip.bottom() {
                    continue;
                }
                let glyph = glyph(&item.icon);
                let is_value = Some(item.id.as_str()) == value.as_str();
                if ui.list_row(row, &item.name, is_value, if glyph.is_some() { 20.0 } else { 0.0 }) {
                    chosen = Some(item.id.clone());
                }
                if let Some(glyph) = glyph {
                    ui.icon(row.x + 15.0, row.y + 14.0, glyph, 15.0, theme.text_dim);
                }
            }
            chosen
        });
        if most > 0.0 {
            ui.scroll_thumb(inner, content, menu.scroll);
        }
        if let Some(id) = chosen {
            if Some(id.as_str()) != value.as_str() {
                self.event(&menu.id, id);
            }
        } else if !(ui.input.mouse_pressed || ui.input.escape) {
            self.menu = Some(menu);
        }
    }
}

fn dropdown<'a>(nodes: &'a [Node], id: &str) -> Option<(&'a str, &'a [Item])> {
    nodes.iter().find_map(|node| match node {
        Node::Dropdown(value, items, options) if options.id == id => Some((value.as_str(), items.as_slice())),
        Node::Row(children, _)
        | Node::Column(children, _)
        | Node::Box(children, _)
        | Node::Scroll(children, _)
        | Node::Section(_, children, _) => dropdown(children, id),
        _ => None,
    })
}

fn limited(number: f64, options: &FieldOptions) -> f64 {
    let step = options.step.unwrap_or(0.0);
    let number = if step > 0.0 {
        let from = options.min.unwrap_or(0.0);
        // Without the noise of 0.1 * 3.
        (((number - from) / step).round() * step * 1e9).round() / 1e9 + from
    } else {
        number
    };
    number.max(options.min.unwrap_or(f64::MIN)).min(options.max.unwrap_or(f64::MAX))
}

/// A short text with a dot, whose color says more.
fn badge(ui: &mut Ui, place: Rect, text: &str, dot: Option<Rgba>) {
    let size = 11.0;
    let start = if dot.is_some() { 16.0 } else { 8.0 };
    let width = (ui.painter.text_width(text, size) + start + 8.0).min(place.w);
    let badge = Rect::new(place.x, place.y, width, place.h);
    ui.painter.fill_round_rect(badge, place.h * 0.5, [16, 17, 20, 215]);
    if let Some(dot) = dot {
        ui.painter.fill_circle(badge.x + 9.0, badge.y + badge.h * 0.5, 3.5, dot);
    }
    let y = badge.y + (badge.h - size) * 0.5 - 1.0;
    ui.painter.text_clipped(badge.x + start, y, text, size, [238, 239, 243, 255], badge.w - start - 5.0);
}

/// A bar. No `part` stands for work of unknown length.
fn progress(ui: &mut Ui, bar: Rect, part: Option<f32>, color: Rgba) {
    ui.painter.fill_round_rect(bar, bar.h * 0.5, [16, 17, 20, 200]);
    let done = match part {
        Some(part) => Rect::new(bar.x, bar.y, bar.w * part.clamp(0.0, 1.0), bar.h),
        None => {
            ui.wants_redraw = true;
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() % 1600;
            let width = bar.w * 0.3;
            let place = (time as f32 / 800.0 - 1.0).abs();
            Rect::new(bar.x + (bar.w - width) * place, bar.y, width, bar.h)
        }
    };
    if done.w > 0.0 {
        ui.painter.fill_round_rect(Rect::new(done.x, done.y, done.w.max(bar.h).min(bar.w), done.h), bar.h * 0.5, color);
    }
}
