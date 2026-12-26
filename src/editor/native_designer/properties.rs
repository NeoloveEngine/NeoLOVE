//! The properties panel's sections for layout, look and behavior, and the
//! kinds of rows they are made of.

use super::menu_editor::Part;
use super::*;
use crate::native_app::form::{Align, Cursor, Dock, WindowState};

impl PropertyRows {
    pub(super) fn right(&self) -> f32 {
        self.x + self.w
    }

    /// A button that goes through `choices`.
    pub(super) fn choice(&mut self, ui: &mut Ui, label: &str, shown: &str, choices: usize) -> bool {
        ui.painter.text(self.x, self.y + 6.0, label, 13.0, ui.theme.text_dim);
        let rect = Rect::new(self.x + Self::LABEL_W, self.y, self.w - Self::LABEL_W, 26.0);
        self.y += 32.0;
        ui.dropdown_button(rect, shown) && choices > 1
    }

    /// One of an enum's words.
    fn word<T: Copy + PartialEq>(
        &mut self,
        ui: &mut Ui,
        label: &str,
        now: T,
        all: &[T],
        word: fn(T) -> &'static str,
    ) -> Option<T> {
        let at = all.iter().position(|value| *value == now).unwrap_or(0);
        self.choice(ui, label, word(now), all.len()).then(|| all[(at + 1) % all.len()])
    }

    /// One of `names`, or none.
    fn name(&mut self, ui: &mut Ui, label: &str, now: &str, names: &[String]) -> Option<String> {
        let shown = if now.is_empty() { "(none)" } else { now };
        let next = names.iter().position(|name| name == now).map_or(0, |at| at + 1);
        self.choice(ui, label, shown, names.len() + 1).then(|| names.get(next).cloned().unwrap_or_default())
    }

    fn color(&mut self, ui: &mut Ui, label: &str, id: &str, value: &str) -> Option<String> {
        let full = self.w;
        let swatch = Rect::new(self.right() - 24.0, self.y + 2.0, 22.0, 22.0);
        self.w -= 30.0;
        let changed = self.text(ui, label, id, value);
        self.w = full;
        match crate::native_app::bitmap::parse_color(value) {
            Some(color) => ui.painter.fill_round_rect(swatch, 3.0, color),
            // The system's own color.
            None => ui.painter.stroke_line(swatch.x + 4.0, swatch.bottom() - 4.0, swatch.right() - 4.0, swatch.y + 4.0, ui.theme.text_dim),
        }
        ui.painter.stroke_round_rect(swatch, 3.0, ui.theme.border);
        changed
    }

    /// Texts, each in a field of its own.
    fn list(&mut self, ui: &mut Ui, label: &str, id: &str, list: &[String]) -> Option<Vec<String>> {
        let mut changed = None;
        ui.painter.text(self.x, self.y + 4.0, label, 13.0, ui.theme.text_dim);
        let add = Rect::new(self.right() - 26.0, self.y, 26.0, 22.0);
        if ui.icon_button(add, icon::ADD, "") {
            changed = Some(list.iter().cloned().chain([String::new()]).collect());
        }
        ui.tooltip(add, "Add a line at the end");
        self.y += 26.0;
        for (index, line) in list.iter().enumerate() {
            let field = Rect::new(self.x, self.y, self.w - 30.0, 24.0);
            let response = ui.text_field(&format!("{id}_{index}"), field, line);
            if response.changed {
                let mut list = list.to_vec();
                list[index] = response.text;
                changed = Some(list);
            }
            let remove = Rect::new(self.right() - 26.0, self.y, 26.0, 24.0);
            if ui.icon_button(remove, icon::CLOSE, "") {
                let mut list = list.to_vec();
                list.remove(index);
                ui.clear_focus();
                changed = Some(list);
            }
            self.y += 27.0;
        }
        self.y += 6.0;
        changed
    }
}

/// Cells of a table's row as they are typed.
fn cells(text: &str) -> Vec<String> {
    text.split('|').map(|cell| cell.trim().to_string()).collect()
}

impl Designer {
    /// A heading that folds what is below it.
    fn section(&mut self, ui: &mut Ui, rows: &mut PropertyRows, label: &'static str) -> bool {
        let open = self.open_sections.contains(label);
        let header = Rect::new(rows.x - 4.0, rows.y, rows.w + 8.0, 26.0);
        if ui.collapsing_header(header, label, open) != open {
            if open {
                self.open_sections.remove(label);
            } else {
                self.open_sections.insert(label);
            }
        }
        rows.y += 32.0;
        open
    }

    fn context_menu_names(&self) -> Vec<String> {
        self.form.context_menus.iter().map(|menu| menu.name.clone()).collect()
    }

    pub(super) fn control_sections(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        if self.section(ui, rows, "Layout") {
            self.layout_properties(ui, rows, index);
        }
        if self.section(ui, rows, "Look") {
            self.look_properties(ui, rows, index);
        }
        if self.section(ui, rows, "Behavior") {
            self.behavior_properties(ui, rows, index);
        }
    }

    /// Put an edited copy of a control back. Typing in one field is one undo
    /// step: `field` names it.
    fn apply(&mut self, index: usize, edited: Control, field: &str) {
        if self.form.controls[index] != edited {
            let key = if field.is_empty() { String::new() } else { format!("prop_{index}_{field}") };
            self.checkpoint(&key);
            self.form.controls[index] = edited;
        }
    }

    fn layout_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        let control = &self.form.controls[index];
        let mut edited = control.clone();
        let parent = self.form.parent_of(index).map(|parent| self.form.controls[parent].clone());
        let id = |field: &str| format!("prop_{index}_{field}");
        let mut field = "";

        ui.painter.text(rows.x, rows.y + 6.0, "Anchor", 13.0, ui.theme.text_dim);
        let width = (rows.w - PropertyRows::LABEL_W - 12.0) / 4.0;
        let mut x = rows.x + PropertyRows::LABEL_W;
        for (label, on, tip) in [
            ("L", &mut edited.anchor.left, "Keep its distance to the left edge"),
            ("T", &mut edited.anchor.top, "Keep its distance to the top edge"),
            ("R", &mut edited.anchor.right, "Keep its distance to the right edge"),
            ("B", &mut edited.anchor.bottom, "Keep its distance to the bottom edge"),
        ] {
            let rect = Rect::new(x, rows.y, width, 26.0);
            let face = if *on { ui.theme.accent } else { ui.theme.panel_alt };
            if ui.button_colored(rect, label, face, ui.theme.text) {
                *on = !*on;
            }
            ui.tooltip(rect, tip);
            x += width + 4.0;
        }
        rows.y += 32.0;
        if let Some(dock) = rows.word(ui, "Dock", edited.dock, Dock::ALL, Dock::as_str) {
            edited.dock = dock;
        }
        if edited.kind.is_container()
            && let Some(value) = rows.number(ui, "Padding", &id("padding"), edited.padding as f64)
        {
            edited.padding = (value as f32).max(0.0);
            field = "padding";
        }
        if let Some(parent) = &parent {
            match parent.kind {
                ControlKind::Tabs => {
                    let pages = parent.items.len().max(1);
                    let at = edited.page.clamp(0, pages as i32 - 1) as usize;
                    let shown = parent.items.get(at).cloned().unwrap_or_default();
                    if rows.choice(ui, "Tab", &shown, pages) {
                        edited.page = ((at + 1) % pages) as i32;
                    }
                }
                ControlKind::Split => {
                    let names = if parent.vertical { ["top", "bottom"] } else { ["left", "right"] };
                    let at = edited.page.clamp(0, 1);
                    if rows.choice(ui, "Pane", names[at as usize], 2) {
                        edited.page = 1 - at;
                    }
                }
                _ => {}
            }
        }
        if let Some(value) = rows.number(ui, "Tab key order", &id("tab_index"), edited.tab_index as f64) {
            edited.tab_index = value as i32;
            field = "tab_index";
        }
        let moved = edited.page != control.page;
        self.apply(index, edited, field);
        if moved {
            self.reveal(index);
        }
    }

    fn look_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        let mut edited = self.form.controls[index].clone();
        let id = |field: &str| format!("prop_{index}_{field}");
        let mut field = "";
        for (label, key, value) in [("Color", "color", &mut edited.color), ("Background", "background", &mut edited.background)] {
            if let Some(color) = rows.color(ui, label, &id(key), value) {
                *value = color;
                field = key;
            }
        }
        if let Some(font) = rows.text(ui, "Font", &id("font"), &edited.font) {
            edited.font = font;
            field = "font";
        }
        if let Some(size) = rows.number(ui, "Font size", &id("font_size"), edited.font_size as f64) {
            edited.font_size = (size as f32).clamp(0.0, 400.0);
            field = "font_size";
        }
        for (label, value) in
            [("Bold", &mut edited.bold), ("Italic", &mut edited.italic), ("Underline", &mut edited.underline)]
        {
            if let Some(on) = rows.check(ui, label, *value) {
                *value = on;
            }
        }
        if let Some(align) = rows.word(ui, "Align text", edited.align, Align::ALL, Align::as_str) {
            edited.align = align;
        }
        if let Some(cursor) = rows.word(ui, "Pointer", edited.cursor, Cursor::ALL, Cursor::as_str) {
            edited.cursor = cursor;
        }
        rows.note(ui, "Empty colors and fonts, and size 0, are the system's own.");
        self.apply(index, edited, field);
    }

    fn behavior_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        let mut edited = self.form.controls[index].clone();
        let kind = edited.kind;
        let id = |field: &str| format!("prop_{index}_{field}");
        let mut field = "";
        let mut texts = vec![("Tooltip", "tooltip", &mut edited.tooltip)];
        if matches!(kind, ControlKind::TextBox | ControlKind::TextArea | ControlKind::NumberBox | ControlKind::FilePicker)
            || (kind == ControlKind::ComboBox && edited.editable)
        {
            texts.push(("Placeholder", "placeholder", &mut edited.placeholder));
        }
        if kind == ControlKind::Link {
            texts.push(("Opens", "url", &mut edited.url));
        }
        for (label, key, value) in texts {
            if let Some(text) = rows.text(ui, label, &id(key), value) {
                *value = text;
                field = key;
            }
        }
        if let Some(name) = rows.name(ui, "Right click", &edited.context_menu, &self.context_menu_names()) {
            edited.context_menu = name;
        }
        if matches!(kind, ControlKind::TextBox | ControlKind::TextArea)
            && let Some(value) = rows.number(ui, "Max. length", &id("max_length"), edited.max_length as f64)
        {
            edited.max_length = value.clamp(0.0, u32::MAX as f64) as u32;
            field = "max_length";
        }
        if kind == ControlKind::NumberBox {
            if let Some(value) = rows.number(ui, "Step", &id("step"), edited.step) {
                edited.step = value.max(0.0);
                field = "step";
            }
            if let Some(value) = rows.number(ui, "Decimals", &id("decimals"), edited.decimals as f64) {
                edited.decimals = value.clamp(0.0, 10.0) as u32;
                field = "decimals";
            }
        }
        let mut checks = Vec::new();
        if kind == ControlKind::TextBox {
            checks.push(("Password", &mut edited.password));
        }
        if kind.is_text_input() {
            checks.push(("Read only", &mut edited.read_only));
        }
        if kind == ControlKind::TextArea {
            checks.push(("Don't wrap lines", &mut edited.no_wrap));
        }
        if kind.has_multi() {
            checks.push(("Select several rows", &mut edited.multi));
        }
        match kind {
            ControlKind::ComboBox => checks.push(("Any text can be typed", &mut edited.editable)),
            ControlKind::Table => {
                checks.push(("Cells can be edited", &mut edited.editable));
                checks.push(("Headers sort", &mut edited.sortable));
            }
            ControlKind::Slider => checks.push(("Upright", &mut edited.vertical)),
            ControlKind::ProgressBar => {
                checks.push(("Upright", &mut edited.vertical));
                checks.push(("Busy, without a value", &mut edited.indeterminate));
            }
            ControlKind::Split => checks.push(("Panes above each other", &mut edited.vertical)),
            _ => {}
        }
        for (label, value) in checks {
            if let Some(on) = rows.check(ui, label, *value) {
                *value = on;
            }
        }
        self.apply(index, edited, field);
    }

    /// What tables, trees, tabs and split panes show.
    pub(super) fn data_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, index: usize) {
        let mut edited = self.form.controls[index].clone();
        let id = |field: &str| format!("prop_{index}_{field}");
        let mut field = "";
        match edited.kind {
            ControlKind::Tree => {
                if let Some(items) = rows.list(ui, "Items (two spaces: one level in)", &id("items"), &edited.items) {
                    edited.items = items;
                    field = "items";
                }
            }
            ControlKind::Table => {
                if let Some(columns) = rows.list(ui, "Columns (Title:width:align)", &id("columns"), &edited.columns) {
                    edited.columns = columns;
                    field = "columns";
                }
                let lines: Vec<String> = edited.rows.iter().map(|row| row.join(" | ")).collect();
                if let Some(lines) = rows.list(ui, "Rows (cell | cell)", &id("rows"), &lines) {
                    edited.rows = lines.iter().map(|line| cells(line)).collect();
                    field = "rows";
                }
            }
            ControlKind::Split => {
                if let Some(value) = rows.number(ui, "Bar at", &id("bar"), edited.value) {
                    edited.value = value.max(0.0);
                    field = "bar";
                }
            }
            _ => {}
        }
        let lines = edited.rows.len() + edited.columns.len() + edited.items.len();
        let control = &self.form.controls[index];
        if lines != control.rows.len() + control.columns.len() + control.items.len() {
            field = "";
        }
        self.apply(index, edited, field);
    }

    pub(super) fn form_sections(&mut self, ui: &mut Ui, rows: &mut PropertyRows) {
        if self.section(ui, rows, "Window") {
            self.window_properties(ui, rows);
        }
        for part in Part::ALL {
            if self.section(ui, rows, part.label()) {
                self.menu_properties(ui, rows, part);
            }
        }
    }

    fn window_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows) {
        // The controls stay where they are.
        let mut edited = Form { controls: Vec::new(), ..self.form.clone() };
        let mut key = "";
        for (label, id, value) in [
            ("Min. width", "form_min_width", &mut edited.min_width),
            ("Min. height", "form_min_height", &mut edited.min_height),
            ("Max. width", "form_max_width", &mut edited.max_width),
            ("Max. height", "form_max_height", &mut edited.max_height),
            ("Padding", "form_padding", &mut edited.padding),
        ] {
            if let Some(number) = rows.number(ui, label, id, *value as f64) {
                *value = (number as f32).max(0.0);
                key = id;
            }
        }
        for (label, id, value) in [("Icon", "form_icon", &mut edited.icon), ("Status bar", "form_status", &mut edited.status)] {
            if let Some(text) = rows.text(ui, label, id, value) {
                *value = text;
                key = id;
            }
        }
        for (label, value) in [
            ("Show the status bar", &mut edited.status_bar),
            ("Always on top", &mut edited.topmost),
            ("Remember size and position", &mut edited.remember),
        ] {
            if let Some(on) = rows.check(ui, label, *value) {
                *value = on;
            }
        }
        if let Some(state) = rows.word(ui, "Opens", edited.state, WindowState::ALL, WindowState::as_str) {
            edited.state = state;
        }
        let buttons: Vec<String> = self
            .form
            .controls
            .iter()
            .filter(|control| control.kind == ControlKind::Button)
            .map(|control| control.name.clone())
            .collect();
        for (label, value) in [("Enter presses", &mut edited.accept_button), ("Escape presses", &mut edited.cancel_button)] {
            if let Some(name) = rows.name(ui, label, value, &buttons) {
                *value = name;
            }
        }
        if let Some(name) = rows.name(ui, "Right click", &edited.context_menu, &self.context_menu_names()) {
            edited.context_menu = name;
        }
        if edited != (Form { controls: Vec::new(), ..self.form.clone() }) {
            self.checkpoint(key);
            edited.controls = std::mem::take(&mut self.form.controls);
            self.form = edited;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_rows_are_typed_as_cells() {
        assert_eq!(cells("a | b|c"), ["a", "b", "c"]);
        assert_eq!(cells(""), [""]);
        // Typing keeps cells that are still empty.
        assert_eq!(cells("a | "), ["a", ""]);
    }
}
