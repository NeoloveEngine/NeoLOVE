//! Menu bars, context menus and the tray icon.

use super::super::menu::Entry as MenuEntry;
use super::ffi::*;
use super::*;

/// Commands of a menu bar count from here, clear of `IDOK` and its kind.
const FIRST_COMMAND: u32 = 0x1000;
const MIIM_STATE: u32 = 0x1;
const MIIM_ID: u32 = 0x2;
const MIIM_SUBMENU: u32 = 0x4;
const MIIM_STRING: u32 = 0x40;
const MIIM_FTYPE: u32 = 0x100;
const TRAY_ID: u32 = 1;

/// "Save" and its shortcut, as menus write them.
fn label(entry: &MenuEntry) -> Vec<u16> {
    match &entry.shortcut {
        Some(shortcut) => {
            let shown = shortcut
                .to_string()
                .replace("Plus", "+")
                .replace("Minus", "-")
                .replace("Comma", ",");
            wide(&format!("{}\t{shown}", entry.text))
        }
        None => wide(&entry.text),
    }
}

fn info(entry: &MenuEntry, text: &[u16], id: u32, submenu: HANDLE) -> MENUITEMINFOW {
    let mut mask = MIIM_STATE | MIIM_ID | MIIM_STRING;
    if entry.separator {
        mask = MIIM_FTYPE | MIIM_ID;
    }
    if !submenu.is_null() {
        mask |= MIIM_SUBMENU;
    }
    MENUITEMINFOW {
        size: std::mem::size_of::<MENUITEMINFOW>() as u32,
        mask,
        kind: if entry.separator { 0x800 } else { 0 },
        state: if entry.enabled { 0 } else { 0x3 } | if entry.checked && !entry.submenu { 0x8 } else { 0 },
        id,
        submenu,
        checked: std::ptr::null_mut(),
        unchecked: std::ptr::null_mut(),
        data: 0,
        text: text.as_ptr(),
        text_max: text.len() as u32,
        bitmap: std::ptr::null_mut(),
    }
}

/// Fill `root`; each entry's command is `first` plus its index.
fn fill(root: HANDLE, entries: &[MenuEntry], first: u32) {
    let mut menus: Vec<HANDLE> = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let owner = match entry.parent {
            Some(parent) => menus.get(parent).copied().unwrap_or(std::ptr::null_mut()),
            None => root,
        };
        // SAFETY: plain call.
        let own = if entry.submenu { unsafe { CreatePopupMenu() } } else { std::ptr::null_mut() };
        menus.push(own);
        if owner.is_null() {
            continue;
        }
        let text = label(entry);
        let item = info(entry, &text, first + index as u32, own);
        // SAFETY: valid menu handles, and a string that outlives the call.
        unsafe { InsertMenuItemW(owner, u32::MAX, 1, &item) };
    }
}

pub(super) fn set_bar(window: usize, hwnd: HWND, entries: &[MenuEntry]) {
    let size = client_size(hwnd);
    let menu = if entries.is_empty() {
        std::ptr::null_mut()
    } else {
        // SAFETY: plain call.
        let menu = unsafe { CreateMenu() };
        fill(menu, entries, FIRST_COMMAND);
        menu
    };
    let old = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let extra = state.extras.entry(window).or_default();
        extra.commands = entries.to_vec();
        std::mem::replace(&mut extra.menu, menu as usize)
    });
    // SAFETY: our own window and menus; the window no longer uses the old one.
    unsafe {
        SetMenu(hwnd, menu);
        if old != 0 {
            DestroyMenu(old as HANDLE);
        }
        if (old != 0) != !menu.is_null() && IsZoomed(hwnd) == 0 && IsIconic(hwnd) == 0 {
            // The bar takes its room from the contents; give it back.
            resize_client(hwnd, size.0, size.1);
        }
        DrawMenuBar(hwnd);
    }
}

pub(super) fn update(window: usize, hwnd: HWND, entry: &MenuEntry) {
    let found = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let extra = state.extras.get_mut(&window)?;
        let index = extra.commands.iter().position(|old| old.id == entry.id)?;
        extra.commands[index] = entry.clone();
        Some((extra.menu as HANDLE, index))
    });
    let Some((menu, index)) = found else {
        return;
    };
    let text = label(entry);
    let id = FIRST_COMMAND + index as u32;
    let item = info(entry, &text, id, std::ptr::null_mut());
    // SAFETY: our own menu, and a string that outlives the call.
    unsafe {
        SetMenuItemInfoW(menu, id, 0, &item);
        DrawMenuBar(hwnd);
    }
}

/// The user chose a command of the menu bar.
pub(super) fn chosen(hwnd: HWND, command: u32) -> bool {
    let id = STATE.with(|state| {
        let state = state.borrow();
        let window = state.window_index.get(&(hwnd as usize))?;
        let index = command.checked_sub(FIRST_COMMAND)? as usize;
        state.extras.get(window)?.commands.get(index).map(|entry| entry.id)
    });
    if let Some(id) = id {
        send(Event::new(id, EventKind::Menu));
    }
    id.is_some()
}

pub(super) fn popup(hwnd: HWND, entries: &[MenuEntry]) -> Option<usize> {
    let mut at = POINT::default();
    // SAFETY: a menu made, shown and destroyed here.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        fill(menu, entries, 1);
        GetCursorPos(&mut at);
        // Return the command, and let either mouse button choose.
        let chosen = TrackPopupMenu(menu, 0x100 | 0x2, at.x, at.y, 0, hwnd, std::ptr::null());
        DestroyMenu(menu);
        chosen
    };
    entries.get((chosen as usize).checked_sub(1)?).map(|entry| entry.id)
}

fn copy_text<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (slot, unit) in out[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
    out
}

fn tray_data(window: HWND, flags: u32) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        size: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        window,
        id: TRAY_ID,
        flags,
        message: WM_TRAY,
        icon: std::ptr::null_mut(),
        tip: [0; 128],
        state: 0,
        state_mask: 0,
        info: [0; 256],
        version: 0,
        info_title: [0; 64],
        info_flags: 0,
        guid: [0; 16],
        balloon_icon: std::ptr::null_mut(),
    }
}

/// Show what `STATE.tray` holds, for the first time or again.
pub(super) fn show_tray(window: HWND, new: bool) -> bool {
    let tray = STATE.with(|state| {
        let state = state.borrow();
        state.tray.as_ref().map(|tray| (tray.icon, tray.tooltip.clone()))
    });
    let Some((icon, tooltip)) = tray else {
        return false;
    };
    let mut data = tray_data(window, 0x1 | 0x2 | 0x4);
    data.icon = icon as HANDLE;
    data.tip = copy_text(&tooltip);
    // SAFETY: a filled structure of the size it says.
    unsafe { Shell_NotifyIconW(if new { 0 } else { 1 }, &data) != 0 }
}

pub(super) fn set_tray(window: HWND, tray: Option<&Tray>) -> Result<(), String> {
    let scale = STATE.with(|state| state.borrow().scale).max(1.0);
    let side = (16.0 * scale) as u32;
    let new = tray.map(|tray| TrayIcon {
        icon: looks::icon(&tray.icon, side, side) as usize,
        tooltip: tray.tooltip.clone(),
        menu: tray.menu.clone(),
    });
    let wanted = new.is_some();
    let old = STATE.with(|state| std::mem::replace(&mut state.borrow_mut().tray, new));
    let had = old.is_some();
    let result = match (wanted, had) {
        (true, _) if show_tray(window, !had) => Ok(()),
        (true, _) => Err("Windows did not take the icon".to_string()),
        (false, true) => {
            // SAFETY: removes our own icon.
            unsafe { Shell_NotifyIconW(2, &tray_data(window, 0)) };
            Ok(())
        }
        _ => Ok(()),
    };
    if let Some(old) = old {
        // SAFETY: the tray copied it.
        unsafe { DestroyIcon(old.icon as HANDLE) };
    }
    result
}

/// The mouse did something on the tray icon.
pub(super) fn tray_event(hwnd: HWND, message: u32) {
    match message {
        WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
            let double = message == WM_LBUTTONDBLCLK;
            send(Event::new(TRAY_CONTROL, if double { EventKind::DoubleClick } else { EventKind::Click }));
        }
        WM_RBUTTONUP => {
            if !send(Event::new(TRAY_CONTROL, EventKind::RightClick)) {
                return;
            }
            let menu = STATE.with(|state| state.borrow().tray.as_ref().map(|tray| tray.menu.clone()));
            if let Some(menu) = menu.filter(|menu| !menu.is_empty()) {
                // Without the foreground, the menu would not close by itself.
                // SAFETY: our own window.
                unsafe { SetForegroundWindow(hwnd) };
                if let Some(id) = popup(hwnd, &menu) {
                    send(Event::new(id, EventKind::Menu));
                }
            }
        }
        _ => {}
    }
}

/// A balloon, which Windows 10 and later show as a notification. It needs an
/// icon in the tray; apps without one get one while it shows.
pub(super) fn notify(window: HWND, title: &str, text: &str) {
    let borrowed = STATE.with(|state| state.borrow().tray.is_none());
    let mut data = tray_data(window, 0x10);
    data.info = copy_text(text);
    data.info_title = copy_text(title);
    // SAFETY: filled structures of the size they say.
    unsafe {
        if borrowed {
            data.flags |= 0x2 | 0x4;
            let icon = SendMessageW(window, 0x007F /* WM_GETICON */, 0, 0) as HANDLE;
            data.icon = if icon.is_null() { LoadIconW(std::ptr::null_mut(), 32512 as *const u16) } else { icon };
            data.tip = copy_text(&window_text(window));
            data.message = WM_TRAY;
            if Shell_NotifyIconW(0, &data) == 0 {
                // It still shows from the last notification.
                Shell_NotifyIconW(1, &data);
            }
            SetTimer(window, NOTIFY_TIMER, 12_000, std::ptr::null());
        } else {
            Shell_NotifyIconW(1, &data);
        }
    }
}

/// Take back the icon a notification needed.
pub(super) fn end_notification(window: HWND) {
    let borrowed = STATE.with(|state| state.borrow().tray.is_none());
    // SAFETY: our own window, timer and icon.
    unsafe {
        KillTimer(window, NOTIFY_TIMER);
        if borrowed {
            Shell_NotifyIconW(2, &tray_data(window, 0));
        }
    }
}
