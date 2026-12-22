//! Windows backend: Win32 common controls (the controls WinForms wraps),
//! with visual styles enabled through an activation context exactly like
//! WinForms' `Application.EnableVisualStyles()`.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use super::bitmap::Bitmap;
use super::form::{Control, ControlKind, Form, Look};
use super::{Backend, Event, EventKind, EventSink, Prop, Rect, TICK_CONTROL, TICK_MS};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::path::Path;

type HWND = *mut c_void;
type HANDLE = *mut c_void;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;
type WNDPROC = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

#[repr(C)]
struct WNDCLASSEXW {
    cbSize: u32,
    style: u32,
    lpfnWndProc: WNDPROC,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HANDLE,
    hIcon: HANDLE,
    hCursor: HANDLE,
    hbrBackground: HANDLE,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
    hIconSm: HANDLE,
}

#[repr(C)]
#[derive(Default)]
struct POINT {
    x: i32,
    y: i32,
}

#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
    lPrivate: u32,
}

#[repr(C)]
#[derive(Default)]
struct RECT {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct INITCOMMONCONTROLSEX {
    dwSize: u32,
    dwICC: u32,
}

#[repr(C)]
struct ACTCTXW {
    cbSize: u32,
    dwFlags: u32,
    lpSource: *const u16,
    wProcessorArchitecture: u16,
    wLangId: u16,
    lpAssemblyDirectory: *const u16,
    lpResourceName: *const u16,
    lpApplicationName: *const u16,
    hModule: HANDLE,
}

#[repr(C)]
struct BITMAPINFOHEADER {
    biSize: u32,
    biWidth: i32,
    biHeight: i32,
    biPlanes: u16,
    biBitCount: u16,
    biCompression: u32,
    biSizeImage: u32,
    biXPelsPerMeter: i32,
    biYPelsPerMeter: i32,
    biClrUsed: u32,
    biClrImportant: u32,
}

#[repr(C)]
struct PAINTSTRUCT {
    hdc: HANDLE,
    fErase: i32,
    rcPaint: RECT,
    fRestore: i32,
    fIncUpdate: i32,
    rgbReserved: [u8; 32],
}

#[repr(C)]
struct CHOOSECOLORW {
    lStructSize: u32,
    hwndOwner: HWND,
    hInstance: HANDLE,
    rgbResult: u32,
    lpCustColors: *mut u32,
    Flags: u32,
    lCustData: LPARAM,
    lpfnHook: *const c_void,
    lpTemplateName: *const u16,
}

#[repr(C)]
struct SCROLLINFO {
    cbSize: u32,
    fMask: u32,
    nMin: i32,
    nMax: i32,
    nPage: u32,
    nPos: i32,
    nTrackPos: i32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn ChooseColorW(choose: *mut CHOOSECOLORW) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WNDCLASSEXW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: HWND,
        menu: HANDLE,
        instance: HANDLE,
        param: *mut c_void,
    ) -> HWND;
    fn DefWindowProcW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn IsDialogMessageW(hwnd: HWND, msg: *mut MSG) -> i32;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> i32;
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn ShowWindow(hwnd: HWND, command: i32) -> i32;
    fn UpdateWindow(hwnd: HWND) -> i32;
    fn SendMessageW(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT;
    fn SetWindowTextW(hwnd: HWND, text: *const u16) -> i32;
    fn GetWindowTextW(hwnd: HWND, text: *mut u16, max: i32) -> i32;
    fn GetWindowTextLengthW(hwnd: HWND) -> i32;
    fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
    fn IsWindowEnabled(hwnd: HWND) -> i32;
    fn IsWindowVisible(hwnd: HWND) -> i32;
    fn MessageBoxW(hwnd: HWND, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn SetTimer(hwnd: HWND, id: usize, ms: u32, callback: *const c_void) -> usize;
    fn AdjustWindowRectEx(rect: *mut RECT, style: u32, menu: i32, ex_style: u32) -> i32;
    fn LoadCursorW(instance: HANDLE, name: *const u16) -> HANDLE;
    fn GetSysColorBrush(index: i32) -> HANDLE;
    fn SetProcessDPIAware() -> i32;
    fn GetDC(hwnd: HWND) -> HANDLE;
    fn ReleaseDC(hwnd: HWND, dc: HANDLE) -> i32;
    fn PrintWindow(hwnd: HWND, dc: HANDLE, flags: u32) -> i32;
    fn GetClientRect(hwnd: HWND, rect: *mut RECT) -> i32;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn BeginPaint(hwnd: HWND, paint: *mut PAINTSTRUCT) -> HANDLE;
    fn EndPaint(hwnd: HWND, paint: *const PAINTSTRUCT) -> i32;
    fn InvalidateRect(hwnd: HWND, rect: *const RECT, erase: i32) -> i32;
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> i32;
    fn GetAncestor(hwnd: HWND, flags: u32) -> HWND;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn GetActiveWindow() -> HWND;
    fn GetSysColor(index: i32) -> u32;
    fn SetScrollInfo(hwnd: HWND, bar: i32, info: *const SCROLLINFO, redraw: i32) -> i32;
    fn GetScrollInfo(hwnd: HWND, bar: i32, info: *mut SCROLLINFO) -> i32;
    fn ScrollWindowEx(
        hwnd: HWND,
        dx: i32,
        dy: i32,
        scroll: *const RECT,
        clip: *const RECT,
        update_region: HANDLE,
        update: *mut RECT,
        flags: u32,
    ) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetDeviceCaps(dc: HANDLE, index: i32) -> i32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        precision: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> HANDLE;
    fn CreateSolidBrush(color: u32) -> HANDLE;
    fn SetTextColor(dc: HANDLE, color: u32) -> u32;
    fn SetBkColor(dc: HANDLE, color: u32) -> u32;
    fn CreateCompatibleDC(dc: HANDLE) -> HANDLE;
    fn CreateCompatibleBitmap(dc: HANDLE, width: i32, height: i32) -> HANDLE;
    fn SelectObject(dc: HANDLE, object: HANDLE) -> HANDLE;
    fn DeleteObject(object: HANDLE) -> i32;
    fn DeleteDC(dc: HANDLE) -> i32;
    fn SetStretchBltMode(dc: HANDLE, mode: i32) -> i32;
    fn StretchDIBits(
        dc: HANDLE,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        source_x: i32,
        source_y: i32,
        source_width: i32,
        source_height: i32,
        bits: *const c_void,
        info: *const BITMAPINFOHEADER,
        usage: u32,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        dc: HANDLE,
        bitmap: HANDLE,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        info: *mut BITMAPINFOHEADER,
        usage: u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HANDLE;
    fn CreateActCtxW(context: *const ACTCTXW) -> HANDLE;
    fn ActivateActCtx(context: HANDLE, cookie: *mut usize) -> i32;
}

#[link(name = "comctl32")]
unsafe extern "system" {
    fn InitCommonControlsEx(init: *const INITCOMMONCONTROLSEX) -> i32;
}

const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
const WS_FIXED_WINDOW: u32 = 0x00CA_0000;
const WS_CLIPCHILDREN: u32 = 0x0200_0000;
const WS_CHILD: u32 = 0x4000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_VSCROLL: u32 = 0x0020_0000;
const WS_HSCROLL: u32 = 0x0010_0000;
const WM_SIZE: u32 = 0x0005;
const WM_VSCROLL: u32 = 0x0115;
const WM_MOUSEWHEEL: u32 = 0x020A;
const WM_MOUSEHWHEEL: u32 = 0x020E;
const SB_HORZ: i32 = 0;
const SB_VERT: i32 = 1;
const SIF_RANGE: u32 = 0x1;
const SIF_PAGE: u32 = 0x2;
const SIF_POS: u32 = 0x4;
const SIF_TRACKPOS: u32 = 0x10;
const SW_SCROLLCHILDREN: u32 = 0x1;
const SW_INVALIDATE: u32 = 0x2;
const SW_ERASE: u32 = 0x4;
const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
const CW_USEDEFAULT: i32 = 0x8000_0000_u32 as i32;
const BS_AUTOCHECKBOX: u32 = 3;
const BS_RADIOBUTTON: u32 = 4;
const BS_GROUPBOX: u32 = 7;
const ES_MULTILINE: u32 = 0x4;
const ES_AUTOVSCROLL: u32 = 0x40;
const ES_AUTOHSCROLL: u32 = 0x80;
const ES_WANTRETURN: u32 = 0x1000;
const ES_NUMBER: u32 = 0x2000;
const SS_CENTERIMAGE: u32 = 0x200;
const CBS_DROPDOWNLIST: u32 = 3;
const CBS_HASSTRINGS: u32 = 0x200;
const LBS_NOTIFY: u32 = 1;
const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
const TBS_NOTICKS: u32 = 0x10;
const UDS_SETBUDDYINT: u32 = 0x2;
const UDS_ALIGNRIGHT: u32 = 0x4;
const UDS_ARROWKEYS: u32 = 0x20;
const UDS_NOTHOUSANDS: u32 = 0x80;

const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_SETFONT: u32 = 0x0030;
const WM_COMMAND: u32 = 0x0111;
const WM_TIMER: u32 = 0x0113;
const WM_HSCROLL: u32 = 0x0114;
const WM_CTLCOLOREDIT: u32 = 0x0133;
const WM_CTLCOLORLISTBOX: u32 = 0x0134;
const WM_CTLCOLORBTN: u32 = 0x0135;
const WM_CTLCOLORSTATIC: u32 = 0x0138;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BM_CLICK: u32 = 0x00F5;
const CB_ADDSTRING: u32 = 0x0143;
const CB_GETCURSEL: u32 = 0x0147;
const CB_RESETCONTENT: u32 = 0x014B;
const CB_SETCURSEL: u32 = 0x014E;
const LB_ADDSTRING: u32 = 0x0180;
const LB_RESETCONTENT: u32 = 0x0184;
const LB_SETCURSEL: u32 = 0x0186;
const LB_GETCURSEL: u32 = 0x0188;
const PBM_SETPOS: u32 = 0x0402;
const PBM_SETRANGE32: u32 = 0x0406;
const PBM_GETRANGE: u32 = 0x0407;
const PBM_GETPOS: u32 = 0x0408;
const TBM_GETPOS: u32 = 0x0400;
const TBM_GETRANGEMIN: u32 = 0x0401;
const TBM_GETRANGEMAX: u32 = 0x0402;
const TBM_SETPOS: u32 = 0x0405;
const TBM_SETRANGEMIN: u32 = 0x0407;
const TBM_SETRANGEMAX: u32 = 0x0408;
const UDM_SETRANGE32: u32 = 0x046F;
const UDM_GETRANGE32: u32 = 0x0470;
const UDM_SETPOS32: u32 = 0x0471;
const UDM_GETPOS32: u32 = 0x0472;
const BN_CLICKED: u32 = 0;
const EN_CHANGE: u32 = 0x0300;
const CBN_SELCHANGE: u32 = 1;
const LBN_SELCHANGE: u32 = 1;
const MB_ICONINFORMATION: u32 = 0x40;
const SW_SHOW: i32 = 5;
const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const COLOR_BTNFACE: i32 = 15;
const LOGPIXELSX: i32 = 88;
const ICC_WIN95_CLASSES: u32 = 0xFF;
const ICC_STANDARD_CLASSES: u32 = 0x4000;
const ACTCTX_FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
const PW_CLIENTONLY: u32 = 0x1;
const PW_RENDERFULLCONTENT: u32 = 0x2;
const SWP_NOZORDER: u32 = 0x4;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOACTIVATE: u32 = 0x10;

const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const SS_ETCHEDFRAME: u32 = 0x12;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_LBUTTONDOWN: u32 = 0x0201;
const WM_LBUTTONUP: u32 = 0x0202;
const SWP_NOMOVE: u32 = 0x2;
const GA_ROOT: u32 = 2;
const HALFTONE: i32 = 4;
const SRCCOPY: u32 = 0x00CC_0020;

const TIMER_ID: usize = 1;
/// `HWND_BOTTOM` for SetWindowPos.
const HWND_BOTTOM: HWND = 1 as HWND;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn colorref(color: [u8; 4]) -> u32 {
    color[0] as u32 | (color[1] as u32) << 8 | (color[2] as u32) << 16
}

struct Entry {
    hwnd: HWND,
    kind: ControlKind,
    /// The up-down arrows attached to a number box's edit control, or a
    /// file picker's Browse... button.
    spin: HWND,
    /// The scroll box this control sits in.
    host: Option<usize>,
}

/// A scroll box's scrollable size and position, in device pixels.
#[derive(Default, Clone, Copy)]
struct Scroller {
    content: (i32, i32),
    position: (i32, i32),
}

struct Colors {
    text: u32,
    window: u32,
    field: u32,
    window_brush: HANDLE,
    field_brush: HANDLE,
}

/// Pixels an Image or Canvas control shows, as bottom-up-free BGRA rows.
struct Picture {
    width: i32,
    height: i32,
    bgra: Vec<u8>,
}

#[derive(Default)]
struct WinState {
    controls: HashMap<usize, Entry>,
    by_hwnd: HashMap<usize, usize>,
    /// Form windows by index, and back.
    windows: HashMap<usize, HWND>,
    window_index: HashMap<usize, usize>,
    /// The dialog that currently disables the other windows.
    modal: Option<usize>,
    pictures: HashMap<usize, Picture>,
    scrollers: HashMap<usize, Scroller>,
    /// The bitmap control holding the mouse, and whether it was pressed.
    pressed: Option<usize>,
    sink: Option<EventSink>,
    colors: Option<Colors>,
    scale: f32,
}

thread_local! {
    static STATE: RefCell<WinState> = RefCell::new(WinState::default());
    /// Set while the script changes a control, so only user input raises events.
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

fn send(event: Event) {
    if QUIET.with(Cell::get) {
        return;
    }
    if let Some(sink) = STATE.with(|state| state.borrow().sink.clone()) {
        sink(event);
    }
}

fn emit(hwnd: HWND, kind: EventKind) {
    let id = STATE.with(|state| state.borrow().by_hwnd.get(&(hwnd as usize)).copied());
    if let Some(id) = id {
        send(Event::new(id, kind));
    }
}

fn main_window() -> HWND {
    STATE.with(|state| {
        state
            .borrow()
            .windows
            .get(&0)
            .copied()
            .unwrap_or(std::ptr::null_mut())
    })
}

/// Hide a dialog and give input back to the other windows if it was modal.
fn hide_window(index: usize) {
    let (hwnd, was_modal) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let was_modal = state.modal == Some(index);
        if was_modal {
            state.modal = None;
        }
        (state.windows.get(&index).copied(), was_modal)
    });
    // SAFETY: our own windows.
    unsafe {
        if was_modal {
            EnableWindow(main_window(), 1);
        }
        if let Some(hwnd) = hwnd {
            ShowWindow(hwnd, SW_HIDE);
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Never unwind into user32.
    let handled = std::panic::catch_unwind(|| match message {
        WM_COMMAND => {
            let code = ((wparam >> 16) & 0xffff) as u32;
            let control = lparam as HWND;
            let kind = STATE.with(|state| {
                let state = state.borrow();
                let id = state.by_hwnd.get(&(control as usize))?;
                state.controls.get(id).map(|entry| entry.kind)
            });
            match (kind, code) {
                (
                    Some(ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton),
                    BN_CLICKED,
                ) => emit(control, EventKind::Click),
                (
                    Some(ControlKind::TextBox | ControlKind::TextArea | ControlKind::NumberBox),
                    EN_CHANGE,
                ) => emit(control, EventKind::Change),
                (Some(ControlKind::ComboBox), CBN_SELCHANGE) => emit(control, EventKind::Change),
                (Some(ControlKind::ListBox), LBN_SELCHANGE) => emit(control, EventKind::Change),
                // Browse... (the runtime shows the dialog) and typing a path.
                (Some(ControlKind::FilePicker), BN_CLICKED) => emit(control, EventKind::Click),
                (Some(ControlKind::FilePicker), EN_CHANGE) => emit(control, EventKind::Change),
                _ => {}
            }
            Some(0)
        }
        WM_HSCROLL if lparam != 0 => {
            emit(lparam as HWND, EventKind::Change);
            Some(0)
        }
        WM_TIMER if wparam == TIMER_ID => {
            if let Some(sink) = STATE.with(|state| state.borrow().sink.clone()) {
                sink(Event::new(TICK_CONTROL, EventKind::Tick));
            }
            Some(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            STATE.with(|state| {
                let state = state.borrow();
                let colors = state.colors.as_ref()?;
                let dc = wparam as HANDLE;
                let field = matches!(message, WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX);
                // SAFETY: `dc` is the device context Windows passed in.
                unsafe {
                    SetTextColor(dc, colors.text);
                    SetBkColor(dc, if field { colors.field } else { colors.window });
                }
                Some(if field { colors.field_brush } else { colors.window_brush } as LRESULT)
            })
        }
        WM_CLOSE => {
            let index = STATE.with(|state| state.borrow().window_index.get(&(hwnd as usize)).copied());
            match index {
                Some(0) | None => {
                    send(Event::new(0, EventKind::Close));
                    // SAFETY: our own top-level window.
                    unsafe { DestroyWindow(hwnd) };
                }
                // Closing a dialog hides it so the script can open it again.
                Some(index) => {
                    hide_window(index);
                    send(Event::new(index, EventKind::Close));
                }
            }
            Some(0)
        }
        WM_DESTROY => {
            if hwnd == main_window() {
                // SAFETY: plain call.
                unsafe { PostQuitMessage(0) };
            }
            Some(0)
        }
        _ => None,
    });
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: forwarding the original message.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn scroll_box_id(hwnd: HWND) -> Option<usize> {
    STATE.with(|state| {
        let state = state.borrow();
        let id = *state.by_hwnd.get(&(hwnd as usize))?;
        state.scrollers.contains_key(&id).then_some(id)
    })
}

/// Show scroll bars for a scroll box's contents (hidden when they fit).
fn update_scroll_bars(id: usize, hwnd: HWND) {
    let Some(scroller) = STATE.with(|state| state.borrow().scrollers.get(&id).copied()) else {
        return;
    };
    let mut client = RECT::default();
    // SAFETY: our own window.
    unsafe { GetClientRect(hwnd, &mut client) };
    // Keep the position valid when the contents or the box shrink.
    let max_x = (scroller.content.0 - client.right).max(0);
    let max_y = (scroller.content.1 - client.bottom).max(0);
    let wanted = (scroller.position.0.min(max_x), scroller.position.1.min(max_y));
    if wanted != scroller.position {
        scroll_box_to(id, hwnd, wanted);
    }
    let position = STATE.with(|state| state.borrow().scrollers.get(&id).map(|s| s.position)).unwrap_or_default();
    for (bar, size, page, pos) in [
        (SB_HORZ, scroller.content.0, client.right, position.0),
        (SB_VERT, scroller.content.1, client.bottom, position.1),
    ] {
        let info = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
            nMin: 0,
            nMax: (size - 1).max(0),
            nPage: page.max(0) as u32,
            nPos: pos,
            nTrackPos: 0,
        };
        // SAFETY: valid struct for our own window.
        unsafe { SetScrollInfo(hwnd, bar, &info, 1) };
    }
}

/// Scroll a scroll box's contents to `position` (device pixels).
fn scroll_box_to(id: usize, hwnd: HWND, position: (i32, i32)) {
    let mut client = RECT::default();
    // SAFETY: our own window.
    unsafe { GetClientRect(hwnd, &mut client) };
    let previous = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let scroller = state.scrollers.get_mut(&id)?;
        let max_x = (scroller.content.0 - client.right).max(0);
        let max_y = (scroller.content.1 - client.bottom).max(0);
        let next = (position.0.clamp(0, max_x), position.1.clamp(0, max_y));
        let previous = scroller.position;
        scroller.position = next;
        Some((previous, next))
    });
    let Some((previous, next)) = previous else {
        return;
    };
    if previous == next {
        return;
    }
    // SAFETY: moves our own child windows and repaints.
    unsafe {
        ScrollWindowEx(
            hwnd,
            previous.0 - next.0,
            previous.1 - next.1,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            SW_SCROLLCHILDREN | SW_INVALIDATE | SW_ERASE,
        );
        for (bar, pos) in [(SB_HORZ, next.0), (SB_VERT, next.1)] {
            let info = SCROLLINFO {
                cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                fMask: SIF_POS,
                nMin: 0,
                nMax: 0,
                nPage: 0,
                nPos: pos,
                nTrackPos: 0,
            };
            SetScrollInfo(hwnd, bar, &info, 1);
        }
    }
}

/// Window procedure of scroll boxes: their own scroll bars and the wheel;
/// everything else (child control notifications, colors) is handled like
/// the form's.
unsafe extern "system" fn scroll_proc(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = std::panic::catch_unwind(|| {
        let id = scroll_box_id(hwnd)?;
        let position = STATE.with(|state| state.borrow().scrollers.get(&id).map(|s| s.position))?;
        let scale = STATE.with(|state| state.borrow().scale).max(1.0);
        let line = (16.0 * scale) as i32;
        match message {
            WM_HSCROLL | WM_VSCROLL if lparam == 0 => {
                let vertical = message == WM_VSCROLL;
                let bar = if vertical { SB_VERT } else { SB_HORZ };
                let mut info = SCROLLINFO {
                    cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
                    fMask: SIF_RANGE | SIF_PAGE | SIF_POS | SIF_TRACKPOS,
                    nMin: 0,
                    nMax: 0,
                    nPage: 0,
                    nPos: 0,
                    nTrackPos: 0,
                };
                // SAFETY: valid struct for our own window.
                unsafe { GetScrollInfo(hwnd, bar, &mut info) };
                let current = if vertical { position.1 } else { position.0 };
                let page = info.nPage as i32;
                let next = match (wparam & 0xffff) as u32 {
                    0 => current - line,          // SB_LINEUP
                    1 => current + line,          // SB_LINEDOWN
                    2 => current - page,          // SB_PAGEUP
                    3 => current + page,          // SB_PAGEDOWN
                    4 | 5 => info.nTrackPos,      // SB_THUMBPOSITION / SB_THUMBTRACK
                    6 => 0,                       // SB_TOP
                    7 => info.nMax,               // SB_BOTTOM
                    _ => current,
                };
                let target = if vertical { (position.0, next) } else { (next, position.1) };
                scroll_box_to(id, hwnd, target);
                Some(0)
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let delta = ((wparam >> 16) & 0xffff) as u16 as i16 as i32;
                let step = delta * line * 3 / 120;
                let target = if message == WM_MOUSEWHEEL {
                    (position.0, position.1 - step)
                } else {
                    (position.0 + step, position.1)
                };
                scroll_box_to(id, hwnd, target);
                Some(0)
            }
            WM_SIZE => {
                update_scroll_bars(id, hwnd);
                None
            }
            _ => None,
        }
    });
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: forwarding to the form's procedure (child notifications).
        _ => unsafe { window_proc(hwnd, message, wparam, lparam) },
    }
}

/// Mouse position in logical pixels from a mouse message's `lparam`.
fn pointer(lparam: LPARAM) -> (f64, f64) {
    let x = (lparam & 0xffff) as u16 as i16 as f64;
    let y = ((lparam >> 16) & 0xffff) as u16 as i16 as f64;
    let scale = STATE.with(|state| state.borrow().scale).max(1.0) as f64;
    (x / scale, y / scale)
}

/// Window procedure of Image and Canvas controls: paints the runtime's
/// pixels and reports the mouse.
unsafe extern "system" fn bitmap_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let handled = std::panic::catch_unwind(|| {
        let id = STATE.with(|state| state.borrow().by_hwnd.get(&(hwnd as usize)).copied());
        match message {
            WM_ERASEBKGND => Some(1),
            WM_PAINT => {
                // SAFETY: standard paint cycle on our own window.
                unsafe {
                    let mut paint: PAINTSTRUCT = std::mem::zeroed();
                    let dc = BeginPaint(hwnd, &mut paint);
                    let mut client = RECT::default();
                    GetClientRect(hwnd, &mut client);
                    STATE.with(|state| {
                        let state = state.borrow();
                        if let Some(picture) = id.and_then(|id| state.pictures.get(&id)) {
                            let info = BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: picture.width,
                                biHeight: -picture.height,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: 0,
                                biSizeImage: 0,
                                biXPelsPerMeter: 0,
                                biYPelsPerMeter: 0,
                                biClrUsed: 0,
                                biClrImportant: 0,
                            };
                            SetStretchBltMode(dc, HALFTONE);
                            StretchDIBits(
                                dc,
                                0,
                                0,
                                client.right,
                                client.bottom,
                                0,
                                0,
                                picture.width,
                                picture.height,
                                picture.bgra.as_ptr().cast(),
                                &info,
                                0,
                                SRCCOPY,
                            );
                        }
                    });
                    EndPaint(hwnd, &paint);
                }
                Some(0)
            }
            WM_LBUTTONDOWN => {
                let id = id?;
                // SAFETY: capture the mouse for our own control.
                unsafe { SetCapture(hwnd) };
                STATE.with(|state| state.borrow_mut().pressed = Some(id));
                let (x, y) = pointer(lparam);
                send(Event { control: id, kind: EventKind::MouseDown, x, y });
                Some(0)
            }
            WM_MOUSEMOVE => {
                let id = id?;
                let canvas = STATE.with(|state| {
                    state.borrow().controls.get(&id).map(|entry| entry.kind) == Some(ControlKind::Canvas)
                });
                if canvas {
                    let (x, y) = pointer(lparam);
                    send(Event { control: id, kind: EventKind::MouseMove, x, y });
                }
                Some(0)
            }
            WM_LBUTTONUP => {
                let id = id?;
                // SAFETY: plain call.
                unsafe { ReleaseCapture() };
                let pressed = STATE.with(|state| state.borrow_mut().pressed.take()) == Some(id);
                let (x, y) = pointer(lparam);
                send(Event { control: id, kind: EventKind::MouseUp, x, y });
                let mut client = RECT::default();
                // SAFETY: our own window.
                unsafe { GetClientRect(hwnd, &mut client) };
                let scale = STATE.with(|state| state.borrow().scale).max(1.0) as f64;
                let inside = x >= 0.0
                    && y >= 0.0
                    && x * scale < client.right as f64
                    && y * scale < client.bottom as f64;
                if pressed && inside {
                    send(Event { control: id, kind: EventKind::Click, x, y });
                }
                Some(0)
            }
            _ => None,
        }
    });
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: forwarding the original message.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

pub(crate) struct Win32Backend {
    instance: HANDLE,
    font: HANDLE,
    scale: f32,
}

const FORM_CLASS: &str = "NeoLOVENativeForm";
const BITMAP_CLASS: &str = "NeoLOVENativeBitmap";
const SCROLL_CLASS: &str = "NeoLOVENativeScrollBox";

/// Turn on Common Controls v6 (themed controls) for this process.
fn enable_visual_styles() {
    const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly>
    <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
  </dependentAssembly></dependency>
</assembly>"#;
    let path = std::env::temp_dir().join("neolove-common-controls-v6.manifest");
    if std::fs::write(&path, MANIFEST).is_err() {
        return;
    }
    let source = wide(&path.to_string_lossy());
    let context = ACTCTXW {
        cbSize: std::mem::size_of::<ACTCTXW>() as u32,
        dwFlags: 0,
        lpSource: source.as_ptr(),
        wProcessorArchitecture: 0,
        wLangId: 0,
        lpAssemblyDirectory: std::ptr::null(),
        lpResourceName: std::ptr::null(),
        lpApplicationName: std::ptr::null(),
        hModule: std::ptr::null_mut(),
    };
    let _ = ACTCTX_FLAG_RESOURCE_NAME_VALID;
    // SAFETY: the struct and strings are valid for the call; the context
    // stays active for the life of the process, as in WinForms.
    unsafe {
        let handle = CreateActCtxW(&context);
        if handle as isize != -1 {
            let mut cookie = 0usize;
            ActivateActCtx(handle, &mut cookie);
        }
    }
}

impl Win32Backend {
    pub(crate) fn create(look: Option<Look>) -> Result<Self, String> {
        enable_visual_styles();
        // SAFETY: Win32 calls with valid, NUL-terminated arguments throughout.
        unsafe {
            SetProcessDPIAware();
            let init = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES,
            };
            InitCommonControlsEx(&init);
            let screen = GetDC(std::ptr::null_mut());
            let dpi = GetDeviceCaps(screen, LOGPIXELSX).max(96);
            ReleaseDC(std::ptr::null_mut(), screen);
            let scale = dpi as f32 / 96.0;

            let instance = GetModuleHandleW(std::ptr::null());
            let colors = look.map(|look| Colors {
                text: colorref(look.text),
                window: colorref(look.window),
                field: colorref(look.field),
                window_brush: CreateSolidBrush(colorref(look.window)),
                field_brush: CreateSolidBrush(colorref(look.field)),
            });
            let background = colors
                .as_ref()
                .map(|colors| colors.window_brush)
                .unwrap_or_else(|| GetSysColorBrush(COLOR_BTNFACE));
            for (name, procedure, brush) in [
                (FORM_CLASS, window_proc as WNDPROC, background),
                (BITMAP_CLASS, bitmap_proc as WNDPROC, std::ptr::null_mut()),
                (SCROLL_CLASS, scroll_proc as WNDPROC, background),
            ] {
                let class_name = wide(name);
                let class = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    style: 0,
                    lpfnWndProc: procedure,
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: instance,
                    hIcon: std::ptr::null_mut(),
                    hCursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16),
                    hbrBackground: brush,
                    lpszMenuName: std::ptr::null(),
                    lpszClassName: class_name.as_ptr(),
                    hIconSm: std::ptr::null_mut(),
                };
                RegisterClassExW(&class);
            }
            // Segoe UI 9pt is the WinForms default; Unify UI uses its own font.
            let (family, pixels) = match look {
                Some(look) => (look.font_family, look.font_size * scale),
                None => ("Segoe UI", 12.0 * scale),
            };
            let face = wide(family);
            let font = CreateFontW(
                -(pixels.round() as i32),
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                face.as_ptr(),
            );
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.colors = colors;
                state.scale = scale;
            });
            Ok(Self {
                instance,
                font,
                scale,
            })
        }
    }

    fn entry<T>(&self, id: usize, read: impl FnOnce(&Entry) -> T) -> Option<T> {
        STATE.with(|state| state.borrow().controls.get(&id).map(read))
    }

    fn handles(&self, id: usize) -> Option<(HWND, ControlKind, HWND)> {
        self.entry(id, |entry| (entry.hwnd, entry.kind, entry.spin))
    }

    fn window(&self, index: usize) -> Option<HWND> {
        STATE.with(|state| state.borrow().windows.get(&index).copied())
    }

    /// Device rectangle in the window, or in a scroll box's client area
    /// (shifted by how far it is scrolled).
    fn place(&self, rect: Rect, host: Option<usize>) -> (i32, i32, i32, i32) {
        let (x, y, width, height) = self.scaled(rect);
        let offset = host
            .and_then(|host| STATE.with(|state| state.borrow().scrollers.get(&host).map(|s| s.position)))
            .unwrap_or_default();
        (x - offset.0, y - offset.1, width, height)
    }

    fn scaled(&self, rect: Rect) -> (i32, i32, i32, i32) {
        let s = self.scale;
        (
            (rect.x * s).round() as i32,
            (rect.y * s).round() as i32,
            (rect.width * s).round().max(1.0) as i32,
            (rect.height * s).round().max(1.0) as i32,
        )
    }

    fn create_child(
        &self,
        parent: HWND,
        class: &str,
        text: &str,
        style: u32,
        ex_style: u32,
        rect: (i32, i32, i32, i32),
    ) -> HWND {
        let class = wide(class);
        let text = wide(text);
        // SAFETY: valid strings and our window as parent.
        unsafe {
            let hwnd = CreateWindowExW(
                ex_style,
                class.as_ptr(),
                text.as_ptr(),
                WS_CHILD | WS_CLIPSIBLINGS | style,
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                parent,
                std::ptr::null_mut(),
                self.instance,
                std::ptr::null_mut(),
            );
            if !hwnd.is_null() {
                SendMessageW(hwnd, WM_SETFONT, self.font as WPARAM, 1);
            }
            hwnd
        }
    }
}

/// A file picker's edit box and Browse... button inside its rectangle.
fn picker_parts(rect: (i32, i32, i32, i32), scale: f32) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let (x, y, width, height) = rect;
    let button = ((80.0 * scale) as i32).min(width / 2);
    let gap = (6.0 * scale) as i32;
    (
        (x, y, (width - button - gap).max(1), height),
        (x + width - button, y, button, height),
    )
}

fn window_text(hwnd: HWND) -> String {
    // SAFETY: the buffer is sized from GetWindowTextLengthW.
    unsafe {
        let length = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut buffer = vec![0u16; length + 1];
        let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32).max(0);
        String::from_utf16_lossy(&buffer[..copied as usize])
    }
}

impl Backend for Win32Backend {
    fn add_window(&self, index: usize, form: &Form) -> Result<(), String> {
        let style = if form.resizable {
            WS_OVERLAPPEDWINDOW
        } else {
            WS_FIXED_WINDOW
        } | WS_CLIPCHILDREN;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: (form.width * self.scale).round() as i32,
            bottom: (form.height * self.scale).round() as i32,
        };
        let class_name = wide(FORM_CLASS);
        let title = wide(&form.title);
        // Dialogs are owned by the main window: they stay above it and
        // close with it.
        let owner = if index == 0 { std::ptr::null_mut() } else { main_window() };
        // SAFETY: valid strings; a top-level window of our registered class.
        let window = unsafe {
            AdjustWindowRectEx(&mut rect, style, 0, 0);
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                owner,
                std::ptr::null_mut(),
                self.instance,
                std::ptr::null_mut(),
            )
        };
        if window.is_null() {
            return Err(format!("Windows could not create window {:?}", form.title));
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.windows.insert(index, window);
            state.window_index.insert(window as usize, index);
        });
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
        let Some(hwnd) = self.window(index) else {
            return;
        };
        // SAFETY: our own windows.
        unsafe {
            if modal {
                STATE.with(|state| state.borrow_mut().modal = Some(index));
                EnableWindow(main_window(), 0);
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
    }

    fn set_title(&self, index: usize, title: &str) {
        if let Some(hwnd) = self.window(index) {
            let title = wide(title);
            // SAFETY: valid window and string.
            unsafe { SetWindowTextW(hwnd, title.as_ptr()) };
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
        let mut parent = self
            .window(window)
            .ok_or_else(|| format!("window {window} does not exist"))?;
        if let Some(host) = host {
            parent = self.handles(host).ok_or("its scroll box does not exist")?.0;
        }
        let s = self.scale;
        let rect = self.place(rect, host);
        let visible = if control.visible { WS_VISIBLE } else { 0 };
        let mut spin = std::ptr::null_mut();
        let child = |class: &str, text: &str, style: u32, ex_style: u32, at| {
            self.create_child(parent, class, text, style, ex_style, at)
        };
        let hwnd = match control.kind {
            ControlKind::Label => {
                let center = if control.height <= 30.0 { SS_CENTERIMAGE } else { 0 };
                child("STATIC", &control.text, visible | center, 0, rect)
            }
            ControlKind::Button => child("BUTTON", &control.text, visible | WS_TABSTOP, 0, rect),
            ControlKind::TextBox => child(
                "EDIT",
                &control.text,
                visible | WS_TABSTOP | ES_AUTOHSCROLL,
                WS_EX_CLIENTEDGE,
                rect,
            ),
            ControlKind::TextArea => child(
                "EDIT",
                &control.text.replace('\n', "\r\n"),
                visible | WS_TABSTOP | WS_VSCROLL | ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN,
                WS_EX_CLIENTEDGE,
                rect,
            ),
            ControlKind::CheckBox => child(
                "BUTTON",
                &control.text,
                visible | WS_TABSTOP | BS_AUTOCHECKBOX,
                0,
                rect,
            ),
            ControlKind::RadioButton => child(
                "BUTTON",
                &control.text,
                visible | WS_TABSTOP | BS_RADIOBUTTON,
                0,
                rect,
            ),
            ControlKind::ComboBox => {
                // A combo box's height includes its drop-down list.
                let tall = (rect.0, rect.1, rect.2, rect.3 + (200.0 * s) as i32);
                child(
                    "COMBOBOX",
                    "",
                    visible | WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS,
                    0,
                    tall,
                )
            }
            ControlKind::ListBox => child(
                "LISTBOX",
                "",
                visible | WS_TABSTOP | WS_VSCROLL | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT,
                WS_EX_CLIENTEDGE,
                rect,
            ),
            ControlKind::ProgressBar => child("msctls_progress32", "", visible, 0, rect),
            ControlKind::Slider => child(
                "msctls_trackbar32",
                "",
                visible | WS_TABSTOP | TBS_NOTICKS,
                0,
                rect,
            ),
            ControlKind::NumberBox => {
                let edit = child(
                    "EDIT",
                    "",
                    visible | WS_TABSTOP | ES_NUMBER | ES_AUTOHSCROLL,
                    WS_EX_CLIENTEDGE,
                    rect,
                );
                // Attached up-down arrows keep the edit's text in sync.
                spin = child(
                    "msctls_updown32",
                    "",
                    visible | UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_ARROWKEYS | UDS_NOTHOUSANDS,
                    0,
                    (0, 0, 0, 0),
                );
                // SAFETY: both windows were just created.
                unsafe { SendMessageW(spin, 0x0469 /* UDM_SETBUDDY */, edit as WPARAM, 0) };
                edit
            }
            ControlKind::GroupBox => child("BUTTON", &control.text, visible | BS_GROUPBOX, 0, rect),
            ControlKind::Panel => {
                let frame = if control.border { SS_ETCHEDFRAME } else { 0 };
                child("STATIC", "", visible | frame, 0, rect)
            }
            ControlKind::Image | ControlKind::Canvas => child(BITMAP_CLASS, "", visible, 0, rect),
            ControlKind::ScrollBox => {
                let edge = if control.border { WS_EX_CLIENTEDGE } else { 0 };
                child(SCROLL_CLASS, "", visible | WS_CLIPCHILDREN | WS_VSCROLL | WS_HSCROLL, edge, rect)
            }
            ControlKind::FilePicker => {
                let (field, button) = picker_parts(rect, s);
                spin = child("BUTTON", "Browse...", visible | WS_TABSTOP, 0, button);
                child("EDIT", &control.text, visible | WS_TABSTOP | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, field)
            }
        };
        if hwnd.is_null() {
            return Err(format!("Windows could not create control {:?}", control.name));
        }
        if control.kind.is_container() {
            // Containers sit behind the controls drawn on them.
            // SAFETY: our own child window.
            unsafe {
                SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        STATE.with(|state| {
            let mut state = state.borrow_mut();
            state.by_hwnd.insert(hwnd as usize, id);
            if !spin.is_null() {
                state.by_hwnd.insert(spin as usize, id);
            }
            state.controls.insert(
                id,
                Entry {
                    hwnd,
                    kind: control.kind,
                    spin,
                    host,
                },
            );
            if control.kind == ControlKind::ScrollBox {
                state.scrollers.insert(id, Scroller::default());
            }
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
        Ok(())
    }

    fn remove(&self, id: usize) {
        let entry = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let entry = state.controls.remove(&id)?;
            state.by_hwnd.remove(&(entry.hwnd as usize));
            state.by_hwnd.remove(&(entry.spin as usize));
            state.pictures.remove(&id);
            state.scrollers.remove(&id);
            Some(entry)
        });
        if let Some(entry) = entry {
            // SAFETY: our own child windows.
            unsafe {
                if !entry.spin.is_null() {
                    DestroyWindow(entry.spin);
                }
                DestroyWindow(entry.hwnd);
            }
        }
    }

    fn set_rect(&self, id: usize, rect: Rect) {
        let Some((hwnd, kind, spin)) = self.handles(id) else {
            return;
        };
        let host = self.entry(id, |entry| entry.host).flatten();
        let (x, y, width, mut height) = self.place(rect, host);
        if kind == ControlKind::ComboBox {
            height += (200.0 * self.scale) as i32;
        }
        if kind == ControlKind::FilePicker {
            let (field, button) = picker_parts((x, y, width, height), self.scale);
            // SAFETY: our own child windows.
            unsafe {
                SetWindowPos(hwnd, std::ptr::null_mut(), field.0, field.1, field.2, field.3, SWP_NOZORDER | SWP_NOACTIVATE);
                SetWindowPos(spin, std::ptr::null_mut(), button.0, button.1, button.2, button.3, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return;
        }
        // SAFETY: our own child windows.
        unsafe {
            SetWindowPos(hwnd, std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
            if kind == ControlKind::ScrollBox {
                update_scroll_bars(id, hwnd);
            }
            if !spin.is_null() {
                // Re-attaching moves the arrows to the edit's new edge.
                SendMessageW(spin, 0x0469 /* UDM_SETBUDDY */, hwnd as WPARAM, 0);
            }
        }
    }

    fn set_content_size(&self, id: usize, width: f32, height: f32) {
        let Some((hwnd, ..)) = self.handles(id) else {
            return;
        };
        let size = ((width * self.scale).round() as i32, (height * self.scale).round() as i32);
        STATE.with(|state| {
            if let Some(scroller) = state.borrow_mut().scrollers.get_mut(&id) {
                scroller.content = size;
            }
        });
        update_scroll_bars(id, hwnd);
    }

    fn set_image(&self, id: usize, image: &Bitmap) {
        let Some((hwnd, _, _)) = self.handles(id) else {
            return;
        };
        // GDI ignores alpha here, so blend onto the window color now.
        let background = STATE.with(|state| {
            state
                .borrow()
                .colors
                .as_ref()
                .map(|colors| colors.window)
                // SAFETY: plain call.
                .unwrap_or_else(|| unsafe { GetSysColor(COLOR_BTNFACE) })
        });
        let back = [
            (background & 0xff) as u32,
            ((background >> 8) & 0xff) as u32,
            ((background >> 16) & 0xff) as u32,
        ];
        let mut bgra = Vec::with_capacity(image.rgba.len());
        for pixel in image.rgba.chunks_exact(4) {
            let alpha = pixel[3] as u32;
            let mix = |channel: usize| ((pixel[channel] as u32 * alpha + back[channel] * (255 - alpha)) / 255) as u8;
            bgra.extend_from_slice(&[mix(2), mix(1), mix(0), 255]);
        }
        STATE.with(|state| {
            state.borrow_mut().pictures.insert(
                id,
                Picture {
                    width: image.width as i32,
                    height: image.height as i32,
                    bgra,
                },
            )
        });
        // SAFETY: repaint our own control.
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }

    fn set_text(&self, id: usize, text: &str) {
        let Some((hwnd, kind, _)) = self.handles(id) else {
            return;
        };
        if !kind.has_text() && kind != ControlKind::NumberBox {
            return;
        }
        let text = if kind == ControlKind::TextArea {
            text.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            text.to_string()
        };
        let _quiet = Quiet::new();
        let text = wide(&text);
        // SAFETY: valid window and string.
        unsafe { SetWindowTextW(hwnd, text.as_ptr()) };
    }

    fn text(&self, id: usize) -> String {
        let Some((hwnd, kind, _)) = self.handles(id) else {
            return String::new();
        };
        match kind {
            ControlKind::ProgressBar | ControlKind::Slider => {
                self.number(id, Prop::Value).to_string()
            }
            ControlKind::Image | ControlKind::Canvas | ControlKind::Panel | ControlKind::ScrollBox => String::new(),
            _ => window_text(hwnd).replace("\r\n", "\n"),
        }
    }

    fn set_number(&self, id: usize, prop: Prop, value: f64) {
        let Some((hwnd, kind, spin)) = self.handles(id) else {
            return;
        };
        let _quiet = Quiet::new();
        let number = value.round() as i32;
        // SAFETY: messages documented for these control classes.
        unsafe {
            match prop {
                Prop::Enabled => {
                    EnableWindow(hwnd, (value != 0.0) as i32);
                    if !spin.is_null() {
                        EnableWindow(spin, (value != 0.0) as i32);
                    }
                }
                Prop::Visible => {
                    let command = if value != 0.0 { SW_SHOW } else { SW_HIDE };
                    ShowWindow(hwnd, command);
                    if !spin.is_null() {
                        ShowWindow(spin, command);
                    }
                }
                Prop::Checked if kind.has_checked() => {
                    SendMessageW(hwnd, BM_SETCHECK, (value != 0.0) as WPARAM, 0);
                }
                Prop::ScrollX | Prop::ScrollY if kind == ControlKind::ScrollBox => {
                    let position = STATE.with(|state| {
                        state.borrow().scrollers.get(&id).map(|s| s.position).unwrap_or_default()
                    });
                    let device = (value * self.scale as f64).round() as i32;
                    let target = if prop == Prop::ScrollX {
                        (device, position.1)
                    } else {
                        (position.0, device)
                    };
                    scroll_box_to(id, hwnd, target);
                }
                Prop::Selected => match kind {
                    ControlKind::ComboBox => {
                        SendMessageW(hwnd, CB_SETCURSEL, number as isize as WPARAM, 0);
                    }
                    ControlKind::ListBox => {
                        SendMessageW(hwnd, LB_SETCURSEL, number as isize as WPARAM, 0);
                    }
                    _ => {}
                },
                Prop::Value | Prop::Min | Prop::Max => {
                    let (min, max) = (
                        self.number(id, Prop::Min) as i32,
                        self.number(id, Prop::Max) as i32,
                    );
                    match (kind, prop) {
                        (ControlKind::ProgressBar, Prop::Value) => {
                            SendMessageW(hwnd, PBM_SETPOS, number as WPARAM, 0);
                        }
                        (ControlKind::ProgressBar, Prop::Min) => {
                            SendMessageW(hwnd, PBM_SETRANGE32, number as WPARAM, max as LPARAM);
                        }
                        (ControlKind::ProgressBar, _) => {
                            SendMessageW(hwnd, PBM_SETRANGE32, min as WPARAM, number as LPARAM);
                        }
                        (ControlKind::Slider, Prop::Value) => {
                            SendMessageW(hwnd, TBM_SETPOS, 1, number as LPARAM);
                        }
                        (ControlKind::Slider, Prop::Min) => {
                            SendMessageW(hwnd, TBM_SETRANGEMIN, 1, number as LPARAM);
                        }
                        (ControlKind::Slider, _) => {
                            SendMessageW(hwnd, TBM_SETRANGEMAX, 1, number as LPARAM);
                        }
                        (ControlKind::NumberBox, Prop::Value) => {
                            SendMessageW(spin, UDM_SETPOS32, 0, number as LPARAM);
                        }
                        (ControlKind::NumberBox, Prop::Min) => {
                            SendMessageW(spin, UDM_SETRANGE32, number as WPARAM, max as LPARAM);
                        }
                        (ControlKind::NumberBox, _) => {
                            SendMessageW(spin, UDM_SETRANGE32, min as WPARAM, number as LPARAM);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn number(&self, id: usize, prop: Prop) -> f64 {
        let Some((hwnd, kind, spin)) = self.handles(id) else {
            return 0.0;
        };
        // SAFETY: messages documented for these control classes.
        unsafe {
            match prop {
                Prop::Enabled => (IsWindowEnabled(hwnd) != 0) as i32 as f64,
                Prop::Visible => (IsWindowVisible(hwnd) != 0) as i32 as f64,
                Prop::ScrollX | Prop::ScrollY if kind == ControlKind::ScrollBox => {
                    let position = STATE.with(|state| {
                        state.borrow().scrollers.get(&id).map(|s| s.position).unwrap_or_default()
                    });
                    let device = if prop == Prop::ScrollX { position.0 } else { position.1 };
                    (device as f64 / self.scale as f64).round()
                }
                Prop::Checked if kind.has_checked() => {
                    (SendMessageW(hwnd, BM_GETCHECK, 0, 0) == 1) as i32 as f64
                }
                Prop::Selected => match kind {
                    ControlKind::ComboBox => SendMessageW(hwnd, CB_GETCURSEL, 0, 0) as i32 as f64,
                    ControlKind::ListBox => SendMessageW(hwnd, LB_GETCURSEL, 0, 0) as i32 as f64,
                    _ => -1.0,
                },
                Prop::Value => match kind {
                    ControlKind::ProgressBar => SendMessageW(hwnd, PBM_GETPOS, 0, 0) as i32 as f64,
                    ControlKind::Slider => SendMessageW(hwnd, TBM_GETPOS, 0, 0) as i32 as f64,
                    ControlKind::NumberBox => {
                        SendMessageW(spin, UDM_GETPOS32, 0, 0) as i32 as f64
                    }
                    _ => 0.0,
                },
                Prop::Min | Prop::Max => {
                    let low = prop == Prop::Min;
                    match kind {
                        ControlKind::ProgressBar => {
                            SendMessageW(hwnd, PBM_GETRANGE, low as WPARAM, 0) as i32 as f64
                        }
                        ControlKind::Slider => SendMessageW(
                            hwnd,
                            if low { TBM_GETRANGEMIN } else { TBM_GETRANGEMAX },
                            0,
                            0,
                        ) as i32 as f64,
                        ControlKind::NumberBox => {
                            let (mut min, mut max) = (0i32, 0i32);
                            SendMessageW(
                                spin,
                                UDM_GETRANGE32,
                                &mut min as *mut i32 as WPARAM,
                                &mut max as *mut i32 as LPARAM,
                            );
                            if low { min as f64 } else { max as f64 }
                        }
                        _ => 0.0,
                    }
                }
                _ => 0.0,
            }
        }
    }

    fn set_items(&self, id: usize, items: &[String]) {
        let Some((hwnd, kind, _)) = self.handles(id) else {
            return;
        };
        let (reset, add) = match kind {
            ControlKind::ComboBox => (CB_RESETCONTENT, CB_ADDSTRING),
            ControlKind::ListBox => (LB_RESETCONTENT, LB_ADDSTRING),
            _ => return,
        };
        let _quiet = Quiet::new();
        // SAFETY: valid window; each string lives for its SendMessageW call.
        unsafe {
            SendMessageW(hwnd, reset, 0, 0);
            for item in items {
                let item = wide(item);
                SendMessageW(hwnd, add, 0, item.as_ptr() as LPARAM);
            }
        }
    }

    fn click(&self, id: usize) {
        if let Some((hwnd, kind, _)) = self.handles(id)
            && matches!(
                kind,
                ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton
            )
        {
            // SAFETY: valid button window.
            unsafe { SendMessageW(hwnd, BM_CLICK, 0, 0) };
        }
    }

    fn message_box(&self, title: &str, text: &str) {
        let (title, text) = (wide(title), wide(text));
        // SAFETY: valid strings; modal to the active (or main) window.
        unsafe {
            let mut owner = GetActiveWindow();
            if owner.is_null() {
                owner = main_window();
            }
            MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_ICONINFORMATION)
        };
    }

    fn confirm(&self, title: &str, text: &str) -> bool {
        const MB_YESNO: u32 = 0x4;
        const MB_ICONQUESTION: u32 = 0x20;
        const IDYES: i32 = 6;
        let (title, text) = (wide(title), wide(text));
        // SAFETY: valid strings; modal to the active (or main) window.
        unsafe {
            let mut owner = GetActiveWindow();
            if owner.is_null() {
                owner = main_window();
            }
            MessageBoxW(owner, text.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES
        }
    }

    fn pick_color(&self, _title: &str, initial: [u8; 4]) -> Option<[u8; 4]> {
        thread_local! {
            /// The dialog's 16 custom colors, kept between uses like WinForms.
            static CUSTOM: RefCell<[u32; 16]> = const { RefCell::new([0x00ff_ffff; 16]) };
        }
        const CC_RGBINIT: u32 = 0x1;
        const CC_FULLOPEN: u32 = 0x2;
        CUSTOM.with(|custom| {
            let mut custom = custom.borrow_mut();
            // SAFETY: plain calls; the struct and custom colors outlive the dialog.
            unsafe {
                let mut owner = GetActiveWindow();
                if owner.is_null() {
                    owner = main_window();
                }
                let mut choose = CHOOSECOLORW {
                    lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                    hwndOwner: owner,
                    hInstance: std::ptr::null_mut(),
                    rgbResult: colorref(initial),
                    lpCustColors: custom.as_mut_ptr(),
                    Flags: CC_RGBINIT | CC_FULLOPEN,
                    lCustData: 0,
                    lpfnHook: std::ptr::null(),
                    lpTemplateName: std::ptr::null(),
                };
                if ChooseColorW(&mut choose) == 0 {
                    return None;
                }
                let rgb = choose.rgbResult;
                Some([(rgb & 0xff) as u8, ((rgb >> 8) & 0xff) as u8, ((rgb >> 16) & 0xff) as u8, 255])
            }
        })
    }

    fn snapshot(&self, index: usize, path: &Path) -> Result<(), String> {
        let window = self.window(index).ok_or("no such window")?;
        // SAFETY: GDI capture of our own window, shown off-screen so it paints.
        unsafe {
            SetWindowPos(
                window,
                std::ptr::null_mut(),
                -32000,
                -32000,
                0,
                0,
                SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            ShowWindow(window, SW_SHOWNOACTIVATE);
            UpdateWindow(window);
            let mut rect = RECT::default();
            GetClientRect(window, &mut rect);
            let (width, height) = (rect.right.max(1), rect.bottom.max(1));
            let screen = GetDC(window);
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap);
            PrintWindow(window, memory, PW_CLIENTONLY | PW_RENDERFULLCONTENT);
            let mut info = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            SelectObject(memory, previous);
            GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                pixels.as_mut_ptr().cast(),
                &mut info,
                0,
            );
            DeleteObject(bitmap);
            DeleteDC(memory);
            ReleaseDC(window, screen);
            ShowWindow(window, SW_HIDE);
            for pixel in pixels.chunks_exact_mut(4) {
                pixel.swap(0, 2);
                pixel[3] = 255;
            }
            image::RgbaImage::from_raw(width as u32, height as u32, pixels)
                .ok_or("capture size mismatch")?
                .save(path)
                .map_err(|error| format!("could not write {}: {error}", path.display()))
        }
    }

    fn run(&self, sink: EventSink) -> Result<(), String> {
        let window = main_window();
        if window.is_null() {
            return Err("the main window was not created".into());
        }
        STATE.with(|state| state.borrow_mut().sink = Some(sink));
        // SAFETY: standard Win32 message loop on our own windows.
        unsafe {
            SetTimer(window, TIMER_ID, TICK_MS, std::ptr::null());
            ShowWindow(window, SW_SHOW);
            UpdateWindow(window);
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                // Tab/Shift+Tab focus movement within whichever form has it.
                let root = if message.hwnd.is_null() {
                    window
                } else {
                    GetAncestor(message.hwnd, GA_ROOT)
                };
                if IsDialogMessageW(root, &mut message) == 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
        }
        STATE.with(|state| state.borrow_mut().sink = None);
        Ok(())
    }

    fn quit(&self) {
        // SAFETY: posting to our own window.
        unsafe { PostMessageW(main_window(), WM_CLOSE, 0, 0) };
    }
}
