//! The menu bar, context menus and the icon in the system's bar.

use super::super::menu::{Entry as MenuEntry, Shortcut, plain_text};
use super::*;

/// The key AppKit knows a shortcut by, and its modifiers.
fn key_equivalent(shortcut: &Shortcut) -> (String, usize) {
    let function = |code: u32| char::from_u32(code).map(String::from).unwrap_or_default();
    let key = match shortcut.key.as_str() {
        "Enter" => "\r".to_string(),
        "Escape" => "\u{1b}".into(),
        "Tab" => "\t".into(),
        "Backspace" => "\u{8}".into(),
        "Delete" => function(0xF728),
        "Insert" => function(0xF727),
        "Home" => function(0xF729),
        "End" => function(0xF72B),
        "PageUp" => function(0xF72C),
        "PageDown" => function(0xF72D),
        "Up" => function(0xF700),
        "Down" => function(0xF701),
        "Left" => function(0xF702),
        "Right" => function(0xF703),
        key => match (shortcut.character(), key.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())) {
            // A capital letter would add Shift by itself.
            (Some(character), _) => character.to_lowercase().to_string(),
            (None, Some(number)) => function(0xF703 + number),
            _ => String::new(),
        },
    };
    let mask = [(shortcut.ctrl, 1 << 20), (shortcut.shift, 1 << 17), (shortcut.alt, 1 << 19)];
    (key, mask.iter().filter(|(on, _)| *on).map(|(_, mask)| mask).sum())
}

fn describe(item: Id, entry: &MenuEntry) {
    // SAFETY: a menu item of ours.
    unsafe {
        send!(item, "setTitle:", ns_string(&plain_text(&entry.text)) => Id; ());
        send!(item, "setEnabled:", entry.enabled as i8 => i8; ());
        send!(item, "setState:", (entry.checked && !entry.submenu) as isize => isize; ());
    }
}

/// Add `entries` to `root`; the items by entry id.
fn fill(target: Id, root: Id, entries: &[MenuEntry]) -> Vec<(usize, Id)> {
    let mut menus: Vec<Id> = Vec::with_capacity(entries.len());
    let mut items = Vec::new();
    for entry in entries {
        let owner = entry.parent.map_or(root, |parent| menus.get(parent).copied().unwrap_or(NIL));
        let mut own = NIL;
        // SAFETY: menu objects made and configured on the main thread.
        unsafe {
            if entry.separator {
                let line: Id = send!(class("NSMenuItem"), "separatorItem"; Id);
                send!(owner, "addItem:", line => Id; ());
            } else {
                let (key, mask) = entry.shortcut.as_ref().map(key_equivalent).unwrap_or_default();
                let action = if entry.submenu { NIL } else { sel("menuChosen:") };
                let item: Id = send!(
                    owner,
                    "addItemWithTitle:action:keyEquivalent:",
                    ns_string("") => Id, action => Sel, ns_string(&key) => Id;
                    Id
                );
                send!(item, "setKeyEquivalentModifierMask:", mask => usize; ());
                send!(item, "setTarget:", target => Id; ());
                send!(item, "setTag:", entry.id as isize => isize; ());
                describe(item, entry);
                if entry.submenu {
                    own = new_menu(&plain_text(&entry.text));
                    send!(item, "setSubmenu:", own => Id; ());
                }
                items.push((entry.id, item));
            }
        }
        menus.push(own);
    }
    items
}

/// An empty menu whose items are enabled as we say.
fn new_menu(title: &str) -> Id {
    // SAFETY: a new autoreleased menu.
    unsafe {
        let menu: Id = send!(class("NSMenu"), "alloc"; Id);
        let menu: Id = send!(menu, "initWithTitle:", ns_string(title) => Id; Id);
        send!(menu, "setAutoenablesItems:", 0i8 => i8; ());
        send!(menu, "autorelease"; Id)
    }
}

/// Put a window's menus in the bar at the top of the screen: the app's own
/// menu first, then the form's, then the usual Edit commands.
pub(super) fn show_bar(target: Id, window: usize) {
    let main = main_window();
    let entries = STATE.with(|state| {
        let state = state.borrow();
        let own = state.menus.get(&window).filter(|menu| !menu.is_empty());
        own.or_else(|| state.menus.get(&0)).cloned().unwrap_or_default()
    });
    // SAFETY: AppKit calls on the main thread with valid objects.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        crate::macos::set_native_app_menu(main, &rust_string(send!(main, "title"; Id)));
        let bar: Id = send!(input::application(), "mainMenu"; Id);
        let usual: Id = send!(bar, "itemAtIndex:", 1isize => isize; Id);
        send!(usual, "retain"; Id);
        send!(bar, "removeItemAtIndex:", 1isize => isize; ());
        let items = fill(target, bar, &entries);
        let edit = entries
            .iter()
            .position(|entry| entry.parent.is_none() && plain_text(&entry.text).eq_ignore_ascii_case("edit"));
        let own_edit = edit.and_then(|index| items.iter().find(|(id, _)| *id == entries[index].id));
        if let Some((_, own)) = own_edit {
            // Text boxes need Copy, Paste and the like even so.
            let own: Id = send!(*own, "submenu"; Id);
            let from: Id = send!(usual, "submenu"; Id);
            let line: Id = send!(class("NSMenuItem"), "separatorItem"; Id);
            send!(own, "addItem:", line => Id; ());
            while send!(from, "numberOfItems"; isize) > 0 {
                let item: Id = send!(from, "itemAtIndex:", 0isize => isize; Id);
                send!(item, "retain"; Id);
                send!(from, "removeItemAtIndex:", 0isize => isize; ());
                send!(own, "addItem:", item => Id; ());
                send!(item, "release"; ());
            }
        } else {
            send!(bar, "addItem:", usual => Id; ());
        }
        send!(usual, "release"; ());
        // The bar keeps the items for as long as it is shown.
        STATE.with(|state| state.borrow_mut().menu_items = items.into_iter().collect());
        objc_autoreleasePoolPop(pool);
    }
}

pub(super) fn update(window: usize, entry: &MenuEntry) {
    let item = STATE.with(|state| {
        let mut state = state.borrow_mut();
        let menu = state.menus.get_mut(&window)?;
        *menu.iter_mut().find(|old| old.id == entry.id)? = entry.clone();
        state.menu_items.get(&entry.id).copied()
    });
    if let Some(item) = item {
        describe(item, entry);
    }
}

pub(super) extern "C" fn menu_chosen(_this: Id, _cmd: Sel, item: Id) {
    guarded(|| {
        // SAFETY: one of our menu items.
        let id = unsafe { send!(item, "tag"; isize) } as usize;
        let taken = STATE.with(|state| {
            let mut state = state.borrow_mut();
            let open = state.popup.is_some();
            if open {
                state.popup = Some(Some(id));
            }
            open
        });
        if !taken {
            send_event(Event::new(id, EventKind::Menu));
        }
    });
}

/// Show a menu at the pointer and wait. AppKit may tell of the choice only
/// after this; [`menu_chosen`] then reports it by itself.
pub(super) fn popup(target: Id, entries: &[MenuEntry]) -> Option<usize> {
    STATE.with(|state| state.borrow_mut().popup = Some(None));
    // SAFETY: a menu made and shown on the main thread.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let menu = new_menu("");
        fill(target, menu, entries);
        let at: NSPoint = send!(class("NSEvent"), "mouseLocation"; NSPoint);
        send!(
            menu,
            "popUpMenuPositioningItem:atLocation:inView:",
            NIL => Id, at => NSPoint, NIL => Id;
            i8
        );
        objc_autoreleasePoolPop(pool);
    }
    STATE.with(|state| state.borrow_mut().popup.take()).flatten()
}

pub(super) fn set_tray(target: Id, tray: Option<&Tray>) -> Result<(), String> {
    let old = STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.tray_menu = tray.map(|tray| tray.menu.clone()).unwrap_or_default();
        state.tray
    });
    // SAFETY: the system's status bar and an item we retain.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let bar: Id = send!(class("NSStatusBar"), "systemStatusBar"; Id);
        let item = match (tray, old) {
            (None, Some(old)) => {
                send!(bar, "removeStatusItem:", old => Id; ());
                send!(old, "release"; ());
                None
            }
            (None, None) => None,
            (Some(_), Some(old)) => Some(old),
            (Some(_), None) => {
                let item: Id = send!(bar, "statusItemWithLength:", -1.0f64 => f64; Id);
                Some(send!(item, "retain"; Id))
            }
        };
        if let (Some(item), Some(tray)) = (item, tray) {
            let button: Id = send!(item, "button"; Id);
            let image = make_image(&tray.icon, 18.0, 18.0);
            send!(button, "setImage:", image => Id; ());
            send!(button, "setToolTip:", ns_string(&tray.tooltip) => Id; ());
            send!(button, "setTarget:", target => Id; ());
            send!(button, "setAction:", sel("trayClicked:") => Sel; ());
            // Either button, when it is let go.
            send!(button, "sendActionOn:", (1usize << 2) | (1 << 4) => usize; isize);
        }
        STATE.with(|state| state.borrow_mut().tray = item);
        objc_autoreleasePoolPop(pool);
    }
    Ok(())
}

pub(super) extern "C" fn tray_clicked(this: Id, _cmd: Sel, _sender: Id) {
    guarded(|| {
        // SAFETY: the event that clicked the icon.
        let right = unsafe {
            let event: Id = send!(input::application(), "currentEvent"; Id);
            !event.is_null() && send!(event, "type"; usize) == 4
        };
        let kind = if right { EventKind::RightClick } else { EventKind::Click };
        if !send_event(Event::new(TRAY_CONTROL, kind)) {
            return;
        }
        // On a Mac either button opens the menu.
        let menu = STATE.with(|state| state.borrow().tray_menu.clone());
        if !menu.is_empty()
            && let Some(id) = popup(this, &menu)
        {
            send_event(Event::new(id, EventKind::Menu));
        }
    });
}
