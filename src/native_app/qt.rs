//! Linux backend: Qt Widgets through the C++ shim in `qt_shim.cpp`.
//!
//! build.rs compiles the shim against the Qt found by pkg-config and the
//! engine embeds the result. It is written to the user's cache and loaded on
//! demand, so only Native projects need Qt installed.

use super::bitmap::Bitmap;
use super::form::{Control, ControlKind, Form, Look};
use super::{
    Backend, Event, EventKind, EventSink, FileDialog, FileDialogKind, Prop, Rect, TICK_CONTROL, TICK_MS,
};
use std::path::PathBuf;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

type EventFn = extern "C" fn(*mut c_void, c_int, c_int, f64, f64);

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
    run: unsafe extern "C" fn(EventFn, *mut c_void, c_int) -> c_int,
    quit: unsafe extern "C" fn(),
}

pub(crate) struct QtBackend {
    api: Api,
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
            _library: std::mem::ManuallyDrop::new(library),
        })
    }
}

struct Context {
    sink: EventSink,
}

extern "C" fn on_event(context: *mut c_void, control: c_int, event: c_int, x: f64, y: f64) {
    // Never unwind into Qt's C++ frames.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: `context` is the `Context` that `run` keeps alive.
        let context = unsafe { &*(context as *const Context) };
        let Some(kind) = EventKind::from_code(event) else {
            return;
        };
        let control = if control < 0 {
            TICK_CONTROL
        } else {
            control as usize
        };
        (context.sink)(Event { control, kind, x, y });
    }));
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
        let owned: Vec<CString> = items.iter().map(|item| cstring(item)).collect();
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
