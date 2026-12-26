//! Choosing and making editor themes: a gallery of theme cards, and an editor
//! beside the real editor, so that every change shows where it will be seen.
//! The Hub and the editor's settings share it.

use std::path::Path;

use super::color_picker::{self, hue_of};
use super::theme::{
    self, MAX_NAME, NamedTheme, PRESETS, PresetKind, SLOTS, Slot, THEME_EXTENSION, ThemeLibrary,
    contrast_of, contrast_problems, custom_ref, hex_text, is_dark, slot_label, system,
};
use super::ui::{
    self, PANEL_RADIUS, Rect, Rgba, Theme, Ui, icon, mix_rgba, readable_text_color,
    with_alpha_scaled,
};

const CARD_H: f32 = 112.0;
const CARD_LABEL_H: f32 = 28.0;
const GAP: f32 = 10.0;
const HEADING_H: f32 = 30.0;
const FOLLOW_H: f32 = 50.0;
const PANEL_W: f32 = 372.0;
const ROW_H: f32 = 26.0;
const UNDO_LIMIT: usize = 100;

#[derive(Clone)]
pub(crate) struct ThemePanel {
    pub library: ThemeLibrary,
    pub recent: Vec<Rgba>,
    editing: Option<Editing>,
    menu: Option<CardMenu>,
    /// Good or bad news, and whether it is bad.
    note: Option<(String, bool)>,
}

#[derive(Clone)]
struct Editing {
    index: usize,
    slot: Slot,
    hue: f32,
    /// The slot's color when it was picked from the list.
    before: Rgba,
    /// The theme as it was when editing began.
    start: Theme,
    undo: Vec<Theme>,
    redo: Vec<Theme>,
    /// A drag or a typed value is one step to undo.
    in_gesture: bool,
    scroll: f32,
    /// The panel is at the left, to see what is under it at the right.
    left: bool,
    tint: f32,
    name: String,
    problem: Option<String>,
}

#[derive(Clone)]
struct CardMenu {
    reference: String,
    x: f32,
    y: f32,
    /// Delete was pressed once.
    sure: bool,
    /// Opened by the click of this frame.
    fresh: bool,
}

enum Item {
    Follow(Rect),
    Heading(&'static str, Rect),
    Card(String, Rect),
    New(Rect),
}

#[derive(Clone, Copy)]
enum MenuAction {
    Edit,
    Copy,
    Export,
    Delete,
}

impl ThemePanel {
    pub(crate) fn new(library: ThemeLibrary, recent: Vec<Rgba>) -> Self {
        Self {
            library,
            recent,
            editing: None,
            menu: None,
            note: None,
        }
    }

    /// The theme to show right now.
    pub(crate) fn theme(&self) -> Theme {
        match &self.editing {
            Some(editing) => self.library.customs[editing.index].theme.clone(),
            None => self.library.current(),
        }
    }

    pub(crate) fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// A menu is open, which closes before anything else does.
    pub(crate) fn has_menu(&self) -> bool {
        self.menu.is_some()
    }

    fn layout(&self, width: f32) -> (Vec<Item>, f32) {
        let mut items = vec![Item::Follow(Rect::new(0.0, 0.0, width, FOLLOW_H))];
        let mut y = FOLLOW_H;
        let columns = (width / 168.0).floor().clamp(2.0, 6.0);
        let card_w = (width - GAP * (columns - 1.0)) / columns;
        let mut section = |title: &'static str, cards: Vec<Option<String>>| {
            items.push(Item::Heading(title, Rect::new(0.0, y, width, HEADING_H)));
            y += HEADING_H;
            let count = cards.len();
            for (index, card) in cards.into_iter().enumerate() {
                let (column, row) = (index % columns as usize, index / columns as usize);
                let rect = Rect::new(
                    column as f32 * (card_w + GAP),
                    y + row as f32 * (CARD_H + GAP),
                    card_w,
                    CARD_H,
                );
                items.push(match card {
                    Some(reference) => Item::Card(reference, rect),
                    None => Item::New(rect),
                });
            }
            y += count.div_ceil(columns as usize) as f32 * (CARD_H + GAP);
        };
        let customs = self
            .library
            .customs
            .iter()
            .map(|named| Some(custom_ref(&named.name)));
        section("Your themes", customs.chain([None]).collect());
        for kind in PresetKind::ALL {
            let presets = PRESETS.iter().filter(|preset| preset.kind == kind);
            section(
                kind.title(),
                presets.map(|preset| Some(preset.id.to_string())).collect(),
            );
        }
        (items, y)
    }

    pub(crate) fn gallery_height(&self, width: f32) -> f32 {
        self.layout(width).1
    }

    /// Draw the cards from the top left of `area`, which may reach out of the
    /// `view` it is scrolled in.
    pub(crate) fn draw_gallery(&mut self, ui: &mut Ui, area: Rect, view: Rect, interactive: bool) {
        let interactive = interactive && self.menu.is_none();
        let (items, _) = self.layout(area.w);
        let at = |rect: &Rect| Rect::new(area.x + rect.x, area.y + rect.y, rect.w, rect.h);
        if interactive && !ui.has_focus() {
            self.choose_with_keys(ui, &items);
        }
        for item in &items {
            let (Item::Follow(rect)
            | Item::Heading(_, rect)
            | Item::Card(_, rect)
            | Item::New(rect)) = item;
            let rect = at(rect);
            if rect.bottom() < view.y || rect.y > view.bottom() {
                continue;
            }
            match item {
                Item::Follow(_) => self.draw_follow(ui, rect, interactive),
                Item::Heading(title, _) => {
                    ui.painter
                        .text(rect.x, rect.y + 7.0, title, 13.0, ui.theme.text);
                    if *title == "Your themes" {
                        self.draw_import_buttons(ui, rect, interactive);
                    }
                }
                Item::Card(reference, _) => self.draw_card(ui, rect, reference, interactive),
                Item::New(_) => self.draw_new_card(ui, rect, interactive),
            }
        }
    }

    /// Arrow keys go through the cards.
    fn choose_with_keys(&mut self, ui: &Ui, items: &[Item]) {
        let step = (ui.input.nudge_x + ui.input.nudge_y * 1000.0) as i32;
        if step == 0 {
            return;
        }
        let cards: Vec<(&String, &Rect)> = items
            .iter()
            .filter_map(|item| match item {
                Item::Card(reference, rect) => Some((reference, rect)),
                _ => None,
            })
            .collect();
        let current = self.library.current_ref();
        let Some(index) = cards
            .iter()
            .position(|(reference, _)| *reference == current)
        else {
            return;
        };
        let next = if step.abs() == 1 {
            index.checked_add_signed(step as isize)
        } else {
            // The nearest card in the closest row above or below.
            let from = cards[index].1;
            let way = ui.input.nudge_y;
            (0..cards.len())
                .filter(|other| (cards[*other].1.y - from.y) * way > 1.0)
                .min_by(|a, b| {
                    let far = |index: usize| {
                        (cards[index].1.y - from.y).abs() * 10.0 + (cards[index].1.x - from.x).abs()
                    };
                    far(*a).total_cmp(&far(*b))
                })
        };
        if let Some((reference, _)) = next.and_then(|index| cards.get(index)) {
            let reference = (*reference).clone();
            self.library.choose(&reference);
        }
    }

    fn draw_follow(&mut self, ui: &mut Ui, rect: Rect, interactive: bool) {
        let on = self.library.follow_system;
        let (title, help) = if on {
            let known = match system::prefers_dark() {
                Some(true) => "It is dark now.",
                Some(false) => "It is light now.",
                None => "This system doesn't say which it is.",
            };
            let (light, dark) = (
                self.library.label(&self.library.light),
                self.library.label(&self.library.dark),
            );
            (
                "Match the system",
                format!("Light: {light}. Dark: {dark}. Click a card to change one. {known}"),
            )
        } else {
            (
                "Match the system",
                "Use one theme while the system is light, and another while it is dark."
                    .to_string(),
            )
        };
        ui.painter
            .text(rect.x, rect.y + 5.0, title, 13.0, ui.theme.text);
        ui.painter.text_clipped(
            rect.x,
            rect.y + 23.0,
            &help,
            11.0,
            ui.theme.text_dim,
            rect.w - 56.0,
        );
        ui.tooltip(Rect::new(rect.x, rect.y + 20.0, rect.w - 56.0, 18.0), &help);
        let switch = Rect::new(rect.right() - 40.0, rect.y + 10.0, 38.0, 20.0);
        if let Some(next) = ui.switch(switch, on).filter(|_| interactive) {
            self.library.follow_system = next;
            if next {
                system::refresh();
                // Start from the theme in use.
                let current = self.library.active.clone();
                self.library.choose(&current);
            }
        }
    }

    fn draw_import_buttons(&mut self, ui: &mut Ui, rect: Rect, interactive: bool) {
        let paste = Rect::new(rect.right() - 26.0, rect.y + 2.0, 26.0, 24.0);
        let import = Rect::new(paste.x - 30.0, paste.y, 26.0, 24.0);
        if let Some((note, bad)) = &self.note {
            let color = if *bad {
                ui.theme.danger
            } else {
                ui.theme.text_dim
            };
            let left = rect.x + ui.painter.text_width("Your themes", 13.0) + 14.0;
            let room = import.x - 8.0 - left;
            ui.painter
                .text_clipped(left, rect.y + 10.0, note, 12.0, color, room);
            ui.tooltip(Rect::new(left, rect.y + 4.0, room, 20.0), note);
        }
        if ui.icon_toggle(import, icon::FOLDER_OPEN, false, ui.theme.text_dim) && interactive {
            let picked = rfd::FileDialog::new()
                .set_title("Import a theme")
                .add_filter("NeoLOVE themes", &[THEME_EXTENSION, "json"])
                .pick_file();
            if let Some(path) = picked {
                self.take_theme(read_theme(&path));
            }
        }
        ui.tooltip(import, "Import a theme file");
        if ui.icon_toggle(paste, icon::CONTENT_PASTE, false, ui.theme.text_dim) && interactive {
            self.take_theme(theme::theme_from_text(
                &ui::read_clipboard().unwrap_or_default(),
            ));
        }
        ui.tooltip(paste, "Paste a theme that was copied as text");
    }

    fn take_theme(&mut self, theme: Result<NamedTheme, String>) {
        match theme {
            Ok(named) => {
                let index = self.library.add(named);
                let name = self.library.customs[index].name.clone();
                self.library.choose(&custom_ref(&name));
                self.note = Some((format!("Added \"{name}\"."), false));
            }
            Err(error) => self.note = Some((error, true)),
        }
    }

    fn draw_card(&mut self, ui: &mut Ui, rect: Rect, reference: &str, interactive: bool) {
        let Some(theme) = self.library.find(reference) else {
            return;
        };
        let chosen = self.library.current_ref() == reference;
        let hovered = ui.hovered(rect);
        let key = ui::motion::key("theme_card", reference, 0.0, 0.0);
        let lit = ui.animate(key, if hovered { 1.0 } else { 0.0 }, 0.0);
        let preview = Rect::new(rect.x, rect.y, rect.w, rect.h - CARD_LABEL_H);
        draw_preview(ui, preview, &theme);
        if chosen || lit > 0.01 {
            let accent = with_alpha_scaled(ui.theme.accent, if chosen { 1.0 } else { lit * 0.7 });
            ui.painter
                .stroke_round_rect(preview.shrink(-2.0), 6.0, accent);
            ui.painter
                .stroke_round_rect(preview.shrink(-3.0), 7.0, accent);
        }
        if chosen {
            let (cx, cy) = (preview.right() - 13.0, preview.y + 13.0);
            ui.painter.fill_circle(cx, cy, 9.0, ui.theme.accent);
            ui.icon(
                cx,
                cy,
                icon::CHECK,
                13.0,
                readable_text_color(ui.theme.accent, [255; 4]),
            );
        }

        let more = Rect::new(rect.right() - 22.0, preview.bottom() + 5.0, 22.0, 20.0);
        let edit = Rect::new(more.x - 23.0, more.y, 22.0, 20.0);
        let custom = self.library.custom_index(reference);
        let label = self.library.label(reference);
        let text = if chosen {
            ui.theme.text
        } else {
            mix_rgba(ui.theme.text_dim, ui.theme.text, lit)
        };
        let mut x = rect.x + 2.0;
        if self.library.follow_system {
            for (used, glyph) in [
                (self.library.light == reference, icon::LIGHT_MODE),
                (self.library.dark == reference, icon::DARK_MODE),
            ] {
                if used {
                    ui.icon(x + 6.0, more.y + 10.0, glyph, 13.0, ui.theme.accent);
                    x += 16.0;
                }
            }
        }
        ui.painter
            .text_clipped(x, more.y + 3.0, &label, 13.0, text, edit.x - x - 4.0);
        if !interactive {
            return;
        }
        if hovered || chosen {
            let glyph = if custom.is_some() {
                icon::EDIT
            } else {
                icon::TUNE
            };
            if ui.icon_toggle(edit, glyph, false, ui.theme.text_dim) {
                self.edit(reference);
                ui.clear_focus();
                return;
            }
            let tip = if custom.is_some() {
                "Edit the colors"
            } else {
                "Make your own theme from this one"
            };
            ui.tooltip(edit, tip);
            if ui.icon_toggle(more, icon::MORE_VERT, false, ui.theme.text_dim) {
                self.menu = Some(CardMenu {
                    reference: reference.to_string(),
                    x: more.x,
                    y: more.bottom() + 2.0,
                    sure: false,
                    fresh: true,
                });
                return;
            }
            ui.tooltip(more, "Copy, export or delete");
        }
        if ui.hovered(preview) && ui.input.mouse_pressed
            || ui.input.mouse_pressed && hovered && !ui.hovered(edit) && !ui.hovered(more)
        {
            self.library.choose(reference);
            self.note = None;
            ui.clear_focus();
        }
    }

    fn draw_new_card(&mut self, ui: &mut Ui, rect: Rect, interactive: bool) {
        let hovered = ui.hovered(rect);
        let area = Rect::new(rect.x, rect.y, rect.w, rect.h - CARD_LABEL_H);
        let lit = ui.animate(
            ui::motion::key("theme_new", "", 0.0, 0.0),
            if hovered { 1.0 } else { 0.0 },
            0.0,
        );
        ui.painter.fill_round_rect(
            area,
            4.0,
            mix_rgba(ui.theme.panel, ui.theme.panel_alt, 0.6 + 0.4 * lit),
        );
        ui.painter
            .stroke_round_rect(area, 4.0, mix_rgba(ui.theme.border, ui.theme.accent, lit));
        let color = mix_rgba(ui.theme.text_dim, ui.theme.accent, lit);
        ui.icon(
            area.x + area.w * 0.5,
            area.y + area.h * 0.5,
            icon::ADD,
            24.0,
            color,
        );
        ui.painter.text_clipped(
            rect.x + 2.0,
            area.bottom() + 8.0,
            "New theme",
            13.0,
            ui.theme.text,
            rect.w - 4.0,
        );
        ui.tooltip(rect, "Make a theme, starting from the one in use");
        if hovered && ui.input.mouse_pressed && interactive {
            let theme = self.library.current();
            let index = self.library.add(NamedTheme {
                name: "My theme".to_string(),
                theme,
            });
            self.start_editing(index);
            ui.clear_focus();
        }
    }

    /// Edit one of the user's themes, or a copy of a preset.
    fn edit(&mut self, reference: &str) {
        let index = match self.library.custom_index(reference) {
            Some(index) => index,
            None => {
                let Some(theme) = self.library.find(reference) else {
                    return;
                };
                let name = format!("My {}", self.library.label(reference));
                self.library.add(NamedTheme { name, theme })
            }
        };
        self.start_editing(index);
    }

    fn start_editing(&mut self, index: usize) {
        let named = &self.library.customs[index];
        let reference = custom_ref(&named.name);
        let theme = named.theme.clone();
        self.editing = Some(Editing {
            index,
            slot: Slot::Accent,
            hue: hue_of(theme.accent, 0.0),
            before: theme.accent,
            undo: Vec::new(),
            redo: Vec::new(),
            in_gesture: false,
            scroll: 0.0,
            left: false,
            tint: 0.5,
            name: named.name.clone(),
            problem: None,
            start: theme,
        });
        self.note = None;
        self.menu = None;
        self.library.choose(&reference);
    }

    fn stop_editing(&mut self) {
        if let Some(editing) = self.editing.take() {
            let theme = &self.library.customs[editing.index].theme;
            // Colors that were chosen are offered elsewhere too.
            for slot in theme::all_slots() {
                let color = slot.get(theme);
                if color != slot.get(&editing.start) && color[3] == 255 {
                    color_picker::remember(&mut self.recent, color);
                }
            }
        }
    }

    // ---- The menu of a card ------------------------------------------------

    /// Draw the open menu over everything else.
    pub(crate) fn draw_menu(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let Some(mut menu) = self.menu.take() else {
            return;
        };
        let custom = self.library.custom_index(&menu.reference);
        let mut entries = vec![
            (
                MenuAction::Edit,
                icon::ADD,
                if custom.is_some() {
                    "Duplicate"
                } else {
                    "Make my own from this"
                },
            ),
            (MenuAction::Copy, icon::CONTENT_COPY, "Copy as text"),
            (MenuAction::Export, icon::DOWNLOAD, "Export to a file…"),
        ];
        if custom.is_some() {
            let label = if menu.sure {
                "Click again to delete"
            } else {
                "Delete"
            };
            entries.push((MenuAction::Delete, icon::DELETE, label));
        }
        let (width, item_h) = (200.0, 26.0);
        let height = entries.len() as f32 * item_h + 8.0;
        let rect = Rect::new(
            menu.x.min(w - width - 4.0).max(4.0),
            menu.y.min(h - height - 4.0),
            width,
            height,
        );
        color_picker::panel(ui, rect);
        let mut chosen = None;
        for (index, (action, glyph, label)) in entries.into_iter().enumerate() {
            let row = Rect::new(
                rect.x + 2.0,
                rect.y + 4.0 + index as f32 * item_h,
                width - 4.0,
                item_h,
            );
            if ui.menu_item(row, glyph, label, matches!(action, MenuAction::Delete)) {
                chosen = Some(action);
            }
        }
        if menu.fresh {
            menu.fresh = false;
            self.menu = Some(menu);
            return;
        }
        let Some(theme) = self.library.find(&menu.reference) else {
            return;
        };
        let named = NamedTheme {
            name: self.library.label(&menu.reference),
            theme,
        };
        match chosen {
            Some(MenuAction::Edit) => {
                let name = if custom.is_some() {
                    named.name
                } else {
                    format!("My {}", named.name)
                };
                let index = self.library.add(NamedTheme {
                    name,
                    theme: named.theme,
                });
                self.start_editing(index);
            }
            Some(MenuAction::Copy) => {
                self.note = Some(if ui::write_clipboard(&theme::theme_to_text(&named)) {
                    (
                        format!("Copied \"{}\". Paste it anywhere to share it.", named.name),
                        false,
                    )
                } else {
                    (
                        "The clipboard can't be reached. Export the theme to a file instead."
                            .to_string(),
                        true,
                    )
                });
            }
            Some(MenuAction::Export) => self.export(&named),
            Some(MenuAction::Delete) if menu.sure => {
                if let Some(index) = custom {
                    self.library.delete(index);
                    self.note = Some((
                        format!("Deleted \"{}\". Cancel brings it back.", named.name),
                        false,
                    ));
                }
            }
            Some(MenuAction::Delete) => {
                menu.sure = true;
                self.menu = Some(menu);
            }
            None if ui.input.mouse_pressed || ui.input.escape => {}
            None => self.menu = Some(menu),
        }
    }

    fn export(&mut self, named: &NamedTheme) {
        let file: String = named
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '-'
                }
            })
            .collect();
        let picked = rfd::FileDialog::new()
            .set_title("Export the theme")
            .add_filter("NeoLOVE themes", &[THEME_EXTENSION])
            .set_file_name(format!("{file}.{THEME_EXTENSION}"))
            .save_file();
        if let Some(path) = picked {
            self.note = Some(match std::fs::write(&path, theme::theme_to_text(named)) {
                Ok(()) => (format!("Exported \"{}\".", named.name), false),
                Err(error) => (format!("The file can't be written: {error}"), true),
            });
        }
    }

    // ---- The theme editor --------------------------------------------------

    /// Draw the theme editor at one side of the window.
    pub(crate) fn draw_editor(&mut self, ui: &mut Ui, w: f32, h: f32, interactive: bool) {
        let Some(mut editing) = self.editing.take() else {
            return;
        };
        // Keys that are typed into a field do nothing else.
        let typing = ui.has_focus();
        let width = PANEL_W.min(w - 16.0);
        let x = if editing.left { 8.0 } else { w - width - 8.0 };
        let panel = Rect::new(x, 8.0, width, h - 16.0);
        // The editor stays usable while the theme isn't.
        let shown = ui.theme.clone();
        theme::fix_contrast(&mut ui.theme);
        ui.shadow(panel);
        ui.painter
            .fill_round_rect(panel, PANEL_RADIUS, ui.theme.panel);
        ui.painter
            .stroke_round_rect(panel, PANEL_RADIUS, ui.theme.border);
        let inner = Rect::new(
            panel.x + 14.0,
            panel.y + 10.0,
            panel.w - 28.0,
            panel.h - 20.0,
        );

        let mut theme = self.library.customs[editing.index].theme.clone();
        let before = theme.clone();
        let mut done = self.draw_title(ui, inner, &mut editing);
        let mut y = inner.y + 34.0;
        if let Some(problem) = &editing.problem {
            ui.painter
                .text_clipped(inner.x, y, problem, 12.0, ui.theme.danger, inner.w);
            y += 18.0;
        }
        let whole_step = self.draw_tools(
            ui,
            Rect::new(inner.x, y, inner.w, 26.0),
            &mut editing,
            &mut theme,
        );
        y += 34.0;
        // A small window keeps room for the list.
        let compact = inner.h < 560.0;
        y = self.draw_picker(
            ui,
            Rect::new(inner.x, y, inner.w, 0.0),
            compact,
            &mut editing,
            &mut theme,
        );
        y = draw_contrast(
            ui,
            Rect::new(inner.x, y, inner.w, 24.0),
            &editing,
            &mut theme,
        );
        let list = Rect::new(
            inner.x - 6.0,
            y + 4.0,
            inner.w + 12.0,
            (inner.bottom() - 40.0 - y).max(0.0),
        );
        self.draw_slots(ui, list, &mut editing, &mut theme);

        // Footer: what is hard to read, and the way back.
        let footer_y = inner.bottom() - 28.0;
        ui.painter.fill_rect(
            Rect::new(panel.x, footer_y - 7.0, panel.w, 1.0),
            ui.theme.border,
        );
        let button = Rect::new(inner.right() - 92.0, footer_y, 92.0, 28.0);
        done |= ui.primary_button(button, "Done");
        ui.tooltip(
            button,
            "Back to the settings, where Save keeps the theme and Cancel doesn't (Esc)",
        );
        let problems = contrast_problems(&theme);
        if problems.is_empty() {
            ui.icon(
                inner.x + 8.0,
                footer_y + 14.0,
                icon::CHECK_CIRCLE,
                15.0,
                ui.theme.text_dim,
            );
            ui.painter.text_clipped(
                inner.x + 20.0,
                footer_y + 7.0,
                "Everything is easy to read",
                12.0,
                ui.theme.text_dim,
                inner.w - 120.0,
            );
        } else {
            let fix = Rect::new(button.x - 76.0, footer_y, 70.0, 28.0);
            ui.icon(
                inner.x + 8.0,
                footer_y + 14.0,
                icon::WARNING,
                15.0,
                ui.theme.selection,
            );
            let text = match problems.len() {
                1 => "1 color is hard to read".to_string(),
                count => format!("{count} colors are hard to read"),
            };
            ui.painter.text_clipped(
                inner.x + 20.0,
                footer_y + 7.0,
                &text,
                12.0,
                ui.theme.text,
                fix.x - inner.x - 26.0,
            );
            if ui.button(fix, "Fix all") {
                theme::fix_contrast(&mut theme);
            }
            ui.tooltip(
                fix,
                "Make these colors lighter or darker until they stand out enough",
            );
        }

        // Keys that a text field doesn't want.
        if !typing && interactive {
            if ui.input.undo {
                editing.step(&mut theme, true);
            } else if ui.input.redo {
                editing.step(&mut theme, false);
            }
            let move_by = ui.input.nudge_y as isize;
            if move_by != 0 {
                let slots: Vec<Slot> = theme::all_slots().collect();
                let index = slots
                    .iter()
                    .position(|slot| *slot == editing.slot)
                    .unwrap_or(0);
                if let Some(slot) = index
                    .checked_add_signed(move_by)
                    .and_then(|index| slots.get(index))
                {
                    editing.pick(*slot, &theme);
                }
            }
            done |= ui.input.escape;
        } else if ui.input.escape {
            ui.clear_focus();
        }

        if interactive {
            let stepped = ui.input.undo || ui.input.redo || whole_step;
            if theme != before && !stepped {
                editing.remember(before);
            }
            if !ui.input.mouse_down && !ui.has_focus() {
                editing.in_gesture = false;
            }
            if theme != self.library.customs[editing.index].theme {
                self.library.customs[editing.index].theme = theme;
                ui.wants_redraw = true;
            }
        }
        ui.theme = shown;
        self.editing = Some(editing);
        if done && interactive {
            ui.clear_focus();
            self.stop_editing();
        }
    }

    fn draw_title(&mut self, ui: &mut Ui, inner: Rect, editing: &mut Editing) -> bool {
        let back = Rect::new(inner.x - 4.0, inner.y, 26.0, 26.0);
        let done = ui.icon_toggle(back, icon::ARROW_BACK, false, ui.theme.text);
        ui.tooltip(back, "Back to the themes (Esc)");
        let swap = Rect::new(inner.right() - 26.0, inner.y, 26.0, 26.0);
        if ui.icon_toggle(swap, icon::SWAP_HORIZ, false, ui.theme.text_dim) {
            editing.left = !editing.left;
        }
        ui.tooltip(swap, "Move this panel to the other side");
        let field = Rect::new(
            back.right() + 6.0,
            inner.y + 1.0,
            swap.x - back.right() - 12.0,
            24.0,
        );
        let response = ui.text_field_with("theme_name", field, &editing.name, "Name", 0.0);
        if response.changed {
            editing.name = response.text.chars().take(MAX_NAME).collect();
            editing.problem = self.library.rename(editing.index, &editing.name).err();
        } else if !ui.is_focused("theme_name") && editing.problem.is_some() {
            // The last name that worked.
            editing.name = self.library.customs[editing.index].name.clone();
            editing.problem = None;
        }
        done
    }

    /// Undo, redo, resets and sharing. Returns whether the theme was swapped
    /// by undo or redo, which are not steps to undo themselves.
    fn draw_tools(
        &mut self,
        ui: &mut Ui,
        row: Rect,
        editing: &mut Editing,
        theme: &mut Theme,
    ) -> bool {
        let mut stepped = false;
        let mut x = row.x - 4.0;
        let mut tool = |ui: &mut Ui, glyph: char, tip: &str, usable: bool| {
            let rect = Rect::new(x, row.y, 28.0, row.h);
            x += 30.0;
            if !usable {
                let color = with_alpha_scaled(ui.theme.text_dim, 0.45);
                ui.icon(rect.x + 14.0, rect.y + 13.0, glyph, 17.0, color);
                return false;
            }
            ui.tooltip(rect, tip);
            ui.icon_toggle(rect, glyph, false, ui.theme.text)
        };
        if tool(ui, icon::UNDO, "Undo (Ctrl+Z)", !editing.undo.is_empty()) {
            editing.step(theme, true);
            stepped = true;
        }
        if tool(ui, icon::REDO, "Redo (Ctrl+Y)", !editing.redo.is_empty()) {
            editing.step(theme, false);
            stepped = true;
        }
        if tool(
            ui,
            icon::RESTART_ALT,
            "Reset every color to how it was",
            *theme != editing.start,
        ) {
            *theme = editing.start.clone();
        }
        let named = NamedTheme {
            name: editing.name.clone(),
            theme: theme.clone(),
        };
        if tool(
            ui,
            icon::CONTENT_COPY,
            "Copy the theme as text, to share it",
            true,
        ) {
            let copied = ui::write_clipboard(&theme::theme_to_text(&named));
            self.note = Some(if copied {
                ("Copied.".to_string(), false)
            } else {
                ("The clipboard can't be reached.".to_string(), true)
            });
        }
        if tool(ui, icon::DOWNLOAD, "Export the theme to a file", true) {
            self.export(&named);
        }
        if let Some((note, bad)) = &self.note {
            let color = if *bad {
                ui.theme.danger
            } else {
                ui.theme.text_dim
            };
            ui.painter.text_clipped(
                x + 6.0,
                row.y + 6.0,
                note,
                12.0,
                color,
                row.right() - x - 6.0,
            );
        }
        stepped
    }

    fn draw_picker(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        compact: bool,
        editing: &mut Editing,
        theme: &mut Theme,
    ) -> f32 {
        let slot = editing.slot;
        let (label, help) = slot_label(slot);
        let mut y = area.y;
        let reset = Rect::new(area.right() - 26.0, y + 2.0, 26.0, 24.0);
        ui.painter
            .text_clipped(area.x, y, label, 14.0, ui.theme.text, area.w - 34.0);
        ui.painter.text_clipped(
            area.x,
            y + 18.0,
            help,
            11.0,
            ui.theme.text_dim,
            area.w - 34.0,
        );
        if slot.get(theme) != slot.get(&editing.start) {
            if ui.icon_toggle(reset, icon::RESTART_ALT, false, ui.theme.text_dim) {
                *slot.of(theme) = slot.get(&editing.start);
                editing.hue = hue_of(slot.get(theme), editing.hue);
            }
            ui.tooltip(reset, "Reset this color");
        }
        y += 38.0;

        let mut color = slot.get(theme);
        let alpha = slot.has_alpha();
        let side = 100.0;
        let strips = if alpha { 56.0 } else { 28.0 };
        let square = Rect::new(
            area.x,
            y,
            area.w - side - strips - 10.0,
            if compact { 64.0 } else { 122.0 },
        );
        let hue = Rect::new(square.right() + 10.0, y, 16.0, square.h);
        let mut changed = color_picker::square(ui, "theme-sv", square, &mut color, editing.hue);
        changed |= color_picker::hue_strip(ui, "theme-hue", hue, &mut color, &mut editing.hue);
        if alpha {
            let strip = Rect::new(hue.right() + 12.0, y, 16.0, square.h);
            changed |= color_picker::alpha_strip(ui, "theme-alpha", strip, &mut color);
        }
        let x = area.right() - side + 4.0;
        let mut typed = color_picker::before_after(
            ui,
            Rect::new(x, y, side - 4.0, 34.0),
            editing.before,
            &mut color,
        );
        typed |= color_picker::hex_field(
            ui,
            "theme_hex",
            Rect::new(x, y + 40.0, side - 4.0, 22.0),
            &mut color,
            alpha,
        );
        for (index, letter) in ["R", "G", "B"].iter().enumerate().filter(|_| !compact) {
            let row = Rect::new(x, y + 66.0 + index as f32 * 19.0, side - 4.0, 18.0);
            ui.painter
                .text(row.x, row.y + 3.0, letter, 11.0, ui.theme.text_dim);
            let value = ui.slider(
                Rect::new(row.x + 14.0, row.y, 52.0, 18.0),
                color[index] as f32,
                0.0,
                255.0,
            );
            if let Some(value) = value {
                color[index] = value.round() as u8;
                typed = true;
            }
            ui.painter.text(
                row.x + 74.0,
                row.y + 3.0,
                &color[index].to_string(),
                11.0,
                ui.theme.text,
            );
        }
        y += square.h + 8.0;

        // Colors this theme has already, then recent ones.
        let rows = if compact { 1 } else { 2 };
        let mut offered: Vec<Rgba> = Vec::new();
        for color in theme::all_slots()
            .filter(|slot| !slot.has_alpha())
            .map(|slot| slot.get(&editing.start))
            .chain(self.recent.iter().copied())
        {
            if !offered.contains(&color) {
                offered.push(color);
            }
        }
        offered.truncate((((area.w + 4.0) / 22.0) as usize) * rows);
        let (picked, height) = color_picker::swatches(ui, area.x, y, area.w, &offered, color);
        if let Some(picked) = picked {
            color = [
                picked[0],
                picked[1],
                picked[2],
                if alpha { color[3] } else { 255 },
            ];
            typed = true;
        }
        if typed {
            editing.hue = hue_of(color, editing.hue);
        }
        if changed || typed {
            let old = slot.get(theme);
            *slot.of(theme) = color;
            // The handle between panels shows the accent, unless it was given
            // a color of its own.
            if slot == Slot::Accent && theme.splitter_hover == old {
                theme.splitter_hover = color;
            }
        }
        y + height + 4.0
    }

    fn draw_slots(&mut self, ui: &mut Ui, view: Rect, editing: &mut Editing, theme: &mut Theme) {
        let content = 128.0
            + SLOTS
                .iter()
                .map(|(_, slots)| 26.0 + slots.len() as f32 * ROW_H)
                .sum::<f32>();
        if ui.hovered(view) && ui.input.scroll != 0.0 {
            editing.scroll -= ui.input.scroll * 40.0;
        }
        editing.scroll = editing.scroll.clamp(0.0, (content - view.h).max(0.0));
        let clip = ui.painter.push_clip(view);
        ui.set_input_clip(view);
        ui.painter
            .fill_rect(Rect::new(view.x, view.y, view.w, 1.0), ui.theme.border);
        let (x, right) = (view.x + 6.0, view.right() - 10.0);
        let mut y = view.y - editing.scroll + 8.0;

        ui.painter
            .text(x, y, "Make it from the accent", 12.0, ui.theme.accent);
        y += 20.0;
        let mut dark = is_dark(theme);
        let shades = Rect::new(x, y, 118.0, 24.0);
        let mut make = false;
        if let Some(index) = ui.segmented(shades, &["Dark", "Light"], usize::from(!dark)) {
            dark = index == 0;
            make = true;
        }
        ui.tooltip(
            shades,
            "Make a dark or a light theme around the accent color",
        );
        let button = Rect::new(right - 92.0, y, 92.0, 24.0);
        make |= ui.icon_button(button, icon::AUTO_FIX, "Make");
        ui.tooltip(
            button,
            "Replace every color with ones that go with the accent",
        );
        ui.painter
            .text(x, y + 32.0, "Tint", 12.0, ui.theme.text_dim);
        let tint = Rect::new(x + 60.0, y + 30.0, right - x - 60.0, 18.0);
        if let Some(value) = ui.slider(tint, editing.tint, 0.0, 1.0) {
            editing.tint = value;
            make = true;
        }
        ui.tooltip(tint, "How much of the accent's hue the panels take on");
        if make {
            let radius = theme.corner_radius;
            *theme = theme::generate(theme.accent, dark, editing.tint);
            theme.corner_radius = radius;
        }
        ui.painter
            .text(x, y + 56.0, "Corners", 12.0, ui.theme.text_dim);
        let corners = Rect::new(x + 60.0, y + 54.0, right - x - 60.0, 18.0);
        if let Some(value) = ui.slider(corners, theme.corner_radius, 0.0, 11.0) {
            theme.corner_radius = theme::clean_radius(value.round());
        }
        ui.tooltip(corners, "How round buttons and fields are");
        y += 84.0;

        let problems = contrast_problems(theme);
        for (group, slots) in SLOTS {
            ui.painter.text(x, y + 6.0, group, 12.0, ui.theme.accent);
            y += 26.0;
            for (slot, label, help) in *slots {
                let row = Rect::new(view.x, y, view.w - 6.0, ROW_H - 1.0);
                y += ROW_H;
                if row.bottom() < view.y || row.y > view.bottom() {
                    continue;
                }
                let chosen = editing.slot == *slot;
                if ui.list_row(row, "", chosen, 0.0) {
                    editing.pick(*slot, theme);
                    ui.clear_focus();
                }
                let face = if chosen {
                    ui.theme.button_active
                } else {
                    ui.theme.panel
                };
                let color = slot.get(theme);
                let swatch = Rect::new(row.x + 8.0, row.y + 4.0, 17.0, 17.0);
                ui.painter.fill_round_rect(swatch, 3.0, color);
                ui.painter.stroke_round_rect(
                    swatch,
                    3.0,
                    mix_rgba(ui.theme.border, ui.theme.text, 0.3),
                );
                let hex = hex_text(color);
                let hex_w = ui.painter.text_width(&hex, 11.0);
                let quiet = readable_text_color(face, ui.theme.text_dim);
                ui.painter
                    .text(row.right() - 8.0 - hex_w, row.y + 7.0, &hex, 11.0, quiet);
                let mut label_right = row.right() - 16.0 - hex_w;
                if problems.contains(slot) {
                    ui.icon(
                        label_right - 7.0,
                        row.y + 12.0,
                        icon::WARNING,
                        14.0,
                        ui.theme.selection,
                    );
                    label_right -= 18.0;
                }
                let text = readable_text_color(face, ui.theme.text);
                let name = if color == slot.get(&editing.start) {
                    (*label).to_string()
                } else {
                    format!("{label} •")
                };
                ui.painter.text_clipped(
                    row.x + 34.0,
                    row.y + 6.0,
                    &name,
                    13.0,
                    text,
                    label_right - row.x - 34.0,
                );
                ui.tooltip(row, help);
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(view, content, editing.scroll);
    }
}

impl Editing {
    fn pick(&mut self, slot: Slot, theme: &Theme) {
        self.slot = slot;
        self.before = slot.get(theme);
        self.hue = hue_of(self.before, self.hue);
    }

    /// Keep the theme as it was before a change, once per drag or typed value.
    fn remember(&mut self, before: Theme) {
        if !self.in_gesture {
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.in_gesture = true;
    }

    fn step(&mut self, theme: &mut Theme, back: bool) {
        let (from, to) = if back {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some(next) = from.pop() {
            to.push(std::mem::replace(theme, next));
            self.hue = hue_of(self.slot.get(theme), self.hue);
        }
    }
}

/// How readable the chosen color is, with a button that makes it so.
fn draw_contrast(ui: &mut Ui, row: Rect, editing: &Editing, theme: &mut Theme) -> f32 {
    let Some(contrast) = contrast_of(theme, editing.slot) else {
        return row.y;
    };
    let sample = Rect::new(row.x, row.y, 34.0, 22.0);
    ui.painter
        .fill_round_rect(sample, 3.0, contrast.on.get(theme));
    ui.painter.stroke_round_rect(sample, 3.0, ui.theme.border);
    ui.painter.text(
        sample.x + 8.0,
        sample.y + 4.0,
        "Aa",
        14.0,
        editing.slot.get(theme),
    );
    let on = slot_label(contrast.on).0.to_lowercase();
    let passes = contrast.passes();
    let text = if passes {
        format!("{:.1}:1 at worst, on {on}. Easy to read.", contrast.ratio)
    } else {
        // Rounded down, so that it never looks like enough.
        format!(
            "{:.1}:1 on {on}. It needs {:.1}:1.",
            (contrast.ratio * 10.0).floor() / 10.0,
            contrast.needed
        )
    };
    let fix = Rect::new(row.right() - 52.0, row.y - 1.0, 52.0, 24.0);
    let room = if passes { row.right() } else { fix.x - 4.0 } - sample.right() - 8.0;
    let color = if passes {
        ui.theme.text_dim
    } else {
        ui.theme.text
    };
    ui.painter
        .text_clipped(sample.right() + 8.0, row.y + 5.0, &text, 12.0, color, room);
    ui.tooltip(
        row,
        "The WCAG contrast ratio. Text needs 4.5:1, and icons and outlines need 3:1",
    );
    if !passes {
        if ui.button(fix, "Fix") {
            *editing.slot.of(theme) = theme::readable_shade(theme, editing.slot);
        }
        ui.tooltip(fix, "Use the nearest shade that stands out enough");
    }
    row.y + 28.0
}

fn read_theme(path: &Path) -> Result<NamedTheme, String> {
    let size = std::fs::metadata(path)
        .map_err(|error| format!("The file can't be read: {error}"))?
        .len();
    if size > 1024 * 1024 {
        return Err("This file is too large to be a theme.".to_string());
    }
    let text = std::fs::read_to_string(path)
        .map_err(|_| "This file isn't text, so it can't be a theme.".to_string())?;
    let mut named = theme::theme_from_text(&text)?;
    if named.name == "Imported theme"
        && let Some(stem) = path.file_stem()
    {
        named.name = stem.to_string_lossy().chars().take(MAX_NAME).collect();
    }
    Ok(named)
}

/// A small editor window in a theme's colors.
pub(crate) fn draw_preview(ui: &mut Ui, rect: Rect, theme: &Theme) {
    let round = 4.0;
    ui.painter.fill_round_rect(rect, round, theme.panel);
    let bar = 11.0;
    ui.painter.fill_round_rect(
        Rect::new(rect.x, rect.y, rect.w, bar + 3.0),
        round,
        theme.toolbar,
    );
    let left_w = (rect.w * 0.27).round();
    let right_w = (rect.w * 0.3).round();
    let body = Rect::new(rect.x, rect.y + bar, rect.w, rect.h - bar);
    // Side panels, with a header each.
    ui.painter
        .fill_rect(Rect::new(body.x, body.y, body.w, body.h - 4.0), theme.panel);
    ui.painter
        .fill_rect(Rect::new(body.x, body.y, left_w, 7.0), theme.header);
    ui.painter.fill_rect(
        Rect::new(body.right() - right_w, body.y, right_w, 7.0),
        theme.header,
    );
    let scene = Rect::new(body.x + left_w, body.y, body.w - left_w - right_w, body.h);
    ui.painter.fill_rect(scene, theme.viewport_bg);
    let mut grid = theme.grid;
    grid[3] = grid[3].max(24);
    for step in 1..5 {
        let x = scene.x + scene.w * step as f32 / 5.0;
        ui.painter
            .fill_rect(Rect::new(x, scene.y, 1.0, scene.h), grid);
    }
    for step in 1..4 {
        let y = scene.y + scene.h * step as f32 / 4.0;
        ui.painter
            .fill_rect(Rect::new(scene.x, y, scene.w, 1.0), grid);
    }
    let line = |ui: &mut Ui, x: f32, y: f32, w: f32, color: Rgba| {
        ui.painter
            .fill_round_rect(Rect::new(x, y, w, 3.0), 1.5, color);
    };
    // Tools: the first is active.
    for index in 0..4 {
        let color = if index == 0 {
            theme.accent
        } else {
            theme.text_dim
        };
        ui.painter.fill_round_rect(
            Rect::new(rect.x + 5.0 + index as f32 * 8.0, rect.y + 3.0, 5.0, 5.0),
            1.5,
            color,
        );
    }
    // The hierarchy, with one row chosen.
    let rows_y = body.y + 11.0;
    ui.painter.fill_rect(
        Rect::new(body.x, rows_y + 6.0, left_w, 8.0),
        theme.button_active,
    );
    ui.painter
        .fill_rect(Rect::new(body.x, rows_y + 6.0, 1.5, 8.0), theme.accent);
    for index in 0..5 {
        let color = if index == 1 {
            readable_text_color(theme.button_active, theme.text)
        } else {
            theme.text
        };
        let indent = if index == 2 || index == 3 { 5.0 } else { 0.0 };
        let length = left_w * [0.5, 0.62, 0.4, 0.46, 0.55][index];
        line(
            ui,
            body.x + 5.0 + indent,
            rows_y + 0.5 + index as f32 * 8.0,
            length,
            color,
        );
    }
    // Something selected in the scene.
    let object = Rect::new(
        scene.x + scene.w * 0.27,
        scene.y + scene.h * 0.28,
        scene.w * 0.42,
        scene.h * 0.4,
    );
    ui.painter
        .fill_rect(object, mix_rgba(theme.viewport_bg, theme.accent, 0.45));
    ui.painter.stroke_rect(object, theme.selection);
    // The inspector: fields, a button and quiet labels.
    let x = body.right() - right_w + 5.0;
    let field_w = right_w - 10.0;
    for index in 0..3 {
        let y = body.y + 12.0 + index as f32 * 11.0;
        line(ui, x, y + 2.0, field_w * 0.32, theme.text_dim);
        let field = Rect::new(x + field_w * 0.42, y, field_w * 0.58, 7.0);
        ui.painter.fill_round_rect(field, 1.5, theme.field);
        ui.painter.stroke_round_rect(field, 1.5, theme.border);
    }
    let button = Rect::new(x, body.y + 47.0, field_w, 9.0);
    if button.bottom() < rect.bottom() - 4.0 {
        ui.painter.fill_round_rect(button, 2.0, theme.button);
        line(
            ui,
            x + field_w * 0.28,
            button.y + 3.0,
            field_w * 0.44,
            readable_text_color(theme.button, theme.text),
        );
    }
    for x in [scene.x, scene.right()] {
        ui.painter
            .fill_rect(Rect::new(x, body.y, 1.0, body.h), theme.border);
    }
    ui.painter
        .stroke_round_rect(rect, round, mix_rgba(theme.border, ui.theme.border, 0.5));
}

#[cfg(test)]
mod tests {
    use super::super::app::EditorConfig;
    use super::super::ui::{FrameInput, Painter, load_fonts};
    use super::*;

    struct Screen {
        panel: ThemePanel,
        pixels: Vec<u32>,
        fonts: ui::Fonts,
        focus: (Option<String>, String, usize, Option<usize>, Option<String>),
    }

    const W: usize = 900;
    const H: usize = 640;

    impl Screen {
        fn new() -> Self {
            Self {
                panel: ThemePanel::new(
                    ThemeLibrary::from_config(&EditorConfig::default()),
                    Vec::new(),
                ),
                pixels: vec![0; W * H],
                fonts: load_fonts().unwrap(),
                focus: Default::default(),
            }
        }

        fn frame(&mut self, input: FrameInput) {
            let painter = Painter::new(&mut self.pixels, W, H, self.fonts.clone());
            let (id, text, cursor, anchor, capture) = std::mem::take(&mut self.focus);
            let mut ui = Ui::new(
                painter,
                input,
                self.panel.theme(),
                id,
                text,
                cursor,
                anchor,
                capture,
            );
            let view = Rect::new(20.0, 20.0, 600.0, 600.0);
            let menu = self.panel.has_menu();
            if self.panel.is_editing() {
                self.panel.draw_editor(&mut ui, W as f32, H as f32, true);
            } else {
                self.panel.draw_gallery(&mut ui, view, view, !menu);
                self.panel.draw_menu(&mut ui, W as f32, H as f32);
            }
            self.focus = ui.into_focus_state();
        }

        fn click(&mut self, x: f32, y: f32) {
            let at = |down| FrameInput {
                mouse_x: x,
                mouse_y: y,
                mouse_pressed: down,
                mouse_down: down,
                ..Default::default()
            };
            self.frame(at(true));
            self.frame(at(false));
        }

        fn card(&self, reference: &str) -> Rect {
            let (items, _) = self.panel.layout(600.0);
            items
                .iter()
                .find_map(|item| match item {
                    Item::Card(found, rect) if found == reference => {
                        Some(Rect::new(rect.x + 20.0, rect.y + 20.0, rect.w, rect.h))
                    }
                    _ => None,
                })
                .unwrap()
        }

        fn edited(&self) -> &Theme {
            &self.panel.library.customs[self.panel.editing.as_ref().unwrap().index].theme
        }
    }

    #[test]
    fn cards_choose_customize_duplicate_and_delete() {
        let mut screen = Screen::new();
        let card = screen.card("slate");
        screen.click(card.x + 30.0, card.y + 30.0);
        assert_eq!(screen.panel.library.active, "slate");
        // The arrow keys go on from there.
        screen.frame(FrameInput {
            nudge_x: 1.0,
            ..Default::default()
        });
        assert_eq!(screen.panel.library.active, "midnight");
        screen.frame(FrameInput {
            nudge_y: 1.0,
            ..Default::default()
        });
        assert_ne!(screen.panel.library.active, "midnight");

        // Customizing a preset edits a copy of it.
        let card = screen.card("slate");
        screen.click(card.right() - 34.0, card.bottom() - 13.0);
        assert!(screen.panel.is_editing());
        assert_eq!(screen.panel.library.active, "custom:My Slate");
        screen.frame(FrameInput {
            escape: true,
            ..Default::default()
        });
        assert!(!screen.panel.is_editing());

        // More > Delete asks once.
        let card = screen.card("custom:My Slate");
        screen.click(card.right() - 11.0, card.bottom() - 13.0);
        let menu = screen.panel.menu.clone().unwrap();
        let delete = (
            menu.x.min(W as f32 - 204.0) + 40.0,
            menu.y + 4.0 + 3.5 * 26.0,
        );
        screen.click(delete.0, delete.1);
        assert_eq!(screen.panel.library.customs.len(), 1);
        screen.click(delete.0, delete.1);
        assert!(screen.panel.library.customs.is_empty());
        assert_eq!(screen.panel.library.active, "dark_plus");
    }

    #[test]
    fn a_drag_in_the_picker_is_one_undo_step() {
        let mut screen = Screen::new();
        screen.panel.edit("dark_plus");
        let start = screen.edited().clone();
        let left = W as f32 - PANEL_W - 8.0 + 14.0;
        let drag = |x: f32, y: f32, pressed: bool| FrameInput {
            mouse_x: left + x,
            mouse_y: 8.0 + 10.0 + 34.0 + 34.0 + 38.0 + y,
            mouse_pressed: pressed,
            mouse_down: true,
            ..Default::default()
        };
        screen.frame(drag(20.0, 20.0, true));
        let first = screen.edited().accent;
        assert_ne!(first, start.accent);
        screen.frame(drag(120.0, 60.0, false));
        assert_ne!(screen.edited().accent, first);
        // The handle between panels goes along with the accent.
        assert_eq!(screen.edited().splitter_hover, screen.edited().accent);
        screen.frame(FrameInput::default());
        screen.frame(FrameInput {
            undo: true,
            ..Default::default()
        });
        assert_eq!(*screen.edited(), start);
        screen.frame(FrameInput {
            redo: true,
            ..Default::default()
        });
        assert_ne!(*screen.edited(), start);
        // Arrow keys pick the next color to edit.
        screen.frame(FrameInput {
            nudge_y: 1.0,
            ..Default::default()
        });
        assert_eq!(screen.panel.editing.as_ref().unwrap().slot, Slot::Selection);
    }

    #[test]
    fn typed_hex_colors_and_names_apply() {
        let mut screen = Screen::new();
        screen.panel.edit("dark_plus");
        let type_into = |screen: &mut Screen, id: &str, text: &str| {
            screen.focus = (Some(id.to_string()), String::new(), 0, None, None);
            screen.frame(FrameInput {
                typed: text.to_string(),
                ..Default::default()
            });
        };
        type_into(&mut screen, "theme_hex", "#aa3377");
        assert_eq!(screen.edited().accent, [0xaa, 0x33, 0x77, 255]);
        type_into(&mut screen, "theme_hex", "what");
        assert_eq!(screen.edited().accent, [0xaa, 0x33, 0x77, 255]);
        type_into(&mut screen, "theme_name", "Plum");
        assert_eq!(screen.panel.library.active, "custom:Plum");
        screen.panel.library.add(NamedTheme {
            name: "Fig".to_string(),
            theme: Theme::default(),
        });
        type_into(&mut screen, "theme_name", "fig");
        assert!(screen.panel.editing.as_ref().unwrap().problem.is_some());
        assert_eq!(screen.panel.library.active, "custom:Plum");
        // Leaving the field brings back the name that works.
        screen.focus = Default::default();
        screen.frame(FrameInput::default());
        assert_eq!(screen.panel.editing.as_ref().unwrap().name, "Plum");
        // Done remembers the colors that were picked.
        screen.frame(FrameInput {
            escape: true,
            ..Default::default()
        });
        assert!(screen.panel.recent.contains(&[0xaa, 0x33, 0x77, 255]));
    }

    #[test]
    fn theme_files_that_are_not_themes_are_refused() {
        let dir = std::env::temp_dir().join(format!("neolove-themes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Sunset.neotheme");
        assert!(read_theme(&path).unwrap_err().contains("can't be read"));
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(read_theme(&path).unwrap_err().contains("isn't text"));
        std::fs::write(&path, r##"{"colors":{"accent":"#f80"}}"##).unwrap();
        let named = read_theme(&path).unwrap();
        assert_eq!(
            (named.name.as_str(), named.theme.accent),
            ("Sunset", [255, 136, 0, 255])
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
