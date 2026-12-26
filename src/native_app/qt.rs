//! Linux backend: Qt Widgets through the C++ shim in `qt_shim.cpp`.
//!
//! build.rs compiles the shim against the Qt found by pkg-config and the
//! engine embeds the result. It is written to the user's cache and loaded on
//! demand, so only Native projects need Qt installed.

use super::bitmap::Bitmap;
use super::form::{Column, Control, ControlKind, Form, Look, WindowState, tree_items};
use super::menu::Entry;
use super::{
    Backend, Event, EventKind, EventSink, FileDialog, FileDialogKind, Frame, Prop, Rect, TICK_CONTROL, TICK_MS,
    TRAY_CONTROL, Tray,
};
use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

type EventFn = extern "C" fn(*mut c_void, c_int, c_int, f64, f64, *const c_char) -> c_int;

/// `neo_qt_entry` in qt_shim.cpp.
#[repr(C)]
struct RawEntry {
    id: c_int,
    parent: c_int,
    text: *const c_char,
    shortcut: *const c_char,
    checkable: c_int,
    checked: c_int,
    enabled: c_int,
    separator: c_int,
    submenu: c_int,
}

/// Menu entries as the shim reads them, and the strings they point to.
struct RawEntries {
    entries: Vec<RawEntry>,
    _texts: Vec<CString>,
}

impl RawEntries {
    fn new(entries: &[Entry]) -> Self {
        let mut texts = Vec::new();
        let entries = entries
            .iter()
            .map(|entry| {
                let text = cstring(&entry.text);
                let shortcut = cstring(&entry.shortcut.as_ref().map(ToString::to_string).unwrap_or_default());
                // A CString's characters stay where they are when it moves.
                let raw = RawEntry {
                    id: entry.id as c_int,
                    parent: entry.parent.map_or(-1, |parent| parent as c_int),
                    text: text.as_ptr(),
                    shortcut: shortcut.as_ptr(),
                    checkable: entry.checkable as c_int,
                    checked: entry.checked as c_int,
                    enabled: entry.enabled as c_int,
                    separator: entry.separator as c_int,
                    submenu: entry.submenu as c_int,
                };
                texts.extend([text, shortcut]);
                raw
            })
            .collect();
        Self {
            entries,
            _texts: texts,
        }
    }
}

#[allow(clippy::type_complexity)]
struct Api {
    init: unsafe extern "C" fn(c_int, *const c_char, c_int, u32, u32, u32, u32, u32) -> c_int,
    add_window: unsafe extern "C" fn(c_int, *const c_char, c_int, c_int, c_int) -> c_int,
    show_window: unsafe extern "C" fn(c_int, c_int, c_int),
    remove: unsafe extern "C" fn(c_int),
    set_rect: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int),
    set_image: unsafe extern "C" fn(c_int, *const u8, c_int, c_int),
    add: unsafe extern "C" fn(
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        c_int,
        *const c_char,
        c_int,
        f64,
        f64,
        f64,
        c_int,
        c_int,
        c_int,
        c_int,
    ) -> c_int,
    set_content_size: unsafe extern "C" fn(c_int, c_int, c_int),
    set_items: unsafe extern "C" fn(c_int, *const *const c_char, c_int),
    set_text: unsafe extern "C" fn(c_int, *const c_char),
    text: unsafe extern "C" fn(c_int) -> *const c_char,
    set_number: unsafe extern "C" fn(c_int, c_int, f64),
    number: unsafe extern "C" fn(c_int, c_int) -> f64,
    click: unsafe extern "C" fn(c_int),
    snapshot: unsafe extern "C" fn(c_int, *const c_char, *mut f64) -> c_int,
    set_title: unsafe extern "C" fn(c_int, *const c_char),
    message_box: unsafe extern "C" fn(*const c_char, *const c_char),
    file_dialog: unsafe extern "C" fn(c_int, *const c_char, *const c_char, *const c_char) -> *const c_char,
    confirm: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int,
    pick_color: unsafe extern "C" fn(*const c_char, u32, *mut u32) -> c_int,
    set_rows: unsafe extern "C" fn(c_int, *const c_char, *const c_char, c_int),
    set_option: unsafe extern "C" fn(c_int, *const c_char, *const c_char) -> c_int,
    option: unsafe extern "C" fn(c_int, *const c_char) -> *const c_char,
    natural_width: unsafe extern "C" fn(c_int) -> c_int,
    focus: unsafe extern "C" fn(c_int),
    focused: unsafe extern "C" fn() -> c_int,
    set_tab_order: unsafe extern "C" fn(*const c_int, c_int),
    set_window_option: unsafe extern "C" fn(c_int, *const c_char, *const c_char),
    frame: unsafe extern "C" fn(c_int, *mut f64) -> c_int,
    set_frame: unsafe extern "C" fn(c_int, c_int, c_int, c_int, c_int, c_int),
    window_state: unsafe extern "C" fn(c_int) -> c_int,
    set_window_state: unsafe extern "C" fn(c_int, c_int),
    set_menu: unsafe extern "C" fn(c_int, *const RawEntry, c_int),
    update_menu: unsafe extern "C" fn(c_int, *const RawEntry),
    popup: unsafe extern "C" fn(c_int, *const RawEntry, c_int) -> c_int,
    set_tray: unsafe extern "C" fn(*const u8, c_int, c_int, *const c_char, *const RawEntry, c_int) -> c_int,
    notify: unsafe extern "C" fn(*const c_char, *const c_char) -> c_int,
    dark: unsafe extern "C" fn() -> c_int,
    run: unsafe extern "C" fn(EventFn, *mut c_void, c_int) -> c_int,
    quit: unsafe extern "C" fn(),
}

pub(crate) struct QtBackend {
    api: Api,
    /// Ids of tree controls, whose items the shim gets with their depths.
    trees: RefCell<HashSet<usize>>,
    /// Never unloaded: Qt's own exit handlers run its code after this is gone,
    /// for example when the app stops because a script failed at startup.
    _library: std::mem::ManuallyDrop<libloading::Library>,
}

#[cfg(neolove_qt)]
const SHIM: &[u8] = include_bytes!(env!("NEOLOVE_QT_SHIM"));

#[cfg(neolove_qt)]
fn load_library() -> Result<libloading::Library, String> {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    SHIM.hash(&mut hasher);
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| std::path::Path::new(&home).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join("neolove");
    let path = cache.join(format!("libneolove_qt-{:016x}.so", hasher.finish()));
    if std::fs::metadata(&path).map(|meta| meta.len()).ok() != Some(SHIM.len() as u64) {
        std::fs::create_dir_all(&cache)
            .map_err(|error| format!("could not create {}: {error}", cache.display()))?;
        // Write then rename so a concurrent launch never loads a partial file.
        let partial = path.with_extension(format!("{}.partial", std::process::id()));
        std::fs::write(&partial, SHIM)
            .map_err(|error| format!("could not write {}: {error}", partial.display()))?;
        std::fs::rename(&partial, &path)
            .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    }
    // SAFETY: the shim is our own library; its initializers only set up Qt.
    unsafe { libloading::Library::new(&path) }.map_err(|error| {
        format!(
            "Native apps on Linux need Qt 6 Widgets (install qt6-base, or libqt6widgets6 on Debian/Ubuntu): {error}"
        )
    })
}

#[cfg(not(neolove_qt))]
fn load_library() -> Result<libloading::Library, String> {
    Err("this NeoLOVE build has no Qt backend: install the Qt 6 development package (qt6-base-dev or qt6-base) and pkg-config, then rebuild NeoLOVE".into())
}

fn cstring(text: &str) -> CString {
    CString::new(text.replace('\0', "")).expect("NUL bytes removed")
}

impl QtBackend {
    pub(crate) fn create(look: Option<Look>) -> Result<Self, String> {
        let library = load_library()?;
        macro_rules! symbol {
            ($name:literal) => {
                // SAFETY: signatures match the extern "C" definitions in qt_shim.cpp.
                *unsafe { library.get($name) }
                    .map_err(|error| format!("Qt backend is incomplete: {error}"))?
            };
        }
        let api = Api {
            init: symbol!(b"neo_qt_init\0"),
            add_window: symbol!(b"neo_qt_add_window\0"),
            show_window: symbol!(b"neo_qt_show_window\0"),
            remove: symbol!(b"neo_qt_remove\0"),
            set_rect: symbol!(b"neo_qt_set_rect\0"),
            set_content_size: symbol!(b"neo_qt_set_content_size\0"),
            set_image: symbol!(b"neo_qt_set_image\0"),
            add: symbol!(b"neo_qt_add\0"),
            set_items: symbol!(b"neo_qt_set_items\0"),
            set_text: symbol!(b"neo_qt_set_text\0"),
            text: symbol!(b"neo_qt_text\0"),
            set_number: symbol!(b"neo_qt_set_number\0"),
            number: symbol!(b"neo_qt_number\0"),
            click: symbol!(b"neo_qt_click\0"),
            snapshot: symbol!(b"neo_qt_snapshot\0"),
            set_title: symbol!(b"neo_qt_set_title\0"),
            message_box: symbol!(b"neo_qt_message_box\0"),
            file_dialog: symbol!(b"neo_qt_file_dialog\0"),
            confirm: symbol!(b"neo_qt_confirm\0"),
            pick_color: symbol!(b"neo_qt_pick_color\0"),
            set_rows: symbol!(b"neo_qt_set_rows\0"),
            set_option: symbol!(b"neo_qt_set_option\0"),
            option: symbol!(b"neo_qt_option\0"),
            natural_width: symbol!(b"neo_qt_natural_width\0"),
            focus: symbol!(b"neo_qt_focus\0"),
            focused: symbol!(b"neo_qt_focused\0"),
            set_tab_order: symbol!(b"neo_qt_set_tab_order\0"),
            set_window_option: symbol!(b"neo_qt_set_window_option\0"),
            frame: symbol!(b"neo_qt_frame\0"),
            set_frame: symbol!(b"neo_qt_set_frame\0"),
            window_state: symbol!(b"neo_qt_window_state\0"),
            set_window_state: symbol!(b"neo_qt_set_window_state\0"),
            set_menu: symbol!(b"neo_qt_set_menu\0"),
            update_menu: symbol!(b"neo_qt_update_menu\0"),
            popup: symbol!(b"neo_qt_popup\0"),
            set_tray: symbol!(b"neo_qt_set_tray\0"),
            notify: symbol!(b"neo_qt_notify\0"),
            dark: symbol!(b"neo_qt_dark\0"),
            run: symbol!(b"neo_qt_run\0"),
            quit: symbol!(b"neo_qt_quit\0"),
        };
        let look_or_default = look.unwrap_or_else(|| Look::of(super::form::Platform::Linux));
        let family = cstring(look_or_default.font_family);
        // SAFETY: all pointers are valid NUL-terminated strings for the call.
        let ok = unsafe {
            (api.init)(
                look.is_some() as c_int,
                family.as_ptr(),
                look_or_default.font_size.round() as c_int,
                Look::rgb(look_or_default.window),
                Look::rgb(look_or_default.text),
                Look::rgb(look_or_default.button),
                Look::rgb(look_or_default.field),
                Look::rgb(look_or_default.accent),
            )
        };
        if ok == 0 {
            return Err("Qt could not start".into());
        }
        Ok(Self {
            api,
            trees: RefCell::default(),
            _library: std::mem::ManuallyDrop::new(library),
        })
    }
}

struct Context {
    sink: EventSink,
}

extern "C" fn on_event(
    context: *mut c_void,
    control: c_int,
    event: c_int,
    x: f64,
    y: f64,
    text: *const c_char,
) -> c_int {
    // Never unwind into Qt's C++ frames.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: `context` is the `Context` that `run` keeps alive, and `text`
        // a NUL-terminated string.
        let (context, text) = unsafe { (&*(context as *const Context), CStr::from_ptr(text)) };
        let Some(kind) = EventKind::from_code(event) else {
            return 1;
        };
        let event = match control {
            -1 => Event::new(TICK_CONTROL, kind),
            -1_000_000 => Event::new(TRAY_CONTROL, kind),
            window if window < 0 => Event::window((-2 - window) as usize, kind),
            control => Event::new(control as usize, kind),
        };
        (context.sink)(event.at(x, y).with_text(text.to_string_lossy())) as c_int
    }))
    .unwrap_or(1)
}

fn round(value: f32) -> c_int {
    value.round() as c_int
}

impl Backend for QtBackend {
    fn add_window(&self, window: usize, form: &Form) -> Result<(), String> {
        let title = cstring(&form.title);
        // SAFETY: valid string pointer for the duration of the call.
        let ok = unsafe {
            (self.api.add_window)(
                window as c_int,
                title.as_ptr(),
                round(form.width),
                round(form.height),
                form.resizable as c_int,
            )
        };
        if ok == 0 {
            return Err(format!("Qt could not create window {window}"));
        }
        Ok(())
    }

    fn show_window(&self, window: usize, visible: bool, modal: bool) {
        // SAFETY: plain values.
        unsafe { (self.api.show_window)(window as c_int, visible as c_int, modal as c_int) }
    }

    fn remove(&self, id: usize) {
        // SAFETY: plain value; unknown ids are ignored.
        unsafe { (self.api.remove)(id as c_int) }
    }

    fn set_rect(&self, id: usize, rect: Rect) {
        // SAFETY: plain values.
        unsafe {
            (self.api.set_rect)(
                id as c_int,
                round(rect.x),
                round(rect.y),
                round(rect.width).max(1),
                round(rect.height).max(1),
            )
        }
    }

    fn set_image(&self, id: usize, image: &Bitmap) {
        if image.rgba.len() != (image.width * image.height * 4) as usize {
            return;
        }
        // SAFETY: `rgba` holds width * height * 4 bytes; Qt copies them.
        unsafe {
            (self.api.set_image)(
                id as c_int,
                image.rgba.as_ptr(),
                image.width as c_int,
                image.height as c_int,
            )
        }
    }

    fn add(
        &self,
        window: usize,
        id: usize,
        control: &Control,
        rect: Rect,
        host: Option<usize>,
    ) -> Result<(), String> {
        if control.kind == ControlKind::Tree {
            self.trees.borrow_mut().insert(id);
        }
        let text = cstring(&control.text);
        // Panels and scroll boxes take their frame flag in the `checked` slot.
        let checked = if matches!(control.kind, ControlKind::Panel | ControlKind::ScrollBox) {
            control.border
        } else {
            control.checked
        };
        // SAFETY: valid string pointer for the duration of the call.
        let ok = unsafe {
            (self.api.add)(
                window as c_int,
                id as c_int,
                control.kind.code(),
                round(rect.x),
                round(rect.y),
                round(rect.width).max(1),
                round(rect.height).max(1),
                text.as_ptr(),
                checked as c_int,
                control.value,
                control.min,
                control.max,
                control.selected,
                control.enabled as c_int,
                control.visible as c_int,
                host.map_or(-1, |host| host as c_int),
            )
        };
        if ok == 0 {
            return Err(format!("Qt could not create control {:?}", control.name));
        }
        Ok(())
    }

    fn set_content_size(&self, id: usize, width: f32, height: f32) {
        // SAFETY: plain values.
        unsafe { (self.api.set_content_size)(id as c_int, round(width), round(height)) }
    }

    fn set_text(&self, id: usize, text: &str) {
        let text = cstring(text);
        // SAFETY: valid string pointer for the duration of the call.
        unsafe { (self.api.set_text)(id as c_int, text.as_ptr()) }
    }

    fn text(&self, id: usize) -> String {
        // SAFETY: the shim returns a NUL-terminated buffer valid until the next call.
        unsafe { CStr::from_ptr((self.api.text)(id as c_int)) }
            .to_string_lossy()
            .into_owned()
    }

    fn set_number(&self, id: usize, prop: Prop, value: f64) {
        // SAFETY: plain values.
        unsafe { (self.api.set_number)(id as c_int, prop as c_int, value) }
    }

    fn number(&self, id: usize, prop: Prop) -> f64 {
        // SAFETY: plain values.
        unsafe { (self.api.number)(id as c_int, prop as c_int) }
    }

    fn set_items(&self, id: usize, items: &[String]) {
        let owned: Vec<CString> = if self.trees.borrow().contains(&id) {
            tree_items(items)
                .into_iter()
                .map(|(depth, text)| cstring(&format!("{depth}\t{text}")))
                .collect()
        } else {
            items.iter().map(|item| cstring(item)).collect()
        };
        let pointers: Vec<*const c_char> = owned.iter().map(|item| item.as_ptr()).collect();
        // SAFETY: `pointers` holds `items.len()` valid strings owned by `owned`.
        unsafe { (self.api.set_items)(id as c_int, pointers.as_ptr(), pointers.len() as c_int) }
    }

    fn click(&self, id: usize) {
        // SAFETY: plain value; the shim ignores ids that are not buttons.
        unsafe { (self.api.click)(id as c_int) }
    }

    fn snapshot(&self, window: usize, path: &std::path::Path) -> Result<(), String> {
        let path_text = cstring(&path.to_string_lossy());
        let mut scale = 1.0;
        // SAFETY: valid string and out-pointer for the duration of the call.
        let ok = unsafe { (self.api.snapshot)(window as c_int, path_text.as_ptr(), &mut scale) };
        if ok == 0 {
            return Err(format!("Qt could not write {}", path.display()));
        }
        Ok(())
    }

    fn set_title(&self, window: usize, title: &str) {
        let title = cstring(title);
        // SAFETY: valid string pointer for the duration of the call.
        unsafe { (self.api.set_title)(window as c_int, title.as_ptr()) }
    }

    fn set_rows(&self, id: usize, columns: &[Column], rows: &[Vec<String>]) {
        // The separators cannot be typed, but a file could hold them.
        let clean = |text: &str| text.replace(['\x1e', '\x1f'], " ");
        let columns: Vec<String> = columns
            .iter()
            .map(|column| {
                let width = column.width.round();
                format!("{}\x1f{width}\x1f{}", clean(&column.title), column.align.as_str())
            })
            .collect();
        let lines: Vec<String> = rows
            .iter()
            .map(|row| row.iter().map(|cell| clean(cell)).collect::<Vec<_>>().join("\x1f"))
            .collect();
        let (columns, lines) = (cstring(&columns.join("\x1e")), cstring(&lines.join("\x1e")));
        // SAFETY: valid strings for the duration of the call.
        unsafe { (self.api.set_rows)(id as c_int, columns.as_ptr(), lines.as_ptr(), rows.len() as c_int) }
    }

    fn set_option(&self, id: usize, name: &str, value: &str) -> bool {
        let (name, value) = (cstring(name), cstring(value));
        // SAFETY: valid strings for the duration of the call.
        unsafe { (self.api.set_option)(id as c_int, name.as_ptr(), value.as_ptr()) != 0 }
    }

    fn option(&self, id: usize, name: &str) -> String {
        let name = cstring(name);
        // SAFETY: the result is a NUL-terminated buffer valid until the next call.
        unsafe { CStr::from_ptr((self.api.option)(id as c_int, name.as_ptr())) }
            .to_string_lossy()
            .into_owned()
    }

    fn natural_width(&self, id: usize) -> Option<f32> {
        // SAFETY: plain value.
        let width = unsafe { (self.api.natural_width)(id as c_int) };
        (width > 0).then_some(width as f32)
    }

    fn focus(&self, id: usize) {
        // SAFETY: plain value.
        unsafe { (self.api.focus)(id as c_int) }
    }

    fn focused(&self) -> Option<usize> {
        // SAFETY: no arguments.
        usize::try_from(unsafe { (self.api.focused)() }).ok()
    }

    fn set_tab_order(&self, _window: usize, order: &[usize]) {
        let ids: Vec<c_int> = order.iter().map(|&id| id as c_int).collect();
        // SAFETY: a list of `ids.len()` numbers.
        unsafe { (self.api.set_tab_order)(ids.as_ptr(), ids.len() as c_int) }
    }

    fn set_window_option(&self, window: usize, name: &str, value: &str) {
        let (name, value) = (cstring(name), cstring(value));
        // SAFETY: valid strings for the duration of the call.
        unsafe { (self.api.set_window_option)(window as c_int, name.as_ptr(), value.as_ptr()) }
    }

    fn frame(&self, window: usize) -> Option<Frame> {
        let mut out = [0.0; 4];
        // SAFETY: room for the four numbers.
        let known = unsafe { (self.api.frame)(window as c_int, out.as_mut_ptr()) } != 0;
        Some(Frame {
            position: known.then_some((out[0] as f32, out[1] as f32)),
            width: out[2] as f32,
            height: out[3] as f32,
        })
    }

    fn set_frame(&self, window: usize, frame: Frame) {
        let (x, y) = frame.position.unwrap_or_default();
        // SAFETY: plain values.
        unsafe {
            (self.api.set_frame)(
                window as c_int,
                frame.position.is_some() as c_int,
                round(x),
                round(y),
                round(frame.width),
                round(frame.height),
            )
        }
    }

    fn window_state(&self, window: usize) -> WindowState {
        // SAFETY: plain value.
        let state = unsafe { (self.api.window_state)(window as c_int) };
        WindowState::ALL.get(state as usize).copied().unwrap_or_default()
    }

    fn set_window_state(&self, window: usize, state: WindowState) {
        // SAFETY: plain values.
        unsafe { (self.api.set_window_state)(window as c_int, state as c_int) }
    }

    fn set_menu(&self, window: usize, entries: &[Entry]) {
        let raw = RawEntries::new(entries);
        // SAFETY: `raw` holds the entries and their strings during the call.
        unsafe { (self.api.set_menu)(window as c_int, raw.entries.as_ptr(), raw.entries.len() as c_int) }
    }

    fn update_menu(&self, window: usize, entry: &Entry) {
        let raw = RawEntries::new(std::slice::from_ref(entry));
        // SAFETY: as above, with one entry.
        unsafe { (self.api.update_menu)(window as c_int, raw.entries.as_ptr()) }
    }

    fn popup(&self, window: usize, entries: &[Entry]) -> Option<usize> {
        let raw = RawEntries::new(entries);
        // SAFETY: as above.
        let chosen = unsafe { (self.api.popup)(window as c_int, raw.entries.as_ptr(), raw.entries.len() as c_int) };
        usize::try_from(chosen).ok()
    }

    fn set_tray(&self, tray: Option<&Tray>) -> Result<(), String> {
        let (icon, tooltip, menu) = match tray {
            Some(tray) => (Some(&tray.icon), tray.tooltip.as_str(), tray.menu.as_slice()),
            None => (None, "", &[][..]),
        };
        let (tooltip, raw) = (cstring(tooltip), RawEntries::new(menu));
        // SAFETY: the pixels, strings and entries live through the call.
        let shown = unsafe {
            (self.api.set_tray)(
                icon.map_or(std::ptr::null(), |icon| icon.rgba.as_ptr()),
                icon.map_or(0, |icon| icon.width as c_int),
                icon.map_or(0, |icon| icon.height as c_int),
                tooltip.as_ptr(),
                raw.entries.as_ptr(),
                raw.entries.len() as c_int,
            )
        };
        if shown == 0 { Err("this desktop has no tray".into()) } else { Ok(()) }
    }

    fn notify(&self, title: &str, text: &str) {
        let (raw_title, raw_text) = (cstring(title), cstring(text));
        // SAFETY: valid strings for the duration of the call.
        if unsafe { (self.api.notify)(raw_title.as_ptr(), raw_text.as_ptr()) } == 0 {
            super::system::notify(title, text);
        }
    }

    fn dark(&self) -> bool {
        // SAFETY: no arguments.
        unsafe { (self.api.dark)() != 0 }
    }

    fn message_box(&self, title: &str, text: &str) {
        let (title, text) = (cstring(title), cstring(text));
        // SAFETY: valid string pointers for the duration of the call.
        unsafe { (self.api.message_box)(title.as_ptr(), text.as_ptr()) }
    }

    fn file_dialog(&self, request: &FileDialog) -> Vec<PathBuf> {
        let kind = match request.kind {
            FileDialogKind::Open => 0,
            FileDialogKind::OpenMany => 1,
            FileDialogKind::Save => 2,
            FileDialogKind::Folder => 3,
        };
        // Qt filter syntax: "Images (*.png *.jpg);;All files (*)".
        let filter = request
            .filters
            .iter()
            .map(|(name, extensions)| {
                let patterns: Vec<String> = extensions
                    .iter()
                    .map(|extension| if extension == "*" { "*".into() } else { format!("*.{extension}") })
                    .collect();
                format!("{name} ({})", patterns.join(" "))
            })
            .collect::<Vec<_>>()
            .join(";;");
        let start = match (&request.folder, &request.name) {
            (Some(folder), Some(name)) => folder.join(name),
            (Some(folder), None) => folder.clone(),
            (None, Some(name)) => PathBuf::from(name),
            (None, None) => PathBuf::new(),
        };
        let (title, start, filter) = (
            cstring(&request.title),
            cstring(&start.to_string_lossy()),
            cstring(&filter),
        );
        // SAFETY: valid strings; the result is NULL or a NUL-terminated
        // buffer the shim keeps until its next string-returning call.
        unsafe {
            let result = (self.api.file_dialog)(kind, title.as_ptr(), start.as_ptr(), filter.as_ptr());
            if result.is_null() {
                return Vec::new();
            }
            std::ffi::CStr::from_ptr(result)
                .to_string_lossy()
                .split('\n')
                .filter(|path| !path.is_empty())
                .map(PathBuf::from)
                .collect()
        }
    }

    fn confirm(&self, title: &str, text: &str) -> bool {
        let (title, text) = (cstring(title), cstring(text));
        // SAFETY: valid string pointers for the duration of the call.
        unsafe { (self.api.confirm)(title.as_ptr(), text.as_ptr()) != 0 }
    }

    fn pick_color(&self, title: &str, initial: [u8; 4]) -> Option<[u8; 4]> {
        let title = cstring(title);
        let mut out = 0u32;
        // SAFETY: valid string and output pointer.
        let picked = unsafe { (self.api.pick_color)(title.as_ptr(), u32::from_be_bytes(initial), &mut out) };
        (picked != 0).then(|| out.to_be_bytes())
    }

    fn run(&self, sink: EventSink) -> Result<(), String> {
        let context = Box::new(Context { sink });
        let pointer = &*context as *const Context as *mut c_void;
        // SAFETY: `context` outlives the event loop, which is the only user.
        let code = unsafe { (self.api.run)(on_event, pointer, TICK_MS as c_int) };
        drop(context);
        if code == 0 {
            Ok(())
        } else {
            Err(format!("Qt event loop exited with code {code}"))
        }
    }

    fn quit(&self) {
        // SAFETY: no arguments.
        unsafe { (self.api.quit)() }
    }
}
