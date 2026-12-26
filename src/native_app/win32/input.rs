//! Mouse, keyboard, focus and dropped files. The message loop shows every
//! message to [`before`] ahead of the control it is for.

use super::ffi::*;
use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    /// A control, or a window when `window` is set.
    pub id: usize,
    pub window: bool,
    pub hwnd: HWND,
}

impl Target {
    fn event(self, kind: EventKind) -> Event {
        if self.window { Event::window(self.id, kind) } else { Event::new(self.id, kind) }
    }

    fn kind(self) -> Option<ControlKind> {
        if self.window { None } else { kind_of(self.id) }
    }

    fn at(self, point: POINT) -> (f64, f64) {
        let mut point = point;
        // SAFETY: plain call.
        unsafe { ScreenToClient(self.hwnd, &mut point) };
        let scale = STATE.with(|state| state.borrow().scale).max(1.0) as f64;
        (point.x as f64 / scale, point.y as f64 / scale)
    }
}

pub(super) fn kind_of(id: usize) -> Option<ControlKind> {
    STATE.with(|state| state.borrow().controls.get(&id).map(|entry| entry.kind))
}

/// The control or window that `hwnd` is, or is part of.
pub(super) fn target_of(hwnd: HWND) -> Option<Target> {
    let mut at = hwnd;
    while !at.is_null() {
        let found = STATE.with(|state| {
            let state = state.borrow();
            let id = state.by_hwnd.get(&(at as usize)).copied();
            let window = state.window_index.get(&(at as usize)).copied();
            match (id, window) {
                (Some(id), _) => Some((id, false)),
                (None, Some(index)) => Some((index, true)),
                _ => None,
            }
        });
        if let Some((id, window)) = found {
            return Some(Target { id, window, hwnd: at });
        }
        // SAFETY: plain call.
        at = unsafe { GetParent(at) };
    }
    None
}

/// Like [`target_of`], but finds the group boxes and disabled controls that
/// leave the mouse to the window behind them.
fn target_at(hwnd: HWND, point: &POINT) -> Option<Target> {
    let target = target_of(hwnd)?;
    let on_scroll_box = target.kind() == Some(ControlKind::ScrollBox);
    if !target.window && !on_scroll_box {
        return Some(target);
    }
    let candidates: Vec<(usize, HWND)> = STATE.with(|state| {
        let state = state.borrow();
        let transparent = |entry: &&Entry| entry.kind == ControlKind::GroupBox;
        state
            .controls
            .iter()
            .filter(|(_, entry)| transparent(entry))
            .map(|(id, entry)| (*id, entry.hwnd))
            .collect()
    });
    candidates
        .into_iter()
        .filter_map(|(id, control)| {
            let mut rect = RECT::default();
            // SAFETY: plain calls on our own windows.
            let inside = unsafe {
                GetParent(control) == target.hwnd
                    && IsWindowVisible(control) != 0
                    && IsWindowEnabled(control) != 0
                    && GetWindowRect(control, &mut rect) != 0
                    && (rect.left..rect.right).contains(&point.x)
                    && (rect.top..rect.bottom).contains(&point.y)
            };
            let area = (rect.right - rect.left) as i64 * (rect.bottom - rect.top) as i64;
            inside.then_some((area, Target { id, window: false, hwnd: control }))
        })
        .min_by_key(|(area, _)| *area)
        .map(|(_, inner)| inner)
        .or(Some(target))
}

fn cursor_position() -> POINT {
    let mut point = POINT::default();
    // SAFETY: plain call.
    unsafe { GetCursorPos(&mut point) };
    point
}

fn copy(point: &POINT) -> POINT {
    POINT { x: point.x, y: point.y }
}

fn pressed(key: i32) -> bool {
    // SAFETY: plain call.
    unsafe { GetKeyState(key) < 0 }
}

/// A key as shortcuts are written, or nothing for Shift and the like.
fn key_name(key: u32) -> Option<String> {
    let name = match key {
        0x0D => "Enter".to_string(),
        0x1B => "Escape".into(),
        0x20 => "Space".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x2E => "Delete".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x60..=0x69 => char::from(b'0' + (key - 0x60) as u8).to_string(),
        0x6A => "*".into(),
        0x6B => "Plus".into(),
        0x6D => "Minus".into(),
        0x6E => ".".into(),
        0x6F => "/".into(),
        0x70..=0x7B => format!("F{}", key - 0x6F),
        // A key an input method took, and Shift, Ctrl, Alt, Caps Lock, Windows.
        0xE5 | 0x10..=0x14 | 0x5B..=0x5D | 0x90 | 0x91 | 0xA0..=0xA5 => return None,
        _ => {
            // SAFETY: plain call; the high bit marks dead keys.
            let code = unsafe { MapVirtualKeyW(key, 2) } & 0x7fff_ffff;
            match char::from_u32(code).filter(|c| *c > ' ')? {
                '+' => "Plus".into(),
                '-' => "Minus".into(),
                ',' => "Comma".into(),
                c => c.to_uppercase().to_string(),
            }
        }
    };
    let (ctrl, shift, alt) = (pressed(0x11), pressed(0x10), pressed(0x12));
    // AltGr types characters; it is not Ctrl+Alt.
    let types = ctrl && alt && pressed(0xA5);
    let mut out = String::new();
    for (on, word) in [(ctrl && !types, "Ctrl+"), (shift, "Shift+"), (alt && !types, "Alt+")] {
        if on {
            out.push_str(word);
        }
    }
    Some(out + &name)
}

/// See a message before its control does. True keeps it from the control.
pub(super) fn before(message: &MSG) -> bool {
    match message.message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_LBUTTONUP | WM_MOUSEMOVE | WM_RBUTTONUP => mouse(message),
        WM_MOUSEWHEEL => {
            let point = cursor_position();
            // SAFETY: plain call.
            let under = unsafe { WindowFromPoint(copy(&point)) };
            let Some(target) = target_at(under, &point) else {
                return false;
            };
            let notches = ((message.wParam >> 16) & 0xffff) as u16 as i16 as f64 / 120.0;
            let (x, y) = target.at(point);
            !send(target.event(EventKind::Wheel).at(x, y).with_text(notches.to_string()))
        }
        WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP => key(message),
        _ => false,
    }
}

fn mouse(message: &MSG) -> bool {
    let mut point = POINT {
        x: (message.lParam & 0xffff) as u16 as i16 as i32,
        y: ((message.lParam >> 16) & 0xffff) as u16 as i16 as i32,
    };
    // SAFETY: plain call.
    unsafe { ClientToScreen(message.hwnd, &mut point) };
    let held = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if message.message == WM_MOUSEMOVE && message.wParam & 1 == 0 {
            state.down = None;
        }
        state.down
    });
    let target = match held {
        Some(target) if matches!(message.message, WM_MOUSEMOVE | WM_LBUTTONUP) => target,
        _ => match target_at(message.hwnd, &point) {
            Some(target) => target,
            None => return false,
        },
    };
    let kind = target.kind();
    // Pictures and canvases report their own mouse in `bitmap_proc`.
    let reports_itself = kind.is_some_and(ControlKind::is_bitmap);
    let (x, y) = target.at(copy(&point));
    let event = |kind: EventKind| target.event(kind).at(x, y);
    match message.message {
        WM_MOUSEMOVE => {
            if held.is_none() {
                hover(Some(target));
            }
            if !reports_itself {
                send(event(EventKind::MouseMove));
            }
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            STATE.with(|state| state.borrow_mut().down = Some(target));
            if !reports_itself {
                send(event(EventKind::MouseDown));
            }
            if message.message == WM_LBUTTONDBLCLK {
                send(event(EventKind::DoubleClick));
            }
        }
        WM_LBUTTONUP => {
            STATE.with(|state| state.borrow_mut().down = None);
            if !reports_itself && held.is_some() {
                // Once the control is done, so that handlers see its new state.
                post(event(EventKind::MouseUp));
            }
        }
        // Lists that wait for a drag tell of right clicks themselves.
        _ if matches!(kind, Some(ControlKind::Table | ControlKind::Tree)) => {}
        _ => {
            if kind == Some(ControlKind::ListBox) {
                data::select_under(target.id, &point);
            }
            return !send(event(EventKind::RightClick));
        }
    }
    false
}

/// A table or tree took the button's release for itself.
pub(super) fn released(id: usize) {
    let down = STATE.with(|state| {
        let mut state = state.borrow_mut();
        if state.down.is_some_and(|down| !down.window && down.id == id) { state.down.take() } else { None }
    });
    if let Some(target) = down {
        let (x, y) = target.at(cursor_position());
        post(target.event(EventKind::MouseUp).at(x, y));
    }
}

pub(super) fn right_clicked(id: usize) {
    let hwnd = STATE.with(|state| state.borrow().controls.get(&id).map(|entry| entry.hwnd));
    if let Some(hwnd) = hwnd {
        let target = Target { id, window: false, hwnd };
        let (x, y) = target.at(cursor_position());
        post(target.event(EventKind::RightClick).at(x, y));
    }
}

fn key(message: &MSG) -> bool {
    if data::editing_key(message) {
        return true;
    }
    let Some(target) = target_of(message.hwnd) else {
        return false;
    };
    let key = message.wParam as u32;
    let up = matches!(message.message, WM_KEYUP | WM_SYSKEYUP);
    let kind = target.kind();
    // An open list uses the keys itself.
    // SAFETY: a message to our own combo box.
    if kind == Some(ControlKind::ComboBox) && unsafe { SendMessageW(target.hwnd, 0x0157, 0, 0) } != 0 {
        return false;
    }
    // The key with a menu on it, or Shift+F10.
    if (up && key == 0x5D) || (!up && key == 0x79 && pressed(0x10)) {
        return !send(target.event(EventKind::RightClick).at(8.0, 8.0));
    }
    let Some(name) = key_name(key) else {
        return false;
    };
    let enter = name == "Enter";
    if up {
        send(target.event(EventKind::KeyUp).with_text(name));
        return false;
    }
    if !send(target.event(EventKind::KeyDown).with_text(name)) {
        return true;
    }
    if enter && matches!(kind, Some(ControlKind::Button | ControlKind::Toggle)) {
        // SAFETY: a message to our own button.
        unsafe { SendMessageW(target.hwnd, BM_CLICK, 0, 0) };
        return true;
    }
    false
}

/// Report what the mouse entered and left.
fn hover(target: Option<Target>) {
    let id = target.filter(|target| !target.window).map(|target| target.id);
    let before = STATE.with(|state| std::mem::replace(&mut state.borrow_mut().hover, id));
    if before == id {
        return;
    }
    for (changed, kind) in [(before, EventKind::MouseLeave), (id, EventKind::MouseEnter)] {
        let Some(changed) = changed else {
            continue;
        };
        if kind_of(changed) == Some(ControlKind::Button) {
            looks::update_button(changed);
        }
        send(Event::new(changed, kind));
    }
}

/// Once a tick: notice that the mouse left.
pub(super) fn check_hover() {
    let (hovered, held) = STATE.with(|state| {
        let state = state.borrow();
        (state.hover, state.down.is_some())
    });
    if hovered.is_none() || held {
        return;
    }
    let point = cursor_position();
    // SAFETY: plain call.
    let under = unsafe { WindowFromPoint(copy(&point)) };
    hover(target_at(under, &point));
}

/// After each message: notice where the keyboard went.
pub(super) fn check_focus() {
    // SAFETY: plain call.
    let focus = unsafe { GetFocus() };
    data::end_edit_unless(focus);
    let id = target_of(focus).filter(|target| !target.window).map(|target| target.id);
    let before = STATE.with(|state| std::mem::replace(&mut state.borrow_mut().focus, id));
    if before == id {
        return;
    }
    if let Some(before) = before {
        if kind_of(before) == Some(ControlKind::NumberBox) {
            data::tidy_number(before);
        }
        send(Event::new(before, EventKind::Blur));
    }
    if let Some(id) = id {
        send(Event::new(id, EventKind::Focus));
    }
}

/// WM_DROPFILES.
pub(super) fn dropped(hwnd: HWND, drop: HANDLE) {
    let mut point = POINT::default();
    let mut paths = Vec::new();
    // SAFETY: `drop` is what Windows passed; the buffer has room for each path.
    unsafe {
        DragQueryPoint(drop, &mut point);
        for index in 0..DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0) {
            let length = DragQueryFileW(drop, index, std::ptr::null_mut(), 0) as usize;
            let mut path = vec![0u16; length + 1];
            DragQueryFileW(drop, index, path.as_mut_ptr(), path.len() as u32);
            paths.push(String::from_utf16_lossy(&path[..length]));
        }
        DragFinish(drop);
    }
    let (index, scale) = STATE.with(|state| {
        let state = state.borrow();
        (state.window_index.get(&(hwnd as usize)).copied(), state.scale.max(1.0) as f64)
    });
    if let Some(index) = index
        && !paths.is_empty()
    {
        post(
            Event::window(index, EventKind::Drop)
                .at(point.x as f64 / scale, point.y as f64 / scale)
                .with_text(paths.join("\n")),
        );
    }
}

/// The pointer a control asks for, as WM_SETCURSOR wants it.
pub(super) fn set_cursor(hwnd: HWND) -> bool {
    let point = cursor_position();
    let Some(target) = target_at(hwnd, &point) else {
        return false;
    };
    let cursor = STATE.with(|state| {
        let state = state.borrow();
        state.controls.get(&target.id).filter(|_| !target.window).map(|entry| entry.extra.cursor)
    });
    match cursor {
        Some(cursor) if cursor != 0 => {
            // SAFETY: one of the system's cursors.
            unsafe { SetCursor(cursor as HANDLE) };
            true
        }
        _ => false,
    }
}
