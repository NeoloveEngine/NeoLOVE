//! Win32 declarations for menus, common controls, input and the tray.

use super::{HANDLE, HWND, LPARAM, POINT, RECT};
use std::ffi::c_void;

#[repr(C)]
pub(super) struct NMHDR {
    pub from: HWND,
    pub id: usize,
    pub code: i32,
}

/// `NMLISTVIEW`, and the start of `NMITEMACTIVATE`.
#[repr(C)]
pub(super) struct NMLISTVIEW {
    pub header: NMHDR,
    pub item: i32,
    pub sub_item: i32,
    pub new_state: u32,
    pub old_state: u32,
    pub changed: u32,
}

#[repr(C)]
pub(super) struct LVITEMW {
    pub mask: u32,
    pub item: i32,
    pub sub_item: i32,
    pub state: u32,
    pub state_mask: u32,
    pub text: *mut u16,
    pub text_max: i32,
    pub image: i32,
    pub param: LPARAM,
    pub indent: i32,
    pub group: i32,
    pub columns: u32,
    pub column_list: *mut u32,
    pub column_formats: *mut i32,
    pub group_index: i32,
}

#[repr(C)]
pub(super) struct NMLVDISPINFOW {
    pub header: NMHDR,
    pub item: LVITEMW,
}

#[repr(C)]
pub(super) struct LVCOLUMNW {
    pub mask: u32,
    pub format: i32,
    pub width: i32,
    pub text: *const u16,
    pub text_max: i32,
    pub sub_item: i32,
    pub image: i32,
    pub order: i32,
    pub min: i32,
    pub default: i32,
    pub ideal: i32,
}

#[repr(C)]
pub(super) struct HDITEMW {
    pub mask: u32,
    pub width: i32,
    pub text: *mut u16,
    pub bitmap: HANDLE,
    pub text_max: i32,
    pub format: i32,
    pub param: LPARAM,
    pub image: i32,
    pub order: i32,
    pub filter: u32,
    pub filter_data: *mut c_void,
    pub state: u32,
}

/// `TVINSERTSTRUCTW` with the larger `TVITEMEXW`.
#[repr(C)]
pub(super) struct TVINSERTSTRUCTW {
    pub parent: isize,
    pub after: isize,
    pub mask: u32,
    pub item: isize,
    pub state: u32,
    pub state_mask: u32,
    pub text: *const u16,
    pub text_max: i32,
    pub image: i32,
    pub selected_image: i32,
    pub children: i32,
    pub param: LPARAM,
    pub integral: i32,
    pub state_ex: u32,
    pub window: HWND,
    pub expanded_image: i32,
    pub reserved: i32,
}

#[repr(C)]
pub(super) struct TVHITTESTINFO {
    pub point: POINT,
    pub flags: u32,
    pub item: isize,
}

#[repr(C)]
pub(super) struct TCITEMW {
    pub mask: u32,
    pub state: u32,
    pub state_mask: u32,
    pub text: *const u16,
    pub text_max: i32,
    pub image: i32,
    pub param: LPARAM,
}

#[repr(C)]
pub(super) struct NMUPDOWN {
    pub header: NMHDR,
    pub position: i32,
    pub delta: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(super) struct SYSTEMTIME {
    pub year: u16,
    pub month: u16,
    pub weekday: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub milliseconds: u16,
}

#[repr(C)]
pub(super) struct DRAWITEMSTRUCT {
    pub kind: u32,
    pub id: u32,
    pub item: u32,
    pub action: u32,
    pub state: u32,
    pub window: HWND,
    pub dc: HANDLE,
    pub rect: RECT,
    pub data: usize,
}

#[repr(C)]
pub(super) struct MINMAXINFO {
    pub reserved: POINT,
    pub max_size: POINT,
    pub max_position: POINT,
    pub min_track: POINT,
    pub max_track: POINT,
}

#[repr(C)]
pub(super) struct TOOLINFOW {
    pub size: u32,
    pub flags: u32,
    pub window: HWND,
    pub id: usize,
    pub rect: RECT,
    pub instance: HANDLE,
    pub text: *const u16,
    pub param: LPARAM,
    pub reserved: *mut c_void,
}

#[repr(C)]
pub(super) struct MENUITEMINFOW {
    pub size: u32,
    pub mask: u32,
    pub kind: u32,
    pub state: u32,
    pub id: u32,
    pub submenu: HANDLE,
    pub checked: HANDLE,
    pub unchecked: HANDLE,
    pub data: usize,
    pub text: *const u16,
    pub text_max: u32,
    pub bitmap: HANDLE,
}

#[repr(C)]
pub(super) struct NOTIFYICONDATAW {
    pub size: u32,
    pub window: HWND,
    pub id: u32,
    pub flags: u32,
    pub message: u32,
    pub icon: HANDLE,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version: u32,
    pub info_title: [u16; 64],
    pub info_flags: u32,
    pub guid: [u8; 16],
    pub balloon_icon: HANDLE,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct WINDOWPLACEMENT {
    pub size: u32,
    pub flags: u32,
    pub show: u32,
    pub min: POINT,
    pub max: POINT,
    pub normal: RECT,
}

#[repr(C)]
#[derive(Default)]
pub(super) struct MONITORINFO {
    pub size: u32,
    pub monitor: RECT,
    pub work: RECT,
    pub flags: u32,
}

#[repr(C)]
pub(super) struct ICONINFO {
    pub icon: i32,
    pub x: u32,
    pub y: u32,
    pub mask: HANDLE,
    pub color: HANDLE,
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn GetParent(hwnd: HWND) -> HWND;
    pub(super) fn GetFocus() -> HWND;
    pub(super) fn SetFocus(hwnd: HWND) -> HWND;
    pub(super) fn GetKeyState(key: i32) -> i16;
    pub(super) fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
    pub(super) fn ClientToScreen(hwnd: HWND, point: *mut POINT) -> i32;
    pub(super) fn ScreenToClient(hwnd: HWND, point: *mut POINT) -> i32;
    pub(super) fn GetCursorPos(point: *mut POINT) -> i32;
    pub(super) fn WindowFromPoint(point: POINT) -> HWND;
    pub(super) fn GetWindowRect(hwnd: HWND, rect: *mut RECT) -> i32;
    pub(super) fn SetCursor(cursor: HANDLE) -> HANDLE;
    pub(super) fn GetWindowLongW(hwnd: HWND, index: i32) -> i32;
    pub(super) fn SetWindowLongW(hwnd: HWND, index: i32, value: i32) -> i32;
    pub(super) fn GetNextDlgTabItem(dialog: HWND, control: HWND, previous: i32) -> HWND;
    pub(super) fn CreateMenu() -> HANDLE;
    pub(super) fn CreatePopupMenu() -> HANDLE;
    pub(super) fn DestroyMenu(menu: HANDLE) -> i32;
    pub(super) fn SetMenu(hwnd: HWND, menu: HANDLE) -> i32;
    pub(super) fn DrawMenuBar(hwnd: HWND) -> i32;
    pub(super) fn InsertMenuItemW(menu: HANDLE, item: u32, by_position: i32, info: *const MENUITEMINFOW) -> i32;
    pub(super) fn SetMenuItemInfoW(menu: HANDLE, item: u32, by_position: i32, info: *const MENUITEMINFOW) -> i32;
    pub(super) fn TrackPopupMenu(
        menu: HANDLE,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: HWND,
        rect: *const RECT,
    ) -> i32;
    pub(super) fn IsIconic(hwnd: HWND) -> i32;
    pub(super) fn IsZoomed(hwnd: HWND) -> i32;
    pub(super) fn GetWindowPlacement(hwnd: HWND, placement: *mut WINDOWPLACEMENT) -> i32;
    pub(super) fn MonitorFromWindow(hwnd: HWND, flags: u32) -> HANDLE;
    pub(super) fn MonitorFromPoint(point: POINT, flags: u32) -> HANDLE;
    pub(super) fn GetMonitorInfoW(monitor: HANDLE, info: *mut MONITORINFO) -> i32;
    pub(super) fn CreateIconIndirect(info: *const ICONINFO) -> HANDLE;
    pub(super) fn DestroyIcon(icon: HANDLE) -> i32;
    pub(super) fn DrawIconEx(
        dc: HANDLE,
        x: i32,
        y: i32,
        icon: HANDLE,
        width: i32,
        height: i32,
        frame: u32,
        brush: HANDLE,
        flags: u32,
    ) -> i32;
    pub(super) fn DrawTextW(dc: HANDLE, text: *const u16, length: i32, rect: *mut RECT, format: u32) -> i32;
    pub(super) fn FillRect(dc: HANDLE, rect: *const RECT, brush: HANDLE) -> i32;
    pub(super) fn FrameRect(dc: HANDLE, rect: *const RECT, brush: HANDLE) -> i32;
    pub(super) fn DrawFocusRect(dc: HANDLE, rect: *const RECT) -> i32;
    pub(super) fn RegisterWindowMessageW(name: *const u16) -> u32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    pub(super) fn CreateBitmap(width: i32, height: i32, planes: u32, bits: u32, data: *const c_void) -> HANDLE;
    pub(super) fn SetBkMode(dc: HANDLE, mode: i32) -> i32;
}

#[link(name = "uxtheme")]
unsafe extern "system" {
    pub(super) fn SetWindowTheme(hwnd: HWND, app: *const u16, list: *const u16) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub(super) fn DragAcceptFiles(hwnd: HWND, accept: i32);
    pub(super) fn DragQueryFileW(drop: HANDLE, index: u32, file: *mut u16, length: u32) -> u32;
    pub(super) fn DragQueryPoint(drop: HANDLE, point: *mut POINT) -> i32;
    pub(super) fn DragFinish(drop: HANDLE);
    pub(super) fn Shell_NotifyIconW(message: u32, data: *const NOTIFYICONDATAW) -> i32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    pub(super) fn RegGetValueW(
        key: isize,
        path: *const u16,
        name: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    pub(super) fn GetLocaleInfoEx(locale: *const u16, kind: u32, data: *mut u16, length: i32) -> i32;
    pub(super) fn GetLocalTime(time: *mut SYSTEMTIME);
}

