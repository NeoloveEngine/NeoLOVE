//! Editing a form's menu bar, toolbar and context menus in the properties
//! panel: the entries as an outline, and the fields of the chosen one.

use super::*;
use crate::native_app::menu::{self, MenuItem};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Menu,
    Toolbar,
    /// Its outermost entries are the menus, by name.
    Context,
}

impl Part {
    pub(super) const ALL: [Part; 3] = [Self::Menu, Self::Toolbar, Self::Context];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Menu => "Menu bar",
            Self::Toolbar => "Toolbar",
            Self::Context => "Context menus",
        }
    }

    pub(super) fn items(self, form: &mut Form) -> &mut Vec<MenuItem> {
        match self {
            Self::Menu => &mut form.menu,
            Self::Toolbar => &mut form.toolbar,
            Self::Context => &mut form.context_menus,
        }
    }
}

/// What the buttons above an outline do to the chosen entry.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    Add,
    Remove,
    Up,
    Down,
    /// Into the submenu of the entry above it.
    Indent,
    /// Out of its submenu.
    Outdent,
}

/// The list an entry is in; its place there is the last number of its path.
fn siblings<'a>(items: &'a mut Vec<MenuItem>, path: &[usize]) -> Option<&'a mut Vec<MenuItem>> {
    match path {
        [] => None,
        [_] => Some(items),
        [first, rest @ ..] => siblings(&mut items.get_mut(*first)?.items, rest),
    }
}

fn entry<'a>(items: &'a mut Vec<MenuItem>, path: &[usize]) -> Option<&'a mut MenuItem> {
    siblings(items, path)?.get_mut(*path.last()?)
}

/// Every entry's path, in the order they are shown.
fn outline(items: &[MenuItem], above: &[usize], out: &mut Vec<Vec<usize>>) {
    for (index, item) in items.iter().enumerate() {
        let path: Vec<usize> = above.iter().copied().chain([index]).collect();
        out.push(path.clone());
        outline(&item.items, &path, out);
    }
}

/// Change the outline; where the chosen entry is afterwards. `None` when it
/// cannot be done.
fn change(items: &mut Vec<MenuItem>, part: Part, path: &[usize], edit: Edit, new: MenuItem) -> Option<Vec<usize>> {
    let mut to = path.to_vec();
    let Some(&at) = path.last() else {
        return (edit == Edit::Add).then(|| {
            items.push(new);
            vec![items.len() - 1]
        });
    };
    let list = siblings(items, path)?;
    if at >= list.len() {
        return None;
    }
    match edit {
        // The first entry of a new context menu goes in it.
        Edit::Add if part == Part::Context && path.len() == 1 => {
            list[at].items.push(new);
            to.push(list[at].items.len() - 1);
        }
        Edit::Add => {
            list.insert(at + 1, new);
            *to.last_mut()? += 1;
        }
        Edit::Remove => {
            list.remove(at);
            if at > 0 {
                *to.last_mut()? -= 1;
            } else if list.is_empty() {
                to.pop();
            }
        }
        Edit::Up if at > 0 => {
            list.swap(at, at - 1);
            *to.last_mut()? -= 1;
        }
        Edit::Down if at + 1 < list.len() => {
            list.swap(at, at + 1);
            *to.last_mut()? += 1;
        }
        Edit::Indent if at > 0 && !list[at - 1].is_separator() && part != Part::Toolbar => {
            // Context menus stay outermost.
            if part == Part::Context && path.len() == 1 {
                return None;
            }
            let item = list.remove(at);
            let into = &mut list[at - 1].items;
            into.push(item);
            let last = into.len() - 1;
            *to.last_mut()? -= 1;
            to.push(last);
        }
        Edit::Outdent if path.len() > if part == Part::Context { 2 } else { 1 } => {
            let item = list.remove(at);
            to.pop();
            siblings(items, &to)?.insert(to.last()? + 1, item);
            *to.last_mut()? += 1;
        }
        _ => return None,
    }
    Some(to)
}

impl Designer {
    /// An entry with a name nothing on the form has.
    fn new_entry(&self) -> MenuItem {
        let mut names: Vec<String> = self.form.controls.iter().map(|control| control.name.clone()).collect();
        for items in [&self.form.menu, &self.form.toolbar, &self.form.context_menus] {
            menu::visit(items, &mut |item| names.push(item.name.clone()));
        }
        let number = (1..).find(|number| !names.contains(&format!("item{number}"))).unwrap_or(1);
        MenuItem::new(&format!("item{number}"), &format!("Item {number}"), "")
    }

    pub(super) fn menu_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, part: Part) {
        let mut paths = Vec::new();
        outline(part.items(&mut self.form), &[], &mut paths);
        let chosen = self
            .menu_at
            .clone()
            .filter(|(at, path)| *at == part && paths.contains(path))
            .map(|(_, path)| path)
            .unwrap_or_default();

        let mut wanted = None;
        let buttons = [
            (Edit::Add, icon::ADD, "Add an entry below"),
            (Edit::Remove, icon::DELETE, "Remove the entry and what is in it"),
            (Edit::Up, icon::ARROW_UPWARD, "Move up"),
            (Edit::Down, icon::ARROW_DOWNWARD, "Move down"),
            (Edit::Outdent, icon::CHEVRON_LEFT, "Move out of its submenu"),
            (Edit::Indent, icon::CHEVRON_RIGHT, "Make it a submenu entry of the one above"),
        ];
        let count = if part == Part::Toolbar { 4 } else { 6 };
        let mut x = rows.x;
        for (edit, glyph, tip) in buttons.into_iter().take(count) {
            let rect = Rect::new(x, rows.y, 30.0, 26.0);
            if ui.icon_button(rect, glyph, "") {
                wanted = Some(edit);
            }
            ui.tooltip(rect, tip);
            x += 34.0;
        }
        if part == Part::Context {
            let rect = Rect::new(x + 4.0, rows.y, rows.right() - x - 4.0, 26.0);
            if ui.button(rect, "New menu") {
                self.checkpoint("");
                let menus = &mut self.form.context_menus;
                let number = (1..)
                    .find(|number| !menus.iter().any(|menu| menu.name == format!("menu{number}")))
                    .unwrap_or(1);
                menus.push(MenuItem { name: format!("menu{number}"), ..MenuItem::default() });
                self.menu_at = Some((part, vec![menus.len() - 1]));
                ui.clear_focus();
            }
        }
        rows.y += 32.0;
        // Entries of a context menu need one to be in.
        if part == Part::Context && chosen.is_empty() && wanted == Some(Edit::Add) {
            wanted = None;
            self.status = "Add a menu first, with New menu".into();
        }

        for path in &paths {
            let Some(item) = entry(part.items(&mut self.form), path) else {
                continue;
            };
            let own_name = part == Part::Context && path.len() == 1;
            let label = if own_name {
                item.name.clone()
            } else if item.is_separator() {
                "--------".to_string()
            } else {
                menu::plain_text(&item.text)
            };
            let row = Rect::new(rows.x, rows.y, rows.w, 22.0);
            if ui.list_row(row, &label, *path == chosen, 6.0 + (path.len() - 1) as f32 * 14.0) {
                self.menu_at = Some((part, path.clone()));
                ui.clear_focus();
            }
            rows.y += 22.0;
        }
        if paths.is_empty() {
            rows.note(ui, "Nothing here yet.");
        } else {
            rows.y += 8.0;
        }
        if let Some(edit) = wanted {
            let new = self.new_entry();
            let mut changed = part.items(&mut self.form).clone();
            if let Some(path) = change(&mut changed, part, &chosen, edit, new) {
                self.checkpoint("");
                *part.items(&mut self.form) = changed;
                self.menu_at = Some((part, path));
                ui.clear_focus();
            }
            return;
        }
        let Some(item) = entry(part.items(&mut self.form), &chosen).cloned() else {
            return;
        };
        self.entry_properties(ui, rows, part, &chosen, &item);
    }

    /// The fields of the chosen entry.
    fn entry_properties(&mut self, ui: &mut Ui, rows: &mut PropertyRows, part: Part, path: &[usize], item: &MenuItem) {
        let id = |field: &str| format!("menu_{part:?}_{path:?}_{field}");
        let menu_itself = part == Part::Context && path.len() == 1;
        let mut edited = item.clone();
        let mut key = String::new();
        let mut fields = vec![("Name", "name", &mut edited.name)];
        if !menu_itself {
            fields.push(("Text", "text", &mut edited.text));
        }
        if !menu_itself && !item.is_separator() {
            fields.push(("Shortcut", "shortcut", &mut edited.shortcut));
            if part == Part::Toolbar {
                fields.push(("Picture", "image", &mut edited.image));
                fields.push(("Tooltip", "tooltip", &mut edited.tooltip));
            }
        }
        for (label, field, value) in fields {
            if let Some(text) = rows.text(ui, label, &id(field), value) {
                *value = text;
                key = id(field);
            }
        }
        if !menu_itself && !item.is_separator() {
            for (label, value) in [
                ("Enabled", &mut edited.enabled),
                ("Has a check mark", &mut edited.checkable),
                ("Checked", &mut edited.checked),
            ] {
                if let Some(on) = rows.check(ui, label, *value) {
                    *value = on;
                }
            }
        }
        if edited != *item {
            self.checkpoint(&key);
            if let Some(entry) = entry(part.items(&mut self.form), path) {
                *entry = edited;
            }
        }
        if menu_itself {
            // Controls and the form keep showing a menu that was renamed.
            let new = part.items(&mut self.form)[path[0]].name.clone();
            if new != item.name && !item.name.is_empty() {
                let users = self.form.controls.iter_mut().map(|control| &mut control.context_menu);
                for user in users.chain([&mut self.form.context_menu]).filter(|user| **user == item.name) {
                    user.clone_from(&new);
                }
            }
            return;
        }
        if !item.name.is_empty() && item.items.is_empty() && !item.is_separator() {
            rows.gap();
            if ui.icon_button(Rect::new(rows.x, rows.y, rows.w, 28.0), icon::CODE, "Edit click handler")
                && (!self.dirty() || self.save())
            {
                let target = self.script_name(&item.name);
                self.insert_handler(&target, "click", false);
            }
            rows.y += 34.0;
        }
        rows.note(ui, "Text \"-\" is a line. \"&\" marks the letter that Alt picks it with. Entries that share a name are one command.");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(items: &[MenuItem]) -> String {
        items
            .iter()
            .map(|item| match item.items.is_empty() {
                true => item.text.clone(),
                false => format!("{}({})", item.text, texts(&item.items)),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn outlines_are_edited_in_place() {
        let new = |text: &str| MenuItem::new("", text, "");
        let mut items = Vec::new();
        let mut at = Vec::new();
        for (edit, text, result) in [
            (Edit::Add, "File", "File"),
            (Edit::Add, "Open", "File Open"),
            (Edit::Indent, "", "File(Open)"),
            (Edit::Add, "Save", "File(Open Save)"),
            (Edit::Up, "", "File(Save Open)"),
            (Edit::Outdent, "", "File(Open) Save"),
            (Edit::Up, "", "Save File(Open)"),
            (Edit::Down, "", "File(Open) Save"),
            (Edit::Remove, "", "File(Open)"),
        ] {
            at = change(&mut items, Part::Menu, &at, edit, new(text)).unwrap_or_else(|| panic!("{edit:?}"));
            assert_eq!(texts(&items), result, "{edit:?}");
        }
        assert_eq!(at, [0]);
        // What cannot be done changes nothing.
        for edit in [Edit::Up, Edit::Down, Edit::Indent, Edit::Outdent] {
            assert_eq!(change(&mut items, Part::Menu, &[0], edit, new("")), None);
        }
        assert_eq!(change(&mut items, Part::Menu, &[7], Edit::Remove, new("")), None);
        assert_eq!(change(&mut items, Part::Menu, &[0, 0], Edit::Remove, new("")), Some(vec![0]));
        assert_eq!(texts(&items), "File");
    }

    #[test]
    fn context_menus_stay_outermost() {
        let new = |text: &str| MenuItem::new("", text, "");
        let mut items = vec![new("one"), new("two")];
        assert_eq!(change(&mut items, Part::Context, &[1], Edit::Indent, new("")), None);
        assert_eq!(change(&mut items, Part::Context, &[1], Edit::Add, new("a")), Some(vec![1, 0]));
        assert_eq!(change(&mut items, Part::Context, &[1, 0], Edit::Outdent, new("")), None);
        assert_eq!(texts(&items), "one two(a)");
    }
}
