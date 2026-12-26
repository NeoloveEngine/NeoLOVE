//! What happens when the user does something: events from the toolkit become
//! calls to the script's handlers.

use super::form::{self, ControlKind};
use super::layout;
use super::state::{Current, Part, State, Target};
use super::{
    Event, EventKind, FileDialog, FileDialogKind, Prop, Scripts, Shared, TRAY_CONTROL, api, bitmap, properties, report, tick,
};
use mlua::Lua;
use std::path::Path;

/// Handle one event. False asks the toolkit not to do what it does by itself.
pub(super) fn dispatch(lua: &Lua, state: &Shared, scripts: &Scripts, event: Event) -> bool {
    if event.kind == EventKind::Tick {
        tick(lua, state, scripts);
        state.borrow_mut().flush();
        return true;
    }
    let (previous, cancelled) = {
        let mut state = state.borrow_mut();
        // Most mouse movement interests nobody.
        if event.kind == EventKind::MouseMove
            && state.pressed.is_none()
            && !event.window
            && !state.handlers.contains_key(&(event.control, event.kind))
        {
            return true;
        }
        (state.current.take(), std::mem::take(&mut state.cancelled))
    };
    let go_on = if event.kind == EventKind::Menu {
        choose(state, event.control);
        true
    } else if event.control == TRAY_CONTROL {
        call(state, &Target::Tray, "tray", &event)
    } else if event.window {
        window_event(state, event)
    } else {
        control_event(state, event)
    };
    let mut state = state.borrow_mut();
    state.current = previous;
    state.cancelled = cancelled;
    state.flush();
    go_on
}

/// Run the handlers of `target` for `event`. False when one cancelled it.
fn call(state: &Shared, target: &Target, name: &str, event: &Event) -> bool {
    call_handlers(state, target, event.kind, name, event, true)
}

/// Run handlers for `kind`, which may differ from what the toolkit said.
pub(super) fn call_handlers(
    state: &Shared,
    target: &Target,
    kind: EventKind,
    name: &str,
    event: &Event,
    position: bool,
) -> bool {
    let handlers = {
        let mut state = state.borrow_mut();
        let Some(handlers) = state.handlers.get(&(target.key(), kind)).cloned() else {
            return true;
        };
        state.cancelled = false;
        let (row, column) = match (kind, target) {
            (EventKind::Edit, _) => (event.x as i64, event.y as i64),
            // Which item of its menu was chosen.
            (EventKind::Click, Target::Command(_)) => (event.x as i64, -1),
            (EventKind::ColumnClick, _) => (-1, event.x as i64),
            (_, Target::Control(id)) if state.control(*id).kind.has_selection() => {
                (state.backend.number(*id, Prop::Selected) as i64, -1)
            }
            _ => (-1, -1),
        };
        state.current = Some(Current {
            kind,
            name: name.to_string(),
            x: event.x,
            y: event.y,
            text: event.text.clone(),
            row,
            column,
        });
        handlers
    };
    let position = position && (kind.is_pointer() || kind == EventKind::Click);
    for handler in handlers {
        let result = if position {
            handler.call::<()>((name, event.x, event.y))
        } else {
            handler.call::<()>(name)
        };
        if let Err(error) = result {
            report(&format!("{name} {} handler", kind.name()), &error);
        }
    }
    !state.borrow().cancelled
}

fn window_event(state: &Shared, event: Event) -> bool {
    let window = event.control;
    let name = {
        let mut state = state.borrow_mut();
        let Some((name, size)) = state.windows.get(window).map(|window| (window.name.clone(), window.size)) else {
            return true;
        };
        match event.kind {
            EventKind::Close => {
                state.remember_places();
                state.windows[window].open = false;
            }
            EventKind::Resize => {
                state.window_resized(window, event.x as f32, event.y as f32);
                // Toolkits also tell of the size they were asked for.
                if state.windows[window].size == size {
                    return true;
                }
            }
            _ => {}
        }
        name
    };
    match event.kind {
        EventKind::KeyDown => return key_down(state, window, None, &event),
        EventKind::Drop => return drop_files(state, window, &event),
        EventKind::Resize => tell_resized(state),
        _ => {}
    }
    let go_on = call(state, &Target::Window(window), &name, &event);
    if event.kind == EventKind::RightClick && go_on {
        let menu = state.borrow().windows[window].form.context_menu.clone();
        return !popup(state, window, &menu);
    }
    go_on
}

/// Run the "resize" handlers of controls that the layout changed.
pub(super) fn tell_resized(state: &Shared) {
    let resized = std::mem::take(&mut state.borrow_mut().resized);
    for id in resized {
        let name = {
            let state = state.borrow();
            if state.live(id).is_none() {
                continue;
            }
            state.display_name(id)
        };
        call_handlers(
            state,
            &Target::Control(id),
            EventKind::Resize,
            &name,
            &Event::new(id, EventKind::Resize),
            false,
        );
    }
}

fn control_event(state: &Shared, event: Event) -> bool {
    let id = event.control;
    let (name, kind, window, part) = {
        let state = state.borrow();
        let Some(live) = state.live(id) else {
            return true;
        };
        (state.display_name(id), live.control.kind, live.window, live.part)
    };
    if let Some(part) = part {
        if let (Part::Tool(choice), EventKind::Click) = (part, event.kind) {
            choose(state, choice);
        }
        return true;
    }
    let target = Target::Control(id);
    match event.kind {
        EventKind::MouseDown => state.borrow_mut().pressed = Some((id, event.x, event.y)),
        EventKind::KeyDown => return key_down(state, window, Some(id), &event),
        EventKind::KeyUp => {
            let form = state.borrow().windows[window].name.clone();
            return call(state, &target, &name, &event)
                && call(state, &Target::Window(window), &form, &event);
        }
        EventKind::RightClick => return right_click(state, window, id, &name, &event),
        EventKind::ColumnClick => {
            let go_on = call(state, &target, &name, &event);
            if go_on && state.borrow().control(id).sortable {
                properties::sort_by_click(&mut state.borrow_mut(), id, event.x as usize);
            }
            return go_on;
        }
        EventKind::Edit => {
            let accepted = call(state, &target, &name, &event);
            let mut state = state.borrow_mut();
            if accepted && let Some(live) = state.live(id) {
                let columns = live.control.columns.len();
                if let Some(row) = state.control_mut(id).rows.get_mut(event.x as usize) {
                    row.resize(row.len().max(columns), String::new());
                    if let Some(cell) = row.get_mut(event.y as usize) {
                        cell.clone_from(&event.text);
                    }
                }
            } else if state.live(id).is_some() {
                // The cell goes back to what it was.
                state.rows_changed(id);
            }
            return accepted;
        }
        _ => {}
    }
    match kind {
        ControlKind::Split => return drag_split(state, id, &name, &event),
        ControlKind::RadioButton if event.kind == EventKind::Click => select_radio(state, id),
        ControlKind::FilePicker if event.kind == EventKind::Click => {
            // Browse... was pressed: the runtime opens the dialog.
            if browse(state, id) {
                return call_handlers(state, &target, EventKind::Change, &name, &event, false);
            }
            return true;
        }
        ControlKind::ColorButton if event.kind == EventKind::Click => {
            if choose_color(state, id) {
                call_handlers(state, &target, EventKind::Change, &name, &event, false);
            }
            return true;
        }
        ControlKind::Link if event.kind == EventKind::Click => {
            let url = state.borrow().control(id).url.clone();
            if !url.is_empty()
                && let Err(error) = api::open_target(state, &url)
            {
                report(&format!("{name}'s url"), &error);
            }
        }
        ControlKind::Tabs if event.kind == EventKind::Change => {
            state.borrow_mut().selection_changed(id);
            tell_resized(state);
        }
        _ => {}
    }
    let mut go_on = call_handlers(
        state,
        &target,
        event.kind,
        &name,
        &event,
        kind.passes_position(event.kind.name()),
    );
    if kind.has_checked() && event.kind == EventKind::Click {
        call_handlers(state, &target, EventKind::Change, &name, &event, false);
    }
    if event.kind == EventKind::MouseUp {
        let pressed = state.borrow_mut().pressed.take();
        // Toolkits report clicks on buttons and pictures by themselves.
        let clicks_itself = kind.is_bitmap()
            || kind.has_checked()
            || matches!(
                kind,
                ControlKind::Button | ControlKind::Link | ControlKind::ColorButton | ControlKind::FilePicker
            );
        if !clicks_itself && pressed.is_some_and(|pressed| pressed.0 == id) && state.borrow().live(id).is_some() {
            go_on &= call_handlers(state, &target, EventKind::Click, &name, &event, false);
        }
    }
    go_on
}

/// The bar of a split control was pressed, dragged or let go.
fn drag_split(state: &Shared, id: usize, name: &str, event: &Event) -> bool {
    let changed = {
        let mut state = state.borrow_mut();
        let pressed = state.pressed.filter(|pressed| pressed.0 == id);
        match (event.kind, pressed) {
            (EventKind::MouseMove, Some((_, x, y))) => {
                let window = state.live(id).map_or(0, |live| live.window);
                let control = state.control_mut(id);
                let moved = if control.vertical { event.y - y } else { event.x - x };
                let before = layout::split_position(control);
                control.value = before as f64 + moved;
                let after = layout::split_position(control);
                control.value = after as f64;
                if after != before {
                    state.sync(window);
                }
                after != before
            }
            (EventKind::MouseUp, _) => {
                state.pressed = None;
                false
            }
            _ => false,
        }
    };
    if changed {
        tell_resized(state);
        call_handlers(state, &Target::Control(id), EventKind::Change, name, event, false);
    }
    true
}

fn key_down(state: &Shared, window: usize, focused: Option<usize>, event: &Event) -> bool {
    if let Some(id) = focused {
        let name = state.borrow().display_name(id);
        if !call(state, &Target::Control(id), &name, event) {
            return false;
        }
    }
    let form = state.borrow().windows[window].name.clone();
    if !call(state, &Target::Window(window), &form, event) {
        return false;
    }
    let choice = state.borrow_mut().shortcut(window, &event.text);
    if let Some(choice) = choice {
        choose(state, choice);
        return false;
    }
    // Enter and Escape press the form's accept and cancel buttons.
    let button = {
        let state = state.borrow();
        let form = &state.windows[window].form;
        let keeps_enter = focused.and_then(|id| state.live(id)).is_some_and(|live| {
            matches!(
                live.control.kind,
                ControlKind::TextArea | ControlKind::Button | ControlKind::Link | ControlKind::ColorButton
            )
        });
        let button = match event.text.as_str() {
            "Enter" if !keeps_enter => &form.accept_button,
            "Escape" => &form.cancel_button,
            _ => return true,
        };
        if button.is_empty() {
            return true;
        }
        state
            .find_in(window, button)
            .filter(|&id| state.shown(id) && state.usable(id))
    };
    let Some(button) = button else {
        return true;
    };
    let backend = state.borrow().backend.clone();
    backend.click(button);
    false
}

/// Show the context menu `name` and run what the user chose. False when there
/// is no such menu.
pub(super) fn popup(state: &Shared, window: usize, name: &str) -> bool {
    let menu = state.borrow_mut().context_menu(window, name);
    let Some(entries) = menu else {
        return false;
    };
    let chosen = match api::scripted_answer(state, "popup", name) {
        // Tests answer with the item's name or text.
        Some(answer) => entries.iter().map(|entry| entry.id).find(|&id| {
            let state = state.borrow();
            let choice = &state.choices[id];
            answer.as_str().is_some_and(|wanted| wanted == choice.name || wanted == choice.text)
        }),
        None => {
            let backend = state.borrow().backend.clone();
            backend.popup(window, &entries)
        }
    };
    if let Some(id) = chosen {
        choose(state, id);
    }
    true
}

fn right_click(state: &Shared, window: usize, id: usize, name: &str, event: &Event) -> bool {
    if !call(state, &Target::Control(id), name, event) {
        return false;
    }
    let menu = {
        let state = state.borrow();
        if state.live(id).is_none() {
            return true;
        }
        let control = state.control(id);
        // Text boxes keep the toolkit's Cut, Copy and Paste unless they have a
        // menu of their own.
        let own = &control.context_menu;
        if !own.is_empty() || control.kind.is_text_input() {
            own.clone()
        } else {
            state
                .ancestors(id)
                .into_iter()
                .map(|ancestor| &state.control(ancestor).context_menu)
                .chain([&state.windows[window].form.context_menu])
                .find(|menu| !menu.is_empty())
                .cloned()
                .unwrap_or_default()
        }
    };
    !popup(state, window, &menu)
}

/// Run the command behind a menu entry or toolbar button. An entry nobody
/// handles goes to the menu it is in.
pub(super) fn choose(state: &Shared, id: usize) {
    let Some(choice) = state.borrow_mut().choose(id) else {
        return;
    };
    let event = Event::new(choice.index, EventKind::Click).with_text(choice.text.clone());
    for name in [&choice.name, &choice.owner] {
        if name.is_empty() {
            continue;
        }
        let (target, shown_name) = {
            let mut state = state.borrow_mut();
            let command = state.command_key(choice.window, name);
            (Target::Command(command), state.command_name(command))
        };
        let handled = state
            .borrow()
            .handlers
            .contains_key(&(target.key(), EventKind::Click));
        if handled {
            let event = Event { x: choice.index as f64, ..event.clone() };
            call_handlers(state, &target, EventKind::Click, &shown_name, &event, false);
            return;
        }
    }
}

/// Run a command as if its first menu entry was chosen.
pub(super) fn choose_command(state: &Shared, command: usize) {
    let id = state.borrow_mut().command_choice(command);
    if let Some(id) = id {
        choose(state, id);
    }
}

/// Files dropped on a window go to the innermost control there with a "drop"
/// handler, else to a file picker, else to the form.
fn drop_files(state: &Shared, window: usize, event: &Event) -> bool {
    let under = state.borrow().controls_at(window, event.x, event.y);
    for (id, x, y) in under {
        let (name, kind, handled, usable) = {
            let state = state.borrow();
            let handled = state.handlers.contains_key(&(id, EventKind::Drop));
            (state.display_name(id), state.control(id).kind, handled, state.usable(id))
        };
        if !usable {
            continue;
        }
        let event = event.clone().at(x, y);
        if handled {
            return call(state, &Target::Control(id), &name, &event);
        }
        if kind == ControlKind::FilePicker {
            let path = event.text.lines().next().unwrap_or_default().to_string();
            state.borrow_mut().set_text(id, &path);
            return call_handlers(state, &Target::Control(id), EventKind::Change, &name, &event, false);
        }
    }
    let name = state.borrow().windows[window].name.clone();
    call(state, &Target::Window(window), &name, event)
}

/// A File Picker's Browse... button: show its dialog and put the chosen path
/// in its box. True when the user chose one.
pub(super) fn browse(state: &Shared, id: usize) -> bool {
    let request = {
        let state = state.borrow();
        let control = state.control(id);
        let current = state.backend.text(id);
        let kind = match control.mode {
            form::PickMode::Open => FileDialogKind::Open,
            form::PickMode::Save => FileDialogKind::Save,
            form::PickMode::Folder => FileDialogKind::Folder,
        };
        let title = match control.mode {
            form::PickMode::Open => "Choose a file",
            form::PickMode::Save => "Save as",
            form::PickMode::Folder => "Choose a folder",
        };
        // Start where the current path is.
        let current = (!current.trim().is_empty()).then(|| state.picture_path(current.trim()));
        let (folder, name) = match (&current, kind) {
            (Some(path), FileDialogKind::Folder) => (Some(path.clone()), None),
            (Some(path), _) => (
                path.parent().map(Path::to_path_buf),
                path.file_name().map(|name| name.to_string_lossy().into_owned()),
            ),
            (None, _) => (None, None),
        };
        FileDialog {
            kind,
            title: title.into(),
            folder,
            name: name.filter(|_| kind == FileDialogKind::Save),
            filters: form::parse_filter(&control.filter),
        }
    };
    let chosen = match api::scripted_answer(state, request.kind.name(), &request.title) {
        Some(answer) => answer.as_str().map(|path| state.borrow().picture_path(path)),
        None => {
            let backend = state.borrow().backend.clone();
            backend.file_dialog(&request).into_iter().next()
        }
    };
    let Some(path) = chosen else {
        return false;
    };
    let backend = state.borrow().backend.clone();
    backend.set_text(id, &path.to_string_lossy());
    true
}

/// A color button was pressed: ask for its color. True when the user chose.
fn choose_color(state: &Shared, id: usize) -> bool {
    let before = state.borrow().control(id).text.clone();
    let initial = bitmap::parse_color(&before).unwrap_or([255, 255, 255, 255]);
    let Some(color) = api::ask_color(state, "Choose a color", initial) else {
        return false;
    };
    let mut state = state.borrow_mut();
    if state.live(id).is_none() {
        return false;
    }
    state.set_text(id, &color);
    true
}

/// Radio buttons are grouped by the runtime, not the toolkit, so every OS
/// follows the form's `group` property the same way.
pub(super) fn select_radio(state: &Shared, control: usize) {
    state.borrow().select_radio(control);
}

impl State {
    pub(super) fn select_radio(&self, control: usize) {
        let Some(selected) = self.live(control) else {
            return;
        };
        for (index, other) in self.alive() {
            if other.window == selected.window
                && other.control.kind == ControlKind::RadioButton
                && other.control.group == selected.control.group
            {
                self.backend
                    .set_number(index, Prop::Checked, if index == control { 1.0 } else { 0.0 });
            }
        }
    }
}
