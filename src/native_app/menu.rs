//! Menu bars, context menus and toolbars: how forms describe them, and the
//! flat list of entries that toolkits build them from.

use super::form::Form;
use serde::{Deserialize, Serialize};

/// One entry of a menu, a submenu or a toolbar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct MenuItem {
    /// What scripts call it; entries that share a name are one command.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// "-" is a separator.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Like "Ctrl+Shift+S"; Ctrl is Command on macOS.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shortcut: String,
    /// A picture in the project, shown on toolbars.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub image: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub tooltip: String,
    /// Choosing it switches its check mark.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub checkable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub checked: bool,
    #[serde(skip_serializing_if = "Clone::clone")]
    pub enabled: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<MenuItem>,
}

impl Default for MenuItem {
    fn default() -> Self {
        Self {
            name: String::new(),
            text: String::new(),
            shortcut: String::new(),
            image: String::new(),
            tooltip: String::new(),
            checkable: false,
            checked: false,
            enabled: true,
            items: Vec::new(),
        }
    }
}

impl MenuItem {
    pub(crate) fn new(name: &str, text: &str, shortcut: &str) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
            shortcut: shortcut.into(),
            ..Self::default()
        }
    }

    #[cfg(test)]
    pub(crate) fn separator() -> Self {
        Self::new("", "-", "")
    }

    #[cfg(test)]
    pub(crate) fn submenu(text: &str, items: Vec<MenuItem>) -> Self {
        Self {
            text: text.into(),
            items,
            ..Self::default()
        }
    }

    pub(crate) fn is_separator(&self) -> bool {
        self.text == "-"
    }
}

/// Visit every entry, outer entries first.
pub(crate) fn visit(items: &[MenuItem], each: &mut dyn FnMut(&MenuItem)) {
    for item in items {
        each(item);
        visit(&item.items, each);
    }
}

pub(crate) fn visit_mut(items: &mut [MenuItem], each: &mut dyn FnMut(&mut MenuItem)) {
    for item in items {
        each(item);
        visit_mut(&mut item.items, each);
    }
}

/// A key with modifiers, as "Ctrl+Shift+S" says it. Key events use the same
/// text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// A letter, a digit, a sign or one of [`KEYS`].
    pub key: String,
}

/// Keys with a name.
pub(crate) const KEYS: [&str; 30] = [
    "Enter", "Escape", "Space", "Tab", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown", "Left",
    "Right", "Up", "Down", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Plus", "Minus",
    "Comma",
];

impl Shortcut {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut shortcut = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: String::new(),
        };
        for word in text.split('+').map(str::trim) {
            match word.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => shortcut.ctrl = true,
                "shift" => shortcut.shift = true,
                "alt" | "option" => shortcut.alt = true,
                _ if !shortcut.key.is_empty() => {
                    return Err(format!("{text:?} has two keys; write a shortcut like \"Ctrl+Shift+S\""));
                }
                lower => {
                    let named = match lower {
                        "esc" => Some("Escape"),
                        "return" => Some("Enter"),
                        "del" => Some("Delete"),
                        _ => KEYS.iter().copied().find(|key| key.eq_ignore_ascii_case(lower)),
                    };
                    let single = word.chars().count() == 1;
                    shortcut.key = match named {
                        Some(key) => key.to_string(),
                        None if single => word.to_uppercase(),
                        None => return Err(format!("{word:?} in the shortcut {text:?} is not a key")),
                    };
                }
            }
        }
        if shortcut.key.is_empty() {
            return Err(format!("the shortcut {text:?} has no key; write one like \"Ctrl+S\""));
        }
        Ok(shortcut)
    }

    /// The character of a one-character key, or of a named sign.
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    #[cfg_attr(windows, allow(dead_code))]
    pub(crate) fn character(&self) -> Option<char> {
        match self.key.as_str() {
            "Plus" => Some('+'),
            "Minus" => Some('-'),
            "Comma" => Some(','),
            "Space" => Some(' '),
            key => {
                let mut chars = key.chars();
                chars.next().filter(|_| chars.next().is_none())
            }
        }
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (on, word) in [(self.ctrl, "Ctrl+"), (self.shift, "Shift+"), (self.alt, "Alt+")] {
            if on {
                f.write_str(word)?;
            }
        }
        f.write_str(&self.key)
    }
}

/// A title without the "&" that marks its access key.
pub(crate) fn plain_text(text: &str) -> String {
    text.replace("&&", "\0").replace('&', "").replace('\0', "&")
}

/// One line of a menu as toolkits get it: entries in order, each with the
/// index of the entry whose submenu it is in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    /// Reported back when the user chooses it.
    pub id: usize,
    pub parent: Option<usize>,
    pub text: String,
    pub shortcut: Option<Shortcut>,
    pub checkable: bool,
    pub checked: bool,
    pub enabled: bool,
    pub separator: bool,
    pub submenu: bool,
}

/// Flatten `items`; ids count up from `first`, in [`visit`] order.
pub(crate) fn entries(items: &[MenuItem], first: usize) -> Vec<Entry> {
    fn walk(items: &[MenuItem], parent: Option<usize>, first: usize, out: &mut Vec<Entry>) {
        for item in items {
            let index = out.len();
            out.push(Entry {
                id: first + index,
                parent,
                text: item.text.clone(),
                shortcut: Shortcut::parse(&item.shortcut).ok(),
                checkable: item.checkable || item.checked,
                checked: item.checked,
                enabled: item.enabled,
                separator: item.is_separator(),
                submenu: !item.items.is_empty(),
            });
            walk(&item.items, Some(index), first, out);
        }
    }
    let mut out = Vec::new();
    walk(items, None, first, &mut out);
    out
}

/// The first mistake in a form's menus.
pub(super) fn check(form: &Form) -> Result<(), String> {
    let mut problem = None;
    let mut check = |item: &MenuItem| {
        let what = if item.name.is_empty() { &item.text } else { &item.name };
        if !item.name.is_empty() && !super::form::is_valid_name(&item.name) {
            problem.get_or_insert(format!(
                "menu item {:?} needs a name of letters, digits and _, not starting with a digit",
                item.name
            ));
        }
        if !item.name.is_empty() && form.controls.iter().any(|control| control.name == item.name) {
            problem.get_or_insert(format!("a menu item and a control are both named {:?}", item.name));
        }
        if !item.shortcut.is_empty()
            && let Err(error) = Shortcut::parse(&item.shortcut)
        {
            problem.get_or_insert(format!("menu item {what:?}: {error}"));
        }
    };
    visit(&form.menu, &mut check);
    visit(&form.toolbar, &mut check);
    for menu in &form.context_menus {
        visit(&menu.items, &mut check);
    }
    if let Some(problem) = problem {
        return Err(problem);
    }
    for (index, menu) in form.context_menus.iter().enumerate() {
        if menu.name.is_empty() {
            return Err("a context menu needs a name".into());
        }
        if form.context_menus[..index].iter().any(|other| other.name == menu.name) {
            return Err(format!("two context menus are named {:?}", menu.name));
        }
    }
    let users = form.controls.iter().map(|control| (&control.name, &control.context_menu));
    for (who, menu) in users.chain([(&form.title, &form.context_menu)]) {
        if !menu.is_empty() && !form.context_menus.iter().any(|other| other.name == *menu) {
            return Err(format!("{who} uses the context menu {menu:?}, which the form does not have"));
        }
    }
    for button in [&form.accept_button, &form.cancel_button] {
        if !button.is_empty() && !form.controls.iter().any(|control| control.name == *button) {
            return Err(format!("there is no button named {button:?} for Enter or Escape to press"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_parse_and_print() {
        for (text, printed) in [
            ("ctrl + shift + s", "Ctrl+Shift+S"),
            ("Cmd+esc", "Ctrl+Escape"),
            ("f5", "F5"),
            ("alt+pageup", "Alt+PageUp"),
            ("Ctrl+Plus", "Ctrl+Plus"),
        ] {
            assert_eq!(Shortcut::parse(text).unwrap().to_string(), printed);
        }
        for bad in ["", "Ctrl", "Ctrl+", "A+B", "Ctrl+Banana"] {
            assert!(Shortcut::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn entries_keep_their_place_in_submenus() {
        let items = vec![
            MenuItem::submenu(
                "File",
                vec![
                    MenuItem::new("open", "Open", "Ctrl+O"),
                    MenuItem::separator(),
                    MenuItem::submenu("Recent", vec![MenuItem::new("a", "a.txt", "")]),
                ],
            ),
            MenuItem::new("about", "About", ""),
        ];
        let entries = entries(&items, 10);
        let places: Vec<_> = entries.iter().map(|entry| (entry.id, entry.parent, entry.text.as_str())).collect();
        assert_eq!(
            places,
            [
                (10, None, "File"),
                (11, Some(0), "Open"),
                (12, Some(0), "-"),
                (13, Some(0), "Recent"),
                (14, Some(3), "a.txt"),
                (15, None, "About"),
            ]
        );
        assert!(entries[2].separator && entries[3].submenu && !entries[5].submenu);
    }

    #[test]
    fn mistakes_are_explained() {
        let with = |edit: &dyn Fn(&mut Form)| {
            let mut form = Form::starter("Demo");
            edit(&mut form);
            form.validate().unwrap_err()
        };
        assert!(with(&|form| form.menu.push(MenuItem::new("a b", "x", ""))).contains("a b"));
        assert!(with(&|form| form.menu.push(MenuItem::new("nameBox", "x", ""))).contains("nameBox"));
        assert!(with(&|form| form.menu.push(MenuItem::new("x", "x", "Ctrl+Nope"))).contains("Nope"));
        assert!(with(&|form| form.context_menu = "gone".into()).contains("gone"));
        assert!(with(&|form| form.accept_button = "gone".into()).contains("gone"));
    }
}
