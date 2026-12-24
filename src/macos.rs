//! What a Mac app needs from AppKit beyond what winit does.

use std::ffi::{CStr, CString, c_char, c_void};
#[cfg(not(neolove_packaged))]
use std::sync::atomic::{AtomicPtr, Ordering};
use winit::event_loop::{EventLoop, EventLoopBuilder};

type Id = *mut c_void;
type Sel = *mut c_void;
const NIL: Id = std::ptr::null_mut();

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    #[cfg(not(neolove_packaged))]
    fn object_getClass(object: Id) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    #[cfg(not(neolove_packaged))]
    fn class_addMethod(class: Id, name: Sel, imp: *const c_void, types: *const c_char) -> i8;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

/// `objc_msgSend` cast to the exact signature of each call.
macro_rules! send {
    ($receiver:expr, $selector:literal $(, $arg:expr => $ty:ty)* ; $ret:ty) => {{
        let function: unsafe extern "C" fn(Id, Sel $(, $ty)*) -> $ret =
            std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        function($receiver, sel_registerName($selector.as_ptr()) $(, $arg)*)
    }};
}

fn class(name: &CStr) -> Id {
    // SAFETY: valid C string.
    unsafe { objc_getClass(name.as_ptr()) }
}

fn application() -> Id {
    // SAFETY: class method without arguments.
    unsafe { send!(class(c"NSApplication"), c"sharedApplication"; Id) }
}

/// An autoreleased NSString.
fn string(text: &str) -> Id {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: NSString copies the NUL-terminated UTF-8 bytes.
    unsafe { send!(class(c"NSString"), c"stringWithUTF8String:", text.as_ptr() => *const c_char; Id) }
}

/// The name in the app menu ("Quit ..."), which is otherwise the program's file
/// name. Call this before the event loop runs, because that creates the menu.
pub(crate) fn set_app_name(name: &str) {
    // SAFETY: plain Foundation calls on the main thread.
    unsafe {
        let process: Id = send!(class(c"NSProcessInfo"), c"processInfo"; Id);
        send!(process, c"setProcessName:", string(name) => Id; ());
    }
}

/// The icon in the Dock. winit has window icons only, which a Mac doesn't show.
/// AppKit has to be running, so call this from the first event.
pub(crate) fn set_dock_icon(png: &[u8]) {
    // SAFETY: NSData copies the bytes, and the application retains the image.
    unsafe {
        let data: Id = send!(
            class(c"NSData"), c"dataWithBytes:length:",
            png.as_ptr().cast() => *const c_void, png.len() => usize; Id
        );
        let image: Id = send!(class(c"NSImage"), c"alloc"; Id);
        let image: Id = send!(image, c"initWithData:", data => Id; Id);
        if !image.is_null() {
            send!(application(), c"setApplicationIconImage:", image => Id; ());
            send!(image, c"release"; ());
        }
    }
}

/// The window that is asked before the app quits.
#[cfg(not(neolove_packaged))]
static MAIN_WINDOW: AtomicPtr<c_void> = AtomicPtr::new(NIL);

/// Quit (Command+Q, the menu or the Dock) ends a winit app at once. Close
/// `window` instead, so that an editor can ask about unsaved changes. The window
/// has to exist until the app ends.
#[cfg(not(neolove_packaged))]
pub(crate) fn quit_by_closing(window: &winit::window::Window) {
    use winit::platform::macos::WindowExtMacOS;

    unsafe extern "C" fn should_terminate(_: Id, _: Sel, _: Id) -> usize {
        const CANCEL: usize = 0;
        let window = MAIN_WINDOW.load(Ordering::Relaxed);
        // SAFETY: the window lives as long as the app. winit reports the click
        // on its close button as CloseRequested, and ends the app after that.
        unsafe { send!(window, c"performClose:", NIL => Id; ()) };
        CANCEL
    }

    MAIN_WINDOW.store(window.ns_window(), Ordering::Relaxed);
    // SAFETY: winit's delegate class exists once there is an event loop, and
    // the method has the signature that AppKit documents.
    unsafe {
        let app = application();
        let delegate: Id = send!(app, c"delegate"; Id);
        if delegate.is_null() {
            return;
        }
        class_addMethod(
            object_getClass(delegate),
            sel_registerName(c"applicationShouldTerminate:".as_ptr()),
            should_terminate as *const c_void,
            c"Q@:@".as_ptr(),
        );
        // In case AppKit remembers which methods the delegate had.
        send!(app, c"setDelegate:", delegate => Id; ());
    }
}

/// The menu of a Native project. Without it Command+Q does nothing, nor do
/// Command+C and its like in text boxes, which are menu commands on a Mac.
#[cfg(feature = "native-ui")]
pub(crate) fn set_native_app_menu(main_window: Id, name: &str) {
    // SAFETY: AppKit calls on the main thread with valid objects.
    unsafe {
        let menu = |title: &str| -> Id {
            let menu: Id = send!(class(c"NSMenu"), c"alloc"; Id);
            send!(menu, c"initWithTitle:", string(title) => Id; Id)
        };
        // Without a target, a command goes to the focused control or the app.
        let add = |menu: Id, title: &str, action: &CStr, key: &str| -> Id {
            send!(
                menu, c"addItemWithTitle:action:keyEquivalent:",
                string(title) => Id, sel_registerName(action.as_ptr()) => Sel, string(key) => Id; Id
            )
        };
        let bar = menu("");
        let submenu = |menu: Id, title: &str| {
            let item: Id = send!(
                bar, c"addItemWithTitle:action:keyEquivalent:",
                string(title) => Id, NIL => Sel, string("") => Id; Id
            );
            send!(item, c"setSubmenu:", menu => Id; ());
        };
        let app = menu(name);
        add(app, &format!("Hide {name}"), c"hide:", "h");
        add(app, "Show All", c"unhideAllApplications:", "");
        let quit = add(app, &format!("Quit {name}"), c"performClose:", "q");
        send!(quit, c"setTarget:", main_window => Id; ());
        submenu(app, name);
        let edit = menu("Edit");
        for (title, action, key) in [
            ("Undo", c"undo:", "z"),
            // A capital letter includes Shift.
            ("Redo", c"redo:", "Z"),
            ("Cut", c"cut:", "x"),
            ("Copy", c"copy:", "c"),
            ("Paste", c"paste:", "v"),
            ("Select All", c"selectAll:", "a"),
        ] {
            add(edit, title, action, key);
        }
        submenu(edit, "Edit");
        send!(application(), c"setMainMenu:", bar => Id; ());
    }
}

/// The event loop of a game that the editor runs and shows in its own window. It
/// stays out of the Dock, and leaves the editor in front.
pub(crate) fn background_event_loop() -> EventLoop<()> {
    use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};

    // macOS slows down programs without a visible window ("App Nap").
    const USER_INITIATED_ALLOWING_SLEEP: u64 = 0x00EF_FFFF;
    const LATENCY_CRITICAL: u64 = 0xFF_0000_0000;
    // SAFETY: plain Foundation calls. The activity lasts for as long as the
    // returned object, which is never released.
    unsafe {
        let process: Id = send!(class(c"NSProcessInfo"), c"processInfo"; Id);
        let activity: Id = send!(
            process, c"beginActivityWithOptions:reason:",
            USER_INITIATED_ALLOWING_SLEEP | LATENCY_CRITICAL => u64,
            string("The editor shows this game") => Id; Id
        );
        send!(activity, c"retain"; Id);
    }
    EventLoopBuilder::new()
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_default_menu(false)
        .with_activate_ignoring_other_apps(false)
        .build()
}
