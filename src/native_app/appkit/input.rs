//! Mouse, keyboard, focus and dropped files. The application object shows
//! every event to [`before`] ahead of the control it is for.

use super::*;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_msgSendSuper();
}

#[repr(C)]
struct Super {
    receiver: Id,
    class: Id,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Target {
    /// A control, or a window when `window` is set.
    pub id: usize,
    pub window: bool,
    /// The control's view, or the window's contents.
    pub view: Id,
}

impl Target {
    fn event(self, kind: EventKind) -> Event {
        if self.window { Event::window(self.id, kind) } else { Event::new(self.id, kind) }
    }

    fn kind(self) -> Option<ControlKind> {
        if self.window { None } else { kind_of(self.id) }
    }
}

pub(super) fn kind_of(id: usize) -> Option<ControlKind> {
    STATE.with(|state| state.borrow().controls.get(&id).map(|entry| entry.kind))
}

/// The application class whose `sendEvent:` tells us of input first.
pub(super) fn application() -> Id {
    thread_local! {
        static CLASS: Cell<usize> = const { Cell::new(0) };
    }
    if CLASS.with(Cell::get) == 0 {
        // SAFETY: a new class with a valid name, method and type encoding.
        let class = unsafe {
            let class = objc_allocateClassPair(class("NSApplication"), c"NeoLOVEApplication".as_ptr(), 0);
            class_addMethod(class, sel("sendEvent:"), send_event_first as *const c_void, c"v@:@".as_ptr());
            objc_registerClassPair(class);
            class
        };
        CLASS.with(|slot| slot.set(class as usize));
    }
    // The first call decides the class of the shared application.
    // SAFETY: a subclass of NSApplication.
    unsafe { send!(CLASS.with(Cell::get) as Id, "sharedApplication"; Id) }
}

extern "C" fn send_event_first(this: Id, cmd: Sel, event: Id) {
    let mut taken = false;
    guarded(|| taken = before(event));
    if !taken {
        let parent = Super { receiver: this, class: class("NSApplication") };
        // SAFETY: calls NSApplication's own sendEvent:.
        unsafe {
            let function: unsafe extern "C" fn(*const Super, Sel, Id) =
                std::mem::transmute(objc_msgSendSuper as unsafe extern "C" fn());
            function(&parent, cmd, event);
        }
    }
    guarded(after);
}

/// The control that `view` is, or is part of.
fn control_of(view: Id) -> Option<(usize, Id)> {
    let mut at = view;
    while !at.is_null() {
        if let Some(id) = STATE.with(|state| state.borrow().by_object.get(&(at as usize)).copied()) {
            let outer = STATE.with(|state| state.borrow().controls.get(&id).map(|entry| entry.outer));
            return outer.map(|outer| (id, outer));
        }
        // SAFETY: `at` is a view.
        at = unsafe { send!(at, "superview"; Id) };
    }
    None
}

/// What is at a point of a window, both in the window's own coordinates.
fn target_at(window: Id, point: NSPoint) -> Option<Target> {
    let index = window_of(window)?;
    let content = STATE.with(|state| state.borrow().windows.get(&index).map(|window| window.content))?;
    // SAFETY: views of our own window; hitTest: takes the parent's coordinates.
    let hit: Id = unsafe {
        let parent: Id = send!(content, "superview"; Id);
        let point: NSPoint = send!(parent, "convertPoint:fromView:", point => NSPoint, NIL => Id; NSPoint);
        send!(content, "hitTest:", point => NSPoint; Id)
    };
    if hit.is_null() {
        return None;
    }
    Some(match control_of(hit) {
        Some((id, view)) => Target { id, window: false, view },
        None => Target { id: index, window: true, view: content },
    })
}

/// A window point in a target's coordinates, from its top left corner.
fn local(target: Target, point: NSPoint) -> (f64, f64) {
    // SAFETY: a view of ours.
    unsafe {
        let point: NSPoint = send!(target.view, "convertPoint:fromView:", point => NSPoint, NIL => Id; NSPoint);
        let flipped = send!(target.view, "isFlipped"; i8) != 0;
        (point.x, if flipped { point.y } else { bounds(target.view).height - point.y })
    }
}

/// The control with the keyboard.
pub(super) fn focused() -> Option<usize> {
    // SAFETY: plain queries.
    unsafe {
        let window: Id = send!(application(), "keyWindow"; Id);
        window_of(window)?;
        let mut view: Id = send!(window, "firstResponder"; Id);
        // Text fields lend the keyboard to a shared editor.
        if responds(view, "isFieldEditor") && send!(view, "isFieldEditor"; i8) != 0 {
            view = send!(view, "delegate"; Id);
        }
        if view.is_null() || !responds(view, "superview") {
            return None;
        }
        control_of(view).map(|(id, _)| id)
    }
}

const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

/// A key as shortcuts are written. Command is what others call Ctrl.
fn key_name(event: Id) -> Option<String> {
    // SAFETY: a key event.
    let (code, flags, typed) = unsafe {
        (
            send!(event, "keyCode"; u16),
            send!(event, "modifierFlags"; usize),
            rust_string(send!(event, "charactersIgnoringModifiers"; Id)),
        )
    };
    let name = match code {
        36 | 76 => "Enter".to_string(),
        53 => "Escape".into(),
        49 => "Space".into(),
        48 => "Tab".into(),
        51 => "Backspace".into(),
        117 => "Delete".into(),
        114 => "Insert".into(),
        115 => "Home".into(),
        119 => "End".into(),
        116 => "PageUp".into(),
        121 => "PageDown".into(),
        123 => "Left".into(),
        124 => "Right".into(),
        125 => "Down".into(),
        126 => "Up".into(),
        _ => {
            const KEYS: [u16; 12] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111];
            if let Some(index) = KEYS.iter().position(|key| *key == code) {
                format!("F{}", index + 1)
            } else {
                match typed.chars().next().filter(|c| !c.is_control() && *c != ' ')? {
                    '+' => "Plus".into(),
                    '-' => "Minus".into(),
                    ',' => "Comma".into(),
                    c => c.to_uppercase().to_string(),
                }
            }
        }
    };
    let mut out = String::new();
    for (mask, word) in [(COMMAND | CONTROL, "Ctrl+"), (SHIFT, "Shift+"), (OPTION, "Alt+")] {
        if flags & mask != 0 {
            out.push_str(word);
        }
    }
    Some(out + &name)
}

/// See an event before its control does. True keeps it from the control.
fn before(event: Id) -> bool {
    // SAFETY: an event from AppKit.
    let (kind, window) = unsafe { (send!(event, "type"; usize), send!(event, "window"; Id)) };
    if window.is_null() || window_of(window).is_none() || blocked(window) {
        return false;
    }
    if matches!(kind, 10 | 11) {
        return key(event, window, kind == 10);
    }
    if !matches!(kind, 1..=6 | 22) {
        return false;
    }
    // SAFETY: a mouse event.
    let point: NSPoint = unsafe { send!(event, "locationInWindow"; NSPoint) };
    let held = STATE.with(|state| state.borrow().down);
    let target = match held {
        Some(target) if matches!(kind, 2 | 6) => target,
        _ => match target_at(window, point) {
            Some(target) => target,
            // The title bar.
            None => {
                hover(None);
                return false;
            }
        },
    };
    let (x, y) = local(target, point);
    let tell = |kind: EventKind| target.event(kind).at(x, y);
    // Pictures and canvases report their own mouse.
    let reports_itself = target.kind().is_some_and(ControlKind::is_bitmap);
    // SAFETY: plain query of a mouse event.
    let flags: usize = unsafe { send!(event, "modifierFlags"; usize) };
    match kind {
        5 | 6 => {
            if held.is_none() {
                hover(Some(target));
            }
            if !reports_itself {
                send_event(tell(EventKind::MouseMove));
            }
            false
        }
        1 if flags & CONTROL == 0 => {
            STATE.with(|state| state.borrow_mut().down = Some(target));
            if !reports_itself {
                send_event(tell(EventKind::MouseDown));
            }
            // SAFETY: plain query of a mouse event.
            if unsafe { send!(event, "clickCount"; isize) } == 2 {
                send_event(tell(EventKind::DoubleClick));
            }
            false
        }
        2 => {
            released(x, y);
            false
        }
        // Control and a click count as a right click.
        1 | 3 => {
            if !target.window {
                data::select_under(target.id, point);
            }
            !send_event(tell(EventKind::RightClick))
        }
        22 => {
            // SAFETY: a scroll event.
            let notches: f64 = unsafe { send!(event, "deltaY"; f64) };
            notches != 0.0 && !send_event(tell(EventKind::Wheel).with_text(notches.to_string()))
        }
        _ => false,
    }
}

/// A modal dialog is open in front of this window.
fn blocked(window: Id) -> bool {
    STATE.with(|state| state.borrow().modal.is_some()) && window == main_window()
}

/// Report that the button was let go, once the control is done with it.
fn released(x: f64, y: f64) {
    if let Some(target) = STATE.with(|state| state.borrow_mut().down.take())
        && !target.kind().is_some_and(ControlKind::is_bitmap)
    {
        post(target.event(EventKind::MouseUp).at(x, y));
    }
}

fn key(event: Id, window: Id, down: bool) -> bool {
    let target = match focused() {
        Some(id) => Event::new(id, EventKind::KeyDown),
        None => match window_of(window) {
            Some(index) => Event::window(index, EventKind::KeyDown),
            None => return false,
        },
    };
    // Typing in a cell is the table's business.
    // SAFETY: plain queries.
    let in_cell = !target.window && kind_of(target.control) == Some(ControlKind::Table) && unsafe {
        let first: Id = send!(window, "firstResponder"; Id);
        responds(first, "isFieldEditor")
    };
    let Some(name) = key_name(event).filter(|_| !in_cell) else {
        return false;
    };
    if down {
        return !send_event(target.with_text(name));
    }
    send_event(Event { kind: EventKind::KeyUp, ..target.with_text(name) });
    false
}

/// Report what the mouse entered and left, and show the control's pointer.
fn hover(target: Option<Target>) {
    let target = target.filter(|target| !target.window);
    let id = target.map(|target| target.id);
    let (before, now) = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let cursor = |id: Option<usize>| {
            id.and_then(|id| state.controls.get(&id)).map_or(NIL, |entry| entry.more.cursor)
        };
        let before = state.hover;
        let cursors = (cursor(before), cursor(id));
        state.hover = id;
        (before, cursors)
    });
    // SAFETY: one of the system's own cursors.
    unsafe {
        if !now.1.is_null() {
            send!(now.1, "set"; ());
        } else if !now.0.is_null() {
            let arrow: Id = send!(class("NSCursor"), "arrowCursor"; Id);
            send!(arrow, "set"; ());
        }
    }
    if before == id {
        return;
    }
    if let Some(before) = before {
        send_event(Event::new(before, EventKind::MouseLeave));
    }
    if let Some(id) = id {
        send_event(Event::new(id, EventKind::MouseEnter));
    }
}

/// After each event and once a tick.
pub(super) fn after() {
    let (down, hovered) = STATE.with(|state| {
        let state = state.borrow();
        (state.down, state.hover)
    });
    // Buttons, sliders and tables keep the mouse until it is let go, and take
    // that event for themselves.
    // SAFETY: plain queries.
    unsafe {
        if let Some(target) = down
            && send!(class("NSEvent"), "pressedMouseButtons"; usize) & 1 == 0
        {
            let window: Id = send!(target.view, "window"; Id);
            let point: NSPoint = send!(window, "mouseLocationOutsideOfEventStream"; NSPoint);
            let (x, y) = local(target, point);
            released(x, y);
        }
        // Nothing moves once the mouse is outside.
        if let Some((_, outer, ..)) = hovered.and_then(handles_of) {
            let window: Id = send!(outer, "window"; Id);
            let point: NSPoint = send!(window, "mouseLocationOutsideOfEventStream"; NSPoint);
            if down.is_none() && target_at(window, point).is_none() {
                hover(None);
            }
        }
    }
    let focus = focused();
    let before = STATE.with(|state| std::mem::replace(&mut state.borrow_mut().focus, focus));
    if before != focus {
        if let Some(before) = before {
            if kind_of(before) == Some(ControlKind::NumberBox) {
                data::tidy_number(before);
            }
            send_event(Event::new(before, EventKind::Blur));
        }
        if let Some(focus) = focus {
            send_event(Event::new(focus, EventKind::Focus));
        }
    }
    for event in STATE.with(|state| std::mem::take(&mut state.borrow_mut().posted)) {
        send_event(event);
    }
}

pub(super) extern "C" fn dragging_entered(_this: Id, _cmd: Sel, _info: Id) -> usize {
    1 // copy
}

pub(super) extern "C" fn perform_drag(this: Id, _cmd: Sel, info: Id) -> i8 {
    let mut taken = 0;
    guarded(|| {
        // SAFETY: the dragging info AppKit passes to a view of ours.
        unsafe {
            let Some(index) = window_of(send!(this, "window"; Id)) else {
                return;
            };
            let board: Id = send!(info, "draggingPasteboard"; Id);
            let classes: Id = send!(class("NSArray"), "arrayWithObject:", class("NSURL") => Id; Id);
            let urls: Id = send!(board, "readObjectsForClasses:options:", classes => Id, NIL => Id; Id);
            let mut paths = Vec::new();
            for at in 0..send!(urls, "count"; usize) {
                let url: Id = send!(urls, "objectAtIndex:", at => usize; Id);
                if send!(url, "isFileURL"; i8) != 0 {
                    paths.push(rust_string(send!(url, "path"; Id)));
                }
            }
            if paths.is_empty() {
                return;
            }
            let point: NSPoint = send!(info, "draggingLocation"; NSPoint);
            let point: NSPoint = send!(this, "convertPoint:fromView:", point => NSPoint, NIL => Id; NSPoint);
            taken = 1;
            post(Event::window(index, EventKind::Drop).at(point.x, point.y).with_text(paths.join("\n")));
        }
    });
    taken
}
