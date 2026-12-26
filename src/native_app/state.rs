//! What the runtime knows about the app's windows, controls and menus, and
//! how it keeps the toolkit in step with it.

use super::bitmap::{self, Canvas};
use super::form::{Align, Column, Control, ControlKind, Cursor, Form, WindowState};
use super::layout::{self, Area, Node};
use super::menu::{self, Entry, MenuItem};
use super::{Backend, DialogScript, EventKind, Frame, Prop, Rect, Timer, lua_error};
use mlua::Function;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Heights of the bars the runtime puts around a form's controls.
pub(crate) const TOOLBAR_HEIGHT: f32 = 40.0;
pub(crate) const STATUS_HEIGHT: f32 = 26.0;

/// A form's window.
pub(super) struct Window {
    pub(super) name: String,
    /// Without its controls.
    pub(super) form: Form,
    pub(super) open: bool,
    /// The room for controls: the contents without toolbar and status bar.
    pub(super) size: (f32, f32),
    /// The menu bar as the toolkit has it.
    pub(super) menu: Vec<Entry>,
}

impl Window {
    /// Heights of the toolbar and the status bar.
    pub(super) fn bars(&self) -> (f32, f32) {
        bars(&self.form)
    }
}

pub(crate) fn bars(form: &Form) -> (f32, f32) {
    (
        if form.toolbar.is_empty() { 0.0 } else { TOOLBAR_HEIGHT },
        if form.status_bar { STATUS_HEIGHT } else { 0.0 },
    )
}

/// The part of the runtime a control the form doesn't list belongs to.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Part {
    /// A toolbar button and its [`Choice`].
    Tool(usize),
    Bar,
}

/// A live control and the window it is in. The control's rectangle is where
/// the layout put it.
pub(super) struct Live {
    pub(super) control: Control,
    pub(super) window: usize,
    parent: Option<usize>,
    pub(super) part: Option<Part>,
    /// Its place in the form.
    order: usize,
    /// Where it was put last, and the size of its container then.
    base: Area,
    within: (f32, f32),
    /// What the toolkit was told.
    sent: (Rect, bool, bool),
}

/// Something the user can choose from a menu or toolbar.
#[derive(Clone)]
pub(super) struct Choice {
    pub(super) window: usize,
    pub(super) name: String,
    pub(super) text: String,
    checkable: bool,
    /// The named menu it is in, and its place there.
    pub(super) owner: String,
    pub(super) index: usize,
}

/// What a name in a script stands for.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    Control(usize),
    Window(usize),
    /// A menu item or toolbar button, and its key in `State::commands`.
    Command(usize),
    Tray,
}

/// Handler keys sit above every control id.
const WINDOW_KEY: usize = 1 << 40;
const COMMAND_KEY: usize = 1 << 41;
const TRAY_KEY: usize = 1 << 42;

impl Target {
    pub(super) fn key(&self) -> usize {
        match self {
            Self::Control(id) => *id,
            Self::Window(window) => WINDOW_KEY + window,
            Self::Command(command) => COMMAND_KEY + command,
            Self::Tray => TRAY_KEY,
        }
    }
}

/// The event being handled, for `forms.event()`.
#[derive(Clone)]
pub(super) struct Current {
    pub(super) kind: EventKind,
    pub(super) name: String,
    pub(super) x: f64,
    pub(super) y: f64,
    pub(super) text: String,
    pub(super) row: i64,
    pub(super) column: i64,
}

pub(super) struct State {
    pub(super) backend: Rc<dyn Backend>,
    pub(super) root: PathBuf,
    /// Where the app may write.
    pub(super) data_root: PathBuf,
    /// The project's icon, for forms without one of their own.
    pub(super) icon: String,
    pub(super) windows: Vec<Window>,
    /// Indexed by control id; destroyed controls leave `None`.
    pub(super) controls: Vec<Option<Live>>,
    pub(super) handlers: HashMap<(usize, EventKind), Vec<Function>>,
    pub(super) canvases: HashMap<usize, Canvas>,
    /// Decoded pictures of Image controls, kept to re-fit on resize.
    pictures: HashMap<usize, tiny_skia::Pixmap>,
    pub(super) timers: Vec<Timer>,
    pub(super) next_timer: u64,
    pub(super) processes: Vec<super::system::Process>,
    pub(super) clipboard: super::system::Clipboard,
    pub(super) unified: bool,
    /// Headless tests record message boxes instead of showing (and blocking on) them.
    pub(super) recorded_messages: Option<Vec<(String, String)>>,
    /// Headless tests: queued answers for file, confirm and color dialogs.
    pub(super) dialog_script: Option<DialogScript>,
    pub(super) quit_requested: bool,
    /// Entries of menus given to the toolkit, by the id it reports.
    pub(super) choices: Vec<Choice>,
    /// Windows and names of the commands scripts handle.
    commands: Vec<(usize, String)>,
    /// Tables whose rows changed since the last flush.
    stale_rows: HashSet<usize>,
    /// The column each table was last sorted by, and whether downwards.
    pub(super) sorted: HashMap<usize, (usize, bool)>,
    /// Controls the layout gave another size, for their "resize" handlers.
    pub(super) resized: Vec<usize>,
    pub(super) current: Option<Current>,
    pub(super) cancelled: bool,
    /// The control the mouse button went down on, and where.
    pub(super) pressed: Option<(usize, f64, f64)>,
}

/// "1" or "0", as options say it.
fn flag(on: bool) -> String {
    if on { "1".into() } else { "0".into() }
}

fn same_size(a: Rect, b: Rect) -> bool {
    a.width == b.width && a.height == b.height
}

/// Window sizes and positions by form name: x, y, width, height, maximized.
type Places = BTreeMap<String, (Option<(f32, f32)>, f32, f32, bool)>;

impl State {
    pub(super) fn new(backend: Rc<dyn Backend>, root: PathBuf, unified: bool, testing: bool) -> Self {
        Self {
            backend,
            data_root: root.clone(),
            icon: crate::parse_project_settings(&root).window_icon.unwrap_or_default(),
            root,
            windows: Vec::new(),
            controls: Vec::new(),
            handlers: HashMap::new(),
            canvases: HashMap::new(),
            pictures: HashMap::new(),
            timers: Vec::new(),
            next_timer: 1,
            processes: Vec::new(),
            clipboard: super::system::Clipboard::new(testing),
            unified,
            recorded_messages: testing.then(Vec::new),
            dialog_script: testing.then(DialogScript::default),
            quit_requested: false,
            choices: Vec::new(),
            commands: Vec::new(),
            stale_rows: HashSet::new(),
            sorted: HashMap::new(),
            resized: Vec::new(),
            current: None,
            cancelled: false,
            pressed: None,
        }
    }

    pub(super) fn live(&self, id: usize) -> Option<&Live> {
        self.controls.get(id)?.as_ref()
    }

    pub(super) fn control(&self, id: usize) -> &Control {
        &self.live(id).expect("live control").control
    }

    pub(super) fn control_mut(&mut self, id: usize) -> &mut Control {
        &mut self.controls[id].as_mut().expect("live control").control
    }

    pub(super) fn alive(&self) -> impl Iterator<Item = (usize, &Live)> {
        self.controls
            .iter()
            .enumerate()
            .filter_map(|(id, live)| live.as_ref().map(|live| (id, live)))
    }

    pub(super) fn find_in(&self, window: usize, name: &str) -> Option<usize> {
        self.alive()
            .find(|(_, live)| live.window == window && live.control.name == name)
            .map(|(id, _)| id)
    }

    pub(super) fn window_named(&self, name: &str) -> Option<usize> {
        self.windows.iter().position(|window| window.name == name)
    }

    /// Resolve `name` or `form.name`; unqualified names prefer the main
    /// window, then the other forms in order.
    pub(super) fn resolve(&self, name: &str) -> mlua::Result<usize> {
        if let Some((form, control)) = name.split_once('.')
            && let Some(window) = self.window_named(form)
        {
            return self.find_in(window, control).ok_or_else(|| {
                lua_error(format!("forms: the {form} form has no control named {control:?}"))
            });
        }
        (0..self.windows.len())
            .find_map(|window| self.find_in(window, name))
            .ok_or_else(|| {
                let names: Vec<_> = self
                    .alive()
                    .map(|(_, live)| match live.window {
                        0 => live.control.name.clone(),
                        window => format!("{}.{}", self.windows[window].name, live.control.name),
                    })
                    .collect();
                lua_error(format!(
                    "forms: there is no control named {name:?} (controls: {})",
                    names.join(", ")
                ))
            })
    }

    pub(super) fn resolve_window(&self, name: &str) -> mlua::Result<usize> {
        self.window_named(name).ok_or_else(|| {
            let names: Vec<_> = self.windows.iter().map(|w| w.name.as_str()).collect();
            lua_error(format!(
                "forms: there is no form named {name:?} (forms: {}); add forms/{name}.form.json in the designer",
                names.join(", ")
            ))
        })
    }

    /// What `name` stands for: a control, else a form, else a menu item.
    pub(super) fn target(&mut self, name: &str) -> mlua::Result<Target> {
        let missing = match self.resolve(name) {
            Ok(id) => return Ok(Target::Control(id)),
            Err(error) => error,
        };
        if let Some(window) = self.window_named(name) {
            return Ok(Target::Window(window));
        }
        if let Some(command) = self.command(name) {
            return Ok(Target::Command(command));
        }
        if name == "tray" {
            return Ok(Target::Tray);
        }
        Err(missing)
    }

    /// The command called `name` or `form.name`.
    fn command(&mut self, name: &str) -> Option<usize> {
        let (windows, item) = match name.split_once('.') {
            Some((form, item)) => {
                let window = self.window_named(form)?;
                (window..window + 1, item)
            }
            None => (0..self.windows.len(), name),
        };
        let window = windows.into_iter().find(|&window| self.item(window, item).is_some())?;
        Some(self.command_key(window, item))
    }

    pub(super) fn command_key(&mut self, window: usize, name: &str) -> usize {
        let known = self.commands.iter().position(|command| command.0 == window && command.1 == name);
        known.unwrap_or_else(|| {
            self.commands.push((window, name.to_string()));
            self.commands.len() - 1
        })
    }

    /// The first menu item or toolbar button of a window with this name.
    fn item(&self, window: usize, name: &str) -> Option<&MenuItem> {
        fn find<'a>(items: &'a [MenuItem], name: &str) -> Option<&'a MenuItem> {
            items
                .iter()
                .find_map(|item| if item.name == name { Some(item) } else { find(&item.items, name) })
        }
        let form = &self.windows[window].form;
        [&form.menu, &form.toolbar, &form.context_menus].into_iter().find_map(|items| find(items, name))
    }

    pub(super) fn command_item(&self, command: usize) -> Option<&MenuItem> {
        let (window, name) = &self.commands[command];
        self.item(*window, name)
    }

    /// A command as something the user can choose.
    pub(super) fn command_choice(&mut self, command: usize) -> Option<usize> {
        let window = self.commands[command].0;
        let item = self.command_item(command)?.clone();
        Some(self.register(window, std::slice::from_ref(&item)))
    }

    pub(super) fn command_name(&self, command: usize) -> String {
        let (window, name) = &self.commands[command];
        match window {
            0 => name.clone(),
            window => format!("{}.{name}", self.windows[*window].name),
        }
    }

    /// Change every item of a command, then what shows it.
    pub(super) fn edit_command(&mut self, command: usize, edit: &mut dyn FnMut(&mut MenuItem)) -> Result<(), String> {
        let (window, name) = self.commands[command].clone();
        self.edit_items(window, &mut |item| {
            if item.name == name {
                edit(item);
            }
        })
    }

    fn edit_items(&mut self, window: usize, edit: &mut dyn FnMut(&mut MenuItem)) -> Result<(), String> {
        let form = &mut self.windows[window].form;
        for items in [&mut form.menu, &mut form.toolbar, &mut form.context_menus] {
            menu::visit_mut(items, edit);
        }
        self.sync_menu(window);
        self.sync_toolbar(window)
    }

    /// Give each of `items` an id for the toolkit to report.
    fn register(&mut self, window: usize, items: &[MenuItem]) -> usize {
        fn walk(items: &[MenuItem], owner: &str, window: usize, choices: &mut Vec<Choice>) {
            for (index, item) in items.iter().enumerate() {
                choices.push(Choice {
                    window,
                    name: item.name.clone(),
                    text: item.text.clone(),
                    checkable: item.checkable,
                    owner: owner.to_string(),
                    index,
                });
                walk(&item.items, &item.name, window, choices);
            }
        }
        let first = self.choices.len();
        walk(items, "", window, &mut self.choices);
        first
    }

    /// Give a window's menu bar to the toolkit, or just what changed in it.
    fn sync_menu(&mut self, window: usize) {
        let items = self.windows[window].form.menu.clone();
        let old = std::mem::take(&mut self.windows[window].menu);
        let first = old.first().map_or(0, |entry| entry.id);
        let mut entries = menu::entries(&items, first);
        let same = !old.is_empty()
            && old.len() == entries.len()
            && old.iter().zip(&entries).all(|(old, new)| {
                (old.parent, &old.shortcut, old.checkable, old.separator, old.submenu)
                    == (new.parent, &new.shortcut, new.checkable, new.separator, new.submenu)
            });
        if same {
            for (old, new) in old.iter().zip(&entries) {
                if old != new {
                    self.choices[new.id].text.clone_from(&new.text);
                    self.backend.update_menu(window, new);
                }
            }
        } else if !(old.is_empty() && items.is_empty()) {
            let first = self.register(window, &items);
            entries = menu::entries(&items, first);
            self.backend.set_menu(window, &entries);
        }
        self.windows[window].menu = entries;
    }

    pub(super) fn replace_menu(&mut self, window: usize, menu: Vec<MenuItem>) {
        self.windows[window].form.menu = menu;
        self.sync_menu(window);
    }

    /// Switch the check mark of a chosen entry; its command, if it has one.
    pub(super) fn choose(&mut self, id: usize) -> Option<Choice> {
        let choice = self.choices.get(id)?.clone();
        if choice.checkable {
            let result = self.edit_items(choice.window, &mut |item| {
                let same = if choice.name.is_empty() { item.text == choice.text } else { item.name == choice.name };
                if same && item.checkable {
                    item.checked = !item.checked;
                }
            });
            if let Err(error) = result {
                eprintln!("NeoLOVE: {error}");
            }
        }
        Some(choice)
    }

    /// Entries of the context menu `name`, ready to pop up.
    pub(super) fn context_menu(&mut self, window: usize, name: &str) -> Option<Vec<Entry>> {
        let menus = &self.windows[window].form.context_menus;
        let items = menus.iter().find(|menu| menu.name == name)?.items.clone();
        let first = self.register(window, &items);
        Some(menu::entries(&items, first))
    }

    /// The id of the enabled entry whose shortcut is `key`, except those the
    /// toolkit watches for itself.
    pub(super) fn shortcut(&mut self, window: usize, key: &str) -> Option<usize> {
        let form = &self.windows[window].form;
        let mut found = None;
        let mut look = |item: &MenuItem| {
            if found.is_none()
                && item.enabled
                && !item.shortcut.is_empty()
                && menu::Shortcut::parse(&item.shortcut).is_ok_and(|shortcut| shortcut.to_string() == key)
            {
                found = Some(item.clone());
            }
        };
        if !self.backend.menu_shortcuts() {
            menu::visit(&form.menu, &mut look);
        }
        menu::visit(&form.toolbar, &mut look);
        for menu in &form.context_menus {
            menu::visit(&menu.items, &mut look);
        }
        let item = found?;
        Some(self.register(window, std::slice::from_ref(&item)))
    }

    /// The enabled menu bar entry with this shortcut.
    pub(super) fn menu_bar_shortcut(&self, window: usize, key: &str) -> Option<usize> {
        self.windows[window]
            .menu
            .iter()
            .find(|entry| entry.enabled && entry.shortcut.as_ref().is_some_and(|shortcut| shortcut.to_string() == key))
            .map(|entry| entry.id)
    }

    fn parent(&self, id: usize) -> Option<usize> {
        self.live(id)?.parent
    }

    pub(super) fn ancestors(&self, id: usize) -> Vec<usize> {
        std::iter::successors(self.parent(id), |&id| self.parent(id)).collect()
    }

    /// The scroll box whose contents `id` is drawn in, if any. Other
    /// containers are flattened into their window; scroll boxes really hold
    /// their contents so the toolkit clips and scrolls them.
    fn host(&self, id: usize) -> Option<usize> {
        self.ancestors(id)
            .into_iter()
            .find(|&ancestor| self.control(ancestor).kind == ControlKind::ScrollBox)
    }

    /// The control's rectangle relative to its window's contents, or to its
    /// host scroll box's contents.
    pub(super) fn rect(&self, id: usize) -> Rect {
        let live = self.live(id).expect("live control");
        let control = &live.control;
        let mut area = Area::of(control);
        if control.kind == ControlKind::Split {
            let bar = layout::split_bar(control);
            area = Area { x: area.x + bar.x, y: area.y + bar.y, ..bar };
        }
        let (mut x, mut y) = (area.x, area.y);
        let mut page = control.page;
        let mut hosted = false;
        for ancestor in self.ancestors(id) {
            let container = self.control(ancestor);
            let inner = layout::inner(container, page);
            x += inner.x;
            y += inner.y;
            if container.kind == ControlKind::ScrollBox {
                hosted = true;
                break;
            }
            x += container.x;
            y += container.y;
            page = container.page;
        }
        if !hosted && live.part.is_none() {
            y += self.windows[live.window].bars().0;
        }
        Rect {
            x,
            y,
            width: area.width.max(1.0),
            height: area.height.max(1.0),
        }
    }

    /// The control's rectangle in its window's contents, scrolled as it is.
    pub(super) fn window_rect(&self, id: usize) -> Rect {
        let mut rect = self.rect(id);
        if let Some(host) = self.host(id) {
            let outer = self.window_rect(host);
            rect.x += outer.x - self.backend.number(host, Prop::ScrollX) as f32;
            rect.y += outer.y - self.backend.number(host, Prop::ScrollY) as f32;
        }
        rect
    }

    /// The shown controls of a window under a point, innermost first, with
    /// the point relative to each.
    pub(super) fn controls_at(&self, window: usize, x: f64, y: f64) -> Vec<(usize, f64, f64)> {
        let mut found: Vec<_> = self
            .alive()
            .filter(|(id, live)| live.window == window && live.part.is_none() && self.shown(*id))
            .filter_map(|(id, _)| {
                let rect = self.window_rect(id);
                let (x, y) = (x - rect.x as f64, y - rect.y as f64);
                let inside = x >= 0.0 && y >= 0.0 && x < rect.width as f64 && y < rect.height as f64;
                inside.then(|| (self.ancestors(id).len(), id, x, y))
            })
            .collect();
        found.sort_by_key(|&(depth, id, ..)| std::cmp::Reverse((depth, id)));
        found.into_iter().map(|(_, id, x, y)| (id, x, y)).collect()
    }

    pub(super) fn shown(&self, id: usize) -> bool {
        let mut current = id;
        loop {
            let control = self.control(current);
            if !control.visible {
                return false;
            }
            let Some(parent) = self.parent(current) else {
                return true;
            };
            let container = self.control(parent);
            if container.kind == ControlKind::Tabs && control.page.max(0) != container.selected.max(0) {
                return false;
            }
            current = parent;
        }
    }

    pub(super) fn usable(&self, id: usize) -> bool {
        self.control(id).enabled && self.ancestors(id).iter().all(|&a| self.control(a).enabled)
    }

    /// `id` and every control inside it, containers before their contents.
    fn subtree(&self, id: usize) -> Vec<usize> {
        let mut result = vec![id];
        // Containers are always made before what they hold.
        for (child, live) in self.alive() {
            if live.parent.is_some_and(|parent| result.contains(&parent)) {
                result.push(child);
            }
        }
        result
    }

    /// The name scripts use: plain for the main window, `form.name` otherwise.
    pub(super) fn display_name(&self, id: usize) -> String {
        let live = self.live(id).expect("live control");
        match live.window {
            0 => live.control.name.clone(),
            window => format!("{}.{}", self.windows[window].name, live.control.name),
        }
    }

    /// The size of what `parent` gives the children on `page`.
    fn room(&self, window: usize, parent: Option<usize>, page: i32) -> (f32, f32) {
        match parent {
            None => self.windows[window].size,
            Some(parent) => {
                let area = layout::inner(self.control(parent), page);
                (area.width, area.height)
            }
        }
    }

    /// Keep the control where it is now, whatever its window was designed for.
    pub(super) fn rebase(&mut self, id: usize) {
        let live = self.live(id).expect("live control");
        let base = Area::of(&live.control);
        let within = self.room(live.window, live.parent, live.control.page);
        let live = self.controls[id].as_mut().expect("live control");
        (live.base, live.within) = (base, within);
    }

    /// Lay a window out and tell the toolkit about every rectangle, visibility
    /// and enabled state that changed.
    pub(super) fn sync(&mut self, window: usize) {
        let members: Vec<usize> = self
            .alive()
            .filter(|(_, live)| live.window == window)
            .map(|(id, _)| id)
            .collect();
        let placed: Vec<usize> = members
            .iter()
            .copied()
            .filter(|&id| self.live(id).is_some_and(|live| live.part.is_none()))
            .collect();
        let nodes: Vec<Node> = placed
            .iter()
            .map(|&id| {
                let live = self.live(id).expect("live control");
                Node {
                    control: &live.control,
                    parent: live.parent.and_then(|parent| placed.binary_search(&parent).ok()),
                    base: live.base,
                    within: live.within,
                    order: live.order,
                }
            })
            .collect();
        let Window { form, size, .. } = &self.windows[window];
        let places = layout::arrange(&nodes, *size, form.padding);
        for (&id, place) in placed.iter().zip(places) {
            place.apply(self.control_mut(id));
        }
        self.place_bars(window);
        for id in members {
            let now = (self.rect(id), self.shown(id), self.usable(id));
            let live = self.controls[id].as_mut().expect("live control");
            let before = std::mem::replace(&mut live.sent, now);
            if before.0 != now.0 {
                self.backend.set_rect(id, now.0);
                if !same_size(before.0, now.0) {
                    self.refresh_bitmap(id);
                    self.resized.push(id);
                }
            }
            if before.1 != now.1 {
                self.backend.set_number(id, Prop::Visible, now.1 as i32 as f64);
            }
            if before.2 != now.2 {
                self.backend.set_number(id, Prop::Enabled, now.2 as i32 as f64);
            }
        }
        self.fit_scroll_boxes(window);
    }

    /// Stretch the toolbar and status bar across the window.
    fn place_bars(&mut self, window: usize) {
        let (width, height) = self.windows[window].size;
        let (top, _) = self.windows[window].bars();
        let bars: Vec<usize> = self
            .alive()
            .filter(|(_, live)| live.window == window && live.part == Some(Part::Bar))
            .map(|(id, _)| id)
            .collect();
        for id in bars {
            let control = self.control_mut(id);
            match control.name.as_str() {
                "toolbar:line" => (control.y, control.width) = (top - 2.0, width),
                "status:line" => (control.y, control.width) = (top + height, width),
                "status:left" => (control.y, control.width) = (top + height + 4.0, (width - 16.0).max(1.0) * 0.6),
                "status:right" => {
                    let wide = (width - 16.0).max(1.0) * 0.4;
                    (control.x, control.y, control.width) = (width - 8.0 - wide, top + height + 4.0, wide);
                }
                _ => {}
            }
        }
    }

    /// Size every scroll box's scrollable area to just hold its contents.
    fn fit_scroll_boxes(&mut self, window: usize) {
        let mut sizes: BTreeMap<usize, (f32, f32)> = self
            .alive()
            .filter(|(_, live)| live.window == window && live.control.kind == ControlKind::ScrollBox)
            .map(|(id, _)| (id, (0.0, 0.0)))
            .collect();
        if sizes.is_empty() {
            return;
        }
        for (id, live) in self.alive().filter(|(_, live)| live.window == window) {
            if live.control.visible
                && let Some(size) = self.host(id).and_then(|host| sizes.get_mut(&host))
            {
                let rect = self.rect(id);
                size.0 = size.0.max(rect.x + rect.width);
                size.1 = size.1.max(rect.y + rect.height);
            }
        }
        for (scroll_box, (width, height)) in sizes {
            // A little room past the last control, like WinForms' AutoScroll.
            self.backend.set_content_size(scroll_box, width + 8.0, height + 8.0);
        }
    }

    /// Re-render a control's picture, or show a canvas's drawing.
    pub(super) fn refresh_bitmap(&mut self, id: usize) {
        let control = self.control(id).clone();
        match control.kind {
            ControlKind::Image => {
                let bitmap = match self.pictures.get(&id) {
                    Some(picture) => bitmap::fit_image(picture, control.width, control.height, control.fit),
                    None => bitmap::blank(control.width, control.height),
                };
                self.backend.set_image(id, &bitmap);
            }
            ControlKind::Canvas => {
                if let Some(canvas) = self.canvases.get_mut(&id) {
                    let (w, h) = (control.width.round(), control.height.round());
                    if canvas.pixmap.width() as f32 != w.max(1.0) || canvas.pixmap.height() as f32 != h.max(1.0) {
                        canvas.resize(w, h);
                    }
                    canvas.dirty = false;
                    let bitmap = canvas.bitmap();
                    self.backend.set_image(id, &bitmap);
                }
            }
            ControlKind::Button => {
                if let Some(picture) = self.pictures.get(&id) {
                    let side = (control.height - 12.0).clamp(8.0, 64.0);
                    self.backend.set_image(id, &bitmap::fit_image(picture, side, side, super::form::Fit::Contain));
                }
            }
            ControlKind::ColorButton => {
                let color = bitmap::parse_color(&control.text).unwrap_or([255, 255, 255, 255]);
                self.backend
                    .set_image(id, &bitmap::swatch(control.width - 20.0, control.height - 14.0, color));
            }
            ControlKind::Split => {
                let bar = layout::split_bar(&control);
                self.backend.set_image(id, &bitmap::grip(bar.width, bar.height));
            }
            _ => {}
        }
    }

    /// The rows of this table changed; the toolkit gets them at the end of
    /// the event, however many changes there are.
    pub(super) fn rows_changed(&mut self, id: usize) {
        self.stale_rows.insert(id);
    }

    pub(super) fn flush_rows(&mut self) {
        for id in std::mem::take(&mut self.stale_rows) {
            let Some(live) = self.live(id) else {
                continue;
            };
            let control = &live.control;
            let columns: Vec<Column> = control.columns.iter().map(|column| Column::parse(column)).collect();
            let selected = self.backend.number(id, Prop::Selected);
            self.backend.set_rows(id, &columns, &control.rows);
            let last = control.rows.len() as f64 - 1.0;
            self.backend.set_number(id, Prop::Selected, selected.min(last));
        }
    }

    /// Show every canvas drawn on since the last flush.
    pub(super) fn flush(&mut self) {
        self.flush_rows();
        let dirty: Vec<usize> = self
            .canvases
            .iter()
            .filter(|(_, canvas)| canvas.dirty)
            .map(|(&id, _)| id)
            .collect();
        for id in dirty {
            self.refresh_bitmap(id);
        }
    }

    pub(super) fn picture_path(&self, path: &str) -> PathBuf {
        let path = Path::new(path);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        }
    }

    /// Load (or clear) an Image control's picture; canvases draw it once.
    pub(super) fn load_picture(&mut self, id: usize) -> Result<(), String> {
        let control = self.control(id).clone();
        if control.image.is_empty() {
            self.pictures.remove(&id);
            return Ok(());
        }
        let picture = bitmap::load_image(&self.picture_path(&control.image))?;
        match control.kind {
            ControlKind::Canvas => {
                if let Some(canvas) = self.canvases.get_mut(&id) {
                    canvas.draw_image(&picture, 0.0, 0.0, Some((control.width, control.height)));
                }
            }
            _ => {
                self.pictures.insert(id, picture);
            }
        }
        Ok(())
    }

    /// What to tell the toolkit about a control besides `Backend::add`'s
    /// arguments: every option that is not as usual.
    ///
    /// - `tooltip`, `placeholder`: text
    /// - `font`: family, size, bold, italic and underline, a line each
    /// - `color`, `background`: "#rrggbb", or nothing
    /// - `align`: left, center, right or default; `cursor`: a `Cursor`
    /// - `readonly`, `password`, `nowrap`, `multi`, `editable`, `vertical`,
    ///   `indeterminate`, `pressed`, `flat`: "1" or "0"
    /// - `maxlength`, `step`, `decimals`: numbers
    /// - `sort`: a table's column and "asc" or "desc"
    /// - `page`: "1" for controls on a page of a tabs control
    pub(super) fn option_value(control: &Control, name: &str) -> String {
        let color = |text: &str| {
            bitmap::parse_color(text)
                .map(|color| bitmap::format_color(color)[..7].to_string())
                .unwrap_or_default()
        };
        match name {
            "tooltip" => control.tooltip.clone(),
            "placeholder" => control.placeholder.clone(),
            "font" => format!(
                "{}\n{}\n{}\n{}\n{}",
                control.font.replace('\n', " "),
                control.font_size.max(0.0),
                flag(control.bold),
                flag(control.italic),
                flag(control.underline)
            ),
            "color" => color(&control.color),
            "background" => color(&control.background),
            "align" => control.align.as_str().into(),
            "cursor" => control.cursor.as_str().into(),
            "readonly" => flag(control.read_only),
            "password" => flag(control.password),
            "nowrap" => flag(control.no_wrap),
            "multi" => flag(control.multi),
            "editable" => flag(control.editable),
            "vertical" => flag(control.vertical),
            "indeterminate" => flag(control.indeterminate),
            "maxlength" => control.max_length.to_string(),
            "step" => (if control.step > 0.0 { control.step } else { 1.0 }).to_string(),
            "decimals" => control.decimals.min(9).to_string(),
            _ => String::new(),
        }
    }

    fn push_options(&self, id: usize) {
        let control = self.control(id);
        let usual = Control::default();
        for name in [
            "decimals", "step", "tooltip", "placeholder", "font", "color", "background", "align", "cursor", "readonly",
            "password", "nowrap", "multi", "editable", "vertical", "indeterminate", "maxlength",
        ] {
            let value = Self::option_value(control, name);
            if value != Self::option_value(&usual, name) {
                self.backend.set_option(id, name, &value);
            }
        }
        // Toolkits round to the decimals they show, and have only learned now
        // how many that is.
        if control.kind == ControlKind::NumberBox && control.decimals > 0 {
            for (prop, value) in [(Prop::Min, control.min), (Prop::Max, control.max), (Prop::Value, control.value)] {
                self.backend.set_number(id, prop, value);
            }
        }
        let mut around = self.live(id).and_then(|live| live.parent).and_then(|parent| self.live(parent));
        while let Some(live) = around {
            match live.control.kind {
                ControlKind::Tabs => {
                    self.backend.set_option(id, "page", "1");
                    break;
                }
                ControlKind::ScrollBox => break,
                _ => around = live.parent.and_then(|parent| self.live(parent)),
            }
        }
        if control.kind == ControlKind::Split && control.cursor == Cursor::Default {
            let cursor = if control.vertical { Cursor::Vertical } else { Cursor::Horizontal };
            self.backend.set_option(id, "cursor", cursor.as_str());
        }
    }

    /// Tell the toolkit an option changed, making the control anew if it must.
    pub(super) fn send_option(&mut self, id: usize, name: &str) -> Result<(), String> {
        let value = Self::option_value(self.control(id), name);
        if self.backend.set_option(id, name, &value) {
            return Ok(());
        }
        let control = self.control(id);
        let mut now = control.clone();
        now.text = self.text(id);
        now.value = self.backend.number(id, Prop::Value);
        if control.kind.has_checked() {
            now.checked = self.backend.number(id, Prop::Checked) != 0.0;
        }
        if control.kind.has_selection() {
            now.selected = self.backend.number(id, Prop::Selected) as i32;
        }
        *self.control_mut(id) = now;
        self.backend.remove(id);
        self.add_to_toolkit(id)?;
        self.order_tabs(self.live(id).expect("live control").window);
        Ok(())
    }

    /// A control's text; what a color button shows is its color.
    pub(super) fn text(&self, id: usize) -> String {
        let control = self.control(id);
        match control.kind {
            ControlKind::ColorButton => control.text.clone(),
            ControlKind::Tree | ControlKind::Tabs => self
                .selected_item(id)
                .unwrap_or_default(),
            _ => self.backend.text(id),
        }
    }

    pub(super) fn selected_item(&self, id: usize) -> Option<String> {
        let control = self.control(id);
        let index = self.backend.number(id, Prop::Selected);
        let item = control.items.get(index as usize).filter(|_| index >= 0.0)?;
        Some(match control.kind {
            ControlKind::Tree => super::form::tree_item(item).1.to_string(),
            _ => item.clone(),
        })
    }

    pub(super) fn set_text(&mut self, id: usize, text: &str) {
        if self.control(id).kind == ControlKind::ColorButton {
            self.control_mut(id).text = text.to_string();
            self.refresh_bitmap(id);
        } else {
            self.backend.set_text(id, text);
        }
    }

    /// Select an item, row or page, as the user does.
    pub(super) fn select(&mut self, id: usize, index: i64) {
        if self.stale_rows.contains(&id) {
            self.flush_rows();
        }
        self.backend.set_number(id, Prop::Selected, index as f64);
        self.selection_changed(id);
    }

    /// Show the page a Tabs control now has selected.
    pub(super) fn selection_changed(&mut self, id: usize) {
        if self.control(id).kind == ControlKind::Tabs {
            self.control_mut(id).selected = self.backend.number(id, Prop::Selected) as i32;
            self.sync(self.live(id).expect("live control").window);
        }
    }

    fn add_to_toolkit(&mut self, id: usize) -> Result<(), String> {
        let live = self.live(id).expect("live control");
        let (window, kind) = (live.window, live.control.kind);
        let mut effective = live.control.clone();
        let sent = (self.rect(id), self.shown(id), self.usable(id));
        (effective.visible, effective.enabled) = (sent.1, sent.2);
        // These are made of simpler controls.
        match kind {
            ControlKind::Split => effective.kind = ControlKind::Canvas,
            ControlKind::ColorButton => {
                effective.kind = ControlKind::Button;
                effective.text = String::new();
            }
            _ => {}
        }
        self.backend.add(window, id, &effective, sent.0, self.host(id))?;
        self.controls[id].as_mut().expect("live control").sent = sent;
        if kind.has_items() {
            self.backend.set_items(id, &effective.items);
            self.backend.set_number(id, Prop::Selected, effective.selected as f64);
            // An editable combo box may hold text of its own.
            if kind == ControlKind::ComboBox && effective.editable && !effective.text.is_empty() {
                self.backend.set_text(id, &effective.text);
            }
        }
        if kind == ControlKind::Table {
            let columns: Vec<Column> = effective.columns.iter().map(|column| Column::parse(column)).collect();
            self.backend.set_rows(id, &columns, &effective.rows);
            self.backend.set_number(id, Prop::Selected, effective.selected as f64);
        }
        self.push_options(id);
        self.refresh_bitmap(id);
        Ok(())
    }

    /// Create a control in `window` and show it with the toolkit.
    pub(super) fn build(&mut self, window: usize, control: Control) -> Result<usize, String> {
        let order = self.controls.len();
        self.build_part(window, control, order, None)
    }

    fn build_part(
        &mut self,
        window: usize,
        control: Control,
        order: usize,
        part: Option<Part>,
    ) -> Result<usize, String> {
        let id = self.controls.len();
        let kind = control.kind;
        let parent = match control.parent.as_str() {
            "" => None,
            parent => self.find_in(window, parent),
        };
        let within = self.room(window, parent, control.page);
        self.controls.push(Some(Live {
            base: Area::of(&control),
            control,
            window,
            parent,
            part,
            order,
            within,
            sent: (Rect { x: 0.0, y: 0.0, width: 0.0, height: 0.0 }, false, false),
        }));
        if kind == ControlKind::Canvas {
            let (width, height) = (self.control(id).width, self.control(id).height);
            self.canvases.insert(id, Canvas::new(width, height));
        }
        if let Err(error) = self.load_picture(id) {
            eprintln!("NeoLOVE: {}: {error}", self.control(id).name);
        }
        if let Err(error) = self.add_to_toolkit(id) {
            self.controls[id] = None;
            return Err(error);
        }
        Ok(id)
    }

    /// Create a form's window and controls (hidden until opened).
    pub(super) fn build_window(&mut self, name: &str, mut form: Form) -> Result<(), String> {
        let window = self.windows.len();
        let (top, bottom) = bars(&form);
        let mut outer = Form {
            height: form.height + top + bottom,
            controls: Vec::new(),
            ..form.clone()
        };
        for limit in [&mut outer.min_height, &mut outer.max_height] {
            if *limit > 0.0 {
                *limit += top + bottom;
            }
        }
        self.backend.add_window(window, &outer)?;
        let controls = std::mem::take(&mut form.controls);
        let order = Form { controls, ..form.clone() };
        let size = (form.width, form.height);
        self.windows.push(Window {
            name: name.to_string(),
            form,
            open: window == 0,
            size,
            menu: Vec::new(),
        });
        self.send_window_options(window);
        self.sync_menu(window);
        for index in order.creation_order() {
            self.build_part(window, order.controls[index].clone(), index, None)?;
        }
        self.build_bars(window)?;
        self.order_tabs(window);
        if self.windows[window].form.remember {
            self.restore_place(window);
        }
        self.sync(window);
        self.resized.clear();
        Ok(())
    }

    fn build_bars(&mut self, window: usize) -> Result<(), String> {
        let part = |kind, name: &str, x, height| {
            let mut control = Control::new(kind, name.into(), x, 0.0);
            control.text = String::new();
            control.height = height;
            control
        };
        if self.windows[window].form.status_bar {
            let line = part(ControlKind::Separator, "status:line", 0.0, 2.0);
            let left = part(ControlKind::Label, "status:left", 8.0, STATUS_HEIGHT - 7.0);
            let mut right = part(ControlKind::Label, "status:right", 0.0, STATUS_HEIGHT - 7.0);
            right.align = Align::Right;
            for control in [line, left, right] {
                self.build_part(window, control, 0, Some(Part::Bar))?;
            }
            self.show_status(window);
        }
        self.sync_toolbar(window)
    }

    /// Put a form's status text in its status bar; "|" starts the right part.
    pub(super) fn show_status(&mut self, window: usize) {
        let status = self.windows[window].form.status.clone();
        let (left, right) = status.split_once('|').unwrap_or((&status, ""));
        for (name, text) in [("status:left", left), ("status:right", right)] {
            if let Some(id) = self.find_in(window, name) {
                self.backend.set_text(id, text.trim());
            }
        }
    }

    /// Make the toolbar's buttons, or bring them up to date.
    fn sync_toolbar(&mut self, window: usize) -> Result<(), String> {
        let items = self.windows[window].form.toolbar.clone();
        if items.is_empty() {
            return Ok(());
        }
        let tools: Vec<usize> = self
            .alive()
            .filter(|(_, live)| live.window == window && matches!(live.part, Some(Part::Tool(_))))
            .map(|(id, _)| id)
            .collect();
        if tools.is_empty() {
            let first = self.register(window, &items);
            let mut line = Control::new(ControlKind::Separator, "toolbar:line".into(), 0.0, 0.0);
            line.height = 2.0;
            self.build_part(window, line, 0, Some(Part::Bar))?;
            let mut x = 6.0;
            for (index, item) in items.iter().enumerate() {
                if item.is_separator() {
                    let mut line = Control::new(ControlKind::Separator, format!("toolbar:{index}"), x + 3.0, 8.0);
                    (line.width, line.height) = (2.0, TOOLBAR_HEIGHT - 18.0);
                    self.build_part(window, line, 0, Some(Part::Tool(first + index)))?;
                    x += 10.0;
                    continue;
                }
                let mut button = Control::new(ControlKind::Button, format!("toolbar:{index}"), x, 4.0);
                button.height = TOOLBAR_HEIGHT - 11.0;
                button.image.clone_from(&item.image);
                button.text = if item.image.is_empty() { item.text.clone() } else { String::new() };
                button.tooltip = if item.tooltip.is_empty() { item.text.clone() } else { item.tooltip.clone() };
                button.enabled = item.enabled;
                button.width = if item.image.is_empty() { 80.0 } else { button.height + 4.0 };
                let id = self.build_part(window, button, 0, Some(Part::Tool(first + index)))?;
                self.backend.set_option(id, "flat", "1");
                if item.image.is_empty() {
                    let guess = item.text.chars().count() as f32 * 7.5 + 20.0;
                    self.control_mut(id).width = self.backend.natural_width(id).unwrap_or(guess).max(32.0);
                }
                if item.checkable || item.checked {
                    self.backend.set_option(id, "pressed", &flag(item.checked));
                }
                x += self.control(id).width + 2.0;
            }
            return Ok(());
        }
        for (id, item) in tools.into_iter().zip(&items) {
            let control = self.control_mut(id);
            let enabled = std::mem::replace(&mut control.enabled, item.enabled);
            if enabled != item.enabled {
                self.backend.set_number(id, Prop::Enabled, item.enabled as i32 as f64);
            }
            if item.checkable || item.checked {
                self.backend.set_option(id, "pressed", &flag(item.checked));
            }
            if item.image.is_empty() && !item.is_separator() {
                self.backend.set_text(id, &item.text);
            }
        }
        Ok(())
    }

    /// Make the Tab key follow the form's `tabIndex`es.
    pub(super) fn order_tabs(&mut self, window: usize) {
        let depth = |id: usize| {
            std::iter::successors(self.live(id), |live| live.parent.and_then(|parent| self.live(parent))).count()
        };
        let mut containers: Vec<(usize, usize)> = self
            .alive()
            .filter(|(_, live)| live.window == window && live.control.kind.is_container())
            .map(|(id, _)| (depth(id), id))
            .collect();
        if !containers.is_empty() {
            containers.sort_unstable();
            let innermost_first: Vec<usize> = containers.into_iter().rev().map(|(_, id)| id).collect();
            self.backend.stack(window, &innermost_first);
        }
        let mut order: Vec<(i32, usize, usize)> = self
            .alive()
            .filter(|(_, live)| live.window == window && live.part.is_none())
            .map(|(id, live)| (live.control.tab_index, live.order, id))
            .collect();
        if order.iter().any(|(tab, ..)| *tab != 0) {
            order.sort_unstable();
            let ids: Vec<usize> = order.into_iter().map(|(.., id)| id).collect();
            self.backend.set_tab_order(window, &ids);
        }
    }

    /// Tell the toolkit a window's limits and flags.
    pub(super) fn send_window_options(&mut self, window: usize) {
        let form = &self.windows[window].form;
        let (top, bottom) = bars(form);
        let limit = |size: f32, bars: f32| if size > 0.0 { size + bars } else { 0.0 };
        let limits = format!(
            "{} {} {} {}",
            limit(form.min_width, 0.0),
            limit(form.min_height, top + bottom),
            limit(form.max_width, 0.0),
            limit(form.max_height, top + bottom)
        );
        self.backend.set_window_option(window, "limits", &limits);
        self.backend.set_window_option(window, "topmost", &flag(form.topmost));
        self.backend.set_window_option(window, "resizable", &flag(form.resizable));
        let icon = if form.icon.is_empty() { &self.icon } else { &form.icon };
        if !icon.is_empty() {
            let path = self.picture_path(icon);
            if path.is_file() {
                self.backend.set_window_option(window, "icon", &path.to_string_lossy());
            } else {
                eprintln!("NeoLOVE: the icon {} was not found", path.display());
            }
        }
    }

    /// A window's contents are now this size.
    pub(super) fn window_resized(&mut self, window: usize, width: f32, height: f32) {
        let (top, bottom) = self.windows[window].bars();
        let size = (width.max(1.0), (height - top - bottom).max(1.0));
        if self.windows[window].size != size {
            self.windows[window].size = size;
            self.sync(window);
        }
    }

    /// Ask for a window size (of the controls' room) or position.
    pub(super) fn move_window(&mut self, window: usize, position: Option<(f32, f32)>, size: (f32, f32)) {
        let (top, bottom) = self.windows[window].bars();
        self.backend.set_frame(
            window,
            Frame {
                position,
                width: size.0.max(1.0),
                height: size.1.max(1.0) + top + bottom,
            },
        );
        // The toolkit keeps to its limits.
        let now = self.backend.frame(window);
        let (width, height) = now.map_or((size.0, size.1 + top + bottom), |now| (now.width, now.height));
        self.window_resized(window, width, height);
    }

    fn places_file(&self) -> PathBuf {
        self.data_root.join(".neolove").join("windows.json")
    }

    fn places(&self) -> Places {
        std::fs::read_to_string(self.places_file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn restore_place(&mut self, window: usize) {
        let Some((position, width, height, maximized)) = self.places().remove(&self.windows[window].name) else {
            return;
        };
        let usable = |size: f32| size.is_finite() && (1.0..=20000.0).contains(&size);
        if self.windows[window].form.resizable && usable(width) && usable(height) {
            self.move_window(window, position, (width, height));
        } else {
            let size = self.windows[window].size;
            self.move_window(window, position, size);
        }
        if maximized {
            self.windows[window].form.state = WindowState::Maximized;
        }
    }

    /// Write down where the windows that should be remembered are.
    pub(super) fn remember_places(&self) {
        // Tests start the same way every time.
        if self.recorded_messages.is_some() || !self.windows.iter().any(|window| window.form.remember) {
            return;
        }
        let before = self.places();
        let mut places = before.clone();
        for (index, window) in self.windows.iter().enumerate() {
            // A window that fills the screen has no place worth keeping.
            if !window.form.remember
                || !window.open
                || self.backend.window_state(index) == WindowState::FullScreen
            {
                continue;
            }
            let Some(frame) = self.backend.frame(index) else {
                continue;
            };
            let maximized = self.backend.window_state(index) == WindowState::Maximized;
            let (top, bottom) = window.bars();
            let place = places
                .entry(window.name.clone())
                .or_insert((frame.position, window.form.width, window.form.height, false));
            // A maximized window goes back to the size it had before.
            if !maximized {
                *place = (frame.position, frame.width, frame.height - top - bottom, false);
            }
            place.3 = maximized;
        }
        if places == before {
            return;
        }
        let path = self.places_file();
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&path, serde_json::to_string(&places).unwrap_or_default()));
        if let Err(error) = written {
            eprintln!("NeoLOVE: could not write {}: {error}", path.display());
        }
    }

    pub(super) fn open_window(&mut self, window: usize, modal: bool) {
        let first = !self.windows[window].open;
        self.windows[window].open = true;
        self.backend.show_window(window, true, modal);
        let state = self.windows[window].form.state;
        if first && state != WindowState::Normal {
            self.backend.set_window_state(window, state);
        }
    }

    /// Destroy a control and everything inside it.
    pub(super) fn destroy(&mut self, id: usize) {
        let window = self.live(id).expect("live control").window;
        let mut members = self.subtree(id);
        members.reverse();
        for member in members {
            self.backend.remove(member);
            self.controls[member] = None;
            self.canvases.remove(&member);
            self.pictures.remove(&member);
            self.handlers.retain(|(control, _), _| *control != member);
        }
        self.sync(window);
    }
}
