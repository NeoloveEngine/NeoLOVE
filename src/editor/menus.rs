//! Menus and the searchable list for adding components. Both can be used with
//! the arrow keys and Enter.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::*;
use crate::editor::ui::readable_text_color;

const ITEM_H: f32 = 26.0;
const GAP_H: f32 = 9.0;

/// What a menu item belongs with. A line is drawn where this changes.
fn group(action: &Action) -> u8 {
    match action {
        Action::NewScene | Action::LoadScene | Action::SaveScene | Action::ExportScene => 1,
        Action::RunScene
        | Action::PauseResumeRun
        | Action::StepRun
        | Action::RestartRun
        | Action::StopRun
        | Action::BuildProject
        | Action::OpenMobileEmulator => 2,
        Action::OpenPlugins | Action::OpenProjectWindowSettings | Action::OpenEditorSettings => 3,
        Action::Rename(_) | Action::Duplicate(_) | Action::Copy(_) | Action::Paste => 4,
        Action::ToggleActive(_)
        | Action::FrameSelected(_)
        | Action::ResetTransform(_)
        | Action::FitCollider3D(_) => 5,
        Action::OpenSelectionTools(..)
        | Action::OpenHierarchyTools(..)
        | Action::OpenArrangeTools(..)
        | Action::OpenViewTools(..) => 6,
        Action::Unparent(_) | Action::AddEntity(_) => 7,
        Action::NewFolder
        | Action::NewScript
        | Action::NewShader
        | Action::NewAnimation
        | Action::NewMaterial
        | Action::NewPhysicsMaterial => 8,
        Action::OpenProjectInVscode | Action::InstallVscodeExtension | Action::RevealInExplorer => 9,
        Action::Delete(_) => 10,
        Action::SelectAll | Action::InvertSelection => 11,
        Action::SelectVisible
        | Action::SelectHidden
        | Action::SelectLocked
        | Action::SelectActive
        | Action::SelectInactive => 12,
        Action::Align(_) => 13,
        Action::BringToFront
        | Action::SendToBack
        | Action::BringForward
        | Action::SendBackward
        | Action::NudgeZ(_) => 14,
        Action::CollapseSelected
        | Action::ExpandSelected
        | Action::CollapseAll
        | Action::ExpandAll => 15,
        Action::ResetPanels => 16,
        Action::RunPluginCommand(..) | Action::OpenPluginWindow(..) => 17,
        Action::ToggleProject | Action::ToggleProjectUndocked => 18,
        Action::ToggleHierarchy | Action::ToggleHierarchyUndocked => 19,
        Action::ToggleInspector | Action::ToggleInspectorUndocked => 20,
        Action::ClosePanel(_) => 21,
        // Stays with the items above it.
        _ => 0,
    }
}

/// Items that open another menu.
fn has_submenu(action: &Action) -> bool {
    group(action) == 6
}

fn shortcut(action: &Action) -> Option<&'static str> {
    Some(match action {
        Action::Rename(_) => "F2",
        Action::Duplicate(_) => "Ctrl+D",
        Action::Copy(_) => "Ctrl+C",
        Action::Paste => "Ctrl+V",
        Action::Delete(_) => "Del",
        Action::FrameSelected(_) => "F",
        Action::RunScene => "F5",
        Action::StopRun => "Shift+F5",
        _ => return None,
    })
}

/// Some labels carry their shortcut after a wide space.
fn split_label(item: &MenuItem) -> (&str, Option<&str>) {
    match item.label.split_once("   ") {
        Some((label, keys)) => (label.trim_end(), Some(keys.trim())),
        None => (&item.label, shortcut(&item.action)),
    }
}

/// Which items have a line above them.
fn separators(items: &[MenuItem]) -> Vec<bool> {
    let mut current = 0;
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let group = group(&item.action);
            let line = index > 0 && group != 0 && current != 0 && group != current;
            if group != 0 {
                current = group;
            }
            line
        })
        .collect()
}

/// The next item for an arrow key, going around at the ends.
fn step(row: Option<usize>, by: f32, count: usize) -> Option<usize> {
    if count == 0 || by == 0.0 {
        return row.filter(|row| *row < count);
    }
    Some(match row {
        None if by > 0.0 => 0,
        None => count - 1,
        Some(row) if by > 0.0 => (row + 1) % count,
        Some(row) => (row + count - 1) % count,
    })
}

impl EditorApp {
    /// Forget which row the arrow keys were on.
    pub(super) fn reset_popup_row(&mut self) {
        self.popup_row = None;
        self.popup_scroll = 0.0;
        self.popup_mouse = None;
    }

    /// The pointer takes over from the arrow keys when it moves.
    pub(super) fn pointer_moved(&mut self, ui: &Ui) -> bool {
        let at = (ui.input.mouse_x, ui.input.mouse_y);
        self.popup_mouse
            .replace(at)
            .is_some_and(|before| before != at)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_menu(
        &mut self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        items: Vec<MenuItem>,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        if !interactive {
            self.reset_popup_row();
        }
        let lines = separators(&items);
        let width = items
            .iter()
            .map(|item| {
                let (label, keys) = split_label(item);
                let keys = keys.map_or(0.0, |keys| ui.painter.text_width(keys, 12.0) + 24.0);
                let arrow = if has_submenu(&item.action) { 20.0 } else { 0.0 };
                ui.painter.text_width(label, 14.0) + 42.0 + keys + arrow
            })
            .fold(200.0_f32, f32::max)
            .min(360.0);
        let content =
            items.len() as f32 * ITEM_H + lines.iter().filter(|line| **line).count() as f32 * GAP_H;
        let height = (content + 8.0).min(h - 8.0);
        let px = x.min(w - width - 4.0).max(2.0);
        let py = y.min(h - height - 4.0).max(2.0);
        let rect = Rect::new(px, py, width, height);
        self.popup_block = Some(rect);
        crate::editor::color_picker::panel(ui, rect);

        let view = Rect::new(px, py + 4.0, width, height - 8.0);
        let hidden = (content - view.h).max(0.0);
        if ui.input.scroll != 0.0 && ui.hovered(rect) {
            self.popup_scroll -= ui.input.scroll * ITEM_H * 2.0;
        }
        if self.pointer_moved(ui) {
            self.popup_row = None;
        }
        let mut moved = false;
        if interactive && ui.input.nudge_y != 0.0 {
            self.popup_row = step(self.popup_row, ui.input.nudge_y, items.len());
            moved = true;
        }
        // A letter goes to the next item that starts with it.
        if interactive && let Some(typed) = ui.input.typed.chars().find(|c| c.is_alphanumeric()) {
            let from = self.popup_row.map_or(0, |row| row + 1);
            let starts = |index: &usize| {
                items[*index]
                    .label
                    .chars()
                    .next()
                    .is_some_and(|first| first.to_lowercase().eq(typed.to_lowercase()))
            };
            let next = (0..items.len())
                .map(|offset| (from + offset) % items.len())
                .find(starts);
            moved |= next.is_some();
            self.popup_row = next.or(self.popup_row);
        }
        let tops: Vec<f32> = lines
            .iter()
            .scan(0.0, |top, line| {
                if *line {
                    *top += GAP_H;
                }
                let at = *top;
                *top += ITEM_H;
                Some(at)
            })
            .collect();
        if moved && let Some(top) = self.popup_row.map(|row| tops[row]) {
            self.popup_scroll = self.popup_scroll.min(top).max(top + ITEM_H - view.h);
        }
        self.popup_scroll = self.popup_scroll.clamp(0.0, hidden);

        let mut chosen: Option<Action> = None;
        let clip = ui.painter.push_clip(view);
        ui.set_input_clip(view);
        for (index, item) in items.iter().enumerate() {
            let top = view.y + tops[index] - self.popup_scroll;
            if lines[index] {
                let line = Rect::new(px + 8.0, top - GAP_H * 0.5, width - 16.0, 1.0);
                ui.painter.fill_rect(line, ui.theme.border);
            }
            let (label, keys) = split_label(item);
            let row = Rect::new(px + 2.0, top, width - 4.0, ITEM_H);
            let lit = self.popup_row == Some(index);
            let pointer = self.popup_row.is_none();
            if ui.menu_row(row, item.glyph, label, item.danger, lit, pointer)
                || lit && interactive && ui.input.enter
            {
                chosen = Some(item.action.clone());
            }
            let over = lit || pointer && ui.hovered(row);
            let face = if over {
                ui.theme.button_active
            } else {
                ui.theme.panel
            };
            let quiet = readable_text_color(face, ui.theme.text_dim);
            if has_submenu(&item.action) {
                ui.icon(
                    row.right() - 12.0,
                    row.y + ITEM_H * 0.5,
                    icon::CHEVRON_RIGHT,
                    16.0,
                    quiet,
                );
            } else if let Some(keys) = keys {
                let keys_w = ui.painter.text_width(keys, 12.0);
                ui.painter
                    .text(row.right() - 10.0 - keys_w, row.y + 5.0, keys, 12.0, quiet);
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(view, content, self.popup_scroll);

        // On the opening frame (`!interactive`) ignore clicks entirely so the
        // click that opened the menu does not immediately close it.
        let clicked_outside = interactive
            && ui.input.mouse_pressed
            && !rect.contains(ui.input.mouse_x, ui.input.mouse_y);
        if let Some(action) = chosen.filter(|_| interactive) {
            self.reset_popup_row();
            ui.input.enter = false;
            self.perform(action);
        } else if !clicked_outside {
            self.popup = Some(Popup::Menu { x, y, items });
        }
    }

    /// The searchable "Add Component" picker. Its search field has the focus
    /// from the start, and Enter adds the marked row. Custom scripts that call
    /// `IComponentPicker(Behaviour)` appear alongside core components.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn draw_component_picker(
        &mut self,
        ui: &mut Ui,
        x: f32,
        y: f32,
        mut query: String,
        mut scroll: f32,
        entries: Vec<ComponentPickerEntry>,
        w: f32,
        h: f32,
        interactive: bool,
    ) {
        const PAD: f32 = 8.0;
        const HEADING_H: f32 = 24.0;
        const HELP_H: f32 = 44.0;
        if !interactive {
            self.reset_popup_row();
        }
        let searching = !query.trim().is_empty();
        let rows = arrange(&entries, &query);
        let row_h = |row: &Row| {
            if matches!(row, Row::Heading(_)) {
                HEADING_H
            } else {
                ITEM_H
            }
        };
        let full: f32 = arrange(&entries, "").iter().map(row_h).sum();
        let with_help = entries.iter().any(|entry| summary(&entry.label).is_some());
        let help_h = if with_help { HELP_H } else { 0.0 };

        // The size stays the same while searching, so nothing jumps about.
        let width = 320.0_f32.min(w - 8.0);
        let chrome = PAD * 2.0 + 26.0 + 6.0 + help_h;
        let list_h = full.min(380.0).min(h - 8.0 - chrome).max(ITEM_H * 2.0);
        let height = chrome + list_h;
        let px = x.min(w - width - 4.0).max(2.0);
        let py = y.min(h - height - 4.0).max(2.0);
        let rect = Rect::new(px, py, width, height);
        self.popup_block = Some(rect);
        crate::editor::color_picker::panel(ui, rect);

        // Enter is captured before drawing the field, which clears focus on Enter.
        let submit = interactive && ui.input.enter;
        let field = Rect::new(px + PAD, py + PAD, width - PAD * 2.0, 26.0);
        let search = ui.search_field("component_picker_search", field, &query, "Search");
        let mut rows = rows;
        if search.changed {
            query = search.text;
            scroll = 0.0;
            self.popup_row = None;
            rows = arrange(&entries, &query);
        }

        let choices: Vec<usize> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Entry(index) => Some(*index),
                Row::Heading(_) => None,
            })
            .collect();
        let list = Rect::new(px, field.bottom() + 6.0, width, list_h);
        let content: f32 = rows.iter().map(row_h).sum();
        let hidden = (content - list.h).max(0.0);
        if interactive && ui.hovered(list) && ui.input.scroll != 0.0 {
            scroll -= ui.input.scroll * ITEM_H * 2.0;
            ui.wants_redraw = true;
        }
        let moved = interactive && ui.input.nudge_y != 0.0;
        let pointer = self.pointer_moved(ui);
        if moved {
            let from = self.popup_row.or(Some(0));
            self.popup_row = step(from, ui.input.nudge_y, choices.len());
        }
        let mut marked = self
            .popup_row
            .unwrap_or(0)
            .min(choices.len().saturating_sub(1));
        if moved {
            let mut top = 0.0;
            for row in &rows {
                if matches!(row, Row::Entry(index) if choices.get(marked) == Some(index)) {
                    scroll = scroll.min(top).max(top + ITEM_H - list.h);
                    // The first heading comes back into view with its entry.
                    if marked == 0 {
                        scroll = 0.0;
                    }
                }
                top += row_h(row);
            }
        }
        scroll = scroll.clamp(0.0, hidden);

        let mut chosen: Option<Action> = None;
        let clip = ui.painter.push_clip(list);
        ui.set_input_clip(list);
        let mut top = list.y - scroll;
        let mut position = 0;
        for row in &rows {
            let area = Rect::new(px + 4.0, top, width - 12.0, row_h(row));
            top += area.h;
            match row {
                Row::Heading(title) => {
                    ui.painter
                        .text(px + PAD + 4.0, area.y + 6.0, title, 11.0, ui.theme.text_dim);
                }
                Row::Entry(index) => {
                    if pointer && ui.hovered(area) {
                        marked = position;
                        self.popup_row = Some(position);
                    }
                    let entry = &entries[*index];
                    let lit = marked == position;
                    if area.bottom() >= list.y
                        && area.y <= list.bottom()
                        && ui.menu_row(area, entry.glyph, &entry.label, false, lit, false)
                    {
                        chosen = Some(entry.action.clone());
                    }
                    if searching && lit {
                        let color = readable_text_color(ui.theme.button_active, ui.theme.text_dim);
                        let title = component_group(entry);
                        let title_w = ui.painter.text_width(title, 11.0);
                        let label_end =
                            area.x + 28.0 + ui.painter.text_width(&entry.label, 14.0) + 8.0;
                        if area.right() - 8.0 - title_w > label_end {
                            ui.painter.text(
                                area.right() - 8.0 - title_w,
                                area.y + 6.0,
                                title,
                                11.0,
                                color,
                            );
                        }
                    }
                    position += 1;
                }
            }
        }
        ui.reset_input_clip();
        ui.painter.set_clip_raw(clip);
        ui.scroll_thumb(list, content, scroll);

        if choices.is_empty() {
            let title = format!("Nothing is called \"{}\"", query.trim());
            let hint = "Scripts that call IComponentPicker are listed too.";
            let y = list.y + (list.h - 80.0).clamp(0.0, 40.0);
            ui.empty_state(
                list,
                y,
                icon::SEARCH,
                &title,
                if with_help { hint } else { "" },
            );
        }

        // What the marked component does.
        if with_help {
            let help = Rect::new(px, rect.bottom() - HELP_H, width, HELP_H);
            ui.painter.fill_rect(
                Rect::new(help.x + 1.0, help.y, help.w - 2.0, 1.0),
                ui.theme.border,
            );
            let text = choices.get(marked).map(|index| help_text(&entries[*index]));
            if let Some(text) = text {
                let lines = wrap_line(&ui.painter, &text, 11.0, width - PAD * 2.0 - 4.0);
                for (index, line) in lines.iter().take(2).enumerate() {
                    let line = if index == 1 && lines.len() > 2 {
                        format!("{line}…")
                    } else {
                        line.clone()
                    };
                    let y = help.y + 7.0 + index as f32 * 15.0;
                    ui.painter.text_clipped(
                        px + PAD + 2.0,
                        y,
                        &line,
                        11.0,
                        ui.theme.text_dim,
                        width - PAD * 2.0,
                    );
                }
            }
        }

        if submit && chosen.is_none() {
            chosen = choices
                .get(marked)
                .map(|index| entries[*index].action.clone());
        }
        let clicked_outside = interactive
            && ui.input.mouse_pressed
            && !rect.contains(ui.input.mouse_x, ui.input.mouse_y);
        if let Some(action) = chosen.filter(|_| interactive) {
            ui.clear_focus();
            self.reset_popup_row();
            self.perform(action);
        } else if clicked_outside {
            ui.clear_focus();
        } else {
            self.popup = Some(Popup::ComponentPicker {
                x,
                y,
                query,
                scroll,
                entries,
            });
        }
    }
}

enum Row {
    Heading(&'static str),
    Entry(usize),
}

/// The rows to show: by group, or the best matches first.
fn arrange(entries: &[ComponentPickerEntry], query: &str) -> Vec<Row> {
    let query = query.trim().to_lowercase();
    if !query.is_empty() {
        let mut found: Vec<(u8, usize)> = entries
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| Some((match_rank(&entry.label, &query)?, index)))
            .collect();
        found.sort();
        return found
            .into_iter()
            .map(|(_, index)| Row::Entry(index))
            .collect();
    }
    let groups: Vec<&'static str> = entries.iter().map(component_group).collect();
    let mut order: Vec<&'static str> = Vec::new();
    for group in GROUPS.iter().chain(&groups) {
        if groups.contains(group) && !order.contains(group) {
            order.push(*group);
        }
    }
    let mut rows = Vec::new();
    for title in order {
        if !title.is_empty() {
            rows.push(Row::Heading(title));
        }
        rows.extend(
            (0..entries.len())
                .filter(|index| groups[*index] == title)
                .map(Row::Entry),
        );
    }
    rows
}

/// How well a name matches: its start, the start of a word in it, the first
/// letters of its words, or anywhere in it. `None` if it doesn't.
fn match_rank(name: &str, query: &str) -> Option<u8> {
    let lower = name.to_lowercase();
    if lower.starts_with(query) {
        return Some(0);
    }
    let chars: Vec<char> = name.chars().collect();
    let starts: Vec<usize> = (0..chars.len())
        .filter(|index| {
            let previous = index.checked_sub(1).map(|index| chars[index]);
            chars[*index].is_uppercase() && !previous.is_some_and(char::is_uppercase)
                || previous.is_none_or(|previous| !previous.is_alphanumeric())
        })
        .collect();
    let from = |index: usize| chars[index..].iter().collect::<String>().to_lowercase();
    if starts.iter().any(|index| from(*index).starts_with(query)) {
        return Some(1);
    }
    let initials: String = starts.iter().map(|index| chars[*index]).collect();
    if initials.to_lowercase().starts_with(query) {
        return Some(2);
    }
    lower.contains(query).then_some(3)
}

const SCRIPTS: &str = "Your scripts";
/// The order of the groups.
const GROUPS: [&str; 10] = [
    "Clipboard",
    SCRIPTS,
    "Drawing",
    "Interface",
    "Physics",
    "Camera and light",
    "Sound",
    "Animation",
    "Organization",
    "Advanced",
];

fn component_group(entry: &ComponentPickerEntry) -> &'static str {
    match &entry.action {
        Action::PasteComponent(_) => "Clipboard",
        Action::AddScriptComponent(..) => SCRIPTS,
        Action::AddComponent(_, name) => match name.as_str() {
            "Script" => SCRIPTS,
            name if ADVANCED_COMPONENTS.contains(&name) => "Advanced",
            "TextBox" | "TextLabel" | "TextInput" | "Panel" | "ScrollList" | "Button"
            | "Slider" | "Dropdown" | "ScreenSpace" | "EntityScaler" => "Interface",
            "Collider2D"
            | "Rigidbody2D"
            | "Rigidbody3D"
            | "Collider3D"
            | "Trigger3D"
            | "Joint3D"
            | "CharacterController3D"
            | "Raycast3D" => "Physics",
            "Camera" | "Camera3D" | "MouseLook3D" | "Light2D" | "LightOccluder2D" | "Light3D"
            | "Environment3D" | "ReflectionProbe3D" => "Camera and light",
            "SpatialSound2D" | "AudioSource3D" | "AudioListener3D" => "Sound",
            "AnimationController" => "Animation",
            "Tag" | "Layer" | "LODGroup3D" | "Visibility3D" | "RenderLayer3D" => "Organization",
            _ => "Drawing",
        },
        _ => "",
    }
}

fn help_text(entry: &ComponentPickerEntry) -> String {
    match &entry.action {
        Action::PasteComponent(_) => "Add a copy of the component you copied.".to_string(),
        Action::AddScriptComponent(_, path) => format!("Your script {path}"),
        Action::AddComponent(_, name) if name == "Script" => {
            "Run a script of this project on the entity.".to_string()
        }
        _ => summary(&entry.label).unwrap_or_default().to_string(),
    }
}

/// The first sentence of a component's page in the manual.
fn summary(name: &str) -> Option<&'static str> {
    static SUMMARIES: OnceLock<HashMap<String, String>> = OnceLock::new();
    SUMMARIES
        .get_or_init(|| {
            crate::manual_source::pages()
                .into_iter()
                .filter_map(|page| {
                    let slug = page.slug.strip_prefix("component-")?.to_string();
                    Some((slug, first_sentence(page.body)))
                })
                .collect()
        })
        .get(&name.to_lowercase())
        .map(String::as_str)
}

fn first_sentence(body: &str) -> String {
    let paragraph: Vec<&str> = body
        .lines()
        .map(str::trim)
        .skip_while(|line| line.is_empty() || line.starts_with('#') || line.starts_with("<!--"))
        .take_while(|line| !line.is_empty())
        .collect();
    let paragraph = paragraph.join(" ");
    let mut text = String::new();
    let mut chars = paragraph.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' | '`' | '[' => {}
            // The target of a link.
            ']' if chars.peek() == Some(&'(') => {
                let _ = chars.by_ref().find(|c| *c == ')');
            }
            '.' if chars.peek().is_none_or(|next| *next == ' ') => {
                text.push('.');
                break;
            }
            c => text.push(c),
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> ComponentPickerEntry {
        ComponentPickerEntry {
            label: name.to_string(),
            glyph: ' ',
            action: Action::AddComponent(1, name.to_string()),
        }
    }

    #[test]
    fn components_are_grouped_and_the_best_match_is_first() {
        let names: Vec<&str> = CORE_COMPONENTS
            .iter()
            .chain(ADVANCED_COMPONENTS)
            .copied()
            .chain(["Script"])
            .collect();
        let entries: Vec<_> = names.iter().map(|name| entry(name)).collect();
        let rows = arrange(&entries, "");
        let shown = rows
            .iter()
            .filter(|row| matches!(row, Row::Entry(_)))
            .count();
        assert_eq!(shown, entries.len(), "every component has a row");
        assert!(matches!(rows[0], Row::Heading(SCRIPTS)));

        let found = |query: &str| -> Vec<&str> {
            arrange(&entries, query)
                .iter()
                .map(|row| match row {
                    Row::Entry(index) => names[*index],
                    Row::Heading(title) => title,
                })
                .collect()
        };
        assert_eq!(found("sprite")[0], "Sprite2D");
        assert_eq!(found("body")[0], "Rigidbody2D");
        assert_eq!(found("light")[0], "Light2D");
        // The first letters of the words.
        assert_eq!(found("cc")[0], "CharacterController3D");
        assert!(found("nothing like it").is_empty());
    }

    #[test]
    fn every_component_says_what_it_does() {
        for name in CORE_COMPONENTS.iter().chain(ADVANCED_COMPONENTS) {
            let text = summary(name).unwrap_or_else(|| panic!("{name} has no page"));
            assert!(
                text.len() > 15 && !text.contains(['[', '*', '`']),
                "{name}: {text}"
            );
        }
    }

    #[test]
    fn menus_show_shortcuts_and_lines_between_groups() {
        let item = |action, label: &str| MenuItem {
            action,
            glyph: ' ',
            label: label.into(),
            danger: false,
        };
        let items = [
            item(Action::NewScene, "New Scene"),
            item(Action::SaveScene, "Save Scene     Ctrl+S"),
            item(Action::RunScene, "Run Project"),
            item(Action::BuildProject, "Build Project…"),
        ];
        assert_eq!(separators(&items), [false, false, true, false]);
        assert_eq!(split_label(&items[1]), ("Save Scene", Some("Ctrl+S")));
        assert_eq!(split_label(&items[2]), ("Run Project", Some("F5")));
        assert_eq!(step(None, 1.0, 3), Some(0));
        assert_eq!(step(Some(2), 1.0, 3), Some(0));
        assert_eq!(step(None, -1.0, 3), Some(2));
        assert_eq!(step(None, 1.0, 0), None);
    }
}
