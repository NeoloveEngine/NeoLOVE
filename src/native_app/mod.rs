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
pub(crate) mod layout;
pub(crate) mod menu;
pub(crate) mod templates;
pub(crate) mod testing;
mod api;
mod events;
mod properties;
mod state;
mod system;
pub(crate) use state::bars as state_bars;
pub(crate) use system::set_arguments;

#[cfg(target_os = "linux")]
mod qt;
#[cfg(windows)]
mod win32;
#[cfg(target_os = "macos")]
mod appkit;

use bitmap::Bitmap;
use form::{Column, Control, Form, Look, WindowState};
use menu::Entry;
use mlua::{Function, Lua, Table};
use events::dispatch;
use state::State;
use std::cell::RefCell;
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

macro_rules! event_kinds {
    ($($(#[$note:meta])* $kind:ident = $code:literal $name:literal,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(i32)]
        pub(crate) enum EventKind {
            $($(#[$note])* $kind = $code),+
        }

        impl EventKind {
            #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
            pub(crate) fn from_code(code: i32) -> Option<Self> {
                match code {
                    $($code => Some(Self::$kind),)+
                    _ => None,
                }
            }

            pub(crate) fn name(self) -> &'static str {
                match self {
                    $(Self::$kind => $name),+
                }
            }

            /// The event scripts call `name`.
            pub(crate) fn parse(name: &str) -> Option<Self> {
                match name {
                    $($name => Some(Self::$kind),)+
                    _ => None,
                }
                .filter(|kind| !matches!(kind, Self::Tick | Self::Menu))
            }
        }
    };
}

event_kinds! {
    Click = 0 "click",
    Change = 1 "change",
    /// The runtime's periodic timer; the control id is [`TICK_CONTROL`].
    Tick = 2 "tick",
    /// The user closed a window.
    Close = 3 "close",
    MouseDown = 4 "mousedown",
    MouseMove = 5 "mousemove",
    MouseUp = 6 "mouseup",
    DoubleClick = 7 "doubleclick",
    RightClick = 8 "rightclick",
    MouseEnter = 9 "mouseenter",
    MouseLeave = 10 "mouseleave",
    /// `x`/`y` are the pointer; `text` is how many notches, up positive.
    Wheel = 11 "wheel",
    /// `text` is the key, written like a shortcut.
    KeyDown = 12 "keydown",
    KeyUp = 13 "keyup",
    Focus = 14 "focus",
    Blur = 15 "blur",
    /// Files dropped on a window; `text` has one path a line.
    Drop = 16 "drop",
    /// A window's contents are now `x` by `y`.
    Resize = 17 "resize",
    /// The menu entry `control` was chosen.
    Menu = 18 "menu",
    /// A table's header `x` was clicked.
    ColumnClick = 19 "columnclick",
    /// `text` was typed in a table's cell at row `x`, column `y`.
    Edit = 20 "edit",
    /// A window is about to close; answering false keeps it open.
    Closing = 21 "closing",
}

impl EventKind {
    fn is_pointer(self) -> bool {
        matches!(
            self,
            Self::MouseDown
                | Self::MouseMove
                | Self::MouseUp
                | Self::DoubleClick
                | Self::RightClick
                | Self::Wheel
                | Self::Drop
        )
    }
}

pub(crate) const TICK_CONTROL: usize = usize::MAX;
/// The tray icon, as an event's "control".
pub(crate) const TRAY_CONTROL: usize = usize::MAX - 1;
/// How often the backend wakes the runtime to run timers and poll network
/// callbacks.
pub(crate) const TICK_MS: u32 = 20;

/// One event from the toolkit. `x`/`y` are the pointer position in the
/// control (logical pixels) for mouse events and Image/Canvas clicks.
#[derive(Clone, Debug)]
pub(crate) struct Event {
    /// The control, or the window when `window` is set.
    pub control: usize,
    pub window: bool,
    pub kind: EventKind,
    pub x: f64,
    pub y: f64,
    pub text: String,
}

impl Event {
    pub(crate) fn new(control: usize, kind: EventKind) -> Self {
        Self {
            control,
            window: false,
            kind,
            x: 0.0,
            y: 0.0,
            text: String::new(),
        }
    }

    pub(crate) fn window(window: usize, kind: EventKind) -> Self {
        Self {
            window: true,
            ..Self::new(window, kind)
        }
    }

    pub(crate) fn at(self, x: f64, y: f64) -> Self {
        Self { x, y, ..self }
    }

    pub(crate) fn with_text(self, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..self
        }
    }
}

/// Receives control events from the toolkit's event loop. False asks the
/// toolkit not to do what it does by itself: close the window, type the key,
/// scroll, or show its own context menu.
pub(crate) type EventSink = Rc<dyn Fn(Event) -> bool>;

/// Where a window is on the screen and the size of its contents. `None` for a
/// place the toolkit doesn't know (Wayland).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Frame {
    pub position: Option<(f32, f32)>,
    pub width: f32,
    pub height: f32,
}

/// The tray icon scripts ask for.
#[derive(Clone, Debug)]
pub(crate) struct Tray {
    pub icon: Bitmap,
    pub tooltip: String,
    pub menu: Vec<Entry>,
}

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
    /// Create window `window` (0 is the main window), hidden. `form`'s size
    /// and limits are those of all its contents.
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
    /// Change how a control looks or behaves; see `State::push_options` for
    /// the names and values. False when the toolkit cannot change it on a live
    /// control, which the runtime then makes anew.
    fn set_option(&self, id: usize, name: &str, value: &str) -> bool {
        let _ = (id, name, value);
        true
    }
    /// `selection`: the selected rows, separated by commas.
    fn option(&self, id: usize, name: &str) -> String {
        let _ = (id, name);
        String::new()
    }
    fn set_rows(&self, id: usize, columns: &[Column], rows: &[Vec<String>]) {
        let _ = (id, columns, rows);
    }
    /// The width a button or label needs for its text.
    fn natural_width(&self, id: usize) -> Option<f32> {
        let _ = id;
        None
    }
    fn focus(&self, id: usize) {
        let _ = id;
    }
    fn focused(&self) -> Option<usize> {
        None
    }
    /// Put containers behind the controls drawn on them, for toolkits that
    /// don't do so by themselves. The innermost come first.
    fn stack(&self, window: usize, containers: &[usize]) {
        let _ = (window, containers);
    }
    fn set_tab_order(&self, window: usize, order: &[usize]) {
        let _ = (window, order);
    }
    /// `limits` ("minWidth minHeight maxWidth maxHeight", 0 for none),
    /// `resizable`, `topmost` ("1" or "0") and `icon` (a picture's path).
    fn set_window_option(&self, window: usize, name: &str, value: &str) {
        let _ = (window, name, value);
    }
    fn frame(&self, window: usize) -> Option<Frame> {
        let _ = window;
        None
    }
    fn set_frame(&self, window: usize, frame: Frame) {
        let _ = (window, frame);
    }
    fn window_state(&self, window: usize) -> WindowState {
        let _ = window;
        WindowState::Normal
    }
    fn set_window_state(&self, window: usize, state: WindowState) {
        let _ = (window, state);
    }
    /// The toolkit watches for the menu bar's shortcuts by itself.
    fn menu_shortcuts(&self) -> bool {
        true
    }
    /// Replace a window's menu bar.
    fn set_menu(&self, window: usize, entries: &[Entry]) {
        let _ = (window, entries);
    }
    /// Change the text, check mark and enabled state of one menu bar entry.
    fn update_menu(&self, window: usize, entry: &Entry) {
        let _ = (window, entry);
    }
    /// Show a menu at the pointer and wait; the id of the entry chosen.
    fn popup(&self, window: usize, entries: &[Entry]) -> Option<usize> {
        let _ = (window, entries);
        None
    }
    /// Show, change or (with `None`) remove the tray icon.
    fn set_tray(&self, tray: Option<&Tray>) -> Result<(), String> {
        let _ = tray;
        Err("this system has no tray".into())
    }
    fn notify(&self, title: &str, text: &str) {
        system::notify(title, text);
    }
    /// The desktop uses a dark theme.
    fn dark(&self) -> bool {
        false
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

type Shared = Rc<RefCell<State>>;

fn lua_error(message: impl Into<String>) -> mlua::Error {
    mlua::Error::external(message.into())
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
        if let Some(data_root) = &data_root {
            state.borrow_mut().data_root.clone_from(data_root);
        }
        for (name, form) in forms {
            state.borrow_mut().build_window(&name, form)?;
        }
        {
            let state = state.borrow();
            if state.windows[0].form.state != WindowState::Normal {
                backend.set_window_state(0, state.windows[0].form.state);
            }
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
        state.processes.clear();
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
    finish_processes(lua, state);
}

/// Tell scripts about programs that ended.
fn finish_processes(lua: &Lua, state: &Shared) {
    let mut ended = Vec::new();
    state.borrow_mut().processes.retain(|process| match process.poll() {
        Some(finished) => {
            ended.push((process.callback.clone(), finished));
            false
        }
        None => true,
    });
    for (callback, finished) in ended {
        let Some(callback) = callback else {
            continue;
        };
        let result = lua.create_table().and_then(|result| {
            result.set("ok", finished.code == Some(0))?;
            result.set("code", finished.code.unwrap_or(-1))?;
            result.set("output", finished.output)?;
            result.set("errors", finished.errors)?;
            callback.call::<()>(result)
        });
        if let Err(error) = result {
            report("forms.run callback", &error);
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
    use super::form::ControlKind;
    use super::*;
    use std::cell::Cell;
    use std::collections::HashMap;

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
        pub menu: RefCell<Vec<Entry>>,
        pub rows: RefCell<HashMap<usize, Vec<Vec<String>>>>,
        pub clicked: RefCell<Vec<usize>>,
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
        fn click(&self, id: usize) {
            self.clicked.borrow_mut().push(id);
        }
        fn set_rows(&self, id: usize, _: &[Column], rows: &[Vec<String>]) {
            self.rows.borrow_mut().insert(id, rows.to_vec());
        }
        fn set_menu(&self, _: usize, entries: &[Entry]) {
            *self.menu.borrow_mut() = entries.to_vec();
        }
        fn update_menu(&self, _: usize, entry: &Entry) {
            for old in self.menu.borrow_mut().iter_mut().filter(|old| old.id == entry.id) {
                *old = entry.clone();
            }
        }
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
        state.borrow_mut().clipboard = system::Clipboard::new(true);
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
        dispatch(&lua, &state, &scripts(&lua), Event::window(1, EventKind::Close));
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
            Event::new(0, EventKind::MouseDown).at(4.0, 7.5),
        );
        let place: Table = lua.globals().get("where").unwrap();
        assert_eq!(place.get::<String>(1).unwrap(), "paint");
        assert_eq!(place.get::<f64>(3).unwrap(), 7.5);
        lua.load(r#"forms.set("paint", "width", 50)"#).exec().unwrap();
        assert_eq!(memory.images.borrow()[&0].width, 50);
    }

    fn form(json: &str) -> Form {
        let form: Form = serde_json::from_str(json).unwrap();
        form.validate().unwrap();
        form
    }

    fn run(lua: &Lua, script: &str) {
        lua.load(script).exec().unwrap();
    }

    #[test]
    fn layouts_follow_the_window() {
        let (lua, state, memory) = setup(form(
            r#"{"width":400,"height":300,"toolbar":[{"name":"go","text":"Go"}],"statusBar":true,"controls":[
                {"name":"side","kind":"panel","dock":"left","width":100,"height":50},
                {"name":"ok","kind":"button","x":300,"y":260,"width":80,"height":30,"anchor":"right bottom"}]}"#,
        ));
        let id = |name: &str| state.borrow().resolve(name).unwrap();
        let (side, ok) = (id("side"), id("ok"));
        let rect = |id: usize| memory.rects.borrow()[&id];
        // Controls start below the toolbar.
        assert_eq!(rect(side), Rect { x: 0.0, y: 40.0, width: 100.0, height: 300.0 });
        run(&lua, r#"sized = 0; forms.on("side", "resize", function() sized += 1 end)"#);
        let full = Event::window(0, EventKind::Resize).at(500.0, 450.0 + 66.0);
        dispatch(&lua, &state, &scripts(&lua), full);
        assert_eq!(rect(ok), Rect { x: 400.0, y: 450.0, width: 80.0, height: 30.0 });
        assert_eq!(rect(side).height, 450.0);
        run(
            &lua,
            r#"
            assert(sized == 1 and forms.get("main", "height") == 450 and forms.get("ok", "x") == 400)
            forms.set("ok", "x", 10) -- it keeps its distance to the right edge from here
            forms.set("side", "visible", false)
            forms.set("ok", "dock", "bottom")
            assert(forms.get("ok", "width") == 500)
            local ok, err = pcall(forms.set, "ok", "dock", "middle")
            assert(not ok and tostring(err):find("dock"), tostring(err))
            local ok, err = pcall(forms.set, "ok", "color", "blurple")
            assert(not ok and tostring(err):find("blurple"))
            local ok, err = pcall(forms.set, "ok", "colour", "red")
            assert(not ok and tostring(err):find("no property"))
            "#,
        );
    }

    #[test]
    fn tabs_show_one_page_and_split_bars_are_dragged() {
        let (lua, state, memory) = setup(form(
            r#"{"controls":[
                {"name":"tabs","kind":"tabs","x":10,"y":10,"width":300,"height":232,"items":["A","B"],"selected":0},
                {"name":"split","kind":"split","parent":"tabs","dock":"fill","value":100},
                {"name":"left","kind":"textarea","parent":"split","dock":"fill"},
                {"name":"right","kind":"textarea","parent":"split","page":1,"dock":"fill"},
                {"name":"other","kind":"label","parent":"tabs","page":1}]}"#,
        ));
        let id = |name: &str| state.borrow().resolve(name).unwrap();
        let rect = |name: &str| memory.rects.borrow()[&id(name)];
        assert_eq!(rect("left"), Rect { x: 10.0, y: 42.0, width: 100.0, height: 200.0 });
        assert_eq!(rect("right"), Rect { x: 116.0, y: 42.0, width: 194.0, height: 200.0 });
        assert_eq!(memory.number(id("other"), Prop::Visible), 0.0);
        run(&lua, r#"moves = 0; forms.on("split", "change", function() moves += 1 end)"#);
        let bar = id("split");
        for (kind, x) in [(EventKind::MouseDown, 3.0), (EventKind::MouseMove, 23.0), (EventKind::MouseUp, 3.0)] {
            dispatch(&lua, &state, &scripts(&lua), Event::new(bar, kind).at(x, 5.0));
        }
        assert_eq!(rect("left").width, 120.0);
        run(&lua, r#"assert(moves == 1 and forms.get("split", "value") == 120); forms.set("tabs", "selectedIndex", 1)"#);
        assert_eq!(memory.number(id("other"), Prop::Visible), 1.0);
        assert_eq!(memory.number(id("left"), Prop::Visible), 0.0);
    }

    #[test]
    fn menus_toolbars_and_shortcuts_run_one_command() {
        let (lua, state, memory) = setup(form(
            r#"{"menu":[{"text":"File","items":[{"name":"save","text":"Save","shortcut":"Ctrl+S"},
                {"name":"recent","text":"Recent","items":[]},{"name":"wrap","text":"Wrap","checkable":true}]}],
                "toolbar":[{"name":"save","text":"Save"},{"name":"print","text":"Print","shortcut":"Ctrl+P"}],
                "acceptButton":"ok","controls":[{"name":"ok","kind":"button"},{"name":"box","kind":"textbox"}]}"#,
        ));
        run(
            &lua,
            r#"
            ran = {}
            for _, name in { "save", "print", "recent", "wrap" } do
                forms.on(name, "click", function(name)
                    table.insert(ran, name .. forms.event().text .. forms.event().row)
                end)
            end
            forms.set("recent", "items", { "a.txt", "b.txt" })
            assert(#forms.get("recent", "items") == 2)
            "#,
        );
        let send = |event: Event| dispatch(&lua, &state, &scripts(&lua), event);
        let entry = |text: &str| memory.menu.borrow().iter().find(|entry| entry.text == text).unwrap().clone();
        send(Event::new(entry("Save").id, EventKind::Menu));
        send(Event::new(entry("b.txt").id, EventKind::Menu));
        send(Event::new(entry("Wrap").id, EventKind::Menu));
        assert!(entry("Wrap").checked);
        let print = state.borrow().resolve("toolbar:1").unwrap();
        send(Event::new(print, EventKind::Click));
        // The toolkit watches the menu bar's shortcuts; the rest is ours.
        assert!(!send(Event::window(0, EventKind::KeyDown).with_text("Ctrl+P")));
        assert!(send(Event::window(0, EventKind::KeyDown).with_text("Ctrl+S")));
        let ids = |name: &str| state.borrow().resolve(name).unwrap();
        assert!(!send(Event::new(ids("box"), EventKind::KeyDown).with_text("Enter")));
        assert_eq!(*memory.clicked.borrow(), [ids("ok")]);
        run(
            &lua,
            r#"
            assert(table.concat(ran, " ") == "saveSave0 recentb.txt1 wrapWrap2 printPrint1 printPrint0", table.concat(ran, " "))
            forms.set("save", "enabled", false)
            assert(forms.get("save", "enabled") == false and forms.get("wrap", "checked"))
            forms.click("print")
            assert(#ran == 6)
            local ok, err = pcall(forms.setMenu, { { text = "X", items = { { name = "1x", text = "Y" } } } })
            assert(not ok and tostring(err):find("1x"))
            forms.setMenu({ { text = "Help", items = { { name = "about", text = "About" } } } })
            forms.on("about", "click", function() end)
            "#,
        );
        assert_eq!(memory.menu.borrow()[0].text, "Help");
        assert_eq!(memory.number(ids("toolbar:0"), Prop::Enabled), 0.0);
    }

    #[test]
    fn tables_sort_edit_and_change_by_row() {
        let (lua, state, memory) = setup(form(
            r#"{"controls":[{"name":"t","kind":"table","columns":["Name","Size:80:right"],
                "rows":[["b","10"],["a","9"]],"sortable":true,"selected":0},{"name":"list","kind":"listbox"}]}"#,
        ));
        run(
            &lua,
            r#"
            forms.addRow("t", { "c", 100 })
            forms.addRow("t", { "first" }, 0)
            forms.setCell("t", 0, 1, "1")
            assert(forms.getCell("t", 0, 1) == "1" and #forms.get("t", "rows") == 4)
            forms.sort("t", 1, true)
            assert(forms.getCell("t", 0, 0) == "c" and forms.getCell("t", 3, 0) == "first")
            forms.removeRow("t", 3)
            local ok, err = pcall(forms.removeRow, "t", 9)
            assert(not ok and tostring(err):find("no row 9"))
            local ok, err = pcall(forms.addRow, "list", "x")
            assert(ok, err)
            assert(forms.get("list", "items")[1] == "x")
            forms.on("t", "edit", function()
                local event = forms.event()
                if event.text == "" then forms.cancelEvent() end
            end)
            "#,
        );
        let send = |event: Event| dispatch(&lua, &state, &scripts(&lua), event);
        assert!(!send(Event::new(0, EventKind::Edit).at(0.0, 0.0)));
        assert!(send(Event::new(0, EventKind::Edit).at(1.0, 0.0).with_text("B")));
        send(Event::new(0, EventKind::ColumnClick).at(1.0, 0.0));
        let names = |memory: &Memory| memory.rows.borrow()[&0].iter().map(|row| row[0].clone()).collect::<Vec<_>>();
        assert_eq!(names(&memory), ["a", "B", "c"]);
        send(Event::new(0, EventKind::ColumnClick).at(1.0, 0.0));
        assert_eq!(names(&memory), ["c", "B", "a"]);
    }

    #[test]
    fn windows_can_refuse_to_close_and_files_can_be_dropped() {
        let (lua, state, _memory) = setup(form(
            r#"{"controls":[{"name":"box","kind":"panel","x":100,"y":100,"width":50,"height":50},
                {"name":"path","kind":"filepicker","x":0,"y":0,"width":80,"height":20}]}"#,
        ));
        run(
            &lua,
            r#"
            forms.on("main", "closing", function() if not saved then forms.cancelEvent() end end)
            forms.on("box", "drop", function(name, x, y)
                dropped = name .. x .. "," .. y .. forms.event().files[2]
            end)
            forms.setClipboard("copied")
            assert(forms.getClipboard() == "copied" and forms.theme() == "light")
            assert(forms.event() == nil)
            "#,
        );
        let send = |event: Event| dispatch(&lua, &state, &scripts(&lua), event);
        assert!(!send(Event::window(0, EventKind::Closing)));
        run(&lua, "saved = true");
        assert!(send(Event::window(0, EventKind::Closing)));
        send(Event::window(0, EventKind::Drop).at(110.0, 120.0).with_text("/a\n/b"));
        assert_eq!(lua.globals().get::<String>("dropped").unwrap(), "box10,20/b");
        send(Event::window(0, EventKind::Drop).at(10.0, 10.0).with_text("/c"));
        run(&lua, r#"assert(forms.get("path", "text") == "/c")"#);
    }
}
