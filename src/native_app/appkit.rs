//! macOS backend: AppKit controls through the Objective-C runtime.
//!
//! Controls are real `NSButton`, `NSTextField`, `NSPopUpButton`,
//! `NSTableView`, ... in a window whose content view is flipped so form
//! coordinates (top-left origin) apply unchanged. Each form is its own
//! `NSWindow`; dialogs stay attached above the main window. Image and Canvas
//! controls are a small `NSView` subclass that draws the runtime's pixels and
//! reports the mouse.

#![allow(non_upper_case_globals)]

use super::bitmap::Bitmap;
use super::form::{Control, ControlKind, Form, Look};
use super::{Backend, Event, EventKind, EventSink, Prop, Rect, TICK_CONTROL, TICK_MS};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

type Id = *mut c_void;
type Sel = *mut c_void;
const NIL: Id = std::ptr::null_mut();

#[repr(C)]
#[derive(Clone, Copy)]
struct NSRect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct NSPoint {
    x: f64,
    y: f64,
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect {
        x,
        y,
        width,
        height,
    }
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> i8;
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}
#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}

fn sel(name: &str) -> Sel {
    let name = CString::new(name).expect("selector");
    // SAFETY: valid C string; selectors are interned for the process.
    unsafe { sel_registerName(name.as_ptr()) }
}

fn class(name: &str) -> Id {
    let name = CString::new(name).expect("class");
    // SAFETY: valid C string.
    unsafe { objc_getClass(name.as_ptr()) }
}

/// `objc_msgSend` cast to the exact signature of each call.
macro_rules! send {
    ($receiver:expr, $selector:literal $(, $arg:expr => $ty:ty)* ; $ret:ty) => {{
        let function: unsafe extern "C" fn(Id, Sel $(, $ty)*) -> $ret =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        function($receiver, sel($selector) $(, $arg)*)
    }};
}

fn ns_string(text: &str) -> Id {
    // SAFETY: NSString copies the UTF-8 bytes.
    unsafe {
        let string: Id = send!(class("NSString"), "alloc"; Id);
        let string: Id = send!(
            string,
            "initWithBytes:length:encoding:",
            text.as_ptr() as *const c_void => *const c_void,
            text.len() => usize,
            4usize => usize;
            Id
        );
        send!(string, "autorelease"; Id)
    }
}

fn rust_string(string: Id) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: UTF8String returns a NUL-terminated buffer owned by `string`.
    unsafe {
        let bytes: *const c_char = send!(string, "UTF8String"; *const c_char);
        if bytes.is_null() {
            String::new()
        } else {
            CStr::from_ptr(bytes).to_string_lossy().into_owned()
        }
    }
}

/// The `bounds` of a view. Intel Macs return a struct of this size through
/// another function than anything else.
fn bounds(view: Id) -> NSRect {
    // SAFETY: a view's property, with the calling convention of each processor.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        {
            let function: unsafe extern "C" fn(Id, Sel) -> NSRect =
                std::mem::transmute(objc_msgSend_stret as unsafe extern "C" fn());
            function(view, sel("bounds"))
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            send!(view, "bounds"; NSRect)
        }
    }
}

fn responds(object: Id, selector: &str) -> bool {
    // SAFETY: plain NSObject query.
    unsafe { send!(object, "respondsToSelector:", sel(selector) => Sel; i8) != 0 }
}

struct Entry {
    kind: ControlKind,
    /// The view placed in the window (a container for some kinds).
    outer: Id,
    /// The main control (`NSButton`, `NSTextField`, ...).
    control: Id,
    /// Text view, table view or stepper, when the kind has one.
    extra: Id,
}

struct Window {
    window: Id,
    content: Id,
    width: f64,
    height: f64,
}

#[derive(Default)]
struct MacState {
    controls: HashMap<usize, Entry>,
    by_object: HashMap<usize, usize>,
    items: HashMap<usize, Vec<String>>,
    windows: HashMap<usize, Window>,
    window_index: HashMap<usize, usize>,
    /// The dialog that currently blocks the main window.
    modal: Option<usize>,
    /// Retained `NSImage` shown by each Image/Canvas view.
    pictures: HashMap<usize, Id>,
    /// The bitmap view holding the mouse.
    pressed: Option<usize>,
    /// The shared color panel while `pick_color` runs it modally.
    color_panel: Option<usize>,
    sink: Option<EventSink>,
}

thread_local! {
    static STATE: RefCell<MacState> = RefCell::new(MacState::default());
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

struct Quiet(bool);
impl Quiet {
    fn new() -> Self {
        Self(QUIET.with(|quiet| quiet.replace(true)))
    }
}
impl Drop for Quiet {
    fn drop(&mut self) {
        QUIET.with(|quiet| quiet.set(self.0));
    }
}

fn lookup(object: Id) -> Option<(usize, ControlKind, Id, Id)> {
    STATE.with(|state| {
        let state = state.borrow();
        let id = *state.by_object.get(&(object as usize))?;
        let entry = state.controls.get(&id)?;
        Some((id, entry.kind, entry.control, entry.extra))
    })
}

fn emit(id: usize, kind: EventKind) {
    send_event(Event::new(id, kind));
}

fn send_event(event: Event) {
    if QUIET.with(Cell::get) {
        return;
    }
    if let Some(sink) = STATE.with(|state| state.borrow().sink.clone()) {
        sink(event);
    }
}

fn window_of(window: Id) -> Option<usize> {
    STATE.with(|state| state.borrow().window_index.get(&(window as usize)).copied())
}

fn main_window() -> Id {
    STATE.with(|state| state.borrow().windows.get(&0).map_or(NIL, |window| window.window))
}

/// Hide a dialog, detaching it from the main window and unblocking that
/// window if the dialog was modal.
fn hide_window(index: usize) {
    let (window, was_modal) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let was_modal = state.modal == Some(index);
        if was_modal {
            state.modal = None;
        }
        (state.windows.get(&index).map(|window| window.window), was_modal)
    });
    let Some(window) = window else {
        return;
    };
    let main = main_window();
    // SAFETY: our own windows.
    unsafe {
        if !main.is_null() {
            send!(main, "removeChildWindow:", window => Id; ());
            if was_modal {
                send!(main, "setIgnoresMouseEvents:", 0i8 => i8; ());
            }
        }
        send!(window, "orderOut:", NIL => Id; ());
    }
}

fn guarded(body: impl FnOnce()) {
    // Never unwind into AppKit.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
}

extern "C" fn fire(_this: Id, _cmd: Sel, sender: Id) {
    guarded(|| {
        let Some((id, kind, control, extra)) = lookup(sender) else {
            return;
        };
        match kind {
            ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton => {
                emit(id, EventKind::Click)
            }
            // Browse...: the runtime shows the dialog.
            ControlKind::FilePicker => emit(id, EventKind::Click),
            ControlKind::NumberBox => {
                // The stepper moved: show its value in the text field.
                if sender == extra {
                    let _quiet = Quiet::new();
                    // SAFETY: both objects belong to this number box.
                    unsafe {
                        let value: isize = send!(extra, "integerValue"; isize);
                        send!(control, "setStringValue:", ns_string(&value.to_string()) => Id; ());
                    }
                }
                emit(id, EventKind::Change)
            }
            _ => emit(id, EventKind::Change),
        }
    });
}

extern "C" fn text_changed(_this: Id, _cmd: Sel, notification: Id) {
    guarded(|| {
        // SAFETY: NSNotification's object is the edited control.
        let object: Id = unsafe { send!(notification, "object"; Id) };
        let Some((id, kind, control, extra)) = lookup(object) else {
            return;
        };
        if kind == ControlKind::NumberBox {
            // Typing a number moves the stepper too.
            // SAFETY: both objects belong to this number box.
            unsafe {
                let value: isize = send!(control, "integerValue"; isize);
                send!(extra, "setIntegerValue:", value => isize; ());
            }
        }
        emit(id, EventKind::Change);
    });
}

extern "C" fn tick(_this: Id, _cmd: Sel, _timer: Id) {
    guarded(|| {
        if let Some(sink) = STATE.with(|state| state.borrow().sink.clone()) {
            sink(Event::new(TICK_CONTROL, EventKind::Tick));
        }
    });
}

/// The close button: the main window closes the app; a dialog hides so the
/// script can open it again.
extern "C" fn window_should_close(_this: Id, _cmd: Sel, window: Id) -> i8 {
    let mut close = 1;
    if is_color_panel(window) {
        return close;
    }
    guarded(|| match window_of(window) {
        Some(0) | None => send_event(Event::new(0, EventKind::Close)),
        Some(index) => {
            close = 0;
            hide_window(index);
            send_event(Event::new(index, EventKind::Close));
        }
    });
    close
}

extern "C" fn window_will_close(_this: Id, _cmd: Sel, notification: Id) {
    guarded(|| {
        // SAFETY: NSNotification's object is the closing window.
        let window: Id = unsafe { send!(notification, "object"; Id) };
        if is_color_panel(window) {
            // Closing the color panel ends `pick_color`'s modal session.
            // SAFETY: plain NSApplication call.
            unsafe {
                let app: Id = send!(class("NSApplication"), "sharedApplication"; Id);
                send!(app, "stopModal"; ());
            }
        } else if matches!(window_of(window), Some(0) | None) {
            stop_application();
        }
    });
}

fn is_color_panel(window: Id) -> bool {
    STATE.with(|state| state.borrow().color_panel) == Some(window as usize)
}

extern "C" fn accepts_first_mouse(_this: Id, _cmd: Sel, _event: Id) -> i8 {
    1
}

/// Draw the view's picture, stretched over its bounds (the runtime already
/// fitted it to the control's size).
extern "C" fn draw_bitmap(this: Id, _cmd: Sel, _dirty: NSRect) {
    guarded(|| {
        let picture = lookup(this)
            .and_then(|(id, ..)| STATE.with(|state| state.borrow().pictures.get(&id).copied()));
        let Some(picture) = picture else {
            return;
        };
        // SAFETY: drawing an NSImage into our own view's bounds.
        unsafe {
            let bounds: NSRect = bounds(this);
            send!(
                picture,
                "drawInRect:fromRect:operation:fraction:respectFlipped:hints:",
                bounds => NSRect,
                rect(0.0, 0.0, 0.0, 0.0) => NSRect,
                2usize => usize,
                1.0f64 => f64,
                1i8 => i8,
                NIL => Id;
                ()
            );
        }
    });
}

/// Mouse position in the view (top-left origin, as the view is flipped).
fn local_point(view: Id, event: Id) -> (f64, f64) {
    // SAFETY: an NSEvent delivered to `view`.
    unsafe {
        let point: NSPoint = send!(event, "locationInWindow"; NSPoint);
        let local: NSPoint = send!(view, "convertPoint:fromView:", point => NSPoint, NIL => Id; NSPoint);
        (local.x, local.y)
    }
}

fn pointer_event(view: Id, event: Id, kind: EventKind) {
    let Some((id, control_kind, ..)) = lookup(view) else {
        return;
    };
    let (x, y) = local_point(view, event);
    match kind {
        EventKind::MouseDown => {
            STATE.with(|state| state.borrow_mut().pressed = Some(id));
            send_event(Event { control: id, kind, x, y });
        }
        EventKind::MouseMove => {
            if control_kind == ControlKind::Canvas {
                send_event(Event { control: id, kind, x, y });
            }
        }
        _ => {
            let pressed = STATE.with(|state| state.borrow_mut().pressed.take()) == Some(id);
            send_event(Event { control: id, kind: EventKind::MouseUp, x, y });
            // SAFETY: our own view.
            let bounds: NSRect = bounds(view);
            if pressed && x >= 0.0 && y >= 0.0 && x < bounds.width && y < bounds.height {
                send_event(Event { control: id, kind: EventKind::Click, x, y });
            }
        }
    }
}

extern "C" fn mouse_down(this: Id, _cmd: Sel, event: Id) {
    guarded(|| pointer_event(this, event, EventKind::MouseDown));
}

extern "C" fn mouse_moved(this: Id, _cmd: Sel, event: Id) {
    guarded(|| pointer_event(this, event, EventKind::MouseMove));
}

extern "C" fn mouse_up(this: Id, _cmd: Sel, event: Id) {
    guarded(|| pointer_event(this, event, EventKind::MouseUp));
}

extern "C" fn table_rows(_this: Id, _cmd: Sel, table: Id) -> isize {
    lookup(table)
        .and_then(|(id, ..)| {
            STATE.with(|state| state.borrow().items.get(&id).map(|items| items.len() as isize))
        })
        .unwrap_or(0)
}

extern "C" fn table_value(_this: Id, _cmd: Sel, table: Id, _column: Id, row: isize) -> Id {
    let text = lookup(table).and_then(|(id, ..)| {
        STATE.with(|state| {
            state
                .borrow()
                .items
                .get(&id)
                .and_then(|items| items.get(row as usize).cloned())
        })
    });
    text.map(|text| ns_string(&text)).unwrap_or(NIL)
}

extern "C" fn is_flipped(_this: Id, _cmd: Sel) -> i8 {
    1
}

/// Register the helper classes once: a flipped view, the action target and
/// the Image/Canvas view.
fn helper_classes() -> (Id, Id, Id) {
    thread_local! {
        static CLASSES: Cell<(usize, usize, usize)> = const { Cell::new((0, 0, 0)) };
    }
    let (view, target, bitmap) = CLASSES.with(Cell::get);
    if view != 0 {
        return (view as Id, target as Id, bitmap as Id);
    }
    // SAFETY: class creation with valid names, IMPs and type encodings.
    unsafe {
        let view = objc_allocateClassPair(class("NSView"), c"NeoLOVEFlippedView".as_ptr(), 0);
        class_addMethod(view, sel("isFlipped"), is_flipped as *const c_void, c"c@:".as_ptr());
        objc_registerClassPair(view);

        let bitmap = objc_allocateClassPair(class("NSView"), c"NeoLOVEBitmapView".as_ptr(), 0);
        let methods: [(&str, *const c_void, &CStr); 7] = [
            ("isFlipped", is_flipped as *const c_void, c"c@:"),
            ("acceptsFirstMouse:", accepts_first_mouse as *const c_void, c"c@:@"),
            ("drawRect:", draw_bitmap as *const c_void, c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}"),
            ("mouseDown:", mouse_down as *const c_void, c"v@:@"),
            ("mouseDragged:", mouse_moved as *const c_void, c"v@:@"),
            ("mouseMoved:", mouse_moved as *const c_void, c"v@:@"),
            ("mouseUp:", mouse_up as *const c_void, c"v@:@"),
        ];
        for (name, imp, types) in methods {
            class_addMethod(bitmap, sel(name), imp, types.as_ptr());
        }
        objc_registerClassPair(bitmap);

        let target = objc_allocateClassPair(class("NSObject"), c"NeoLOVEFormsTarget".as_ptr(), 0);
        let methods: [(&str, *const c_void, &CStr); 8] = [
            ("fire:", fire as *const c_void, c"v@:@"),
            ("windowShouldClose:", window_should_close as *const c_void, c"c@:@"),
            ("tick:", tick as *const c_void, c"v@:@"),
            ("controlTextDidChange:", text_changed as *const c_void, c"v@:@"),
            ("textDidChange:", text_changed as *const c_void, c"v@:@"),
            ("tableViewSelectionDidChange:", text_changed as *const c_void, c"v@:@"),
            ("windowWillClose:", window_will_close as *const c_void, c"v@:@"),
            ("numberOfRowsInTableView:", table_rows as *const c_void, c"q@:@"),
        ];
        for (name, imp, types) in methods {
            class_addMethod(target, sel(name), imp, types.as_ptr());
        }
        class_addMethod(
            target,
            sel("tableView:objectValueForTableColumn:row:"),
            table_value as *const c_void,
            c"@@:@@q".as_ptr(),
        );
        objc_registerClassPair(target);
        CLASSES.with(|classes| classes.set((view as usize, target as usize, bitmap as usize)));
        (view, target, bitmap)
    }
}

fn stop_application() {
    // SAFETY: stopping the shared application and waking its run loop.
    unsafe {
        let app: Id = send!(class("NSApplication"), "sharedApplication"; Id);
        send!(app, "stop:", NIL => Id; ());
        let event: Id = send!(
            class("NSEvent"),
            "otherEventWithType:location:modifierFlags:timestamp:windowNumber:context:subtype:data1:data2:",
            15usize => usize,
            0.0f64 => f64,
            0.0f64 => f64,
            0usize => usize,
            0.0f64 => f64,
            0isize => isize,
            NIL => Id,
            0i16 => i16,
            0isize => isize,
            0isize => isize;
            Id
        );
        send!(app, "postEvent:atStart:", event => Id, 1i8 => i8; ());
    }
}

pub(crate) struct AppKitBackend {
    target: Id,
    flipped: Id,
    bitmap: Id,
    font: Id,
    text_color: Id,
    /// Unify UI window color, or nil for the system color.
    background: Id,
}

/// A file picker's text field and Browse... button inside a width x height box.
fn picker_frames(width: f64, height: f64) -> (NSRect, NSRect) {
    let button = 88.0f64.min(width / 2.0);
    (
        rect(0.0, 0.0, (width - button - 6.0).max(10.0), height),
        rect(width - button, 0.0, button, height),
    )
}

fn color(rgba: [u8; 4]) -> Id {
    // SAFETY: class method returning an autoreleased color.
    unsafe {
        send!(
            class("NSColor"),
            "colorWithSRGBRed:green:blue:alpha:",
            rgba[0] as f64 / 255.0 => f64,
            rgba[1] as f64 / 255.0 => f64,
            rgba[2] as f64 / 255.0 => f64,
            1.0f64 => f64;
            Id
        )
    }
}

impl AppKitBackend {
    pub(crate) fn create(look: Option<Look>) -> Result<Self, String> {
        let (flipped, target_class, bitmap) = helper_classes();
        // SAFETY: AppKit calls on the main thread with valid objects.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let app: Id = send!(class("NSApplication"), "sharedApplication"; Id);
            send!(app, "setActivationPolicy:", 0isize => isize; i8);
            let target: Id = send!(target_class, "new"; Id);
            let (font, text_color, background) = match look {
                Some(look) => {
                    let mut font: Id = send!(
                        class("NSFont"),
                        "fontWithName:size:",
                        ns_string(look.font_family) => Id,
                        look.font_size as f64 => f64;
                        Id
                    );
                    if font.is_null() {
                        font = send!(class("NSFont"), "systemFontOfSize:", look.font_size as f64 => f64; Id);
                    }
                    let font: Id = send!(font, "retain"; Id);
                    let text: Id = send!(color(look.text), "retain"; Id);
                    let background: Id = send!(color(look.window), "retain"; Id);
                    (font, text, background)
                }
                None => (NIL, NIL, NIL),
            };
            objc_autoreleasePoolPop(pool);
            Ok(Self {
                target,
                flipped,
                bitmap,
                font,
                text_color,
                background,
            })
        }
    }

    fn window(&self, index: usize) -> Option<(Id, Id, f64, f64)> {
        STATE.with(|state| {
            state
                .borrow()
                .windows
                .get(&index)
                .map(|window| (window.window, window.content, window.width, window.height))
        })
    }

    fn handles(&self, id: usize) -> Option<(ControlKind, Id, Id, Id)> {
        STATE.with(|state| {
            state
                .borrow()
                .controls
                .get(&id)
                .map(|entry| (entry.kind, entry.outer, entry.control, entry.extra))
        })
    }

    /// Unify UI: apply the shared font and text color where supported.
    fn style(&self, view: Id) {
        if !self.font.is_null() && responds(view, "setFont:") {
            // SAFETY: the view accepts setFont:.
            unsafe { send!(view, "setFont:", self.font => Id; ()) };
        }
        if !self.text_color.is_null() && responds(view, "setTextColor:") {
            // SAFETY: the view accepts setTextColor:.
            unsafe { send!(view, "setTextColor:", self.text_color => Id; ()) };
        }
    }

    unsafe fn target_action(&self, control: Id) {
        // SAFETY: caller passes an NSControl.
        unsafe {
            send!(control, "setTarget:", self.target => Id; ());
            send!(control, "setAction:", sel("fire:") => Sel; ());
        }
    }
}

impl Backend for AppKitBackend {
    fn add_window(&self, index: usize, form: &Form) -> Result<(), String> {
        // SAFETY: AppKit calls on the main thread with valid objects.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let mut style = 1usize | 2; // titled, closable
            if index == 0 {
                style |= 4; // miniaturizable
            }
            if form.resizable {
                style |= 8;
            }
            let bounds = rect(0.0, 0.0, form.width as f64, form.height as f64);
            let window: Id = send!(class("NSWindow"), "alloc"; Id);
            let window: Id = send!(
                window,
                "initWithContentRect:styleMask:backing:defer:",
                bounds => NSRect,
                style => usize,
                2usize => usize,
                0i8 => i8;
                Id
            );
            if window.is_null() {
                objc_autoreleasePoolPop(pool);
                return Err(format!("macOS could not create window {:?}", form.title));
            }
            send!(window, "setReleasedWhenClosed:", 0i8 => i8; ());
            send!(window, "setTitle:", ns_string(&form.title) => Id; ());
            send!(window, "setDelegate:", self.target => Id; ());
            if !self.background.is_null() {
                send!(window, "setBackgroundColor:", self.background => Id; ());
            }
            let content: Id = send!(self.flipped, "alloc"; Id);
            let content: Id = send!(content, "initWithFrame:", bounds => NSRect; Id);
            send!(window, "setContentView:", content => Id; ());
            send!(window, "center"; ());
            objc_autoreleasePoolPop(pool);
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.windows.insert(
                    index,
                    Window {
                        window,
                        content,
                        width: form.width as f64,
                        height: form.height as f64,
                    },
                );
                state.window_index.insert(window as usize, index);
            });
        }
        Ok(())
    }

    fn show_window(&self, index: usize, visible: bool, modal: bool) {
        if index == 0 {
            return;
        }
        if !visible {
            hide_window(index);
            return;
        }
        let Some((window, ..)) = self.window(index) else {
            return;
        };
        let main = main_window();
        // SAFETY: our own windows.
        unsafe {
            send!(window, "center"; ());
            if !main.is_null() {
                // Attached dialogs stay above the main window and move with it.
                send!(main, "addChildWindow:ordered:", window => Id, 1isize => isize; ());
                if modal {
                    // A modal dialog blocks the main window without a nested
                    // run loop, so scripts and timers keep running.
                    STATE.with(|state| state.borrow_mut().modal = Some(index));
                    send!(main, "setIgnoresMouseEvents:", 1i8 => i8; ());
                }
            }
            send!(window, "makeKeyAndOrderFront:", NIL => Id; ());
        }
    }

    fn add(
        &self,
        window: usize,
        id: usize,
        control: &Control,
        area: Rect,
        host: Option<usize>,
    ) -> Result<(), String> {
        let (_, mut content, ..) = self
            .window(window)
            .ok_or_else(|| format!("window {window} does not exist"))?;
        if let Some(host) = host {
            // Inside a scroll box: its (flipped) document view.
            content = self.handles(host).ok_or("its scroll box does not exist")?.3;
        }
        let frame = rect(
            area.x as f64,
            area.y as f64,
            area.width.max(1.0) as f64,
            area.height.max(1.0) as f64,
        );
        let local = rect(0.0, 0.0, frame.width, frame.height);
        let text = ns_string(&control.text);
        // SAFETY: AppKit object creation and configuration with valid objects.
        let (outer, main, extra) = unsafe {
            let pool = objc_autoreleasePoolPush();
            let made: (Id, Id, Id) = match control.kind {
                ControlKind::Label => {
                    let label: Id = send!(class("NSTextField"), "labelWithString:", text => Id; Id);
                    if control.height > 30.0 {
                        send!(label, "setMaximumNumberOfLines:", 0isize => isize; ());
                    }
                    (label, label, NIL)
                }
                ControlKind::Button => {
                    let button: Id = send!(
                        class("NSButton"),
                        "buttonWithTitle:target:action:",
                        text => Id, self.target => Id, sel("fire:") => Sel;
                        Id
                    );
                    if control.height > 34.0 {
                        // Rounded push buttons have a fixed height.
                        send!(button, "setBezelStyle:", 2usize => usize; ());
                    }
                    (button, button, NIL)
                }
                ControlKind::TextBox => {
                    let field: Id = send!(class("NSTextField"), "textFieldWithString:", text => Id; Id);
                    send!(field, "setDelegate:", self.target => Id; ());
                    (field, field, NIL)
                }
                ControlKind::TextArea => {
                    let scroll: Id = send!(class("NSTextView"), "scrollableTextView"; Id);
                    let view: Id = send!(scroll, "documentView"; Id);
                    send!(view, "setString:", text => Id; ());
                    send!(view, "setDelegate:", self.target => Id; ());
                    send!(scroll, "setBorderType:", 2usize => usize; ());
                    (scroll, view, NIL)
                }
                ControlKind::CheckBox | ControlKind::RadioButton => {
                    let constructor = if control.kind == ControlKind::CheckBox {
                        send!(
                            class("NSButton"),
                            "checkboxWithTitle:target:action:",
                            text => Id, self.target => Id, sel("fire:") => Sel;
                            Id
                        )
                    } else {
                        send!(
                            class("NSButton"),
                            "radioButtonWithTitle:target:action:",
                            text => Id, self.target => Id, sel("fire:") => Sel;
                            Id
                        )
                    };
                    let button: Id = constructor;
                    // Each radio sits in its own view so AppKit's automatic
                    // grouping never overrides the form's `group` property.
                    let holder: Id = send!(class("NSView"), "alloc"; Id);
                    let holder: Id = send!(holder, "initWithFrame:", frame => NSRect; Id);
                    let holder: Id = send!(holder, "autorelease"; Id);
                    send!(button, "setFrame:", local => NSRect; ());
                    send!(holder, "addSubview:", button => Id; ());
                    (holder, button, NIL)
                }
                ControlKind::ComboBox => {
                    let popup: Id = send!(class("NSPopUpButton"), "alloc"; Id);
                    let popup: Id = send!(popup, "initWithFrame:pullsDown:", frame => NSRect, 0i8 => i8; Id);
                    let popup: Id = send!(popup, "autorelease"; Id);
                    self.target_action(popup);
                    (popup, popup, NIL)
                }
                ControlKind::ListBox => {
                    let scroll: Id = send!(class("NSScrollView"), "alloc"; Id);
                    let scroll: Id = send!(scroll, "initWithFrame:", frame => NSRect; Id);
                    let scroll: Id = send!(scroll, "autorelease"; Id);
                    send!(scroll, "setHasVerticalScroller:", 1i8 => i8; ());
                    send!(scroll, "setBorderType:", 2usize => usize; ());
                    let table: Id = send!(class("NSTableView"), "alloc"; Id);
                    let table: Id = send!(table, "initWithFrame:", local => NSRect; Id);
                    let table: Id = send!(table, "autorelease"; Id);
                    let column: Id = send!(class("NSTableColumn"), "alloc"; Id);
                    let column: Id = send!(column, "initWithIdentifier:", ns_string("items") => Id; Id);
                    let column: Id = send!(column, "autorelease"; Id);
                    send!(column, "setWidth:", frame.width - 4.0 => f64; ());
                    send!(table, "addTableColumn:", column => Id; ());
                    send!(table, "setHeaderView:", NIL => Id; ());
                    send!(table, "setDataSource:", self.target => Id; ());
                    send!(table, "setDelegate:", self.target => Id; ());
                    send!(scroll, "setDocumentView:", table => Id; ());
                    (scroll, table, NIL)
                }
                ControlKind::ProgressBar => {
                    let bar: Id = send!(class("NSProgressIndicator"), "alloc"; Id);
                    let bar: Id = send!(bar, "initWithFrame:", frame => NSRect; Id);
                    let bar: Id = send!(bar, "autorelease"; Id);
                    send!(bar, "setIndeterminate:", 0i8 => i8; ());
                    send!(bar, "setStyle:", 0usize => usize; ());
                    (bar, bar, NIL)
                }
                ControlKind::Slider => {
                    let slider: Id = send!(
                        class("NSSlider"),
                        "sliderWithValue:minValue:maxValue:target:action:",
                        control.value => f64, control.min => f64, control.max => f64,
                        self.target => Id, sel("fire:") => Sel;
                        Id
                    );
                    (slider, slider, NIL)
                }
                ControlKind::NumberBox => {
                    let holder: Id = send!(class("NSView"), "alloc"; Id);
                    let holder: Id = send!(holder, "initWithFrame:", frame => NSRect; Id);
                    let holder: Id = send!(holder, "autorelease"; Id);
                    let field: Id = send!(class("NSTextField"), "textFieldWithString:", ns_string("0") => Id; Id);
                    send!(field, "setFrame:", rect(0.0, 0.0, (frame.width - 22.0).max(10.0), frame.height) => NSRect; ());
                    send!(field, "setDelegate:", self.target => Id; ());
                    let stepper: Id = send!(class("NSStepper"), "alloc"; Id);
                    let stepper: Id = send!(stepper, "initWithFrame:", rect(frame.width - 19.0, 0.0, 19.0, frame.height) => NSRect; Id);
                    let stepper: Id = send!(stepper, "autorelease"; Id);
                    send!(stepper, "setValueWraps:", 0i8 => i8; ());
                    self.target_action(stepper);
                    send!(holder, "addSubview:", field => Id; ());
                    send!(holder, "addSubview:", stepper => Id; ());
                    (holder, field, stepper)
                }
                ControlKind::GroupBox => {
                    let group: Id = send!(class("NSBox"), "alloc"; Id);
                    let group: Id = send!(group, "initWithFrame:", frame => NSRect; Id);
                    let group: Id = send!(group, "autorelease"; Id);
                    send!(group, "setTitle:", text => Id; ());
                    (group, group, NIL)
                }
                ControlKind::Panel => {
                    // A borderless panel is a plain view; with a border it
                    // is a custom NSBox with a thin frame and no title.
                    let panel: Id = if control.border {
                        let panel: Id = send!(class("NSBox"), "alloc"; Id);
                        let panel: Id = send!(panel, "initWithFrame:", frame => NSRect; Id);
                        send!(panel, "setBoxType:", 4usize => usize; ());
                        send!(panel, "setTitlePosition:", 0usize => usize; ());
                        send!(panel, "setBorderWidth:", 1.0f64 => f64; ());
                        let border: Id = send!(class("NSColor"), "gridColor"; Id);
                        send!(panel, "setBorderColor:", border => Id; ());
                        let clear: Id = send!(class("NSColor"), "clearColor"; Id);
                        send!(panel, "setFillColor:", clear => Id; ());
                        panel
                    } else {
                        let panel: Id = send!(self.flipped, "alloc"; Id);
                        send!(panel, "initWithFrame:", frame => NSRect; Id)
                    };
                    let panel: Id = send!(panel, "autorelease"; Id);
                    (panel, panel, NIL)
                }
                ControlKind::ScrollBox => {
                    let scroll: Id = send!(class("NSScrollView"), "alloc"; Id);
                    let scroll: Id = send!(scroll, "initWithFrame:", frame => NSRect; Id);
                    let scroll: Id = send!(scroll, "autorelease"; Id);
                    send!(scroll, "setHasVerticalScroller:", 1i8 => i8; ());
                    send!(scroll, "setHasHorizontalScroller:", 1i8 => i8; ());
                    send!(scroll, "setAutohidesScrollers:", 1i8 => i8; ());
                    send!(scroll, "setDrawsBackground:", 0i8 => i8; ());
                    send!(scroll, "setBorderType:", if control.border { 2usize } else { 0usize } => usize; ());
                    let document: Id = send!(self.flipped, "alloc"; Id);
                    let document: Id = send!(document, "initWithFrame:", rect(0.0, 0.0, 1.0, 1.0) => NSRect; Id);
                    let document: Id = send!(document, "autorelease"; Id);
                    send!(scroll, "setDocumentView:", document => Id; ());
                    (scroll, scroll, document)
                }
                ControlKind::FilePicker => {
                    let holder: Id = send!(class("NSView"), "alloc"; Id);
                    let holder: Id = send!(holder, "initWithFrame:", frame => NSRect; Id);
                    let holder: Id = send!(holder, "autorelease"; Id);
                    let field: Id = send!(class("NSTextField"), "textFieldWithString:", text => Id; Id);
                    send!(field, "setDelegate:", self.target => Id; ());
                    let button: Id = send!(
                        class("NSButton"),
                        "buttonWithTitle:target:action:",
                        ns_string("Browse\u{2026}") => Id, self.target => Id, sel("fire:") => Sel;
                        Id
                    );
                    let (field_frame, button_frame) = picker_frames(frame.width, frame.height);
                    send!(field, "setFrame:", field_frame => NSRect; ());
                    send!(button, "setFrame:", button_frame => NSRect; ());
                    send!(holder, "addSubview:", field => Id; ());
                    send!(holder, "addSubview:", button => Id; ());
                    (holder, field, button)
                }
                ControlKind::Image | ControlKind::Canvas => {
                    let view: Id = send!(self.bitmap, "alloc"; Id);
                    let view: Id = send!(view, "initWithFrame:", frame => NSRect; Id);
                    let view: Id = send!(view, "autorelease"; Id);
                    if control.kind == ControlKind::Canvas {
                        // Report mouse moves without a button held, too.
                        let area: Id = send!(class("NSTrackingArea"), "alloc"; Id);
                        let area: Id = send!(
                            area,
                            "initWithRect:options:owner:userInfo:",
                            local => NSRect,
                            0x222usize => usize, // mouse moved | active in key window | in visible rect
                            view => Id,
                            NIL => Id;
                            Id
                        );
                        send!(view, "addTrackingArea:", area => Id; ());
                        send!(area, "release"; ());
                    }
                    (view, view, NIL)
                }
            };
            let (outer, main, extra) = made;
            if !matches!(
                control.kind,
                ControlKind::CheckBox
                    | ControlKind::RadioButton
                    | ControlKind::ComboBox
                    | ControlKind::ListBox
                    | ControlKind::ProgressBar
                    | ControlKind::NumberBox
                    | ControlKind::GroupBox
                    | ControlKind::Panel
                    | ControlKind::Image
                    | ControlKind::Canvas
                    | ControlKind::ScrollBox
                    | ControlKind::FilePicker
            ) {
                send!(outer, "setFrame:", frame => NSRect; ());
            }
            send!(content, "addSubview:", outer => Id; ());
            // Keep our own references; views are otherwise autoreleased.
            send!(outer, "retain"; Id);
            self.style(main);
            objc_autoreleasePoolPop(pool);
            (outer, main, extra)
        };
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.by_object.insert(main as usize, id);
            if !extra.is_null() {
                state.by_object.insert(extra as usize, id);
            }
            state.controls.insert(
                id,
                Entry {
                    kind: control.kind,
                    outer,
                    control: main,
                    extra,
                },
            );
        });
        let _quiet = Quiet::new();
        if control.kind.has_range() {
            self.set_number(id, Prop::Min, control.min);
            self.set_number(id, Prop::Max, control.max);
            self.set_number(id, Prop::Value, control.value);
        }
        if control.kind.has_checked() {
            self.set_number(id, Prop::Checked, control.checked as i32 as f64);
        }
        if !control.enabled {
            self.set_number(id, Prop::Enabled, 0.0);
        }
        if !control.visible {
            self.set_number(id, Prop::Visible, 0.0);
        }
        Ok(())
    }

    fn remove(&self, id: usize) {
        let removed = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let entry = state.controls.remove(&id)?;
            state.by_object.remove(&(entry.control as usize));
            state.by_object.remove(&(entry.extra as usize));
            state.items.remove(&id);
            let picture = state.pictures.remove(&id);
            Some((entry.outer, picture))
        });
        if let Some((outer, picture)) = removed {
            // SAFETY: our retained view and image.
            unsafe {
                send!(outer, "removeFromSuperview"; ());
                send!(outer, "release"; ());
                if let Some(picture) = picture {
                    send!(picture, "release"; ());
                }
            }
        }
    }

    fn set_rect(&self, id: usize, area: Rect) {
        let Some((kind, outer, control, extra)) = self.handles(id) else {
            return;
        };
        let (width, height) = (area.width.max(1.0) as f64, area.height.max(1.0) as f64);
        // SAFETY: frames of our own views.
        unsafe {
            send!(outer, "setFrame:", rect(area.x as f64, area.y as f64, width, height) => NSRect; ());
            match kind {
                ControlKind::CheckBox | ControlKind::RadioButton => {
                    send!(control, "setFrame:", rect(0.0, 0.0, width, height) => NSRect; ());
                }
                ControlKind::NumberBox => {
                    send!(control, "setFrame:", rect(0.0, 0.0, (width - 22.0).max(10.0), height) => NSRect; ());
                    send!(extra, "setFrame:", rect(width - 19.0, 0.0, 19.0, height) => NSRect; ());
                }
                ControlKind::FilePicker => {
                    let (field_frame, button_frame) = picker_frames(width, height);
                    send!(control, "setFrame:", field_frame => NSRect; ());
                    send!(extra, "setFrame:", button_frame => NSRect; ());
                }
                _ => {}
            }
        }
    }

    fn set_content_size(&self, id: usize, width: f32, height: f32) {
        let Some((ControlKind::ScrollBox, _, _, document)) = self.handles(id) else {
            return;
        };
        // SAFETY: resizing our own document view.
        unsafe {
            send!(
                document,
                "setFrameSize:",
                NSPoint { x: width.max(1.0) as f64, y: height.max(1.0) as f64 } => NSPoint;
                ()
            );
        }
    }

    fn set_image(&self, id: usize, image: &Bitmap) {
        let Some((_, outer, ..)) = self.handles(id) else {
            return;
        };
        if image.width == 0 || image.height == 0 {
            return;
        }
        // SAFETY: an NSBitmapImageRep that allocates its own buffer, filled
        // with exactly width * height * 4 bytes.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let rep: Id = send!(class("NSBitmapImageRep"), "alloc"; Id);
            let rep: Id = send!(
                rep,
                "initWithBitmapDataPlanes:pixelsWide:pixelsHigh:bitsPerSample:samplesPerPixel:hasAlpha:isPlanar:colorSpaceName:bitmapFormat:bytesPerRow:bitsPerPixel:",
                std::ptr::null_mut::<*mut u8>() => *mut *mut u8,
                image.width as isize => isize,
                image.height as isize => isize,
                8isize => isize,
                4isize => isize,
                1i8 => i8,
                0i8 => i8,
                ns_string("NSDeviceRGBColorSpace") => Id,
                2usize => usize, // non-premultiplied alpha
                (image.width as isize) * 4 => isize,
                32isize => isize;
                Id
            );
            if rep.is_null() {
                objc_autoreleasePoolPop(pool);
                return;
            }
            let data: *mut u8 = send!(rep, "bitmapData"; *mut u8);
            if !data.is_null() {
                std::ptr::copy_nonoverlapping(image.rgba.as_ptr(), data, image.rgba.len());
            }
            let bounds: NSRect = bounds(outer);
            let picture: Id = send!(class("NSImage"), "alloc"; Id);
            let picture: Id = send!(
                picture,
                "initWithSize:",
                NSPoint { x: bounds.width, y: bounds.height } => NSPoint;
                Id
            );
            send!(picture, "addRepresentation:", rep => Id; ());
            send!(rep, "release"; ());
            let old = STATE.with(|state| state.borrow_mut().pictures.insert(id, picture));
            if let Some(old) = old {
                send!(old, "release"; ());
            }
            send!(outer, "setNeedsDisplay:", 1i8 => i8; ());
            objc_autoreleasePoolPop(pool);
        }
    }

    fn set_text(&self, id: usize, text: &str) {
        let Some((kind, _, control, extra)) = self.handles(id) else {
            return;
        };
        let _quiet = Quiet::new();
        let value = ns_string(text);
        // SAFETY: setters documented for each class.
        unsafe {
            match kind {
                ControlKind::Label | ControlKind::TextBox | ControlKind::FilePicker => {
                    send!(control, "setStringValue:", value => Id; ())
                }
                ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton => {
                    send!(control, "setTitle:", value => Id; ())
                }
                ControlKind::GroupBox => send!(control, "setTitle:", value => Id; ()),
                ControlKind::TextArea => send!(control, "setString:", value => Id; ()),
                ControlKind::NumberBox => {
                    if let Ok(number) = text.trim().parse::<isize>() {
                        send!(extra, "setIntegerValue:", number => isize; ());
                        send!(control, "setStringValue:", ns_string(&number.to_string()) => Id; ());
                    }
                }
                _ => {}
            }
        }
    }

    fn text(&self, id: usize) -> String {
        let Some((kind, _, control, _)) = self.handles(id) else {
            return String::new();
        };
        // SAFETY: getters documented for each class.
        unsafe {
            match kind {
                ControlKind::Label
                | ControlKind::TextBox
                | ControlKind::NumberBox
                | ControlKind::FilePicker => {
                    rust_string(send!(control, "stringValue"; Id))
                }
                ControlKind::Button
                | ControlKind::CheckBox
                | ControlKind::RadioButton
                | ControlKind::GroupBox => rust_string(send!(control, "title"; Id)),
                ControlKind::TextArea => rust_string(send!(control, "string"; Id)),
                ControlKind::ComboBox => rust_string(send!(control, "titleOfSelectedItem"; Id)),
                ControlKind::ListBox => {
                    let row = self.number(id, Prop::Selected);
                    STATE.with(|state| {
                        state
                            .borrow()
                            .items
                            .get(&id)
                            .and_then(|items| items.get(row as usize).filter(|_| row >= 0.0).cloned())
                            .unwrap_or_default()
                    })
                }
                ControlKind::ProgressBar | ControlKind::Slider => {
                    self.number(id, Prop::Value).to_string()
                }
                ControlKind::Image | ControlKind::Canvas | ControlKind::Panel | ControlKind::ScrollBox => {
                    String::new()
                }
            }
        }
    }

    fn set_number(&self, id: usize, prop: Prop, value: f64) {
        let Some((kind, outer, control, extra)) = self.handles(id) else {
            return;
        };
        let _quiet = Quiet::new();
        let on = (value != 0.0) as i8;
        // SAFETY: setters documented for each class, guarded by respondsToSelector:.
        unsafe {
            match prop {
                Prop::Visible => send!(outer, "setHidden:", 1 - on => i8; ()),
                Prop::ScrollX | Prop::ScrollY if kind == ControlKind::ScrollBox => {
                    let clip: Id = send!(outer, "contentView"; Id);
                    let bounds: NSRect = bounds(clip);
                    let point = if prop == Prop::ScrollX {
                        NSPoint { x: value, y: bounds.y }
                    } else {
                        NSPoint { x: bounds.x, y: value }
                    };
                    // scrollPoint: keeps the position inside the contents.
                    send!(extra, "scrollPoint:", point => NSPoint; ());
                }
                Prop::Enabled => {
                    for view in [control, extra] {
                        if view.is_null() {
                            continue;
                        }
                        if responds(view, "setEnabled:") {
                            send!(view, "setEnabled:", on => i8; ());
                        } else if responds(view, "setEditable:") {
                            send!(view, "setEditable:", on => i8; ());
                        }
                    }
                }
                Prop::Checked if kind.has_checked() => {
                    send!(control, "setState:", on as isize => isize; ())
                }
                Prop::Selected => match kind {
                    ControlKind::ComboBox => {
                        send!(control, "selectItemAtIndex:", value as isize => isize; ())
                    }
                    ControlKind::ListBox => {
                        if value < 0.0 {
                            send!(control, "deselectAll:", NIL => Id; ());
                        } else {
                            let rows: Id = send!(class("NSIndexSet"), "indexSetWithIndex:", value as usize => usize; Id);
                            send!(control, "selectRowIndexes:byExtendingSelection:", rows => Id, 0i8 => i8; ());
                        }
                    }
                    _ => {}
                },
                Prop::Value | Prop::Min | Prop::Max => {
                    let target = if kind == ControlKind::NumberBox { extra } else { control };
                    let setter = match prop {
                        Prop::Value => "setDoubleValue:",
                        Prop::Min => "setMinValue:",
                        _ => "setMaxValue:",
                    };
                    if !target.is_null() && responds(target, setter) {
                        match prop {
                            Prop::Value => send!(target, "setDoubleValue:", value => f64; ()),
                            Prop::Min => send!(target, "setMinValue:", value => f64; ()),
                            _ => send!(target, "setMaxValue:", value => f64; ()),
                        }
                    }
                    if kind == ControlKind::NumberBox && prop == Prop::Value {
                        let shown = (value.round() as isize).to_string();
                        send!(control, "setStringValue:", ns_string(&shown) => Id; ());
                    }
                }
                _ => {}
            }
        }
    }

    fn number(&self, id: usize, prop: Prop) -> f64 {
        let Some((kind, outer, control, extra)) = self.handles(id) else {
            return 0.0;
        };
        // SAFETY: getters documented for each class, guarded by respondsToSelector:.
        unsafe {
            match prop {
                Prop::Visible => (send!(outer, "isHidden"; i8) == 0) as i32 as f64,
                Prop::ScrollX | Prop::ScrollY if kind == ControlKind::ScrollBox => {
                    let clip: Id = send!(outer, "contentView"; Id);
                    let bounds: NSRect = bounds(clip);
                    if prop == Prop::ScrollX { bounds.x } else { bounds.y }
                }
                Prop::Enabled => {
                    if responds(control, "isEnabled") {
                        (send!(control, "isEnabled"; i8) != 0) as i32 as f64
                    } else if responds(control, "isEditable") {
                        (send!(control, "isEditable"; i8) != 0) as i32 as f64
                    } else {
                        1.0
                    }
                }
                Prop::Checked if kind.has_checked() => {
                    (send!(control, "state"; isize) != 0) as i32 as f64
                }
                Prop::Selected => match kind {
                    ControlKind::ComboBox => send!(control, "indexOfSelectedItem"; isize) as f64,
                    ControlKind::ListBox => send!(control, "selectedRow"; isize) as f64,
                    _ => -1.0,
                },
                Prop::Value | Prop::Min | Prop::Max => {
                    let target = if kind == ControlKind::NumberBox { extra } else { control };
                    let getter = match prop {
                        Prop::Value => "doubleValue",
                        Prop::Min => "minValue",
                        _ => "maxValue",
                    };
                    if target.is_null() || !responds(target, getter) {
                        return 0.0;
                    }
                    match prop {
                        Prop::Value => send!(target, "doubleValue"; f64),
                        Prop::Min => send!(target, "minValue"; f64),
                        _ => send!(target, "maxValue"; f64),
                    }
                }
                _ => 0.0,
            }
        }
    }

    fn set_items(&self, id: usize, items: &[String]) {
        let Some((kind, _, control, _)) = self.handles(id) else {
            return;
        };
        let _quiet = Quiet::new();
        STATE.with(|state| state.borrow_mut().items.insert(id, items.to_vec()));
        // SAFETY: documented NSPopUpButton / NSTableView calls.
        unsafe {
            match kind {
                ControlKind::ComboBox => {
                    send!(control, "removeAllItems"; ());
                    for item in items {
                        send!(control, "addItemWithTitle:", ns_string(item) => Id; ());
                    }
                }
                ControlKind::ListBox => send!(control, "reloadData"; ()),
                _ => {}
            }
        }
    }

    fn click(&self, id: usize) {
        if let Some((kind, _, control, _)) = self.handles(id)
            && matches!(
                kind,
                ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton
            )
        {
            // SAFETY: performClick: on an NSButton.
            unsafe { send!(control, "performClick:", NIL => Id; ()) };
        }
    }

    fn set_title(&self, index: usize, title: &str) {
        if let Some((window, ..)) = self.window(index) {
            // SAFETY: our window.
            unsafe { send!(window, "setTitle:", ns_string(title) => Id; ()) };
        }
    }

    fn message_box(&self, title: &str, text: &str) {
        // SAFETY: modal NSAlert.
        unsafe {
            let alert: Id = send!(class("NSAlert"), "new"; Id);
            send!(alert, "setMessageText:", ns_string(title) => Id; ());
            send!(alert, "setInformativeText:", ns_string(text) => Id; ());
            send!(alert, "runModal"; isize);
            send!(alert, "release"; ());
        }
    }

    /// `NSColorPanel` run modally until the user closes it. The panel has
    /// no Cancel button, so closing it keeps the color shown.
    fn pick_color(&self, title: &str, initial: [u8; 4]) -> Option<[u8; 4]> {
        // SAFETY: AppKit calls on the main thread with valid objects.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let app: Id = send!(class("NSApplication"), "sharedApplication"; Id);
            let panel: Id = send!(class("NSColorPanel"), "sharedColorPanel"; Id);
            send!(panel, "setShowsAlpha:", 0i8 => i8; ());
            send!(panel, "setTitle:", ns_string(title) => Id; ());
            send!(panel, "setColor:", color(initial) => Id; ());
            send!(panel, "setDelegate:", self.target => Id; ());
            STATE.with(|state| state.borrow_mut().color_panel = Some(panel as usize));
            send!(app, "runModalForWindow:", panel => Id; isize);
            STATE.with(|state| state.borrow_mut().color_panel = None);
            send!(panel, "setDelegate:", NIL => Id; ());
            let space: Id = send!(class("NSColorSpace"), "sRGBColorSpace"; Id);
            let chosen: Id = send!(panel, "color"; Id);
            let chosen: Id = send!(chosen, "colorUsingColorSpace:", space => Id; Id);
            let result = (!chosen.is_null()).then(|| {
                let channel = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
                [
                    channel(send!(chosen, "redComponent"; f64)),
                    channel(send!(chosen, "greenComponent"; f64)),
                    channel(send!(chosen, "blueComponent"; f64)),
                    255,
                ]
            });
            objc_autoreleasePoolPop(pool);
            result
        }
    }

    fn snapshot(&self, index: usize, path: &Path) -> Result<(), String> {
        let (_, content, width, height) = self.window(index).ok_or("no such window")?;
        // SAFETY: caching the content view's drawing into a bitmap.
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let bounds = rect(0.0, 0.0, width, height);
            let image: Id = send!(content, "bitmapImageRepForCachingDisplayInRect:", bounds => NSRect; Id);
            if image.is_null() {
                objc_autoreleasePoolPop(pool);
                return Err("AppKit could not capture the form".into());
            }
            send!(content, "cacheDisplayInRect:toBitmapImageRep:", bounds => NSRect, image => Id; ());
            let properties: Id = send!(class("NSDictionary"), "dictionary"; Id);
            let data: Id = send!(image, "representationUsingType:properties:", 4usize => usize, properties => Id; Id);
            let saved = !data.is_null()
                && send!(data, "writeToFile:atomically:", ns_string(&path.to_string_lossy()) => Id, 1i8 => i8; i8) != 0;
            objc_autoreleasePoolPop(pool);
            if saved {
                Ok(())
            } else {
                Err(format!("could not write {}", path.display()))
            }
        }
    }

    fn run(&self, sink: EventSink) -> Result<(), String> {
        let main = main_window();
        if main.is_null() {
            return Err("the main window was not created".into());
        }
        STATE.with(|state| state.borrow_mut().sink = Some(sink));
        // SAFETY: AppKit run loop on the main thread.
        unsafe {
            let app: Id = send!(class("NSApplication"), "sharedApplication"; Id);
            let _timer: Id = send!(
                class("NSTimer"),
                "scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:",
                TICK_MS as f64 / 1000.0 => f64,
                self.target => Id,
                sel("tick:") => Sel,
                NIL => Id,
                1i8 => i8;
                Id
            );
            crate::macos::set_native_app_menu(main, &rust_string(send!(main, "title"; Id)));
            send!(main, "makeKeyAndOrderFront:", NIL => Id; ());
            send!(app, "activateIgnoringOtherApps:", 1i8 => i8; ());
            send!(app, "run"; ());
        }
        STATE.with(|state| state.borrow_mut().sink = None);
        Ok(())
    }

    fn quit(&self) {
        // SAFETY: closing our window; windowWillClose: stops the run loop.
        unsafe { send!(main_window(), "close"; ()) };
    }
}
