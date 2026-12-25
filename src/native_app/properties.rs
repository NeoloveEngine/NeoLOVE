//! Reading and changing controls, windows and menu items from scripts.

use super::api::{number_arg, string_list, truthy, value_to_string};
use super::form::{Control, ControlKind, Form, WindowState, is_valid_name, tree_items};
use super::layout;
use super::menu::{self, MenuItem};
use super::state::{State, Target};
use super::{Prop, lua_error};
use mlua::{Lua, Table, Value};
use serde_json::Value as Json;

/// Properties the toolkit holds.
fn numeric_prop(prop: &str) -> Option<Prop> {
    Some(match prop {
        "checked" => Prop::Checked,
        "value" => Prop::Value,
        "min" => Prop::Min,
        "max" => Prop::Max,
        "selectedIndex" | "selected" => Prop::Selected,
        "scrollX" => Prop::ScrollX,
        "scrollY" => Prop::ScrollY,
        _ => return None,
    })
}

const PROPERTIES: &str = "text, checked, value, min, max, selectedIndex, selectedIndexes, selectedItem, items, rows, \
     columns, enabled, visible, focused, x, y, width, height, anchor, dock, padding, page, tooltip, font, fontSize, \
     bold, italic, underline, color, background, align, cursor, placeholder, password, readOnly, maxLength, noWrap, \
     multi, editable, sortable, vertical, indeterminate, step, decimals, url, image, fit, scrollX, scrollY, mode, \
     filter, group, tabIndex, contextMenu, kind, parent";
const WINDOW_PROPERTIES: &str = "title, x, y, width, height, minWidth, minHeight, maxWidth, maxHeight, state, \
     topmost, resizable, icon, status, padding, contextMenu, acceptButton, cancelButton, remember, visible, focused";
const ITEM_PROPERTIES: &str = "text, enabled, checked, items";

fn unknown_property(what: &str, prop: &str, known: &str) -> mlua::Error {
    lua_error(format!("forms: {what} has no property {prop:?}; use {known}"))
}

pub(super) fn to_json(value: &Value) -> mlua::Result<Json> {
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => (*flag).into(),
        Value::Integer(number) => (*number).into(),
        // Languages with one kind of number say 2.0 for 2.
        Value::Number(number) if number.fract() == 0.0 && number.abs() < 1e15 => (*number as i64).into(),
        Value::Number(number) => serde_json::Number::from_f64(*number)
            .map(Json::Number)
            .ok_or_else(|| lua_error("forms: a number must be finite"))?,
        Value::Table(table) => {
            if table.raw_len() > 0 {
                let items = table.sequence_values::<Value>();
                Json::Array(items.map(|item| to_json(&item?)).collect::<mlua::Result<_>>()?)
            } else {
                let mut map = serde_json::Map::new();
                for pair in table.clone().pairs::<Value, Value>() {
                    let (key, value) = pair?;
                    map.insert(value_to_string(&key)?, to_json(&value)?);
                }
                if map.is_empty() { Json::Array(Vec::new()) } else { Json::Object(map) }
            }
        }
        other => value_to_string(other)?.into(),
    })
}

pub(super) fn from_json(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(flag) => Value::Boolean(*flag),
        Json::Number(number) => match number.as_i64() {
            Some(integer) => Value::Integer(integer),
            // Sizes are 32-bit; don't show their rounding.
            None => number_value(number.as_f64().unwrap_or(0.0)),
        },
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table()?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index + 1, from_json(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(map) => {
            let table = lua.create_table()?;
            for (key, value) in map {
                table.raw_set(key.as_str(), from_json(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

fn number_value(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        Value::Integer(value as i64)
    } else {
        Value::Number(value)
    }
}

/// One field of a control or form as JSON, whether or not a file would
/// leave it out.
fn field(whole: &impl serde::Serialize, name: &str, usual: Json) -> mlua::Result<Json> {
    let value = serde_json::to_value(whole).map_err(|error| lua_error(error.to_string()))?;
    Ok(value.get(name).cloned().unwrap_or(usual))
}

/// What a control's field is when its file leaves it out.
fn usual_control(name: &str) -> Json {
    match name {
        "border" | "bold" | "italic" | "underline" | "password" | "readOnly" | "noWrap" | "multi" | "editable"
        | "sortable" | "vertical" | "indeterminate" => false.into(),
        "padding" | "page" | "fontSize" | "maxLength" | "step" | "decimals" | "tabIndex" => 0.into(),
        "items" | "rows" | "columns" => Json::Array(Vec::new()),
        "anchor" => "left top".into(),
        "dock" => "none".into(),
        "align" | "cursor" => "default".into(),
        _ => "".into(),
    }
}

/// `whole` with one field changed, or what is wrong with the value.
fn with_field<T: serde::Serialize + serde::de::DeserializeOwned>(whole: &T, name: &str, value: Json) -> Result<T, String> {
    let mut json = serde_json::to_value(whole).map_err(|error| error.to_string())?;
    json[name] = value;
    serde_json::from_value(json).map_err(|error| format!("{name}: {error}"))
}

pub(super) fn get_property(lua: &Lua, state: &mut State, name: &str, prop: &str) -> mlua::Result<Value> {
    match state.target(name)? {
        Target::Control(id) => get_control(lua, state, id, prop),
        Target::Window(window) => get_window(lua, state, window, prop),
        Target::Command(command) => {
            let item = state.command_item(command).cloned().unwrap_or_default();
            match prop {
                "text" => Ok(Value::String(lua.create_string(&item.text)?)),
                "enabled" => Ok(Value::Boolean(item.enabled)),
                "checked" => Ok(Value::Boolean(item.checked)),
                "items" => {
                    let texts: Vec<Json> = item.items.iter().map(|item| item.text.clone().into()).collect();
                    from_json(lua, &Json::Array(texts))
                }
                _ => Err(unknown_property("a menu item", prop, ITEM_PROPERTIES)),
            }
        }
        Target::Tray => Err(lua_error("forms: the tray icon has no properties; use forms.setTray")),
    }
}

fn get_control(lua: &Lua, state: &State, id: usize, prop: &str) -> mlua::Result<Value> {
    let control = state.control(id);
    let backend = &state.backend;
    let string = |text: &str| lua.create_string(text).map(Value::String);
    match prop {
        "text" => string(&state.text(id)),
        "selectedItem" => match control.kind {
            ControlKind::Table => {
                let index = backend.number(id, Prop::Selected);
                match control.rows.get(index as usize).filter(|_| index >= 0.0) {
                    Some(row) => string(row.first().map_or("", String::as_str)),
                    None => Ok(Value::Nil),
                }
            }
            _ => match state.selected_item(id) {
                Some(item) => string(&item),
                None => Ok(Value::Nil),
            },
        },
        "selectedIndexes" => {
            let list = lua.create_table()?;
            for index in selected_rows(state, id) {
                list.raw_push(index)?;
            }
            Ok(Value::Table(list))
        }
        // Where a tree's selected item is: "Fruit/Apple".
        "selectedPath" => {
            let index = backend.number(id, Prop::Selected);
            string(&tree_path(control, index as i64))
        }
        "focused" => Ok(Value::Boolean(backend.focused() == Some(id))),
        "x" | "y" | "width" | "height" => Ok(number_value(match prop {
            "x" => control.x,
            "y" => control.y,
            "width" => control.width,
            _ => control.height,
        } as f64)),
        "value" if control.kind == ControlKind::Split => Ok(number_value(layout::split_position(control) as f64)),
        _ => {
            if let Some(numeric) = numeric_prop(prop) {
                let value = backend.number(id, numeric);
                return Ok(if numeric == Prop::Checked {
                    Value::Boolean(value != 0.0)
                } else {
                    number_value(value)
                });
            }
            // A control's own flags; containers can still hide or disable it.
            if Control::FIELDS.contains(&prop) && prop != "name" {
                return from_json(lua, &field(control, prop, usual_control(prop))?);
            }
            Err(unknown_property(&format!("a {}", control.kind.label()), prop, PROPERTIES))
        }
    }
}

fn get_window(lua: &Lua, state: &State, window: usize, prop: &str) -> mlua::Result<Value> {
    let shown = &state.windows[window];
    let position = |pick: fn((f32, f32)) -> f32| match state.backend.frame(window).and_then(|frame| frame.position) {
        Some(position) => number_value(pick(position) as f64),
        None => Value::Integer(0),
    };
    Ok(match prop {
        "width" => number_value(shown.size.0 as f64),
        "height" => number_value(shown.size.1 as f64),
        "x" => position(|position| position.0),
        "y" => position(|position| position.1),
        "state" => Value::String(lua.create_string(state.backend.window_state(window).as_str())?),
        "focused" => Value::Boolean(
            state
                .backend
                .focused()
                .and_then(|id| state.live(id))
                .is_some_and(|live| live.window == window),
        ),
        "visible" => Value::Boolean(shown.open),
        "text" => Value::String(lua.create_string(&shown.form.title)?),
        _ if WINDOW_PROPERTIES.split(',').any(|known| known.trim() == prop) => {
            let usual = match prop {
                "topmost" | "resizable" | "remember" => Json::Bool(false),
                "icon" | "status" | "contextMenu" | "acceptButton" | "cancelButton" => "".into(),
                _ => 0.into(),
            };
            from_json(lua, &field(&shown.form, prop, usual)?)?
        }
        _ => return Err(unknown_property("a form", prop, WINDOW_PROPERTIES)),
    })
}

/// Rows the user selected, in order.
pub(super) fn selected_rows(state: &State, id: usize) -> Vec<i64> {
    let control = state.control(id);
    if control.kind.has_multi() && control.multi {
        let mut rows: Vec<i64> = state
            .backend
            .option(id, "selection")
            .split(',')
            .filter_map(|row| row.trim().parse().ok())
            .collect();
        rows.sort_unstable();
        return rows;
    }
    Some(state.backend.number(id, Prop::Selected) as i64)
        .filter(|&index| index >= 0)
        .into_iter()
        .collect()
}

fn tree_path(control: &Control, index: i64) -> String {
    let items = tree_items(&control.items);
    let Some(&(mut depth, text)) = usize::try_from(index).ok().and_then(|index| items.get(index)) else {
        return String::new();
    };
    let mut path = vec![text];
    for &(level, text) in items[..index as usize].iter().rev() {
        if level < depth {
            path.push(text);
            depth = level;
        }
    }
    path.reverse();
    path.join("/")
}

pub(super) fn set_property(state: &mut State, name: &str, prop: &str, value: &Value) -> mlua::Result<()> {
    match state.target(name)? {
        Target::Control(id) => set_control(state, id, name, prop, value),
        Target::Window(window) => set_window(state, window, prop, value),
        Target::Command(command) => set_item(state, command, prop, value),
        Target::Tray => Err(lua_error("forms: the tray icon has no properties; use forms.setTray")),
    }
}

fn set_item(state: &mut State, command: usize, prop: &str, value: &Value) -> mlua::Result<()> {
    let result = match prop {
        "text" => {
            let text = value_to_string(value)?;
            state.edit_command(command, &mut |item| item.text.clone_from(&text))
        }
        "enabled" => {
            let enabled = truthy(value);
            state.edit_command(command, &mut |item| item.enabled = enabled)
        }
        "checked" => {
            let checked = truthy(value);
            state.edit_command(command, &mut |item| item.checked = checked)
        }
        // A menu of plain texts, such as recent files. Choosing one runs the
        // menu's own handler.
        "items" => {
            let items: Vec<MenuItem> = string_list(value)?.iter().map(|text| MenuItem::new("", text, "")).collect();
            state.edit_command(command, &mut |item| item.items.clone_from(&items))
        }
        _ => return Err(unknown_property("a menu item", prop, ITEM_PROPERTIES)),
    };
    result.map_err(lua_error)
}

fn set_window(state: &mut State, window: usize, prop: &str, value: &Value) -> mlua::Result<()> {
    let number = || -> mlua::Result<f32> {
        let number = number_arg(std::slice::from_ref(value), 0, prop)? as f32;
        if number.is_finite() {
            Ok(number)
        } else {
            Err(lua_error(format!("forms: {prop} must be a finite number")))
        }
    };
    match prop {
        "title" | "text" => {
            let title = value_to_string(value)?;
            state.backend.set_title(window, &title);
            state.windows[window].form.title = title;
        }
        "width" | "height" | "x" | "y" => {
            let number = number()?;
            let mut size = state.windows[window].size;
            let mut position = None;
            match prop {
                "width" => size.0 = number.max(1.0),
                "height" => size.1 = number.max(1.0),
                _ => {
                    let (x, y) = state.backend.frame(window).and_then(|frame| frame.position).unwrap_or_default();
                    position = Some(if prop == "x" { (number, y) } else { (x, number) });
                }
            }
            state.move_window(window, position, size);
        }
        "state" => {
            let text = value_to_string(value)?;
            let wanted = WindowState::parse(&text)
                .ok_or_else(|| lua_error(format!("forms: state must be {}, not {text:?}", WindowState::choices())))?;
            state.windows[window].form.state = wanted;
            if window == 0 || state.windows[window].open {
                state.backend.set_window_state(window, wanted);
            }
        }
        // An app in the tray hides its main window instead of closing it.
        "visible" => {
            let visible = truthy(value);
            state.windows[window].open = visible;
            state.backend.show_window(window, visible, false);
        }
        "status" => {
            if !state.windows[window].form.status_bar {
                return Err(lua_error(format!(
                    "forms: the {} form has no status bar; turn it on in the designer",
                    state.windows[window].name
                )));
            }
            state.windows[window].form.status = value_to_string(value)?;
            state.show_status(window);
        }
        _ if WINDOW_PROPERTIES.split(',').any(|known| known.trim() == prop) && prop != "focused" => {
            let form = &state.windows[window].form;
            let changed: Form = with_field(form, prop, to_json(value)?).map_err(|error| lua_error(format!("forms: {error}")))?;
            state.windows[window].form = changed;
            state.send_window_options(window);
            state.sync(window);
        }
        _ => return Err(unknown_property("a form", prop, WINDOW_PROPERTIES)),
    }
    Ok(())
}

fn set_control(state: &mut State, id: usize, name: &str, prop: &str, value: &Value) -> mlua::Result<()> {
    let backend = state.backend.clone();
    let kind = state.control(id).kind;
    let window = state.live(id).map_or(0, |live| live.window);
    let wrong_kind = |what: &str| lua_error(format!("forms: {name} is a {}, not a {what}", kind.label()));
    match prop {
        "text" => state.set_text(id, &value_to_string(value)?),
        "items" => {
            let items = string_list(value)?;
            backend.set_items(id, &items);
            state.control_mut(id).items = items;
            state.selection_changed(id);
        }
        "rows" | "columns" => {
            if kind != ControlKind::Table {
                return Err(wrong_kind("Table"));
            }
            if prop == "rows" {
                state.control_mut(id).rows = row_list(value)?;
            } else {
                state.control_mut(id).columns = string_list(value)?;
            }
            state.rows_changed(id);
        }
        "selectedItem" => {
            let wanted = value_to_string(value)?;
            let control = state.control(id);
            let position = match kind {
                ControlKind::Table => control.rows.iter().position(|row| row.first() == Some(&wanted)),
                ControlKind::Tree => tree_items(&control.items).iter().position(|item| item.1 == wanted),
                _ => control.items.iter().position(|item| *item == wanted),
            };
            state.select(id, position.map_or(-1, |index| index as i64));
        }
        "selectedIndexes" => {
            let rows: Vec<String> = string_list(value)?;
            if !(kind.has_multi() && state.control(id).multi) {
                return Err(lua_error(format!("forms: {name} selects one row at a time; set its multi property first")));
            }
            state.flush_rows();
            backend.set_option(id, "selection", &rows.join(","));
        }
        "focused" => {
            if truthy(value) {
                backend.focus(id);
            }
        }
        "visible" | "enabled" => {
            let control = state.control_mut(id);
            if prop == "visible" {
                control.visible = truthy(value);
            } else {
                control.enabled = truthy(value);
            }
            state.sync(window);
        }
        "x" | "y" | "width" | "height" => {
            let number = number_arg(std::slice::from_ref(value), 0, prop)? as f32;
            if !number.is_finite() {
                return Err(lua_error(format!("forms: {prop} must be a finite number")));
            }
            let control = state.control_mut(id);
            match prop {
                "x" => control.x = number,
                "y" => control.y = number,
                "width" => control.width = number.max(1.0),
                _ => control.height = number.max(1.0),
            }
            state.rebase(id);
            state.sync(window);
        }
        "image" => {
            if !kind.is_bitmap() && kind != ControlKind::Button {
                return Err(lua_error(format!(
                    "forms: {name} is a {}, not an Image, Canvas or Button",
                    kind.label()
                )));
            }
            state.control_mut(id).image = value_to_string(value)?;
            state.load_picture(id).map_err(lua_error)?;
            state.refresh_bitmap(id);
        }
        "scrollX" | "scrollY" if kind != ControlKind::ScrollBox => return Err(wrong_kind("Scroll Box")),
        "selectedIndex" | "selected" => {
            state.select(id, number_arg(std::slice::from_ref(value), 0, prop)? as i64);
        }
        "value" if kind == ControlKind::Split => {
            state.control_mut(id).value = number_arg(std::slice::from_ref(value), 0, prop)?;
            state.sync(window);
        }
        "kind" | "parent" | "name" => {
            return Err(lua_error(format!(
                "forms: a control's {prop} cannot change; destroy it and create another"
            )));
        }
        _ => {
            if let Some(numeric) = numeric_prop(prop) {
                let number = if numeric == Prop::Checked {
                    if truthy(value) { 1.0 } else { 0.0 }
                } else {
                    number_arg(std::slice::from_ref(value), 0, prop)?
                };
                if !number.is_finite() {
                    return Err(lua_error(format!("forms: {prop} must be a finite number")));
                }
                backend.set_number(id, numeric, number);
                match numeric {
                    Prop::Min => state.control_mut(id).min = number,
                    Prop::Max => state.control_mut(id).max = number,
                    Prop::Checked if number != 0.0 && kind == ControlKind::RadioButton => state.select_radio(id),
                    _ => {}
                }
                return Ok(());
            }
            if !Control::FIELDS.contains(&prop) {
                return Err(unknown_property(&format!("a {}", kind.label()), prop, PROPERTIES));
            }
            set_field(state, id, name, prop, value)?;
        }
    }
    Ok(())
}

/// Change a property the form file describes, then whatever shows it.
fn set_field(state: &mut State, id: usize, name: &str, prop: &str, value: &Value) -> mlua::Result<()> {
    // Nothing means the usual value.
    let json = match value {
        Value::Nil => usual_control(prop),
        value => to_json(value)?,
    };
    let changed: Control = with_field(state.control(id), prop, json).map_err(|error| lua_error(format!("forms: {name}.{error}")))?;
    changed.check().map_err(|error| lua_error(format!("forms: {error}")))?;
    let window = state.live(id).map_or(0, |live| live.window);
    if prop == "contextMenu"
        && !changed.context_menu.is_empty()
        && !state.windows[window].form.context_menus.iter().any(|menu| menu.name == changed.context_menu)
    {
        return Err(lua_error(format!("forms: the form has no context menu named {:?}", changed.context_menu)));
    }
    *state.control_mut(id) = changed;
    let option = match prop {
        "anchor" | "dock" | "padding" | "page" => {
            state.rebase(id);
            state.sync(window);
            return Ok(());
        }
        "fit" => {
            state.refresh_bitmap(id);
            return Ok(());
        }
        "tabIndex" => {
            state.order_tabs(window);
            return Ok(());
        }
        "font" | "fontSize" | "bold" | "italic" | "underline" => "font",
        "readOnly" => "readonly",
        "maxLength" => "maxlength",
        "noWrap" => "nowrap",
        "vertical" if state.control(id).kind == ControlKind::Split => {
            state.sync(window);
            state.refresh_bitmap(id);
            let cursor = if state.control(id).vertical { "vertical" } else { "horizontal" };
            state.backend.set_option(id, "cursor", cursor);
            return Ok(());
        }
        "tooltip" | "color" | "background" | "align" | "cursor" | "placeholder" | "password" | "multi" | "editable"
        | "vertical" | "indeterminate" | "step" | "decimals" => prop,
        _ => return Ok(()),
    };
    state.send_option(id, option).map_err(lua_error)
}

pub(super) fn row_list(value: &Value) -> mlua::Result<Vec<Vec<String>>> {
    match value {
        Value::Nil => Ok(Vec::new()),
        Value::Table(table) => table
            .clone()
            .sequence_values::<Value>()
            .map(|row| match row? {
                row @ Value::Table(_) => string_list(&row),
                other => Ok(vec![value_to_string(&other)?]),
            })
            .collect(),
        _ => Err(lua_error("forms: rows must be a list of rows, each a list of strings")),
    }
}

/// `forms.create{ kind = ..., name = ..., form = ..., parent = ..., ... }`.
pub(super) fn create(state: &mut State, spec: &Table) -> mlua::Result<String> {
    let kind_name: String = spec
        .get::<Option<String>>("kind")?
        .ok_or_else(|| lua_error("forms.create: kind is required, e.g. { kind = \"button\" }"))?;
    let kind = ControlKind::parse(&kind_name).ok_or_else(|| {
        let kinds: Vec<&str> = ControlKind::ALL.into_iter().map(ControlKind::word).collect();
        lua_error(format!("forms.create: unknown kind {kind_name:?}; use {}", kinds.join(", ")))
    })?;
    let window = match spec.get::<Option<String>>("form")? {
        Some(form) => state.resolve_window(&form)?,
        None => 0,
    };
    let name = match spec.get::<Option<String>>("name")? {
        Some(name) => name,
        None => {
            let prefix = kind.name_prefix();
            (1..)
                .map(|index| format!("{prefix}{index}"))
                .find(|name| state.find_in(window, name).is_none())
                .expect("unbounded")
        }
    };
    if !is_valid_name(&name) {
        return Err(lua_error(format!(
            "forms.create: {name:?} is not a valid name (letters, digits and _, not starting with a digit)"
        )));
    }
    if state.find_in(window, &name).is_some() {
        return Err(lua_error(format!("forms.create: a control named {name:?} already exists")));
    }
    let mut control = Control::new(kind, name.clone(), 0.0, 0.0);
    for pair in spec.pairs::<String, Value>() {
        let (key, value) = pair?;
        let field = if key == "selectedIndex" { "selected" } else { key.as_str() };
        match field {
            "kind" | "name" | "form" => continue,
            _ if value.is_nil() => continue,
            "items" => {
                control.items = string_list(&value)?;
                control.selected = if control.items.is_empty() || kind == ControlKind::Tree { -1 } else { 0 };
                continue;
            }
            "rows" => {
                control.rows = row_list(&value)?;
                continue;
            }
            _ => {}
        }
        if !Control::FIELDS.contains(&field) {
            eprintln!("NeoLOVE: forms.create: {name} has no property {key:?}");
            continue;
        }
        control = with_field(&control, field, to_json(&value)?).map_err(|error| lua_error(format!("forms.create: {error}")))?;
    }
    if let Some(selected) = spec.get::<Option<i64>>("selectedIndex")? {
        control.selected = selected as i32;
    }
    control.check().map_err(|error| lua_error(format!("forms.create: {error}")))?;
    if !control.parent.is_empty() {
        let parent = state.find_in(window, &control.parent).ok_or_else(|| {
            lua_error(format!("forms.create: no container named {:?} on that form", control.parent))
        })?;
        let kind = state.control(parent).kind;
        if !kind.is_container() {
            return Err(lua_error(format!(
                "forms.create: {} is a {}; only panels, group boxes, scroll boxes, tabs and split panes hold controls",
                control.parent,
                kind.label()
            )));
        }
    }
    let id = state.build(window, control).map_err(lua_error)?;
    if state.control(id).tab_index != 0 {
        state.order_tabs(window);
    }
    state.sync(window);
    Ok(name)
}

/// The table a script names, for the functions that work on rows.
fn table_id(state: &State, name: &str) -> mlua::Result<usize> {
    let id = state.resolve(name)?;
    match state.control(id).kind {
        ControlKind::Table => Ok(id),
        kind => Err(lua_error(format!("forms: {name} is a {}, not a Table", kind.label()))),
    }
}

fn place(index: Option<f64>, length: usize) -> usize {
    index.map_or(length, |index| (index.max(0.0) as usize).min(length))
}

fn existing(what: &str, index: f64, length: usize) -> mlua::Result<usize> {
    if index >= 0.0 && (index as usize) < length {
        return Ok(index as usize);
    }
    Err(lua_error(format!("forms: there is no {what} {index} (they go from 0 to {})", length as i64 - 1)))
}

/// Add a row to a table, or an item to a control with items.
pub(super) fn add_item(state: &mut State, name: &str, value: &Value, index: Option<f64>) -> mlua::Result<i64> {
    let id = state.resolve(name)?;
    if state.control(id).kind == ControlKind::Table {
        let row = match value {
            Value::Table(_) => string_list(value)?,
            other => vec![value_to_string(other)?],
        };
        let rows = &mut state.control_mut(id).rows;
        let at = place(index, rows.len());
        rows.insert(at, row);
        state.rows_changed(id);
        return Ok(at as i64);
    }
    let text = value_to_string(value)?;
    edit_items(state, id, name, |items| {
        let at = place(index, items.len());
        items.insert(at, text);
        Ok(at)
    })
}

pub(super) fn remove_item(state: &mut State, name: &str, index: f64) -> mlua::Result<()> {
    let id = state.resolve(name)?;
    if state.control(id).kind == ControlKind::Table {
        let rows = &mut state.control_mut(id).rows;
        let at = existing("row", index, rows.len())?;
        rows.remove(at);
        state.rows_changed(id);
        return Ok(());
    }
    edit_items(state, id, name, |items| {
        let at = existing("item", index, items.len())?;
        items.remove(at);
        Ok(at)
    })?;
    Ok(())
}

/// Change a control's items and keep the same place selected.
fn edit_items(
    state: &mut State,
    id: usize,
    name: &str,
    edit: impl FnOnce(&mut Vec<String>) -> mlua::Result<usize>,
) -> mlua::Result<i64> {
    let kind = state.control(id).kind;
    if !kind.has_items() {
        return Err(lua_error(format!("forms: {name} is a {}, which has no items or rows", kind.label())));
    }
    let selected = state.backend.number(id, Prop::Selected);
    let mut items = state.control(id).items.clone();
    let at = edit(&mut items)?;
    state.backend.set_items(id, &items);
    let last = items.len() as f64 - 1.0;
    state.control_mut(id).items = items;
    state.backend.set_number(id, Prop::Selected, selected.min(last));
    state.selection_changed(id);
    Ok(at as i64)
}

pub(super) fn get_cell(state: &State, name: &str, row: f64, column: f64) -> mlua::Result<String> {
    let control = state.control(table_id(state, name)?);
    let row = existing("row", row, control.rows.len())?;
    let column = existing("column", column, control.columns.len())?;
    Ok(control.rows[row].get(column).cloned().unwrap_or_default())
}

pub(super) fn set_cell(state: &mut State, name: &str, row: f64, column: f64, text: String) -> mlua::Result<()> {
    let id = table_id(state, name)?;
    let control = state.control_mut(id);
    let row = existing("row", row, control.rows.len())?;
    let column = existing("column", column, control.columns.len())?;
    let cells = &mut control.rows[row];
    if cells.len() <= column {
        cells.resize(column + 1, String::new());
    }
    cells[column] = text;
    state.rows_changed(id);
    Ok(())
}

/// Sort a table by a column: by value where both cells are numbers.
pub(super) fn sort_table(state: &mut State, id: usize, column: usize, descending: bool) {
    state.flush_rows();
    let selected = state.backend.number(id, Prop::Selected);
    let rows = std::mem::take(&mut state.control_mut(id).rows);
    let mut order: Vec<(usize, Vec<String>)> = rows.into_iter().enumerate().collect();
    let cell = |row: &(usize, Vec<String>)| row.1.get(column).cloned().unwrap_or_default();
    order.sort_by(|a, b| {
        let (a, b) = (cell(a), cell(b));
        let numbers = a.trim().parse::<f64>().ok().zip(b.trim().parse::<f64>().ok());
        let ordering = match numbers {
            Some((a, b)) => a.total_cmp(&b),
            None => a.to_lowercase().cmp(&b.to_lowercase()),
        };
        if descending { ordering.reverse() } else { ordering }
    });
    let now = order.iter().position(|row| row.0 as f64 == selected);
    state.control_mut(id).rows = order.into_iter().map(|row| row.1).collect();
    state.rows_changed(id);
    state.flush_rows();
    state
        .backend
        .set_number(id, Prop::Selected, now.map_or(-1.0, |index| index as f64));
    let direction = if descending { "desc" } else { "asc" };
    state.backend.set_option(id, "sort", &format!("{column} {direction}"));
}

pub(super) fn sort_named(state: &mut State, name: &str, column: f64, descending: bool) -> mlua::Result<()> {
    let id = table_id(state, name)?;
    let column = existing("column", column, state.control(id).columns.len())?;
    state.sorted.insert(id, (column, descending));
    sort_table(state, id, column, descending);
    Ok(())
}

/// A click on a header sorts by it; another turns the order around.
pub(super) fn sort_by_click(state: &mut State, id: usize, column: usize) {
    let descending = state.sorted.get(&id) == Some(&(column, false));
    state.sorted.insert(id, (column, descending));
    sort_table(state, id, column, descending);
}

/// Replace a form's menu bar from a script's description of it.
pub(super) fn set_menu(state: &mut State, window: usize, value: &Value) -> mlua::Result<()> {
    let menu: Vec<MenuItem> = serde_json::from_value(to_json(value)?).map_err(|error| {
        lua_error(format!(
            "forms.setMenu: {error}; a menu is a list like {{ {{ text = \"File\", items = {{ {{ name = \"open\", text = \"Open\" }} }} }} }}"
        ))
    })?;
    let form = Form {
        menu: menu.clone(),
        ..Form::default()
    };
    menu::check(&form).map_err(|error| lua_error(format!("forms.setMenu: {error}")))?;
    state.replace_menu(window, menu);
    Ok(())
}
