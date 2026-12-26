//! Windows backend: Win32 common controls (the controls WinForms wraps),
//! with visual styles enabled through an activation context exactly like
//! WinForms' `Application.EnableVisualStyles()`.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

mod data;
mod ffi;
mod input;
mod looks;
mod menus;

use super::bitmap::Bitmap;
use super::form::{Align, Column, Control, ControlKind, Form, Look, WindowState};
use super::menu::Entry as MenuEntry;
use super::{Backend, Event, EventKind, EventSink, Frame, Prop, Rect, TICK_CONTROL, TICK_MS, TRAY_CONTROL, Tray};
use ffi::*;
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
#[derive(Default, Clone, Copy)]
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
    fn KillTimer(hwnd: HWND, id: usize) -> i32;
    fn LoadIconW(instance: HANDLE, name: *const u16) -> HANDLE;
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
const UDS_ALIGNRIGHT: u32 = 0x4;
const UDS_ARROWKEYS: u32 = 0x20;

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
const ICC_LINK_CLASS: u32 = 0x8000;
const ACTCTX_FLAG_RESOURCE_NAME_VALID: u32 = 0x8;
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

const WM_ACTIVATE: u32 = 0x0006;
const WM_SETCURSOR: u32 = 0x0020;
const WM_GETMINMAXINFO: u32 = 0x0024;
const WM_DRAWITEM: u32 = 0x002B;
const WM_NOTIFY: u32 = 0x004E;
const WM_KEYDOWN: u32 = 0x0100;
const WM_KEYUP: u32 = 0x0101;
const WM_SYSKEYDOWN: u32 = 0x0104;
const WM_SYSKEYUP: u32 = 0x0105;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_DROPFILES: u32 = 0x0233;
/// Ours: events that waited for a control to finish, and forms.quit().
const WM_POSTED: u32 = 0x8001;
const WM_TRAY: u32 = 0x8002;
const WM_QUIT_APP: u32 = 0x8003;
const LB_SETSEL: u32 = 0x0185;
const LBS_EXTENDEDSEL: u32 = 0x0800;
const CBS_DROPDOWN: u32 = 2;
const CBN_EDITCHANGE: u32 = 5;
const BN_DOUBLECLICKED: u32 = 5;
const SWP_FRAMECHANGED: u32 = 0x20;
const WS_POPUP: u32 = 0x8000_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;
const SS_NOTIFY: u32 = 0x100;
const ES_ALIGN: u32 = 0x3;
const CS_DBLCLKS: u32 = 0x8;

const NOTIFY_TIMER: usize = 2;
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
    extra: Extra,
}

/// What some controls need besides their window. Handles are kept as numbers.
#[derive(Default)]
struct Extra {
    color: Option<u32>,
    background: Option<u32>,
    /// A brush of the background color.
    brush: usize,
    font: usize,
    /// The font is this control's own, not the app's.
    own_font: bool,
    icon: usize,
    icon_size: (i32, i32),
    cursor: usize,
    /// It sits on a page of a tabs control.
    on_page: bool,
    /// Toolbar buttons have no border until the mouse is over them.
    flat: bool,
    /// A switch or a toolbar button is on.
    on: bool,
    vertical: bool,
    editable: bool,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    decimals: usize,
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
    /// Tree items in the order of the control's `items`.
    tree: Vec<isize>,
    /// The date or time last seen.
    shown: String,
    tooltip: Vec<u16>,
}

/// What windows need besides their handle.
#[derive(Default)]
struct WindowExtra {
    menu: usize,
    commands: Vec<MenuEntry>,
    /// Smallest and largest contents, in form pixels; 0 for no limit.
    limits: [f32; 4],
    tooltips: usize,
    /// How the window was before it filled the screen.
    windowed: Option<(u32, RECT, bool)>,
    /// A state asked for before the window was shown.
    pending: Option<WindowState>,
    /// The control that had the keyboard when another window took it.
    focus: usize,
    icons: Vec<usize>,
}

struct TrayIcon {
    icon: usize,
    tooltip: String,
    menu: Vec<MenuEntry>,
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
    extras: HashMap<usize, WindowExtra>,
    tray: Option<TrayIcon>,
    /// Events to report once the current message is done.
    posted: Vec<Event>,
    /// What the left mouse button was pressed on, until it is let go.
    down: Option<input::Target>,
    hover: Option<usize>,
    focus: Option<usize>,
    editing: Option<data::Editing>,
    /// The script hid the main window before the app ran.
    start_hidden: bool,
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

/// Report an event; false when a script cancelled it.
fn send(event: Event) -> bool {
    if QUIET.with(Cell::get) {
        return true;
    }
    let sink = STATE.with(|state| state.borrow().sink.clone());
    sink.is_none_or(|sink| sink(event))
}

/// Report an event after the current message, when it is safe for a handler
/// to remove the control.
fn post(event: Event) {
    if QUIET.with(Cell::get) {
        return;
    }
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        // Lists tell of a new selection in several steps.
        let told = state.posted.iter().any(|before| {
            event.kind == EventKind::Change && before.kind == event.kind && before.control == event.control
        });
        if !told {
            state.posted.push(event);
        }
    });
    // SAFETY: a message to our own window.
    unsafe { PostMessageW(main_window(), WM_POSTED, 0, 0) };
}

fn send_posted() {
    for event in STATE.with(|state| std::mem::take(&mut state.borrow_mut().posted)) {
        send(event);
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

/// The size of a window's contents, in device pixels.
fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut client = RECT::default();
    // SAFETY: plain call.
    unsafe { GetClientRect(hwnd, &mut client) };
    (client.right, client.bottom)
}

/// The size a window needs for contents of `width` by `height`.
fn outer_size(hwnd: HWND, width: i32, height: i32) -> (i32, i32) {
    let menu = STATE.with(|state| {
        let state = state.borrow();
        let index = state.window_index.get(&(hwnd as usize));
        index.and_then(|index| state.extras.get(index)).is_some_and(|extra| extra.menu != 0)
    });
    let mut rect = RECT { left: 0, top: 0, right: width, bottom: height };
    // SAFETY: a valid rectangle.
    unsafe { AdjustWindowRectEx(&mut rect, looks::style(hwnd), menu as i32, 0) };
    (rect.right - rect.left, rect.bottom - rect.top)
}

fn resize_client(hwnd: HWND, width: i32, height: i32) {
    let (width, height) = outer_size(hwnd, width, height);
    let flags = SWP_NOZORDER | SWP_NOMOVE | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // SAFETY: our own window.
    unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, width, height, flags) };
}

/// WM_GETMINMAXINFO.
fn limit_size(hwnd: HWND, info: &mut MINMAXINFO) {
    let Some((limits, scale)) = STATE.with(|state| {
        let state = state.borrow();
        let index = state.window_index.get(&(hwnd as usize))?;
        Some((state.extras.get(index)?.limits, state.scale))
    }) else {
        return;
    };
    let size = |size: f32| (size * scale).round() as i32;
    let (least, most) = (
        outer_size(hwnd, size(limits[0]), size(limits[1])),
        outer_size(hwnd, size(limits[2]), size(limits[3])),
    );
    if limits[0] > 0.0 {
        info.min_track.x = info.min_track.x.max(least.0);
    }
    if limits[1] > 0.0 {
        info.min_track.y = info.min_track.y.max(least.1);
    }
    if limits[2] > 0.0 {
        info.max_track.x = most.0;
        info.max_size.x = info.max_size.x.min(most.0);
    }
    if limits[3] > 0.0 {
        info.max_track.y = most.1;
        info.max_size.y = info.max_size.y.min(most.1);
    }
}

/// Windows forgets which control had the keyboard when the user switches to
/// another window and back.
fn activated(hwnd: HWND, active: bool) {
    let index = STATE.with(|state| state.borrow().window_index.get(&(hwnd as usize)).copied());
    let Some(index) = index else {
        return;
    };
    // A tree selects its first item when it gets the keyboard.
    let _quiet = Quiet::new();
    // SAFETY: plain calls on our own windows.
    unsafe {
        if !active {
            let focus = GetFocus();
            STATE.with(|state| {
                if let Some(extra) = state.borrow_mut().extras.get_mut(&index) {
                    extra.focus = focus as usize;
                }
            });
            return;
        }
        let before = STATE.with(|state| state.borrow().extras.get(&index).map_or(0, |extra| extra.focus)) as HWND;
        let known = input::target_of(before).is_some_and(|target| !target.window);
        if known && GetAncestor(before, GA_ROOT) == hwnd && IsWindowVisible(before) != 0 {
            SetFocus(before);
        } else {
            let first = GetNextDlgTabItem(hwnd, std::ptr::null_mut(), 0);
            SetFocus(if first.is_null() { hwnd } else { first });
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
            if lparam == 0 && menus::chosen(hwnd, (wparam & 0xffff) as u32) {
                return Some(0);
            }
            let kind = STATE.with(|state| {
                let state = state.borrow();
                let id = state.by_hwnd.get(&(control as usize))?;
                state.controls.get(id).map(|entry| entry.kind)
            });
            match (kind, code) {
                // Buttons drawn by us call a quick second click a double click.
                (Some(ControlKind::Button), BN_CLICKED | BN_DOUBLECLICKED)
                | (Some(ControlKind::CheckBox | ControlKind::RadioButton | ControlKind::Link), BN_CLICKED) => {
                    emit(control, EventKind::Click);
                }
                (Some(ControlKind::Toggle), BN_CLICKED | BN_DOUBLECLICKED) => {
                    STATE.with(|state| {
                        let mut state = state.borrow_mut();
                        let id = state.by_hwnd.get(&(control as usize)).copied();
                        if let Some(entry) = id.and_then(|id| state.controls.get_mut(&id)) {
                            entry.extra.on = !entry.extra.on;
                        }
                    });
                    looks::repaint(control);
                    emit(control, EventKind::Click);
                }
                (
                    Some(ControlKind::TextBox | ControlKind::TextArea | ControlKind::NumberBox),
                    EN_CHANGE,
                ) => emit(control, EventKind::Change),
                // The text of an editable box follows the choice only later.
                (Some(ControlKind::ComboBox), CBN_SELCHANGE | CBN_EDITCHANGE) => {
                    if let Some(target) = input::target_of(control) {
                        post(Event::new(target.id, EventKind::Change));
                    }
                }
                (Some(ControlKind::ListBox), LBN_SELCHANGE) => emit(control, EventKind::Change),
                // Browse... (the runtime shows the dialog) and typing a path.
                (Some(ControlKind::FilePicker), BN_CLICKED) => emit(control, EventKind::Click),
                (Some(ControlKind::FilePicker), EN_CHANGE) => emit(control, EventKind::Change),
                _ => {}
            }
            Some(0)
        }
        WM_HSCROLL | WM_VSCROLL if lparam != 0 => {
            // Number boxes tell of their arrows with UDN_DELTAPOS.
            if input::target_of(lparam as HWND).and_then(|target| input::kind_of(target.id)) == Some(ControlKind::Slider) {
                emit(lparam as HWND, EventKind::Change);
            }
            Some(0)
        }
        WM_NOTIFY => data::notified(lparam),
        WM_DRAWITEM => {
            // SAFETY: Windows passes a DRAWITEMSTRUCT.
            looks::draw_item(unsafe { &*(lparam as *const DRAWITEMSTRUCT) }).then_some(1)
        }
        WM_SETCURSOR if lparam & 0xffff == 1 => input::set_cursor(wparam as HWND).then_some(1),
        WM_GETMINMAXINFO => {
            // SAFETY: Windows passes a MINMAXINFO.
            limit_size(hwnd, unsafe { &mut *(lparam as *mut MINMAXINFO) });
            None
        }
        WM_ACTIVATE => {
            activated(hwnd, wparam & 0xffff != 0);
            Some(0)
        }
        // Not when it was minimized.
        WM_SIZE if wparam != 1 => {
            let found = STATE.with(|state| {
                let state = state.borrow();
                Some((*state.window_index.get(&(hwnd as usize))?, state.scale.max(1.0) as f64))
            });
            if let Some((index, scale)) = found {
                let (width, height) = client_size(hwnd);
                send(Event::window(index, EventKind::Resize).at(width as f64 / scale, height as f64 / scale));
            }
            Some(0)
        }
        WM_DROPFILES => {
            input::dropped(hwnd, wparam as HANDLE);
            Some(0)
        }
        WM_POSTED => {
            send_posted();
            Some(0)
        }
        WM_TRAY => {
            menus::tray_event(hwnd, (lparam & 0xffff) as u32);
            Some(0)
        }
        WM_TIMER if wparam == NOTIFY_TIMER => {
            menus::end_notification(hwnd);
            Some(0)
        }
        WM_TIMER if wparam == TIMER_ID => {
            input::check_hover();
            if let Some(sink) = STATE.with(|state| state.borrow().sink.clone()) {
                sink(Event::new(TICK_CONTROL, EventKind::Tick));
            }
            Some(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let field = matches!(message, WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX);
            let (text, back, brush) = looks::paint_colors(lparam as HWND, field)?;
            let dc = wparam as HANDLE;
            // SAFETY: `dc` is the device context Windows passed in.
            unsafe {
                SetTextColor(dc, text);
                SetBkColor(dc, back);
            }
            Some(brush as LRESULT)
        }
        WM_CLOSE => {
            let index = STATE.with(|state| state.borrow().window_index.get(&(hwnd as usize)).copied());
            if !send(Event::window(index.unwrap_or(0), EventKind::Closing)) {
                return Some(0);
            }
            match index {
                Some(0) | None => {
                    send(Event::window(0, EventKind::Close));
                    // SAFETY: our own top-level window.
                    unsafe { DestroyWindow(hwnd) };
                }
                // Closing a dialog hides it so the script can open it again.
                Some(index) => {
                    hide_window(index);
                    send(Event::window(index, EventKind::Close));
                }
            }
            Some(0)
        }
        // forms.quit() asks nobody whether the window may close.
        WM_QUIT_APP => {
            send(Event::window(0, EventKind::Close));
            // SAFETY: our own top-level window.
            unsafe { DestroyWindow(hwnd) };
            Some(0)
        }
        WM_DESTROY => {
            if hwnd == main_window() {
                let _ = menus::set_tray(hwnd, None);
                menus::end_notification(hwnd);
                // SAFETY: plain call.
                unsafe { PostQuitMessage(0) };
            }
            Some(0)
        }
        // Explorer started again and lost the tray.
        _ if message == taskbar_created() => {
            menus::show_tray(main_window(), true);
            None
        }
        _ => None,
    });
    match handled {
        Ok(Some(result)) => result,
        // SAFETY: forwarding the original message.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

fn taskbar_created() -> u32 {
    thread_local! {
        static MESSAGE: u32 = {
            let name = wide("TaskbarCreated");
            // SAFETY: a valid string.
            unsafe { RegisterWindowMessageW(name.as_ptr()) }
        };
    }
    MESSAGE.with(|message| *message)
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
                Some(0)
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
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let id = id?;
                // SAFETY: capture the mouse for our own control.
                unsafe { SetCapture(hwnd) };
                STATE.with(|state| state.borrow_mut().pressed = Some(id));
                let (x, y) = pointer(lparam);
                send(Event::new(id, EventKind::MouseDown).at(x, y));
                Some(0)
            }
            WM_MOUSEMOVE => {
                let id = id?;
                let canvas = STATE.with(|state| {
                    state.borrow().controls.get(&id).map(|entry| entry.kind) == Some(ControlKind::Canvas)
                });
                if canvas {
                    let (x, y) = pointer(lparam);
                    send(Event::new(id, EventKind::MouseMove).at(x, y));
                }
                Some(0)
            }
            WM_LBUTTONUP => {
                let id = id?;
                // SAFETY: plain call.
                unsafe { ReleaseCapture() };
                let pressed = STATE.with(|state| state.borrow_mut().pressed.take()) == Some(id);
                let (x, y) = pointer(lparam);
                send(Event::new(id, EventKind::MouseUp).at(x, y));
                let mut client = RECT::default();
                // SAFETY: our own window.
                unsafe { GetClientRect(hwnd, &mut client) };
                let scale = STATE.with(|state| state.borrow().scale).max(1.0) as f64;
                let inside = x >= 0.0
                    && y >= 0.0
                    && x * scale < client.right as f64
                    && y * scale < client.bottom as f64;
                if pressed && inside {
                    send(Event::new(id, EventKind::Click).at(x, y));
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
    /// The family and size of `font`.
    face: (&'static str, f32),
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
                dwICC: ICC_WIN95_CLASSES | ICC_STANDARD_CLASSES | ICC_LINK_CLASS,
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
                    style: CS_DBLCLKS,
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
            let face = match look {
                Some(look) => (look.font_family, look.font_size),
                None => ("Segoe UI", 12.0),
            };
            let font = looks::font("", face, scale);
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.colors = colors;
                state.scale = scale;
            });
            Ok(Self {
                instance,
                font,
                face,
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

/// What a link control shows: its text, marked as a link.
fn link_text(text: &str) -> String {
    format!("<a>{}</a>", text.replace('&', "&&"))
}

impl Win32Backend {
    fn move_to(&self, hwnd: HWND, x: i32, y: i32, width: i32, height: i32) {
        // SAFETY: our own child window.
        unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, width, height, SWP_NOZORDER | SWP_NOACTIVATE) };
    }

    fn message(&self, hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> isize {
        // SAFETY: callers pass what the message is documented to take, to a
        // window of ours.
        unsafe { SendMessageW(hwnd, message, wparam, lparam) }
    }

    fn change<T>(&self, id: usize, change: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        STATE.with(|state| state.borrow_mut().controls.get_mut(&id).map(change))
    }

    fn color_table(&self, hwnd: HWND, text: u32, back: u32) {
        self.message(hwnd, 0x1024 /* LVM_SETTEXTCOLOR */, 0, text as isize);
        self.message(hwnd, 0x1001 /* LVM_SETBKCOLOR */, 0, back as isize);
        self.message(hwnd, 0x1026 /* LVM_SETTEXTBKCOLOR */, 0, back as isize);
    }

    fn color_tree(&self, hwnd: HWND, text: u32, back: u32) {
        self.message(hwnd, 0x111E /* TVM_SETTEXTCOLOR */, 0, text as isize);
        self.message(hwnd, 0x111D /* TVM_SETBKCOLOR */, 0, back as isize);
    }

    /// Pictures come at twice the size they are shown at.
    fn set_icon(&self, id: usize, hwnd: HWND, image: &Bitmap) {
        let size = |pixels: u32| (pixels as f32 * self.scale / 2.0).round().max(1.0) as u32;
        let (width, height) = (size(image.width), size(image.height));
        let icon = looks::icon(image, width, height);
        let old = self.change(id, |entry| {
            entry.extra.icon_size = (width as i32, height as i32);
            std::mem::replace(&mut entry.extra.icon, icon as usize)
        });
        if window_text(hwnd).is_empty() {
            looks::set_style(hwnd, looks::style(hwnd) | 0x40 /* BS_ICON */);
        }
        self.message(hwnd, 0x00F7 /* BM_SETIMAGE */, 1, icon as isize);
        if let Some(old) = old.filter(|old| *old != 0) {
            // SAFETY: the button uses the new one now.
            unsafe { DestroyIcon(old as HANDLE) };
        }
        looks::update_button(id);
    }

    fn set_colors(&self, id: usize, hwnd: HWND, kind: ControlKind) {
        let Some((color, background)) = self.change(id, |entry| {
            let extra = &mut entry.extra;
            if extra.brush != 0 {
                // SAFETY: our own brush; the control asks for a new one when it paints.
                unsafe { DeleteObject(extra.brush as HANDLE) };
            }
            // SAFETY: plain call.
            extra.brush = extra.background.map_or(0, |color| unsafe { CreateSolidBrush(color) } as usize);
            (extra.color, extra.background)
        }) else {
            return;
        };
        let (text, field) = STATE.with(|state| {
            let state = state.borrow();
            // SAFETY: plain calls.
            let system = unsafe { (GetSysColor(8), GetSysColor(5)) };
            state.colors.as_ref().map_or(system, |colors| (colors.text, colors.field))
        });
        let (shown, back) = (color.unwrap_or(text), background.unwrap_or(field));
        match kind {
            ControlKind::Button | ControlKind::Toggle => looks::update_button(id),
            ControlKind::Table => self.color_table(hwnd, shown, back),
            ControlKind::Tree => self.color_tree(hwnd, shown, back),
            ControlKind::CheckBox | ControlKind::RadioButton | ControlKind::GroupBox | ControlKind::ProgressBar => {
                // Themed ones paint in the theme's colors only.
                let none = [0u16];
                let plain = color.is_some() || kind == ControlKind::ProgressBar;
                let name = if plain { none.as_ptr() } else { std::ptr::null() };
                // SAFETY: our own window and a valid string or null.
                unsafe { SetWindowTheme(hwnd, name, name) };
                if kind == ControlKind::ProgressBar {
                    // CLR_DEFAULT gives the usual colors back.
                    let bar = color.unwrap_or(0xff00_0000);
                    self.message(hwnd, 0x0409 /* PBM_SETBARCOLOR */, 0, bar as isize);
                    self.message(hwnd, 0x2001 /* PBM_SETBKCOLOR */, 0, background.unwrap_or(0xff00_0000) as isize);
                }
            }
            _ => {}
        }
        looks::repaint(hwnd);
    }

    fn set_tooltip(&self, id: usize, hwnd: HWND, text: &str) {
        // SAFETY: plain call.
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        let found = STATE.with(|state| {
            let state = state.borrow();
            let index = *state.window_index.get(&(root as usize))?;
            Some((index, state.extras.get(&index)?.tooltips))
        });
        let Some((index, tooltips)) = found else {
            return;
        };
        let mut tips = tooltips as HWND;
        if tips.is_null() {
            let class = wide("tooltips_class32");
            // SAFETY: a popup owned by our window.
            tips = unsafe {
                CreateWindowExW(
                    0x8, // topmost
                    class.as_ptr(),
                    std::ptr::null(),
                    WS_POPUP | 0x1 | 0x2, // always, and "&" is only a character
                    0,
                    0,
                    0,
                    0,
                    root,
                    std::ptr::null_mut(),
                    self.instance,
                    std::ptr::null_mut(),
                )
            };
            // Long texts wrap.
            self.message(tips, 0x0418 /* TTM_SETMAXTIPWIDTH */, 0, (400.0 * self.scale) as isize);
            STATE.with(|state| {
                if let Some(extra) = state.borrow_mut().extras.get_mut(&index) {
                    extra.tooltips = tips as usize;
                }
            });
        }
        let had = self.entry(id, |entry| !entry.extra.tooltip.is_empty()).unwrap_or_default();
        let text = if text.is_empty() { Vec::new() } else { wide(text) };
        let info = TOOLINFOW {
            size: std::mem::size_of::<TOOLINFOW>() as u32,
            flags: 0x1 | 0x10, // the id is a window, which the tooltip watches
            window: root,
            id: hwnd as usize,
            rect: RECT::default(),
            instance: std::ptr::null_mut(),
            text: text.as_ptr(),
            param: 0,
            reserved: std::ptr::null_mut(),
        };
        let info = &info as *const TOOLINFOW as isize;
        match (had, text.is_empty()) {
            (true, true) => {
                self.message(tips, 0x0433 /* TTM_DELTOOLW */, 0, info);
            }
            (true, false) => {
                self.message(tips, 0x0439 /* TTM_UPDATETIPTEXTW */, 0, info);
            }
            (false, false) => {
                self.message(tips, 0x0432 /* TTM_ADDTOOLW */, 0, info);
            }
            (false, true) => {}
        }
        self.change(id, |entry| entry.extra.tooltip = text);
    }

    /// Give a window the state it was asked for before it was shown.
    fn apply_pending(&self, index: usize) {
        let state = STATE.with(|state| {
            state.borrow_mut().extras.get_mut(&index).and_then(|extra| extra.pending.take())
        });
        if let Some(state) = state {
            self.set_window_state(index, state);
        }
    }

    fn fill_screen(&self, index: usize, hwnd: HWND, fill: bool) {
        let before = STATE.with(|state| {
            state.borrow_mut().extras.get_mut(&index).and_then(|extra| extra.windowed.take())
        });
        let flags = SWP_FRAMECHANGED | SWP_NOZORDER;
        // SAFETY: plain calls on our own window with valid structures.
        unsafe {
            if fill && before.is_none() {
                let style = looks::style(hwnd);
                let maximized = IsZoomed(hwnd) != 0;
                if maximized {
                    ShowWindow(hwnd, 9);
                }
                let mut rect = RECT::default();
                GetWindowRect(hwnd, &mut rect);
                let mut info = MONITORINFO {
                    size: std::mem::size_of::<MONITORINFO>() as u32,
                    ..MONITORINFO::default()
                };
                GetMonitorInfoW(MonitorFromWindow(hwnd, 2), &mut info);
                STATE.with(|state| {
                    if let Some(extra) = state.borrow_mut().extras.get_mut(&index) {
                        extra.windowed = Some((style, rect, maximized));
                    }
                });
                looks::set_style(hwnd, style & !(WS_OVERLAPPEDWINDOW) | WS_POPUP);
                let screen = &info.monitor;
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    screen.left,
                    screen.top,
                    screen.right - screen.left,
                    screen.bottom - screen.top,
                    flags,
                );
            } else if fill {
                STATE.with(|state| {
                    if let Some(extra) = state.borrow_mut().extras.get_mut(&index) {
                        extra.windowed = before;
                    }
                });
            } else if let Some((style, rect, maximized)) = before {
                looks::set_style(hwnd, style | looks::style(hwnd) & WS_VISIBLE);
                let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
                SetWindowPos(hwnd, std::ptr::null_mut(), rect.left, rect.top, width, height, flags);
                if maximized {
                    ShowWindow(hwnd, 3);
                }
            }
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
            state.extras.insert(index, WindowExtra::default());
        });
        // SAFETY: our own new window.
        unsafe { DragAcceptFiles(window, 1) };
        Ok(())
    }

    fn show_window(&self, index: usize, visible: bool, modal: bool) {
        if index == 0 {
            // Before the app runs, this says whether it starts with a window.
            let running = STATE.with(|state| {
                let mut state = state.borrow_mut();
                state.start_hidden = !visible && state.sink.is_none();
                state.sink.is_some()
            });
            if !running {
                return;
            }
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
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, 9 /* SW_RESTORE */);
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
        }
        self.apply_pending(index);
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
        let unplaced = rect;
        let rect = self.place(rect, host);
        let visible = if control.visible { WS_VISIBLE } else { 0 };
        let mut spin = std::ptr::null_mut();
        let child = |class: &str, text: &str, style: u32, ex_style: u32, at| {
            self.create_child(parent, class, text, style, ex_style, at)
        };
        let hwnd = match control.kind {
            ControlKind::Label => {
                let center = if control.height <= 30.0 { SS_CENTERIMAGE } else { 0 };
                child("STATIC", &control.text, visible | center | SS_NOTIFY, 0, rect)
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
                visible
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | ES_MULTILINE
                    | ES_AUTOVSCROLL
                    | ES_WANTRETURN
                    | if control.no_wrap { ES_AUTOHSCROLL | WS_HSCROLL } else { 0 },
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
                    visible
                        | WS_TABSTOP
                        | WS_VSCROLL
                        | CBS_HASSTRINGS
                        | if control.editable { CBS_DROPDOWN | 0x40 /* CBS_AUTOHSCROLL */ } else { CBS_DROPDOWNLIST },
                    0,
                    tall,
                )
            }
            ControlKind::ListBox => child(
                "LISTBOX",
                "",
                visible
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | LBS_NOTIFY
                    | LBS_NOINTEGRALHEIGHT
                    | if control.multi { LBS_EXTENDEDSEL } else { 0 },
                WS_EX_CLIENTEDGE,
                rect,
            ),
            ControlKind::ProgressBar => {
                child("msctls_progress32", "", visible | if control.vertical { 0x4 } else { 0 }, 0, rect)
            }
            ControlKind::Slider => child(
                "msctls_trackbar32",
                "",
                visible | WS_TABSTOP | TBS_NOTICKS | if control.vertical { 0x2 } else { 0 },
                0,
                rect,
            ),
            ControlKind::NumberBox => {
                let edit = child(
                    "EDIT",
                    "",
                    visible | WS_TABSTOP | ES_AUTOHSCROLL,
                    WS_EX_CLIENTEDGE,
                    rect,
                );
                // Arrows attached to the edit; `data::notified` moves the value.
                spin = child(
                    "msctls_updown32",
                    "",
                    visible | UDS_ALIGNRIGHT | UDS_ARROWKEYS,
                    0,
                    (0, 0, 0, 0),
                );
                // SAFETY: both windows were just created.
                unsafe {
                    SendMessageW(spin, UDM_SETRANGE32, -1_000_000_isize as WPARAM, 1_000_000);
                    SendMessageW(spin, 0x0469 /* UDM_SETBUDDY */, edit as WPARAM, 0);
                }
                edit
            }
            ControlKind::GroupBox => child("BUTTON", &control.text, visible | BS_GROUPBOX, 0, rect),
            ControlKind::Panel => {
                let frame = if control.border { SS_ETCHEDFRAME } else { 0 };
                child("STATIC", "", visible | frame | SS_NOTIFY, 0, rect)
            }
            ControlKind::Image | ControlKind::Canvas => child(BITMAP_CLASS, "", visible, 0, rect),
            ControlKind::ScrollBox => {
                let edge = WS_EX_CONTROLPARENT | if control.border { WS_EX_CLIENTEDGE } else { 0 };
                child(SCROLL_CLASS, "", visible | WS_CLIPCHILDREN | WS_VSCROLL | WS_HSCROLL, edge, rect)
            }
            ControlKind::FilePicker => {
                let (field, button) = picker_parts(rect, s);
                spin = child("BUTTON", "Browse...", visible | WS_TABSTOP, 0, button);
                child("EDIT", &control.text, visible | WS_TABSTOP | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, field)
            }
            ControlKind::Tabs => child("SysTabControl32", "", visible | WS_TABSTOP, 0, rect),
            ControlKind::Table => {
                // Rows are kept here and asked for as they are drawn.
                let single = if control.multi { 0 } else { 0x4 };
                child(
                    "SysListView32",
                    "",
                    visible | WS_TABSTOP | 0x1 | 0x8 | 0x1000 | single,
                    WS_EX_CLIENTEDGE,
                    rect,
                )
            }
            ControlKind::Tree => {
                child("SysTreeView32", "", visible | WS_TABSTOP | 0x1 | 0x4 | 0x20, WS_EX_CLIENTEDGE, rect)
            }
            ControlKind::DatePicker => child("SysDateTimePick32", "", visible | WS_TABSTOP, 0, rect),
            ControlKind::TimePicker => child("SysDateTimePick32", "", visible | WS_TABSTOP | 0x9, 0, rect),
            ControlKind::Link => {
                let link = child("SysLink", &link_text(&control.text), visible | WS_TABSTOP, 0, rect);
                // Only the newer common controls have links.
                if link.is_null() {
                    child("BUTTON", &control.text, visible | WS_TABSTOP, 0, rect)
                } else {
                    link
                }
            }
            ControlKind::Separator => child(
                "STATIC",
                "",
                visible | if control.width >= control.height { 0x10 } else { 0x11 },
                0,
                rect,
            ),
            ControlKind::Toggle => child("BUTTON", &control.text, visible | WS_TABSTOP | 0xB, 0, rect),
            // The runtime makes these of other controls.
            ControlKind::Split | ControlKind::ColorButton => {
                return Err(format!("{:?} has no window of its own", control.kind));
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
                    extra: Extra {
                        font: self.font as usize,
                        on: control.checked,
                        vertical: control.vertical,
                        min: control.min,
                        max: control.max,
                        value: control.value,
                        step: if control.step > 0.0 { control.step } else { 1.0 },
                        decimals: control.decimals as usize,
                        ..Extra::default()
                    },
                },
            );
            if control.kind == ControlKind::ScrollBox {
                state.scrollers.insert(id, Scroller::default());
            }
        });
        let _quiet = Quiet::new();
        let plain = STATE.with(|state| state.borrow().colors.is_none());
        match control.kind {
            ControlKind::Table => data::start_table(hwnd, plain),
            ControlKind::TimePicker => data::start_time(hwnd),
            ControlKind::Link => self.set_rect(id, unplaced),
            _ => {}
        }
        if let Some((text, field)) = STATE.with(|state| {
            state.borrow().colors.as_ref().map(|colors| (colors.text, colors.field))
        }) {
            match control.kind {
                ControlKind::Table => self.color_table(hwnd, text, field),
                ControlKind::Tree => self.color_tree(hwnd, text, field),
                // Only the row of tabs is Windows' own; see `place`.
                ControlKind::Tabs => self.set_rect(id, unplaced),
                _ => {}
            }
        }
        if matches!(control.kind, ControlKind::DatePicker | ControlKind::TimePicker) {
            data::set_when(id, &control.text);
        }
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
        let _quiet = Quiet::new();
        if STATE.with(|state| state.borrow().editing.as_ref().is_some_and(|editing| editing.is_in(id))) {
            data::end_edit(false);
        }
        let entry = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let entry = state.controls.remove(&id)?;
            state.down = state.down.filter(|down| down.window || down.id != id);
            state.hover = state.hover.filter(|hover| *hover != id);
            state.focus = state.focus.filter(|focus| *focus != id);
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
                if entry.extra.own_font {
                    DeleteObject(entry.extra.font as HANDLE);
                }
                if entry.extra.brush != 0 {
                    DeleteObject(entry.extra.brush as HANDLE);
                }
                if entry.extra.icon != 0 {
                    DestroyIcon(entry.extra.icon as HANDLE);
                }
            }
        }
    }

    fn set_rect(&self, id: usize, rect: Rect) {
        let Some((hwnd, kind, spin)) = self.handles(id) else {
            return;
        };
        let _quiet = Quiet::new();
        let host = self.entry(id, |entry| entry.host).flatten();
        let (x, mut y, mut width, mut height) = self.place(rect, host);
        match kind {
            // Two pixels in the middle of the control.
            ControlKind::Separator if width >= height => (y, height) = (y + height / 2 - 1, 2),
            ControlKind::Separator => {
                self.move_to(hwnd, x + width / 2 - 1, y, 2, height);
                return;
            }
            ControlKind::Link => {
                // Text is not centered by itself.
                let line = ((self.face.1 * 1.4 * self.scale) as i32).min(height);
                (y, height) = (y + (height - line) / 2, line);
            }
            // With colors of our own, the window shows through the page.
            ControlKind::Tabs if STATE.with(|state| state.borrow().colors.is_some()) => {
                height = height.min((super::layout::TAB_HEIGHT * self.scale) as i32);
            }
            _ => width = width.max(1),
        }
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
        if self.entry(id, |entry| entry.kind) == Some(ControlKind::Button) {
            self.set_icon(id, hwnd, image);
            return;
        }
        // GDI ignores alpha here, so blend onto the color behind it now.
        let background = looks::background(id);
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
        let _quiet = Quiet::new();
        let text = match kind {
            ControlKind::TextArea => text.replace("\r\n", "\n").replace('\n', "\r\n"),
            ControlKind::Link => link_text(text),
            ControlKind::DatePicker | ControlKind::TimePicker => {
                data::set_when(id, text);
                return;
            }
            ControlKind::NumberBox | ControlKind::ComboBox => text.to_string(),
            _ if kind.has_text() => text.to_string(),
            _ => return,
        };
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
            ControlKind::Image
            | ControlKind::Canvas
            | ControlKind::Panel
            | ControlKind::ScrollBox
            | ControlKind::Table
            | ControlKind::Separator => String::new(),
            ControlKind::DatePicker | ControlKind::TimePicker => data::when(id),
            ControlKind::Link => {
                let text = window_text(hwnd);
                let inner = text.strip_prefix("<a>").and_then(|text| text.strip_suffix("</a>"));
                inner.unwrap_or(&text).to_string()
            }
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
                Prop::Checked if kind == ControlKind::Toggle => {
                    STATE.with(|state| {
                        if let Some(entry) = state.borrow_mut().controls.get_mut(&id) {
                            entry.extra.on = value != 0.0;
                        }
                    });
                    looks::repaint(hwnd);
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
                    ControlKind::ListBox if !data::several(hwnd) => {
                        SendMessageW(hwnd, LB_SETCURSEL, number as isize as WPARAM, 0);
                    }
                    _ => data::select(id, number),
                },
                Prop::Value if kind == ControlKind::NumberBox => data::set_number(id, value),
                Prop::Min | Prop::Max if kind == ControlKind::NumberBox => {
                    STATE.with(|state| {
                        if let Some(entry) = state.borrow_mut().controls.get_mut(&id) {
                            let limit = if prop == Prop::Min { &mut entry.extra.min } else { &mut entry.extra.max };
                            *limit = value;
                        }
                    });
                    data::update_digits(id);
                    data::set_number(id, data::number(id));
                }
                Prop::Value if kind == ControlKind::Slider => {
                    // Upright sliders have their smallest value at the top.
                    let turned = self.entry(id, |entry| entry.extra.vertical) == Some(true);
                    let ends = self.number(id, Prop::Min) + self.number(id, Prop::Max);
                    let shown = if turned { ends as i32 - number } else { number };
                    SendMessageW(hwnd, TBM_SETPOS, 1, shown as LPARAM);
                }
                Prop::Min | Prop::Max if kind == ControlKind::Slider => {
                    let position = self.number(id, Prop::Value);
                    let message = if prop == Prop::Min { TBM_SETRANGEMIN } else { TBM_SETRANGEMAX };
                    SendMessageW(hwnd, message, 1, number as LPARAM);
                    self.set_number(id, Prop::Value, position);
                }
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
                        _ => {}
                    }
                }
                _ => {}
            }
        }
    }

    fn number(&self, id: usize, prop: Prop) -> f64 {
        let Some((hwnd, kind, _)) = self.handles(id) else {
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
                Prop::Checked if kind == ControlKind::Toggle => {
                    self.entry(id, |entry| entry.extra.on).unwrap_or_default() as i32 as f64
                }
                Prop::Checked if kind.has_checked() => {
                    (SendMessageW(hwnd, BM_GETCHECK, 0, 0) == 1) as i32 as f64
                }
                Prop::Selected => match kind {
                    ControlKind::ComboBox => SendMessageW(hwnd, CB_GETCURSEL, 0, 0) as i32 as f64,
                    _ => data::selected(id) as f64,
                },
                Prop::Value => match kind {
                    ControlKind::ProgressBar => SendMessageW(hwnd, PBM_GETPOS, 0, 0) as i32 as f64,
                    ControlKind::Slider => {
                        let shown = SendMessageW(hwnd, TBM_GETPOS, 0, 0) as i32 as f64;
                        if self.entry(id, |entry| entry.extra.vertical) == Some(true) {
                            self.number(id, Prop::Min) + self.number(id, Prop::Max) - shown
                        } else {
                            shown
                        }
                    }
                    ControlKind::NumberBox => data::number(id),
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
                        ControlKind::NumberBox => self
                            .entry(id, |entry| if low { entry.extra.min } else { entry.extra.max })
                            .unwrap_or_default(),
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
            _ => {
                let _quiet = Quiet::new();
                data::set_items(id, items);
                return;
            }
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
                ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton | ControlKind::Toggle
            )
        {
            // SAFETY: valid button window.
            unsafe { SendMessageW(hwnd, BM_CLICK, 0, 0) };
        } else if input::kind_of(id) == Some(ControlKind::Link) {
            send(Event::new(id, EventKind::Click));
        }
    }

    fn set_option(&self, id: usize, name: &str, value: &str) -> bool {
        let Some((hwnd, kind, spin)) = self.handles(id) else {
            return true;
        };
        let _quiet = Quiet::new();
        let on = value == "1";
        let edits = matches!(
            kind,
            ControlKind::TextBox | ControlKind::TextArea | ControlKind::NumberBox | ControlKind::FilePicker
        );
        let restyle = |mask: u32, bits: u32| {
            looks::set_style(hwnd, looks::style(hwnd) & !mask | bits);
            looks::repaint(hwnd);
        };
        match name {
            "tooltip" => self.set_tooltip(id, hwnd, value),
            "placeholder" => {
                let text = wide(value);
                match kind {
                    ControlKind::TextBox | ControlKind::FilePicker => {
                        self.message(hwnd, 0x1501 /* EM_SETCUEBANNER */, 1, text.as_ptr() as isize);
                    }
                    ControlKind::ComboBox => {
                        self.message(hwnd, 0x1703 /* CB_SETCUEBANNER */, 0, text.as_ptr() as isize);
                    }
                    _ => {}
                }
            }
            "font" => {
                let usual = value == "\n0\n0\n0\n0";
                let font = if usual { self.font } else { looks::font(value, self.face, self.scale) };
                let old = self.change(id, |entry| {
                    let old = entry.extra.own_font.then_some(entry.extra.font);
                    entry.extra.font = font as usize;
                    entry.extra.own_font = !usual;
                    old
                });
                self.message(hwnd, WM_SETFONT, font as usize, 1);
                if kind == ControlKind::FilePicker {
                    self.message(spin, WM_SETFONT, font as usize, 1);
                }
                if let Some(old) = old.flatten() {
                    // SAFETY: the control uses the new font now.
                    unsafe { DeleteObject(old as HANDLE) };
                }
            }
            "color" => {
                self.change(id, |entry| entry.extra.color = looks::color(value));
                self.set_colors(id, hwnd, kind);
            }
            "background" => {
                self.change(id, |entry| entry.extra.background = looks::color(value));
                self.set_colors(id, hwnd, kind);
            }
            "page" => {
                self.change(id, |entry| entry.extra.on_page = on);
                looks::repaint(hwnd);
            }
            "align" => {
                let align = Align::parse(value).unwrap_or(Align::Default);
                let place = match align {
                    Align::Center => 1,
                    Align::Right => 2,
                    _ => 0,
                };
                match kind {
                    ControlKind::Label => restyle(0x3, place),
                    _ if edits => restyle(ES_ALIGN, place),
                    ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton => {
                        let bits = match align {
                            Align::Default => 0,
                            Align::Left => 0x100,
                            Align::Right => 0x200,
                            Align::Center => 0x300,
                        };
                        restyle(0x300, bits);
                    }
                    _ => {}
                }
            }
            "cursor" => {
                self.change(id, |entry| entry.extra.cursor = looks::cursor(value) as usize);
            }
            "readonly" => {
                if edits {
                    self.message(hwnd, 0x00CF /* EM_SETREADONLY */, on as usize, 0);
                }
                // Its arrows and Browse... button change the text too.
                if !spin.is_null() {
                    // SAFETY: our own child windows.
                    unsafe { EnableWindow(spin, (!on && IsWindowEnabled(hwnd) != 0) as i32) };
                }
            }
            "password" => {
                let dot = if on { '●' as usize } else { 0 };
                if kind == ControlKind::TextBox {
                    self.message(hwnd, 0x00CC /* EM_SETPASSWORDCHAR */, dot, 0);
                    looks::repaint(hwnd);
                }
            }
            "maxlength" => {
                let length = value.parse::<usize>().ok().filter(|length| *length > 0);
                if edits {
                    self.message(hwnd, 0x00C5 /* EM_LIMITTEXT */, length.unwrap_or(0x7fff_fffe), 0);
                } else if kind == ControlKind::ComboBox {
                    self.message(hwnd, 0x0141 /* CB_LIMITTEXT */, length.unwrap_or(0), 0);
                }
            }
            "step" => {
                let step = value.parse::<f64>().unwrap_or(1.0);
                self.change(id, |entry| entry.extra.step = step);
                if kind == ControlKind::Slider {
                    self.message(hwnd, 0x0417 /* TBM_SETLINESIZE */, 0, step.round().max(1.0) as isize);
                }
            }
            "decimals" if kind == ControlKind::NumberBox => {
                let shown = data::number(id);
                self.change(id, |entry| entry.extra.decimals = value.parse().unwrap_or(0));
                data::update_digits(id);
                data::set_number(id, shown);
            }
            "indeterminate" if kind == ControlKind::ProgressBar => {
                restyle(0x8, if on { 0x8 } else { 0 });
                self.message(hwnd, 0x040A /* PBM_SETMARQUEE */, on as usize, 30);
            }
            "multi" if kind == ControlKind::Table => restyle(0x4, if on { 0 } else { 0x4 }),
            "editable" if kind == ControlKind::Table => {
                self.change(id, |entry| entry.extra.editable = on);
            }
            "flat" => {
                self.change(id, |entry| entry.extra.flat = on);
                looks::set_style(hwnd, looks::style(hwnd) & !WS_TABSTOP);
                looks::update_button(id);
            }
            "pressed" => {
                self.change(id, |entry| entry.extra.on = on);
                looks::update_button(id);
            }
            "sort" if kind == ControlKind::Table => {
                let columns = self.entry(id, |entry| entry.extra.columns.len()).unwrap_or_default();
                data::set_sort(hwnd, value, columns);
            }
            "selection" => data::set_selection(id, value),
            // Chosen when the control is made.
            "vertical" => return !matches!(kind, ControlKind::Slider | ControlKind::ProgressBar),
            "nowrap" => return kind != ControlKind::TextArea,
            "multi" => return kind != ControlKind::ListBox,
            "editable" => return kind != ControlKind::ComboBox,
            _ => {}
        }
        true
    }

    fn option(&self, id: usize, name: &str) -> String {
        if name != "selection" {
            return String::new();
        }
        let rows: Vec<String> = data::selection(id).iter().map(usize::to_string).collect();
        rows.join(",")
    }

    fn set_rows(&self, id: usize, columns: &[Column], rows: &[Vec<String>]) {
        let _quiet = Quiet::new();
        data::set_rows(id, columns, rows, self.scale);
    }

    fn natural_width(&self, id: usize) -> Option<f32> {
        let (hwnd, font) = self.entry(id, |entry| (entry.hwnd, entry.extra.font))?;
        Some(looks::natural_width(hwnd, font as HANDLE) as f32 / self.scale + 20.0)
    }

    fn focus(&self, id: usize) {
        let _quiet = Quiet::new();
        let Some((hwnd, ..)) = self.handles(id) else {
            return;
        };
        // SAFETY: our own windows.
        unsafe {
            let root = GetAncestor(hwnd, GA_ROOT);
            // A window that is not in front takes it when it comes there.
            STATE.with(|state| {
                let mut state = state.borrow_mut();
                let index = state.window_index.get(&(root as usize)).copied();
                if let Some(extra) = index.and_then(|index| state.extras.get_mut(&index)) {
                    extra.focus = hwnd as usize;
                }
            });
            if GetActiveWindow() == root {
                SetFocus(hwnd);
            }
        }
    }

    fn focused(&self) -> Option<usize> {
        // SAFETY: plain call.
        input::target_of(unsafe { GetFocus() })
            .filter(|target| !target.window)
            .map(|target| target.id)
    }

    fn set_tab_order(&self, _window: usize, order: &[usize]) {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        // Windows goes from front to back; containers stay behind.
        for &id in order.iter().rev() {
            let Some((hwnd, kind, spin)) = self.handles(id) else {
                continue;
            };
            if kind.is_container() || kind == ControlKind::Canvas {
                continue;
            }
            // SAFETY: our own child windows; the arrows or Browse... button
            // follow the text.
            unsafe {
                if !spin.is_null() {
                    SetWindowPos(spin, std::ptr::null_mut(), 0, 0, 0, 0, flags);
                }
                SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, 0, 0, flags);
            }
        }
    }

    fn stack(&self, _window: usize, containers: &[usize]) {
        for &id in containers {
            if let Some((hwnd, ..)) = self.handles(id) {
                // SAFETY: our own child window.
                unsafe {
                    SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }

    fn set_window_option(&self, window: usize, name: &str, value: &str) {
        let Some(hwnd) = self.window(window) else {
            return;
        };
        let _quiet = Quiet::new();
        let on = value == "1";
        match name {
            "limits" => {
                let mut limits = [0.0f32; 4];
                for (limit, text) in limits.iter_mut().zip(value.split(' ')) {
                    *limit = text.parse().unwrap_or(0.0);
                }
                STATE.with(|state| {
                    if let Some(extra) = state.borrow_mut().extras.get_mut(&window) {
                        extra.limits = limits;
                    }
                });
            }
            "resizable" => {
                let style = looks::style(hwnd);
                let wanted = style & !(WS_THICKFRAME | WS_MAXIMIZEBOX) | if on { WS_THICKFRAME | WS_MAXIMIZEBOX } else { 0 };
                let filled = STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    let extra = state.extras.get_mut(&window);
                    extra.and_then(|extra| extra.windowed.as_mut()).map(|windowed| windowed.0 = wanted).is_some()
                });
                if wanted != style && !filled {
                    let (width, height) = client_size(hwnd);
                    looks::set_style(hwnd, wanted);
                    resize_client(hwnd, width, height);
                }
            }
            "topmost" => {
                let after = if on { -1isize } else { -2 } as HWND;
                // SAFETY: our own window.
                unsafe { SetWindowPos(hwnd, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            }
            "icon" => {
                let picture = match image::open(value) {
                    Ok(picture) => picture.to_rgba8(),
                    Err(error) => {
                        eprintln!("NeoLOVE: could not read the icon {value}: {error}");
                        return;
                    }
                };
                let picture = Bitmap {
                    width: picture.width(),
                    height: picture.height(),
                    rgba: picture.into_raw(),
                };
                let mut icons = Vec::new();
                for (kind, side) in [(0usize, 16.0), (1, 32.0)] {
                    let side = (side * self.scale) as u32;
                    let icon = looks::icon(&picture, side, side);
                    self.message(hwnd, 0x0080 /* WM_SETICON */, kind, icon as isize);
                    icons.push(icon as usize);
                }
                let old = STATE.with(|state| {
                    let mut state = state.borrow_mut();
                    state.extras.get_mut(&window).map(|extra| std::mem::replace(&mut extra.icons, icons))
                });
                for icon in old.unwrap_or_default() {
                    // SAFETY: the window uses the new ones now.
                    unsafe { DestroyIcon(icon as HANDLE) };
                }
            }
            _ => {}
        }
    }

    fn frame(&self, window: usize) -> Option<Frame> {
        let hwnd = self.window(window)?;
        let mut rect = RECT::default();
        // SAFETY: plain calls with valid structures.
        let (width, height) = unsafe {
            if IsIconic(hwnd) != 0 {
                let mut placement = WINDOWPLACEMENT {
                    size: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..WINDOWPLACEMENT::default()
                };
                GetWindowPlacement(hwnd, &mut placement);
                rect = placement.normal;
                let (outer_width, outer_height) = outer_size(hwnd, 0, 0);
                (rect.right - rect.left - outer_width, rect.bottom - rect.top - outer_height)
            } else {
                GetWindowRect(hwnd, &mut rect);
                client_size(hwnd)
            }
        };
        Some(Frame {
            position: Some((rect.left as f32 / self.scale, rect.top as f32 / self.scale)),
            width: width as f32 / self.scale,
            height: height as f32 / self.scale,
        })
    }

    fn set_frame(&self, window: usize, frame: Frame) {
        let Some(hwnd) = self.window(window) else {
            return;
        };
        let _quiet = Quiet::new();
        // SAFETY: plain calls on our own window.
        unsafe {
            if IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, 9);
            }
            if let Some((x, y)) = frame.position {
                let (x, y) = ((x * self.scale).round() as i32, (y * self.scale).round() as i32);
                // Not where a screen used to be.
                if !MonitorFromPoint(POINT { x: x + 60, y: y + 10 }, 0).is_null() {
                    let flags = SWP_NOZORDER | SWP_NOSIZE | SWP_NOACTIVATE;
                    SetWindowPos(hwnd, std::ptr::null_mut(), x, y, 0, 0, flags);
                }
            }
        }
        let size = |size: f32| (size * self.scale).round() as i32;
        if client_size(hwnd) != (size(frame.width), size(frame.height)) {
            resize_client(hwnd, size(frame.width), size(frame.height));
        }
    }

    fn window_state(&self, window: usize) -> WindowState {
        let Some(hwnd) = self.window(window) else {
            return WindowState::Normal;
        };
        let (filled, pending) = STATE.with(|state| {
            let state = state.borrow();
            let extra = state.extras.get(&window);
            (extra.is_some_and(|extra| extra.windowed.is_some()), extra.and_then(|extra| extra.pending))
        });
        // SAFETY: plain calls.
        unsafe {
            match pending {
                Some(pending) => pending,
                None if IsIconic(hwnd) != 0 => WindowState::Minimized,
                None if filled => WindowState::FullScreen,
                None if IsZoomed(hwnd) != 0 => WindowState::Maximized,
                None => WindowState::Normal,
            }
        }
    }

    fn set_window_state(&self, window: usize, wanted: WindowState) {
        let Some(hwnd) = self.window(window) else {
            return;
        };
        // SAFETY: plain call.
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            // ShowWindow would show it too early.
            STATE.with(|state| {
                if let Some(extra) = state.borrow_mut().extras.get_mut(&window) {
                    extra.pending = Some(wanted);
                }
            });
            return;
        }
        {
            let _quiet = Quiet::new();
            if wanted != WindowState::Minimized {
                self.fill_screen(window, hwnd, wanted == WindowState::FullScreen);
            }
            let command = match wanted {
                WindowState::Minimized => Some(6),
                WindowState::Maximized => Some(3),
                // SAFETY: plain calls.
                WindowState::Normal if unsafe { IsIconic(hwnd) != 0 || IsZoomed(hwnd) != 0 } => Some(9),
                _ => None,
            };
            if let Some(command) = command {
                // SAFETY: our own window.
                unsafe { ShowWindow(hwnd, command) };
            }
        }
        if wanted != WindowState::Minimized {
            let (width, height) = client_size(hwnd);
            post(
                Event::window(window, EventKind::Resize)
                    .at((width as f32 / self.scale) as f64, (height as f32 / self.scale) as f64),
            );
        }
    }

    /// IsDialogMessageW leaves no room for accelerators; the runtime matches
    /// shortcuts from the keys it is told about.
    fn menu_shortcuts(&self) -> bool {
        false
    }

    fn set_menu(&self, window: usize, entries: &[MenuEntry]) {
        if let Some(hwnd) = self.window(window) {
            let _quiet = Quiet::new();
            menus::set_bar(window, hwnd, entries);
        }
    }

    fn update_menu(&self, window: usize, entry: &MenuEntry) {
        if let Some(hwnd) = self.window(window) {
            menus::update(window, hwnd, entry);
        }
    }

    fn popup(&self, window: usize, entries: &[MenuEntry]) -> Option<usize> {
        menus::popup(self.window(window)?, entries)
    }

    fn set_tray(&self, tray: Option<&Tray>) -> Result<(), String> {
        menus::set_tray(main_window(), tray)
    }

    fn notify(&self, title: &str, text: &str) {
        menus::notify(main_window(), title, text);
    }

    fn dark(&self) -> bool {
        looks::dark()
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
            // The menu bar belongs in the picture; the frame does not.
            let (mut frame, mut corner) = (RECT::default(), POINT::default());
            GetWindowRect(window, &mut frame);
            ClientToScreen(window, &mut corner);
            let (inner_width, inner_height) = client_size(window);
            let mut without_menu = RECT::default();
            AdjustWindowRectEx(&mut without_menu, looks::style(window), 0, 0);
            let left = corner.x - frame.left;
            let top = (-without_menu.top).min(corner.y - frame.top);
            let menu_height = corner.y - frame.top - top;
            let (width, height) = ((frame.right - frame.left).max(1), (frame.bottom - frame.top).max(1));
            let screen = GetDC(window);
            let memory = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let previous = SelectObject(memory, bitmap);
            PrintWindow(window, memory, PW_RENDERFULLCONTENT);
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
            let picture = image::RgbaImage::from_raw(width as u32, height as u32, pixels).ok_or("capture size mismatch")?;
            image::imageops::crop_imm(
                &picture,
                left as u32,
                top as u32,
                inner_width.max(1) as u32,
                (inner_height + menu_height).max(1) as u32,
            )
            .to_image()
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
            // An app in the tray may start without its window.
            if !STATE.with(|state| std::mem::take(&mut state.borrow_mut().start_hidden)) {
                ShowWindow(window, SW_SHOW);
                UpdateWindow(window);
                self.apply_pending(0);
            }
            let mut message: MSG = std::mem::zeroed();
            while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                // Tab/Shift+Tab focus movement within whichever form has it.
                let root = if message.hwnd.is_null() {
                    window
                } else {
                    GetAncestor(message.hwnd, GA_ROOT)
                };
                if input::before(&message) {
                    continue;
                }
                if IsDialogMessageW(root, &mut message) == 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                input::check_focus();
            }
        }
        STATE.with(|state| state.borrow_mut().sink = None);
        Ok(())
    }

    fn quit(&self) {
        // SAFETY: posting to our own window.
        unsafe { PostMessageW(main_window(), WM_QUIT_APP, 0, 0) };
    }
}
