//! Native project kind: desktop applications built from OS-native controls.
//!
//! A Native project describes its windows in `forms/*.form.json` (edited in
//! the WinForms-style designer). `main` is the main window; every other form
//! is an extra window (a dialog) the script opens with `forms.open`. Scripts,
//! in any NeoLOVE language, drive the windows through the `forms` global:
//!
//! ```lua
//! forms.on("helloButton", "click", function()
//!     forms.set("output", "text", "Hello, " .. forms.get("nameBox", "text"))
//! end)
//! ```
//!
//! Each OS uses its own toolkit: Qt on Linux, Win32 common controls on
//! Windows and AppKit on macOS. Layout (containers, visibility, positions) and
//! the pixels of Image and Canvas controls are resolved here, so every
//! backend only creates flat controls in a window. Native projects export for
//! desktop only.

pub(crate) mod bitmap;
pub(crate) mod form;
pub(crate) mod templates;
pub(crate) mod testing;
mod api;

#[cfg(target_os = "linux")]
mod qt;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "macos")]
mod appkit;

use bitmap::{Bitmap, Canvas};
use form::{Control, ControlKind, Form, Look};
use mlua::{Function, Lua, Table};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Numeric (and boolean) control properties shared by every backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum Prop {
    Checked = 0,
    Value = 1,
    Min = 2,
    Max = 3,
    Selected = 4,
    Enabled = 5,
    Visible = 6,
    /// Scroll boxes: how far the contents are scrolled, in form pixels.
    ScrollX = 7,
    ScrollY = 8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(i32)]
pub(crate) enum EventKind {
    Click = 0,
    Change = 1,
    /// The runtime's periodic timer; the control id is [`TICK_CONTROL`].
    Tick = 2,
    /// The user closed a window; the "control" is the window's index.
    Close = 3,
    MouseDown = 4,
    MouseMove = 5,
    MouseUp = 6,
}

impl EventKind {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Self::Click,
            1 => Self::Change,
            2 => Self::Tick,
            3 => Self::Close,
            4 => Self::MouseDown,
            5 => Self::MouseMove,
            6 => Self::MouseUp,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Change => "change",
            Self::Tick => "tick",
            Self::Close => "close",
            Self::MouseDown => "mousedown",
            Self::MouseMove => "mousemove",
            Self::MouseUp => "mouseup",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "click" => Self::Click,
            "change" => Self::Change,
            "close" => Self::Close,
            "mousedown" => Self::MouseDown,
            "mousemove" => Self::MouseMove,
            "mouseup" => Self::MouseUp,
            _ => return None,
        })
    }

    fn is_pointer(self) -> bool {
        matches!(self, Self::MouseDown | Self::MouseMove | Self::MouseUp)
    }
}

pub(crate) const TICK_CONTROL: usize = usize::MAX;
/// How often the backend wakes the runtime to run timers and poll network
/// callbacks.
pub(crate) const TICK_MS: u32 = 20;

/// One event from the toolkit. `x`/`y` are the pointer position in the
/// control (logical pixels) for mouse events and Image/Canvas clicks.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Event {
    pub control: usize,
    pub kind: EventKind,
    pub x: f64,
    pub y: f64,
}

impl Event {
    pub(crate) fn new(control: usize, kind: EventKind) -> Self {
        Self {
            control,
            kind,
            x: 0.0,
            y: 0.0,
        }
    }
}

/// Receives control events from the toolkit's event loop.
pub(crate) type EventSink = Rc<dyn Fn(Event)>;

/// A control's rectangle in window coordinates (logical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// One OS toolkit. Methods take `&self` so script callbacks can change
/// controls while the toolkit's event loop is running; setters never raise
/// events (only the user does). Controls are flat children of their window:
/// the runtime resolves containers into window rectangles and effective
/// visibility before calling the backend.
pub(crate) trait Backend {
    /// Create window `window` (0 is the main window), hidden.
    fn add_window(&self, window: usize, form: &Form) -> Result<(), String>;
    /// Show or hide a window other than the main one. Modal windows block
    /// input to the other windows while shown.
    fn show_window(&self, window: usize, visible: bool, modal: bool);
    fn set_title(&self, window: usize, title: &str);
    /// Create control `id` in `window` at `rect`, with `control`'s values.
    /// With a `host`, the control goes inside that scroll box's scrolling
    /// contents and `rect` is relative to them; otherwise it is relative to
    /// the window.
    fn add(
        &self,
        window: usize,
        id: usize,
        control: &Control,
        rect: Rect,
        host: Option<usize>,
    ) -> Result<(), String>;
    /// The size of a scroll box's scrollable contents.
    fn set_content_size(&self, id: usize, width: f32, height: f32);
    fn remove(&self, id: usize);
    fn set_rect(&self, id: usize, rect: Rect);
    /// Show pixels in an Image or Canvas control, scaled to fill it.
    fn set_image(&self, id: usize, image: &Bitmap);
    fn set_text(&self, id: usize, text: &str);
    fn text(&self, id: usize) -> String;
    fn set_number(&self, id: usize, prop: Prop, value: f64);
    fn number(&self, id: usize, prop: Prop) -> f64;
    fn set_items(&self, id: usize, items: &[String]);
    /// Click a button, check box or radio button as the user would, raising
    /// its events (WinForms' `PerformClick`).
    fn click(&self, id: usize);
    /// Render a window, without showing it, into a PNG at `path` using the
    /// toolkit's real widgets and the desktop's theme.
    fn snapshot(&self, window: usize, path: &Path) -> Result<(), String> {
        let _ = (window, path);
        Err("this toolkit cannot capture previews yet".into())
    }
    fn message_box(&self, title: &str, text: &str);
    /// A file or folder dialog, modal to the active window. Empty when the
    /// user cancels. The default is the OS dialog through `rfd` (the
    /// Windows common item dialog, `NSOpenPanel`/`NSSavePanel`).
    fn file_dialog(&self, request: &FileDialog) -> Vec<PathBuf> {
        system_file_dialog(request)
    }
    /// A Yes/No question. True for Yes.
    fn confirm(&self, title: &str, text: &str) -> bool {
        rfd::MessageDialog::new()
            .set_title(title)
            .set_description(text)
            .set_level(rfd::MessageLevel::Info)
            .set_buttons(rfd::MessageButtons::YesNo)
            .show()
            == rfd::MessageDialogResult::Yes
    }
    /// The OS color picker. `None` when the user cancels.
    fn pick_color(&self, title: &str, initial: [u8; 4]) -> Option<[u8; 4]> {
        let _ = (title, initial);
        None
    }
    /// Show the main window and block until it closes or [`Backend::quit`] runs.
    fn run(&self, sink: EventSink) -> Result<(), String>;
    fn quit(&self);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FileDialogKind {
    Open,
    OpenMany,
    Save,
    Folder,
}

impl FileDialogKind {
    fn name(self) -> &'static str {
        match self {
            Self::Open => "openFile",
            Self::OpenMany => "openFiles",
            Self::Save => "saveFile",
            Self::Folder => "pickFolder",
        }
    }
}

/// What a script asked a file dialog for.
#[derive(Clone, Debug)]
pub(crate) struct FileDialog {
    pub kind: FileDialogKind,
    pub title: String,
    /// The folder the dialog starts in.
    pub folder: Option<PathBuf>,
    /// Suggested file name (save dialogs).
    pub name: Option<String>,
    /// (description, extensions without dots; "*" for any).
    pub filters: Vec<(String, Vec<String>)>,
}

fn system_file_dialog(request: &FileDialog) -> Vec<PathBuf> {
    let mut dialog = rfd::FileDialog::new().set_title(&request.title);
    if let Some(folder) = &request.folder {
        dialog = dialog.set_directory(folder);
    }
    if let Some(name) = &request.name {
        dialog = dialog.set_file_name(name);
    }
    for (name, extensions) in &request.filters {
        dialog = dialog.add_filter(name, extensions);
    }
    match request.kind {
        FileDialogKind::Open => dialog.pick_file().into_iter().collect(),
        FileDialogKind::OpenMany => dialog.pick_files().unwrap_or_default(),
        FileDialogKind::Save => dialog.save_file().into_iter().collect(),
        FileDialogKind::Folder => dialog.pick_folder().into_iter().collect(),
    }
}

/// Headless tests answer dialogs from a queue instead of showing them.
#[derive(Default)]
pub(super) struct DialogScript {
    /// Answers for the next dialogs, in order (from `answer` test steps).
    pub(super) answers: std::collections::VecDeque<serde_json::Value>,
    /// Every dialog shown: {"dialog", "title", "answer"}.
    pub(super) shown: Vec<serde_json::Value>,
}

fn create_backend(look: Option<Look>) -> Result<Rc<dyn Backend>, String> {
    #[cfg(target_os = "linux")]
    return qt::QtBackend::create(look).map(|backend| Rc::new(backend) as Rc<dyn Backend>);
    #[cfg(windows)]
    return win32::Win32Backend::create(look).map(|backend| Rc::new(backend) as Rc<dyn Backend>);
    #[cfg(target_os = "macos")]
    return appkit::AppKitBackend::create(look)
        .map(|backend| Rc::new(backend) as Rc<dyn Backend>);
    #[allow(unreachable_code)]
    {
        let _ = look;
        Err("Native projects run on Windows, macOS and Linux desktops only".into())
    }
}

struct Timer {
    id: u64,
    interval: Duration,
    due: Instant,
    repeat: bool,
    callback: Function,
}

/// A form's window.
struct Window {
    name: String,
    form: Form,
    open: bool,
}

/// A live control and the window it is in.
struct Live {
    control: Control,
    window: usize,
}

/// Handler keys for window events sit above every control id.
const WINDOW_KEY: usize = 1 << 40;

struct State {
    backend: Rc<dyn Backend>,
    root: PathBuf,
    windows: Vec<Window>,
    /// Indexed by control id; destroyed controls leave `None`.
    controls: Vec<Option<Live>>,
    handlers: HashMap<(usize, EventKind), Vec<Function>>,
    canvases: HashMap<usize, Canvas>,
    /// Decoded pictures of Image controls, kept to re-fit on resize.
    pictures: HashMap<usize, tiny_skia::Pixmap>,
    timers: Vec<Timer>,
    next_timer: u64,
    unified: bool,
    /// Headless tests record message boxes instead of showing (and blocking on) them.
    recorded_messages: Option<Vec<(String, String)>>,
    /// Headless tests: queued answers for file, confirm and color dialogs.
    dialog_script: Option<DialogScript>,
    quit_requested: bool,
}

type Shared = Rc<RefCell<State>>;

fn lua_error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::external(message.into())
}

impl State {
    fn new(backend: Rc<dyn Backend>, root: PathBuf, unified: bool, testing: bool) -> Self {
        Self {
            backend,
            root,
            windows: Vec::new(),
            controls: Vec::new(),
            handlers: HashMap::new(),
            canvases: HashMap::new(),
            pictures: HashMap::new(),
            timers: Vec::new(),
            next_timer: 1,
            unified,
            recorded_messages: testing.then(Vec::new),
            dialog_script: testing.then(DialogScript::default),
            quit_requested: false,
        }
    }

    fn live(&self, id: usize) -> Option<&Live> {
        self.controls.get(id)?.as_ref()
    }

    fn control(&self, id: usize) -> &Control {
        &self.live(id).expect("live control").control
    }

    fn control_mut(&mut self, id: usize) -> &mut Control {
        &mut self.controls[id].as_mut().expect("live control").control
    }

    fn alive(&self) -> impl Iterator<Item = (usize, &Live)> {
        self.controls
            .iter()
            .enumerate()
            .filter_map(|(id, live)| live.as_ref().map(|live| (id, live)))
    }

    fn find_in(&self, window: usize, name: &str) -> Option<usize> {
        self.alive()
            .find(|(_, live)| live.window == window && live.control.name == name)
            .map(|(id, _)| id)
    }

    fn window_named(&self, name: &str) -> Option<usize> {
        self.windows.iter().position(|window| window.name == name)
    }

    /// Resolve `name` or `form.name`; unqualified names prefer the main
    /// window, then the other forms in order.
    fn resolve(&self, name: &str) -> mlua::Result<usize> {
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

    fn resolve_window(&self, name: &str) -> mlua::Result<usize> {
        self.window_named(name).ok_or_else(|| {
            let names: Vec<_> = self.windows.iter().map(|w| w.name.as_str()).collect();
            lua_error(format!(
                "forms: there is no form named {name:?} (forms: {}); add forms/{name}.form.json in the designer",
                names.join(", ")
            ))
        })
    }

    fn parent(&self, id: usize) -> Option<usize> {
        let live = self.live(id)?;
        if live.control.parent.is_empty() {
            return None;
        }
        self.find_in(live.window, &live.control.parent)
    }

    fn ancestors(&self, id: usize) -> Vec<usize> {
        let mut result = Vec::new();
        let mut current = id;
        while let Some(parent) = self.parent(current) {
            if result.contains(&parent) || result.len() > self.controls.len() {
                break;
            }
            result.push(parent);
            current = parent;
        }
        result
    }

    /// The scroll box whose contents `id` is drawn in, if any. Panels and
    /// group boxes are flattened into their window; scroll boxes really hold
    /// their contents so the toolkit clips and scrolls them.
    fn host(&self, id: usize) -> Option<usize> {
        self.ancestors(id)
            .into_iter()
            .find(|&ancestor| self.control(ancestor).kind == ControlKind::ScrollBox)
    }

    /// The control's rectangle relative to its window, or to its host scroll
    /// box's contents.
    fn rect(&self, id: usize) -> Rect {
        let control = self.control(id);
        let (mut x, mut y) = (control.x, control.y);
        for ancestor in self.ancestors(id) {
            if self.control(ancestor).kind == ControlKind::ScrollBox {
                break;
            }
            x += self.control(ancestor).x;
            y += self.control(ancestor).y;
        }
        Rect {
            x,
            y,
            width: control.width.max(1.0),
            height: control.height.max(1.0),
        }
    }

    fn shown(&self, id: usize) -> bool {
        self.control(id).visible && self.ancestors(id).iter().all(|&a| self.control(a).visible)
    }

    fn usable(&self, id: usize) -> bool {
        self.control(id).enabled && self.ancestors(id).iter().all(|&a| self.control(a).enabled)
    }

    /// `id` and every control inside it, containers before their contents.
    fn subtree(&self, id: usize) -> Vec<usize> {
        let mut result = vec![id];
        let mut cursor = 0;
        while cursor < result.len() {
            let current = result[cursor];
            for (child, _) in self.alive() {
                if self.parent(child) == Some(current) && !result.contains(&child) {
                    result.push(child);
                }
            }
            cursor += 1;
        }
        result
    }

    /// The name scripts use: plain for the main window, `form.name` otherwise.
    fn display_name(&self, id: usize) -> String {
        let live = self.live(id).expect("live control");
        match live.window {
            0 => live.control.name.clone(),
            window => format!("{}.{}", self.windows[window].name, live.control.name),
        }
    }

    /// Push a control's effective rectangle, visibility and enabled state
    /// (and its contents') to the toolkit after a layout change.
    fn sync_subtree(&mut self, id: usize) {
        for member in self.subtree(id) {
            let rect = self.rect(member);
            let (shown, usable) = (self.shown(member), self.usable(member));
            self.backend.set_rect(member, rect);
            self.backend.set_number(member, Prop::Visible, shown as i32 as f64);
            self.backend.set_number(member, Prop::Enabled, usable as i32 as f64);
        }
        self.refresh_bitmap(id);
        self.fit_scroll_boxes();
    }

    /// Size every scroll box's scrollable area to just hold its contents.
    fn fit_scroll_boxes(&mut self) {
        let boxes: Vec<usize> = self
            .alive()
            .filter(|(_, live)| live.control.kind == ControlKind::ScrollBox)
            .map(|(id, _)| id)
            .collect();
        for scroll_box in boxes {
            let (mut width, mut height) = (0.0f32, 0.0f32);
            let members: Vec<usize> = self.alive().map(|(id, _)| id).collect();
            for member in members {
                if self.host(member) == Some(scroll_box) && self.control(member).visible {
                    let rect = self.rect(member);
                    width = width.max(rect.x + rect.width);
                    height = height.max(rect.y + rect.height);
                }
            }
            // A little room past the last control, like WinForms' AutoScroll.
            self.backend.set_content_size(scroll_box, width + 8.0, height + 8.0);
        }
    }

    /// Re-render an Image control's picture, or show a canvas's drawing.
    fn refresh_bitmap(&mut self, id: usize) {
        let control = self.control(id).clone();
        match control.kind {
            ControlKind::Image => {
                let bitmap = match self.pictures.get(&id) {
                    Some(picture) => {
                        bitmap::fit_image(picture, control.width, control.height, control.fit)
                    }
                    None => bitmap::blank(control.width, control.height),
                };
                self.backend.set_image(id, &bitmap);
            }
            ControlKind::Canvas => {
                if let Some(canvas) = self.canvases.get_mut(&id) {
                    let (w, h) = (control.width.round(), control.height.round());
                    if canvas.pixmap.width() as f32 != w.max(1.0)
                        || canvas.pixmap.height() as f32 != h.max(1.0)
                    {
                        canvas.resize(w, h);
                    }
                    canvas.dirty = false;
                    let bitmap = canvas.bitmap();
                    self.backend.set_image(id, &bitmap);
                }
            }
            _ => {}
        }
    }

    /// Show every canvas drawn on since the last flush.
    fn flush(&mut self) {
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

    fn picture_path(&self, path: &str) -> PathBuf {
        let path = Path::new(path);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        }
    }

    /// Load (or clear) an Image control's picture; canvases draw it once.
    fn load_picture(&mut self, id: usize) -> Result<(), String> {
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

    /// Create a control in `window` and show it with the toolkit.
    fn build(&mut self, window: usize, control: Control) -> Result<usize, String> {
        let id = self.controls.len();
        let kind = control.kind;
        self.controls.push(Some(Live { control, window }));
        let rect = self.rect(id);
        let mut effective = self.control(id).clone();
        effective.visible = self.shown(id);
        effective.enabled = self.usable(id);
        let host = self.host(id);
        if let Err(error) = self.backend.add(window, id, &effective, rect, host) {
            self.controls[id] = None;
            return Err(error);
        }
        if host.is_some() || kind == ControlKind::ScrollBox {
            self.fit_scroll_boxes();
        }
        if kind.has_items() {
            self.backend.set_items(id, &effective.items);
            self.backend
                .set_number(id, Prop::Selected, effective.selected as f64);
        }
        if kind == ControlKind::Canvas {
            self.canvases
                .insert(id, Canvas::new(effective.width, effective.height));
        }
        if kind.is_bitmap() {
            if let Err(error) = self.load_picture(id) {
                eprintln!("NeoLOVE: {}: {error}", effective.name);
            }
            self.refresh_bitmap(id);
        }
        Ok(id)
    }

    /// Create a form's window and controls (hidden until opened).
    fn build_window(&mut self, name: &str, form: Form) -> Result<(), String> {
        let window = self.windows.len();
        self.backend.add_window(window, &form)?;
        let order = form.creation_order();
        self.windows.push(Window {
            name: name.to_string(),
            form: Form {
                controls: Vec::new(),
                ..form.clone()
            },
            open: window == 0,
        });
        for index in order {
            self.build(window, form.controls[index].clone())?;
        }
        Ok(())
    }

    /// Destroy a control and everything inside it.
    fn destroy(&mut self, id: usize) {
        let mut members = self.subtree(id);
        members.reverse();
        for member in members {
            self.backend.remove(member);
            self.controls[member] = None;
            self.canvases.remove(&member);
            self.pictures.remove(&member);
            self.handlers.retain(|(control, _), _| *control != member);
        }
        self.fit_scroll_boxes();
    }
}

/// Run a Native project: build its forms with the host toolkit, start the
/// project's script in its language, then hand control to the toolkit.
pub(crate) fn run(project_root: &Path, data_root: Option<PathBuf>) -> Result<(), String> {
    let app = App::start(project_root, data_root, false)?;
    let (lua, state, scripts) = (app.lua.clone(), app.state.clone(), app.scripts.clone());
    let sink: EventSink = Rc::new(move |event| dispatch(&lua, &state, &scripts, event));
    app.run(sink)
}

/// A started Native app: windows built and the project's script running.
struct App {
    lua: Lua,
    state: Shared,
    scripts: Rc<Scripts>,
    backend: Rc<dyn Backend>,
}

impl App {
    fn start(project_root: &Path, data_root: Option<PathBuf>, testing: bool) -> Result<Self, String> {
        let mut forms = Vec::new();
        for name in form::form_names(project_root) {
            forms.push((name.clone(), Form::load(&form::form_path(project_root, &name))?));
        }
        let unify = forms[0].1.unify;
        let look = unify.enabled.then(|| Look::of(unify.base));
        let backend = create_backend(look)?;
        let state: Shared = Rc::new(RefCell::new(State::new(
            backend.clone(),
            project_root.to_path_buf(),
            unify.enabled,
            testing,
        )));
        for (name, form) in forms {
            state.borrow_mut().build_window(&name, form)?;
        }

        let lua = Lua::new();
        let language = crate::ProjectLanguage::read(project_root)?;
        let scripts = start_scripts(&lua, project_root, data_root, &state, language)
            .map_err(|error| crate::lua_error::describe_lua_error(&error))?;
        state.borrow_mut().flush();
        Ok(Self {
            lua,
            state,
            scripts: Rc::new(scripts),
            backend,
        })
    }

    fn run(self, sink: EventSink) -> Result<(), String> {
        let result = self.backend.run(sink);
        // Drop script callbacks before the Lua state they belong to.
        let mut state = self.state.borrow_mut();
        state.handlers.clear();
        state.timers.clear();
        result
    }
}

/// Build the form at `form_path` with the host toolkit and capture it to
/// `output` (PNG) without showing a window or running any script. The
/// designer uses this to preview the real native controls.
pub(crate) fn snapshot(form_path: &Path, output: &Path, root: Option<&Path>) -> Result<(), String> {
    let form = Form::load(form_path)?;
    let look = form.unify.enabled.then(|| Look::of(form.unify.base));
    let backend = create_backend(look)?;
    let mut state = State::new(
        backend.clone(),
        root.map(Path::to_path_buf)
            .unwrap_or_else(|| form::project_root_of(form_path)),
        form.unify.enabled,
        false,
    );
    state.build_window("preview", form)?;
    backend.snapshot(0, output)
}

/// Script runtimes that need periodic ticks while the window is open.
struct Scripts {
    #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
    runtime: Option<crate::script_runtime::ProjectRuntime>,
    _native: Rc<crate::native_module::NativeModules>,
}

fn start_scripts(
    lua: &Lua,
    root: &Path,
    data_root: Option<PathBuf>,
    state: &Shared,
    language: crate::ProjectLanguage,
) -> mlua::Result<Scripts> {
    let require = lua.create_require_function(mlua::TextRequirer::new())?;
    lua.globals().set("require", require)?;
    let data_root = data_root.unwrap_or_else(|| root.to_path_buf());
    crate::saves::add_saves_module(lua, root, &data_root)?;
    crate::fs_module::add_fs_module_with_data_root(lua, root.to_path_buf(), data_root)?;
    crate::http::add_http_module(lua)?;
    crate::websocket::add_websocket_module(lua)?;
    lua.globals().set("Rng", crate::rng::create_module(lua)?)?;
    api::install(lua, state)?;

    let native = crate::native_module::NativeModules::install(lua, root)?;
    let runtime = if language != crate::ProjectLanguage::Luau && !language.is_native() {
        Some(crate::script_runtime::ProjectRuntime::start(lua, root, language)?)
    } else {
        None
    };
    let entry = root.join(language.entry());
    if language.is_native() {
        native.run_entry(&entry)?;
    } else if let Some(runtime) = &runtime {
        runtime.run(lua, &entry)?;
    } else {
        let name = PathBuf::from(language.entry());
        lua.load(entry.as_path())
            .set_name(format!("@{}", name.display()))
            .exec()?;
    }
    Ok(Scripts {
        runtime,
        _native: native,
    })
}

fn dispatch(lua: &Lua, state: &Shared, scripts: &Scripts, event: Event) {
    match event.kind {
        EventKind::Tick => tick(lua, state, scripts),
        EventKind::Close => {
            let name = {
                let mut state = state.borrow_mut();
                let Some(window) = state.windows.get_mut(event.control) else {
                    return;
                };
                window.open = false;
                window.name.clone()
            };
            call_handlers(state, WINDOW_KEY + event.control, EventKind::Close, &name, None);
        }
        _ => {
            let (name, kind) = {
                let state = state.borrow();
                let Some(live) = state.live(event.control) else {
                    return;
                };
                (state.display_name(event.control), live.control.kind)
            };
            if kind == ControlKind::RadioButton && event.kind == EventKind::Click {
                select_radio(state, event.control);
            }
            if kind == ControlKind::FilePicker {
                // Browse... was pressed: the runtime opens the dialog.
                if event.kind == EventKind::Click && browse(state, event.control) {
                    call_handlers(state, event.control, EventKind::Change, &name, None);
                }
                if event.kind == EventKind::Change {
                    call_handlers(state, event.control, EventKind::Change, &name, None);
                }
                state.borrow_mut().flush();
                return;
            }
            let position = (event.kind.is_pointer() || kind.is_bitmap()).then_some((event.x, event.y));
            call_handlers(state, event.control, event.kind, &name, position);
            if kind.has_checked() && event.kind == EventKind::Click {
                call_handlers(state, event.control, EventKind::Change, &name, None);
            }
        }
    }
    state.borrow_mut().flush();
}

/// A File Picker's Browse... button: show its dialog and put the chosen path
/// in its box. True when the user chose one.
fn browse(state: &Shared, id: usize) -> bool {
    let request = {
        let state = state.borrow();
        let control = state.control(id);
        let current = control_text(&state, id);
        let kind = match control.mode {
            form::PickMode::Open => FileDialogKind::Open,
            form::PickMode::Save => FileDialogKind::Save,
            form::PickMode::Folder => FileDialogKind::Folder,
        };
        let title = match control.mode {
            form::PickMode::Open => "Choose a file",
            form::PickMode::Save => "Save as",
            form::PickMode::Folder => "Choose a folder",
        };
        // Start where the current path is.
        let current = (!current.trim().is_empty()).then(|| state.picture_path(current.trim()));
        let (folder, name) = match (&current, kind) {
            (Some(path), FileDialogKind::Folder) => (Some(path.clone()), None),
            (Some(path), _) => (
                path.parent().map(Path::to_path_buf),
                path.file_name().map(|name| name.to_string_lossy().into_owned()),
            ),
            (None, _) => (None, None),
        };
        FileDialog {
            kind,
            title: title.into(),
            folder,
            name: name.filter(|_| kind == FileDialogKind::Save),
            filters: form::parse_filter(&control.filter),
        }
    };
    let chosen = match api::scripted_answer(state, request.kind.name(), &request.title) {
        Some(answer) => answer.as_str().map(|path| state.borrow().picture_path(path)),
        None => {
            let backend = state.borrow().backend.clone();
            backend.file_dialog(&request).into_iter().next()
        }
    };
    let Some(path) = chosen else {
        return false;
    };
    let backend = state.borrow().backend.clone();
    backend.set_text(id, &path.to_string_lossy());
    true
}

fn control_text(state: &State, id: usize) -> String {
    state.backend.text(id)
}

/// Radio buttons are grouped by the runtime, not the toolkit, so every OS
/// follows the form's `group` property the same way.
fn select_radio(state: &Shared, control: usize) {
    let state = state.borrow();
    let Some(selected) = state.live(control) else {
        return;
    };
    let (window, group) = (selected.window, selected.control.group.clone());
    for (index, other) in state.alive() {
        if other.window == window
            && other.control.kind == ControlKind::RadioButton
            && other.control.group == group
        {
            state
                .backend
                .set_number(index, Prop::Checked, if index == control { 1.0 } else { 0.0 });
        }
    }
}

fn call_handlers(
    state: &Shared,
    key: usize,
    kind: EventKind,
    name: &str,
    position: Option<(f64, f64)>,
) {
    let handlers = state
        .borrow()
        .handlers
        .get(&(key, kind))
        .cloned()
        .unwrap_or_default();
    for handler in handlers {
        let result = match position {
            Some((x, y)) => handler.call::<()>((name, x, y)),
            None => handler.call::<()>(name),
        };
        if let Err(error) = result {
            report(&format!("{name} {} handler", kind.name()), &error);
        }
    }
}

fn tick(lua: &Lua, state: &Shared, scripts: &Scripts) {
    if let Some(runtime) = &scripts.runtime
        && let Err(error) = runtime.tick()
    {
        report("script runtime", &error);
    }
    let globals = lua.globals();
    for module in ["http", "websocket", "updater"] {
        if let Ok(poll) = globals
            .get::<Table>(module)
            .and_then(|table| table.get::<Function>("_poll"))
            && let Err(error) = poll.call::<()>(())
        {
            report(&format!("{module} callbacks"), &error);
        }
    }
    let now = Instant::now();
    let due: Vec<Function> = {
        let mut state = state.borrow_mut();
        let mut due = Vec::new();
        state.timers.retain_mut(|timer| {
            if timer.due > now {
                return true;
            }
            due.push(timer.callback.clone());
            timer.due = now + timer.interval;
            timer.repeat
        });
        due
    };
    for callback in due {
        if let Err(error) = callback.call::<()>(()) {
            report("timer", &error);
        }
    }
}

thread_local! {
    /// Script errors collected for headless test reports.
    static ERRORS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn report(context: &str, error: &mlua::Error) {
    let message = format!("in {context}\n{}", crate::lua_error::describe_lua_error(error));
    eprintln!("\x1b[31mLua Error:\x1b[0m {message}");
    ERRORS.with(|errors| errors.borrow_mut().push(message));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A toolkit stand-in that records control state in memory.
    #[derive(Default)]
    pub(super) struct Memory {
        pub text: RefCell<HashMap<usize, String>>,
        pub numbers: RefCell<HashMap<(usize, i32), f64>>,
        pub rects: RefCell<HashMap<usize, Rect>>,
        pub images: RefCell<HashMap<usize, Bitmap>>,
        pub windows: RefCell<HashMap<usize, bool>>,
        pub removed: RefCell<Vec<usize>>,
        pub hosts: RefCell<HashMap<usize, Option<usize>>>,
        pub content: RefCell<HashMap<usize, (f32, f32)>>,
        pub quit: Cell<bool>,
    }

    impl Backend for Memory {
        fn add_window(&self, window: usize, _: &Form) -> Result<(), String> {
            self.windows.borrow_mut().insert(window, window == 0);
            Ok(())
        }
        fn show_window(&self, window: usize, visible: bool, _: bool) {
            self.windows.borrow_mut().insert(window, visible);
        }
        fn set_title(&self, _: usize, _: &str) {}
        fn add(
            &self,
            _: usize,
            id: usize,
            control: &Control,
            rect: Rect,
            host: Option<usize>,
        ) -> Result<(), String> {
            self.hosts.borrow_mut().insert(id, host);
            self.text.borrow_mut().insert(id, control.text.clone());
            self.rects.borrow_mut().insert(id, rect);
            self.set_number(id, Prop::Checked, control.checked as i32 as f64);
            self.set_number(id, Prop::Selected, control.selected as f64);
            self.set_number(id, Prop::Visible, control.visible as i32 as f64);
            self.set_number(id, Prop::Enabled, control.enabled as i32 as f64);
            self.set_number(id, Prop::Value, control.value);
            Ok(())
        }
        fn remove(&self, id: usize) {
            self.removed.borrow_mut().push(id);
        }
        fn set_rect(&self, id: usize, rect: Rect) {
            self.rects.borrow_mut().insert(id, rect);
        }
        fn set_content_size(&self, id: usize, width: f32, height: f32) {
            self.content.borrow_mut().insert(id, (width, height));
        }
        fn set_image(&self, id: usize, image: &Bitmap) {
            self.images.borrow_mut().insert(id, image.clone());
        }
        fn set_text(&self, id: usize, text: &str) {
            self.text.borrow_mut().insert(id, text.to_string());
        }
        fn text(&self, id: usize) -> String {
            self.text.borrow().get(&id).cloned().unwrap_or_default()
        }
        fn set_number(&self, id: usize, prop: Prop, value: f64) {
            self.numbers.borrow_mut().insert((id, prop as i32), value);
        }
        fn number(&self, id: usize, prop: Prop) -> f64 {
            self.numbers
                .borrow()
                .get(&(id, prop as i32))
                .copied()
                .unwrap_or(0.0)
        }
        fn set_items(&self, _: usize, _: &[String]) {}
        fn click(&self, _: usize) {}
        fn message_box(&self, _: &str, _: &str) {}
        fn run(&self, _: EventSink) -> Result<(), String> {
            Ok(())
        }
        fn quit(&self) {
            self.quit.set(true);
        }
    }

    pub(super) fn setup_forms(forms: Vec<(&str, Form)>) -> (Lua, Shared, Rc<Memory>) {
        let memory = Rc::new(Memory::default());
        let state: Shared = Rc::new(RefCell::new(State::new(
            memory.clone(),
            PathBuf::from("."),
            false,
            false,
        )));
        for (name, form) in forms {
            state.borrow_mut().build_window(name, form).unwrap();
        }
        let lua = Lua::new();
        api::install(&lua, &state).unwrap();
        (lua, state, memory)
    }

    fn setup(form: Form) -> (Lua, Shared, Rc<Memory>) {
        setup_forms(vec![("main", form)])
    }

    fn scripts(lua: &Lua) -> Scripts {
        Scripts {
            runtime: None,
            _native: crate::native_module::NativeModules::install(lua, Path::new(".")).unwrap(),
        }
    }

    #[test]
    fn script_handlers_read_and_write_controls() {
        let (lua, state, memory) = setup(Form::starter("Test"));
        lua.load(
            r#"
            forms.on("helloButton", "click", function(name)
                forms.set("output", "text", name .. ": Hello, " .. forms.get("nameBox", "text"))
            end)
            "#,
        )
        .exec()
        .unwrap();
        memory.set_text(1, "Ada");
        dispatch(&lua, &state, &scripts(&lua), Event::new(2, EventKind::Click));
        assert_eq!(memory.text(3), "helloButton: Hello, Ada");
    }

    #[test]
    fn radio_groups_are_exclusive_and_method_syntax_works() {
        let mut form = Form::default();
        for name in ["a", "b", "c"] {
            let mut radio = Control::new(ControlKind::RadioButton, name.into(), 0.0, 0.0);
            radio.group = if name == "c" { "other".into() } else { String::new() };
            form.controls.push(radio);
        }
        let (lua, _state, memory) = setup(form);
        lua.load(
            r#"
            forms:set("c", "checked", true)
            forms.set("a", "checked", true)
            forms.set("b", "checked", true)
            assert(forms.get("a", "checked") == false)
            assert(forms:get("b", "checked") == true)
            assert(forms.get("c", "checked") == true)
            "#,
        )
        .exec()
        .unwrap();
        assert_eq!(memory.number(1, Prop::Checked), 1.0);
    }

    #[test]
    fn items_and_selection_round_trip() {
        let mut form = Form::default();
        form.controls
            .push(Control::new(ControlKind::ComboBox, "combo".into(), 0.0, 0.0));
        let (lua, _state, _memory) = setup(form);
        lua.load(
            r#"
            forms.set("combo", "items", {"red", "green", "blue"})
            forms.set("combo", "selectedItem", "blue")
            assert(forms.get("combo", "selectedIndex") == 2)
            assert(forms.get("combo", "selectedItem") == "blue")
            assert(#forms.get("combo", "items") == 3)
            local ok, err = pcall(forms.get, "missing", "text")
            assert(not ok and tostring(err):find("no control named"))
            "#,
        )
        .exec()
        .unwrap();
    }

    #[test]
    fn timers_run_on_tick() {
        let (lua, state, _memory) = setup(Form::default());
        lua.load("count = 0; forms.after(0, function() count = count + 1 end)")
            .exec()
            .unwrap();
        let scripts = scripts(&lua);
        std::thread::sleep(Duration::from_millis(30));
        tick(&lua, &state, &scripts);
        tick(&lua, &state, &scripts);
        assert_eq!(lua.globals().get::<i64>("count").unwrap(), 1);
    }

    #[test]
    fn panels_move_hide_and_disable_their_contents() {
        let mut form = Form::default();
        let mut panel = Control::new(ControlKind::Panel, "page".into(), 100.0, 50.0);
        panel.width = 300.0;
        let mut slider = Control::new(ControlKind::Slider, "volume".into(), 10.0, 20.0);
        slider.parent = "page".into();
        form.controls.push(slider);
        form.controls.push(panel);
        let (lua, state, memory) = setup(form);
        let slider = state.borrow().find_in(0, "volume").unwrap();
        assert_eq!(memory.rects.borrow()[&slider].x, 110.0);
        lua.load(
            r#"
            forms.set("page", "visible", false)
            assert(forms.get("volume", "visible") == true) -- its own flag
            forms.set("page", "x", 0)
            forms.set("volume", "enabled", false)
            "#,
        )
        .exec()
        .unwrap();
        assert_eq!(memory.number(slider, Prop::Visible), 0.0);
        assert_eq!(memory.rects.borrow()[&slider].x, 10.0);
        assert_eq!(memory.number(slider, Prop::Enabled), 0.0);
        lua.load(r#"forms.set("page", "visible", true)"#).exec().unwrap();
        assert_eq!(memory.number(slider, Prop::Visible), 1.0);
    }

    #[test]
    fn controls_are_created_and_destroyed_at_runtime() {
        let (lua, state, memory) = setup(Form::default());
        lua.load(
            r#"
            local panel = forms.create({ kind = "panel", name = "box", x = 10, y = 10, width = 200, height = 100 })
            assert(panel == "box")
            local made = forms.create({ kind = "button", parent = "box", x = 5, y = 5, text = "Go" })
            assert(made == "button1")
            assert(forms.get("button1", "text") == "Go")
            assert(forms.exists("button1"))
            clicks = 0
            forms.on("button1", "click", function() clicks += 1 end)
            local ok, err = pcall(forms.create, { kind = "button", name = "box" })
            assert(not ok and tostring(err):find("already"))
            local ok2, err2 = pcall(forms.create, { kind = "rocket" })
            assert(not ok2 and tostring(err2):find("kind"))
            forms.destroy("box")
            assert(not forms.exists("button1"))
            assert(#forms.controls() == 0)
            "#,
        )
        .exec()
        .unwrap();
        assert_eq!(memory.removed.borrow().len(), 2);
        assert!(state.borrow().handlers.is_empty());
    }

    #[test]
    fn scroll_boxes_host_their_contents_and_size_to_fit() {
        let mut form = Form::default();
        form.controls.push(Control::new(ControlKind::ScrollBox, "list".into(), 20.0, 30.0));
        let mut panel = Control::new(ControlKind::Panel, "row".into(), 10.0, 300.0);
        panel.parent = "list".into();
        panel.width = 200.0;
        panel.height = 40.0;
        form.controls.push(panel);
        let mut button = Control::new(ControlKind::Button, "go".into(), 5.0, 5.0);
        button.parent = "row".into();
        form.controls.push(button);
        let (lua, state, memory) = setup(form);
        let id = |name: &str| state.borrow().resolve(name).unwrap();
        let (list, row, go) = (id("list"), id("row"), id("go"));
        // Contents are hosted by the scroll box, positioned inside it (panels
        // between them still flatten).
        assert_eq!(memory.hosts.borrow()[&row], Some(list));
        assert_eq!(memory.hosts.borrow()[&go], Some(list));
        assert_eq!(memory.hosts.borrow()[&list], None);
        let rect = memory.rects.borrow()[&go];
        assert_eq!((rect.x, rect.y), (15.0, 305.0));
        assert_eq!(memory.content.borrow()[&list], (218.0, 348.0));
        // New controls grow the scrollable area.
        lua.load(r#"forms.create({ kind = "label", parent = "list", x = 0, y = 500, width = 50, height = 20 })"#)
            .exec()
            .unwrap();
        assert_eq!(memory.content.borrow()[&list], (218.0, 528.0));
        lua.load(r#"forms.set("list", "scrollY", 120); assert(forms.get("list", "scrollY") == 120)"#)
            .exec()
            .unwrap();
    }

    #[test]
    fn file_pickers_browse_with_their_mode_and_filter() {
        let mut form = Form::default();
        let mut picker = Control::new(ControlKind::FilePicker, "export".into(), 0.0, 0.0);
        picker.mode = form::PickMode::Save;
        picker.filter = "Images: png jpg | All files: *".into();
        form.controls.push(picker);
        let (lua, state, memory) = setup(form);
        let id = state.borrow().resolve("export").unwrap();
        state.borrow_mut().dialog_script = Some(DialogScript::default());
        state
            .borrow_mut()
            .dialog_script
            .as_mut()
            .unwrap()
            .answers
            .push_back(serde_json::json!("/tmp/out.png"));
        lua.load(r#"changed = nil; forms.on("export", "change", function(name) changed = forms.get(name, "text") end)"#)
            .exec()
            .unwrap();
        let scripts = scripts(&lua);
        dispatch(&lua, &state, &scripts, Event::new(id, EventKind::Click));
        assert_eq!(memory.text.borrow()[&id], "/tmp/out.png");
        assert_eq!(lua.globals().get::<String>("changed").unwrap(), "/tmp/out.png");
        let shown = state.borrow().dialog_script.as_ref().unwrap().shown.clone();
        assert_eq!(shown[0]["dialog"], "saveFile");
        assert_eq!(
            form::parse_filter("Images: png *.jpg | txt"),
            vec![
                ("Images".to_string(), vec!["png".to_string(), "jpg".to_string()]),
                ("txt".to_string(), vec!["txt".to_string()]),
            ]
        );
    }

    #[test]
    fn file_confirm_and_color_dialogs_take_scripted_answers() {
        let (lua, state, _memory) = setup(Form::default());
        {
            let mut state = state.borrow_mut();
            let script = state.dialog_script.get_or_insert_with(Default::default);
            for answer in [
                serde_json::json!("notes/a.txt"),
                serde_json::json!(["x.png", "/abs/y.png"]),
                serde_json::json!(null),
                serde_json::json!(true),
                serde_json::json!("#ff8800"),
            ] {
                script.answers.push_back(answer);
            }
        }
        lua.load(
            r##"
            local path = forms.openFile({ title = "Pick notes", filters = { {"Text", "txt", "*.md"} } })
            assert(path:sub(-11) == "notes/a.txt", path)
            local many = forms.openFiles({ filters = { Images = {"png"} } })
            assert(#many == 2 and many[2] == "/abs/y.png")
            assert(forms.saveFile({ name = "out.txt" }) == nil)
            assert(forms.confirm("Delete it?") == true)
            assert(forms.pickColor("#000") == "#ff8800")
            -- Nothing queued: the user cancels.
            assert(forms.pickFolder() == nil)
            "##,
        )
        .exec()
        .unwrap();
        let shown = state.borrow().dialog_script.as_ref().unwrap().shown.clone();
        let kinds: Vec<&str> = shown.iter().map(|dialog| dialog["dialog"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["openFile", "openFiles", "saveFile", "confirm", "pickColor", "pickFolder"]);
        assert_eq!(shown[0]["title"], "Pick notes");
    }

    #[test]
    fn dialogs_open_close_and_report_closing() {
        let mut dialog = Form::default();
        dialog.modal = true;
        dialog
            .controls
            .push(Control::new(ControlKind::Button, "ok".into(), 0.0, 0.0));
        let (lua, state, memory) = setup_forms(vec![("main", Form::starter("A")), ("settings", dialog)]);
        lua.load(
            r#"
            closed = nil
            forms.on("settings", "close", function(name) closed = name end)
            forms.on("settings.ok", "click", function() forms.close("settings") end)
            assert(forms.isOpen("settings") == false)
            forms.open("settings")
            assert(forms.isOpen("settings"))
            local list = forms.forms()
            assert(list[1] == "main" and list[2] == "settings")
            assert(forms.controls("settings")[1] == "ok")
            "#,
        )
        .exec()
        .unwrap();
        assert_eq!(memory.windows.borrow()[&1], true);
        let ok = state.borrow().find_in(1, "ok").unwrap();
        dispatch(&lua, &state, &scripts(&lua), Event::new(ok, EventKind::Click));
        assert_eq!(memory.windows.borrow()[&1], false);
        dispatch(&lua, &state, &scripts(&lua), Event::new(1, EventKind::Close));
        assert_eq!(lua.globals().get::<String>("closed").unwrap(), "settings");
    }

    #[test]
    fn canvases_draw_and_report_pointer_positions() {
        let mut form = Form::default();
        form.controls
            .push(Control::new(ControlKind::Canvas, "paint".into(), 0.0, 0.0));
        let (lua, state, memory) = setup(form);
        lua.load(
            r##"
            local c = forms.canvas("paint")
            c:clear("#000000")
            c.fillRect(10, 10, 20, 20, "#ff0000")
            c:fillCircle(100, 50, 10, { 0, 255, 0 })
            c:line(0, 100, 50, 100, "white", 3)
            c:text("Hi", 120, 80, "yellow", 18)
            assert(c:getPixel(15, 15) == "#ff0000ff", tostring(c:getPixel(15, 15)))
            assert(c:width() == 240, tostring(c:width()))
            assert(c:width() == 240 and c:height() == 160)
            where = nil
            forms.on("paint", "mousedown", function(name, x, y) where = { name, x, y } end)
            "##,
        )
        .exec()
        .unwrap();
        state.borrow_mut().flush();
        let image = memory.images.borrow()[&0].clone();
        let red = ((15 * image.width + 15) * 4) as usize;
        assert_eq!(&image.rgba[red..red + 4], &[255, 0, 0, 255]);
        dispatch(
            &lua,
            &state,
            &scripts(&lua),
            Event {
                control: 0,
                kind: EventKind::MouseDown,
                x: 4.0,
                y: 7.5,
            },
        );
        let place: Table = lua.globals().get("where").unwrap();
        assert_eq!(place.get::<String>(1).unwrap(), "paint");
        assert_eq!(place.get::<f64>(3).unwrap(), 7.5);
        lua.load(r#"forms.set("paint", "width", 50)"#).exec().unwrap();
        assert_eq!(memory.images.borrow()[&0].width, 50);
    }
}
