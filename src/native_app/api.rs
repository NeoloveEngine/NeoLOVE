//! The `forms` global that scripts in every language use.

use super::bitmap::{self, Canvas};
use super::form::{Control, ControlKind, Fit, PickMode, Platform, is_valid_name};
use super::{
    EventKind, FileDialog, FileDialogKind, Prop, Shared, State, TICK_MS, Timer, WINDOW_KEY, lua_error,
};
use mlua::{Function, Lua, MultiValue, Table, Value};
use std::time::{Duration, Instant};

/// Every `forms` function also accepts method-call syntax (`forms:get(...)`,
/// `canvas:fillRect(...)`), which some language bridges use for members.
pub(super) fn arguments(args: MultiValue) -> Vec<Value> {
    let mut values: Vec<Value> = args.into_iter().collect();
    if let Some(Value::Table(table)) = values.first()
        && table.raw_get::<bool>("__neolove_forms").unwrap_or(false)
    {
        values.remove(0);
    }
    values
}

fn string_arg(values: &[Value], index: usize, what: &str) -> mlua::Result<String> {
    match values.get(index) {
        Some(Value::String(text)) => Ok(text.to_str()?.to_string()),
        Some(Value::Integer(number)) => Ok(number.to_string()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        other => Err(lua_error(format!(
            "forms: expected {what} (a string), got {}",
            other.map(Value::type_name).unwrap_or("nothing")
        ))),
    }
}

fn number_arg(values: &[Value], index: usize, what: &str) -> mlua::Result<f64> {
    match values.get(index) {
        Some(Value::Integer(number)) => Ok(*number as f64),
        Some(Value::Number(number)) => Ok(*number),
        Some(Value::String(text)) => text
            .to_str()?
            .trim()
            .parse()
            .map_err(|_| lua_error(format!("forms: {what} must be a number"))),
        Some(Value::Boolean(value)) => Ok(if *value { 1.0 } else { 0.0 }),
        other => Err(lua_error(format!(
            "forms: expected {what} (a number), got {}",
            other.map(Value::type_name).unwrap_or("nothing")
        ))),
    }
}

fn optional_number(values: &[Value], index: usize, what: &str, default: f64) -> mlua::Result<f64> {
    match values.get(index) {
        None | Some(Value::Nil) => Ok(default),
        _ => number_arg(values, index, what),
    }
}

fn function_arg(lua: &Lua, values: &[Value], index: usize) -> mlua::Result<Function> {
    use mlua::ObjectLike;
    match values.get(index) {
        Some(Value::Function(function)) => Ok(function.clone()),
        // Bridged callables (Python/C#/JS objects) may arrive as callable
        // tables or userdata; wrap them so they are invoked like functions.
        Some(value @ (Value::Table(_) | Value::UserData(_))) => {
            let value = value.clone();
            lua.create_function(move |_, args: MultiValue| match &value {
                Value::Table(table) => table.call::<MultiValue>(args),
                Value::UserData(data) => data.call::<MultiValue>(args),
                _ => unreachable!(),
            })
        }
        other => Err(lua_error(format!(
            "forms: expected a callback function, got {}",
            other.map(Value::type_name).unwrap_or("nothing")
        ))),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Nil => false,
        Value::Boolean(value) => *value,
        Value::Integer(value) => *value != 0,
        Value::Number(value) => *value != 0.0,
        _ => true,
    }
}

pub(super) fn value_to_string(value: &Value) -> mlua::Result<String> {
    Ok(match value {
        Value::Nil => String::new(),
        Value::String(text) => text.to_str()?.to_string(),
        Value::Integer(number) => number.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Boolean(value) => value.to_string(),
        other => other.to_string()?,
    })
}

fn string_list(value: &Value) -> mlua::Result<Vec<String>> {
    match value {
        Value::Table(table) => table
            .sequence_values::<Value>()
            .map(|item| item.and_then(|item| value_to_string(&item)))
            .collect(),
        Value::Nil => Ok(Vec::new()),
        _ => Err(lua_error("forms: items must be a list of strings")),
    }
}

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

const PROPERTIES: &str = "text, checked, value, min, max, selectedIndex, selectedItem, items, \
     enabled, visible, x, y, width, height, image, fit, scrollX, scrollY, mode, filter, kind, parent";

fn unknown_property(prop: &str) -> mlua::Error {
    lua_error(format!("forms: unknown property {prop:?}; use {PROPERTIES}"))
}

pub(super) fn get_property(lua: &Lua, state: &State, name: &str, prop: &str) -> mlua::Result<Value> {
    let id = state.resolve(name)?;
    let control = state.control(id);
    let backend = &state.backend;
    let string = |text: &str| lua.create_string(text).map(Value::String);
    match prop {
        "text" => string(&backend.text(id)),
        "items" => {
            let list = lua.create_table()?;
            for (index, item) in control.items.iter().enumerate() {
                list.raw_set(index + 1, item.as_str())?;
            }
            Ok(Value::Table(list))
        }
        "selectedItem" => {
            let index = backend.number(id, Prop::Selected);
            match control.items.get(index as usize).filter(|_| index >= 0.0) {
                Some(item) => string(item),
                None => Ok(Value::Nil),
            }
        }
        // A control's own flags; containers can still hide or disable it.
        "visible" => Ok(Value::Boolean(control.visible)),
        "enabled" => Ok(Value::Boolean(control.enabled)),
        "x" => Ok(Value::Number(control.x as f64)),
        "y" => Ok(Value::Number(control.y as f64)),
        "width" => Ok(Value::Number(control.width as f64)),
        "height" => Ok(Value::Number(control.height as f64)),
        "image" => string(&control.image),
        "fit" => string(control.fit.as_str()),
        "mode" => string(control.mode.as_str()),
        "filter" => string(&control.filter),
        "parent" => string(&control.parent),
        "group" => string(&control.group),
        "kind" => string(&serde_json::to_value(control.kind).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()),
        _ => {
            let Some(numeric) = numeric_prop(prop) else {
                return Err(unknown_property(prop));
            };
            let value = backend.number(id, numeric);
            if numeric == Prop::Checked {
                Ok(Value::Boolean(value != 0.0))
            } else if numeric == Prop::Selected || value.fract() == 0.0 {
                Ok(Value::Integer(value as i64))
            } else {
                Ok(Value::Number(value))
            }
        }
    }
}

pub(super) fn set_property(state: &mut State, name: &str, prop: &str, value: &Value) -> mlua::Result<()> {
    let id = state.resolve(name)?;
    let backend = state.backend.clone();
    let kind = state.control(id).kind;
    match prop {
        "text" => backend.set_text(id, &value_to_string(value)?),
        "items" => {
            let items = string_list(value)?;
            backend.set_items(id, &items);
            state.control_mut(id).items = items;
        }
        "selectedItem" => {
            let wanted = value_to_string(value)?;
            let index = state
                .control(id)
                .items
                .iter()
                .position(|item| *item == wanted)
                .map(|index| index as f64)
                .unwrap_or(-1.0);
            backend.set_number(id, Prop::Selected, index);
        }
        "visible" | "enabled" => {
            let flag = truthy(value);
            let control = state.control_mut(id);
            if prop == "visible" {
                control.visible = flag;
            } else {
                control.enabled = flag;
            }
            state.sync_subtree(id);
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
            state.sync_subtree(id);
        }
        "image" => {
            if !kind.is_bitmap() {
                return Err(lua_error(format!("forms: {name} is a {}, not an Image or Canvas", kind.label())));
            }
            state.control_mut(id).image = value_to_string(value)?;
            state.load_picture(id).map_err(lua_error)?;
            state.refresh_bitmap(id);
        }
        "fit" => {
            let text = value_to_string(value)?;
            let fit = Fit::parse(&text).ok_or_else(|| {
                lua_error(format!("forms: fit must be contain, cover, stretch or center, not {text:?}"))
            })?;
            state.control_mut(id).fit = fit;
            state.refresh_bitmap(id);
        }
        "group" => state.control_mut(id).group = value_to_string(value)?,
        "mode" => {
            let text = value_to_string(value)?;
            let mode = PickMode::parse(&text).ok_or_else(|| {
                lua_error(format!("forms: mode must be open, save or folder, not {text:?}"))
            })?;
            state.control_mut(id).mode = mode;
        }
        "filter" => state.control_mut(id).filter = value_to_string(value)?,
        "scrollX" | "scrollY" if kind != ControlKind::ScrollBox => {
            return Err(lua_error(format!("forms: {name} is a {}, not a Scroll Box", kind.label())));
        }
        _ => {
            let Some(numeric) = numeric_prop(prop) else {
                return Err(unknown_property(prop));
            };
            let number = if numeric == Prop::Checked {
                if truthy(value) { 1.0 } else { 0.0 }
            } else {
                number_arg(std::slice::from_ref(value), 0, prop)?
            };
            backend.set_number(id, numeric, number);
            if numeric == Prop::Checked && number != 0.0 && kind == ControlKind::RadioButton {
                let (window, group) = {
                    let live = state.live(id).expect("live");
                    (live.window, live.control.group.clone())
                };
                for (index, other) in state.alive() {
                    if index != id
                        && other.window == window
                        && other.control.kind == ControlKind::RadioButton
                        && other.control.group == group
                    {
                        backend.set_number(index, Prop::Checked, 0.0);
                    }
                }
            }
        }
    }
    Ok(())
}

/// `forms.create{ kind = ..., name = ..., form = ..., parent = ..., ... }`.
fn create(state: &mut State, spec: &Table) -> mlua::Result<String> {
    let kind_name: String = spec
        .get::<Option<String>>("kind")?
        .ok_or_else(|| lua_error("forms.create: kind is required, e.g. { kind = \"button\" }"))?;
    let kind: ControlKind = serde_json::from_value(serde_json::Value::String(kind_name.clone()))
        .map_err(|_| {
            lua_error(format!(
                "forms.create: unknown kind {kind_name:?}; use label, button, textbox, textarea, checkbox, radiobutton, combobox, listbox, progressbar, slider, numberbox, groupbox, image, canvas, panel, scrollbox or filepicker"
            ))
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
    if let Some(parent) = spec.get::<Option<String>>("parent")? {
        let parent_id = state.find_in(window, &parent).ok_or_else(|| {
            lua_error(format!("forms.create: no panel, group box or scroll box named {parent:?} on that form"))
        })?;
        if !state.control(parent_id).kind.is_container() {
            return Err(lua_error(format!(
                "forms.create: {parent} is a {}; only panels, group boxes and scroll boxes hold controls",
                state.control(parent_id).kind.label()
            )));
        }
        control.parent = parent;
    }
    for (key, field) in [("x", &mut control.x), ("y", &mut control.y), ("width", &mut control.width), ("height", &mut control.height)] {
        if let Some(value) = spec.get::<Option<f64>>(key)? {
            *field = value as f32;
        }
    }
    if let Some(text) = spec.get::<Option<String>>("text")? {
        control.text = text;
    }
    if let Some(items) = spec.get::<Option<Value>>("items")? {
        control.items = string_list(&items)?;
        control.selected = if control.items.is_empty() { -1 } else { 0 };
    }
    for (key, field) in [("value", &mut control.value), ("min", &mut control.min), ("max", &mut control.max)] {
        if let Some(value) = spec.get::<Option<f64>>(key)? {
            *field = value;
        }
    }
    if let Some(selected) = spec.get::<Option<i64>>("selectedIndex")? {
        control.selected = selected as i32;
    }
    for (key, field) in [("checked", &mut control.checked), ("enabled", &mut control.enabled), ("visible", &mut control.visible), ("border", &mut control.border)] {
        if let Some(value) = spec.get::<Option<bool>>(key)? {
            *field = value;
        }
    }
    if let Some(group) = spec.get::<Option<String>>("group")? {
        control.group = group;
    }
    if let Some(image) = spec.get::<Option<String>>("image")? {
        control.image = image;
    }
    if let Some(mode) = spec.get::<Option<String>>("mode")? {
        control.mode = PickMode::parse(&mode)
            .ok_or_else(|| lua_error(format!("forms.create: mode must be open, save or folder, not {mode:?}")))?;
    }
    if let Some(filter) = spec.get::<Option<String>>("filter")? {
        control.filter = filter;
    }
    if let Some(fit) = spec.get::<Option<String>>("fit")? {
        control.fit = Fit::parse(&fit).ok_or_else(|| lua_error(format!("forms.create: unknown fit {fit:?}")))?;
    }
    state.build(window, control).map_err(lua_error)?;
    Ok(name)
}

fn color_arg(values: &[Value], index: usize, default: [u8; 4]) -> mlua::Result<[u8; 4]> {
    match values.get(index) {
        None | Some(Value::Nil) => Ok(default),
        Some(Value::String(text)) => {
            let text = text.to_str()?;
            bitmap::parse_color(&text).ok_or_else(|| {
                lua_error(format!(
                    "forms canvas: {:?} is not a color; use \"#rrggbb\", \"#rrggbbaa\", a name like \"red\", or {{r, g, b, a}} (0-255)",
                    &*text
                ))
            })
        }
        Some(Value::Table(table)) => {
            let channel = |index: usize, default: u8| -> mlua::Result<u8> {
                Ok(table.get::<Option<f64>>(index)?.map_or(default, |v| v.clamp(0.0, 255.0) as u8))
            };
            Ok([channel(1, 0)?, channel(2, 0)?, channel(3, 0)?, channel(4, 255)?])
        }
        Some(other) => Err(lua_error(format!("forms canvas: expected a color, got {}", other.type_name()))),
    }
}

fn points_arg(values: &[Value], index: usize) -> mlua::Result<Vec<(f32, f32)>> {
    let Some(Value::Table(table)) = values.get(index) else {
        return Err(lua_error("forms canvas: points must be a list {x1, y1, x2, y2, ...}"));
    };
    let numbers: Vec<f64> = table.sequence_values::<f64>().collect::<mlua::Result<_>>()?;
    if numbers.len() < 4 || numbers.len() % 2 != 0 {
        return Err(lua_error("forms canvas: points needs an even count of at least 4 numbers"));
    }
    Ok(numbers.chunks(2).map(|pair| (pair[0] as f32, pair[1] as f32)).collect())
}

/// `filters` as `{ {"Images", "png", "jpg"}, {"All files", "*"} }`, or as a
/// map `{ Images = {"png", "jpg"} }` (sorted by name).
fn dialog_filters(value: Value) -> mlua::Result<Vec<(String, Vec<String>)>> {
    let clean = |extension: String| -> String {
        let extension = extension.trim();
        let extension = extension.strip_prefix("*.").or_else(|| extension.strip_prefix('.')).unwrap_or(extension);
        extension.to_string()
    };
    let Value::Table(table) = value else {
        return Ok(Vec::new());
    };
    let mut filters = Vec::new();
    for entry in table.clone().sequence_values::<Value>() {
        let Value::Table(entry) = entry? else {
            return Err(lua_error(
                "forms dialogs: filters is a list like { {\"Images\", \"png\", \"jpg\"} }",
            ));
        };
        let mut parts = entry.sequence_values::<String>();
        let name = parts.next().transpose()?.unwrap_or_else(|| "Files".into());
        let extensions = parts.map(|part| part.map(clean)).collect::<mlua::Result<Vec<_>>>()?;
        filters.push((name, extensions));
    }
    if filters.is_empty() {
        for pair in table.pairs::<Value, Value>() {
            let (key, value) = pair?;
            if let Value::String(name) = key {
                let extensions = string_list(&value)?.into_iter().map(clean).collect();
                filters.push((name.to_str()?.to_string(), extensions));
            }
        }
        filters.sort_by(|a, b| a.0.cmp(&b.0));
    }
    Ok(filters)
}

fn file_dialog_request(state: &Shared, kind: FileDialogKind, options: Option<&Value>) -> mlua::Result<FileDialog> {
    let default_title = match kind {
        FileDialogKind::Open => "Open",
        FileDialogKind::OpenMany => "Open files",
        FileDialogKind::Save => "Save as",
        FileDialogKind::Folder => "Choose a folder",
    };
    let mut request = FileDialog {
        kind,
        title: default_title.into(),
        folder: None,
        name: None,
        filters: Vec::new(),
    };
    match options {
        None | Some(Value::Nil) => {}
        Some(Value::Table(options)) => {
            if let Some(title) = options.get::<Option<String>>("title")? {
                request.title = title;
            }
            if let Some(folder) = options.get::<Option<String>>("folder")? {
                request.folder = Some(state.borrow().picture_path(&folder));
            }
            request.name = options.get::<Option<String>>("name")?;
            request.filters = dialog_filters(options.get::<Value>("filters")?)?;
        }
        Some(_) => {
            return Err(lua_error(format!(
                "forms.{}: options is a table like {{ title = \"...\", folder = \"...\", filters = {{ {{\"Images\", \"png\"}} }} }}",
                kind.name()
            )))
        }
    }
    Ok(request)
}

/// In headless tests, take the next queued answer instead of showing the
/// dialog. `None` when not testing.
pub(super) fn scripted_answer(state: &Shared, dialog: &str, title: &str) -> Option<serde_json::Value> {
    let mut state = state.borrow_mut();
    let script = state.dialog_script.as_mut()?;
    let answer = script.answers.pop_front();
    let note = if answer.is_none() { " (no answer queued: cancelled)" } else { "" };
    let answer = answer.unwrap_or(serde_json::Value::Null);
    println!("[{dialog}] {title}{note}");
    script.shown.push(serde_json::json!({ "dialog": dialog, "title": title, "answer": answer }));
    Some(answer)
}

fn path_value(lua: &Lua, path: &std::path::Path) -> mlua::Result<Value> {
    Ok(Value::String(lua.create_string(path.to_string_lossy().as_bytes())?))
}

/// The function behind openFile, openFiles, saveFile and pickFolder.
fn run_file_dialog(lua: &Lua, state: &Shared, kind: FileDialogKind, args: &[Value]) -> mlua::Result<Value> {
    let request = file_dialog_request(state, kind, args.first())?;
    let paths: Vec<std::path::PathBuf> = match scripted_answer(state, kind.name(), &request.title) {
        Some(answer) => {
            let texts: Vec<String> = match answer {
                serde_json::Value::String(text) => vec![text],
                serde_json::Value::Array(items) => {
                    items.into_iter().filter_map(|item| item.as_str().map(str::to_string)).collect()
                }
                _ => Vec::new(),
            };
            let state = state.borrow();
            texts.iter().map(|text| state.picture_path(text)).collect()
        }
        None => {
            let backend = state.borrow().backend.clone();
            backend.file_dialog(&request)
        }
    };
    if kind == FileDialogKind::OpenMany {
        let list = lua.create_table()?;
        for path in &paths {
            list.raw_push(path_value(lua, path)?)?;
        }
        return Ok(Value::Table(list));
    }
    match paths.first() {
        Some(path) => path_value(lua, path),
        None => Ok(Value::Nil),
    }
}

const BLACK: [u8; 4] = [0, 0, 0, 255];

/// `forms.canvas(name)`: drawing functions bound to one Canvas control.
fn canvas_object(lua: &Lua, state: &Shared, id: usize, name: String) -> mlua::Result<Table> {
    let object = lua.create_table()?;
    object.raw_set("__neolove_forms", true)?;
    object.raw_set("name", name.as_str())?;
    type Draw = fn(&mut Canvas, &[Value], &State) -> mlua::Result<Value>;
    let methods: [(&str, Draw); 15] = [
        ("clear", |canvas, args, _| {
            canvas.clear(color_arg(args, 0, [255, 255, 255, 255])?);
            Ok(Value::Nil)
        }),
        ("fillRect", |canvas, args, _| {
            canvas.fill_rect(
                number_arg(args, 0, "x")? as f32,
                number_arg(args, 1, "y")? as f32,
                number_arg(args, 2, "width")? as f32,
                number_arg(args, 3, "height")? as f32,
                color_arg(args, 4, BLACK)?,
            );
            Ok(Value::Nil)
        }),
        ("strokeRect", |canvas, args, _| {
            canvas.stroke_rect(
                number_arg(args, 0, "x")? as f32,
                number_arg(args, 1, "y")? as f32,
                number_arg(args, 2, "width")? as f32,
                number_arg(args, 3, "height")? as f32,
                color_arg(args, 4, BLACK)?,
                optional_number(args, 5, "line width", 1.0)? as f32,
            );
            Ok(Value::Nil)
        }),
        ("line", |canvas, args, _| {
            let points = [
                (number_arg(args, 0, "x1")? as f32, number_arg(args, 1, "y1")? as f32),
                (number_arg(args, 2, "x2")? as f32, number_arg(args, 3, "y2")? as f32),
            ];
            canvas.line(&points, color_arg(args, 4, BLACK)?, optional_number(args, 5, "line width", 1.0)? as f32);
            Ok(Value::Nil)
        }),
        ("polyline", |canvas, args, _| {
            let points = points_arg(args, 0)?;
            canvas.line(&points, color_arg(args, 1, BLACK)?, optional_number(args, 2, "line width", 1.0)? as f32);
            Ok(Value::Nil)
        }),
        ("fillPolygon", |canvas, args, _| {
            let points = points_arg(args, 0)?;
            canvas.fill_polygon(&points, color_arg(args, 1, BLACK)?);
            Ok(Value::Nil)
        }),
        ("fillCircle", |canvas, args, _| {
            canvas.fill_circle(
                number_arg(args, 0, "x")? as f32,
                number_arg(args, 1, "y")? as f32,
                number_arg(args, 2, "radius")? as f32,
                color_arg(args, 3, BLACK)?,
            );
            Ok(Value::Nil)
        }),
        ("strokeCircle", |canvas, args, _| {
            canvas.stroke_circle(
                number_arg(args, 0, "x")? as f32,
                number_arg(args, 1, "y")? as f32,
                number_arg(args, 2, "radius")? as f32,
                color_arg(args, 3, BLACK)?,
                optional_number(args, 4, "line width", 1.0)? as f32,
            );
            Ok(Value::Nil)
        }),
        ("text", |canvas, args, _| {
            canvas.text(
                &value_to_string(args.first().unwrap_or(&Value::Nil))?,
                number_arg(args, 1, "x")? as f32,
                number_arg(args, 2, "y")? as f32,
                optional_number(args, 4, "size", 14.0)? as f32,
                color_arg(args, 3, BLACK)?,
            );
            Ok(Value::Nil)
        }),
        ("image", |canvas, args, state| {
            let path = string_arg(args, 0, "image path")?;
            let picture = bitmap::load_image(&state.picture_path(&path)).map_err(lua_error)?;
            let size = match (args.get(3), args.get(4)) {
                (Some(w), Some(h)) if !w.is_nil() && !h.is_nil() => Some((
                    number_arg(args, 3, "width")? as f32,
                    number_arg(args, 4, "height")? as f32,
                )),
                _ => None,
            };
            canvas.draw_image(&picture, number_arg(args, 1, "x")? as f32, number_arg(args, 2, "y")? as f32, size);
            Ok(Value::Nil)
        }),
        ("setPixel", |canvas, args, _| {
            canvas.set_pixel(
                number_arg(args, 0, "x")?.floor() as i32,
                number_arg(args, 1, "y")?.floor() as i32,
                color_arg(args, 2, BLACK)?,
            );
            Ok(Value::Nil)
        }),
        ("getPixel", |_, _, _| Ok(Value::Nil)),
        ("width", |canvas, _, _| Ok(Value::Integer(canvas.pixmap.width() as i64))),
        ("height", |canvas, _, _| Ok(Value::Integer(canvas.pixmap.height() as i64))),
        ("save", |canvas, args, state| {
            let path = string_arg(args, 0, "file path")?;
            canvas.save(&state.picture_path(&path)).map_err(lua_error)?;
            Ok(Value::Nil)
        }),
    ];
    for (method, draw) in methods {
        let s = state.clone();
        let name = name.clone();
        let function = lua.create_function(move |lua, args: MultiValue| {
            let args = arguments(args);
            let mut guard = s.borrow_mut();
            let state = &mut *guard;
            let mut canvas = state
                .canvases
                .remove(&id)
                .ok_or_else(|| lua_error(format!("forms canvas: {name} was destroyed")))?;
            let result = if method == "getPixel" {
                let pixel = canvas.pixel(
                    number_arg(&args, 0, "x")?.floor() as i32,
                    number_arg(&args, 1, "y")?.floor() as i32,
                );
                match pixel {
                    Some(color) => Ok(Value::String(lua.create_string(bitmap::format_color(color))?)),
                    None => Ok(Value::Nil),
                }
            } else {
                draw(&mut canvas, &args, state)
            };
            state.canvases.insert(id, canvas);
            result
        })?;
        object.raw_set(method, function)?;
    }
    Ok(object)
}

pub(super) fn install(lua: &Lua, state: &Shared) -> mlua::Result<()> {
    let forms = lua.create_table()?;
    forms.raw_set("__neolove_forms", true)?;
    forms.set("platform", Platform::host().as_str())?;
    forms.set("unified", state.borrow().unified)?;

    macro_rules! function {
        ($name:literal, |$lua:ident, $state:ident, $args:ident| $body:expr) => {{
            let s = state.clone();
            forms.set(
                $name,
                lua.create_function(move |$lua, args: MultiValue| {
                    #[allow(unused_variables)]
                    let $args = arguments(args);
                    let $state = &s;
                    #[allow(unused_variables)]
                    let $lua = $lua;
                    $body
                })?,
            )?;
        }};
    }

    function!("on", |lua, s, args| {
        let target = string_arg(&args, 0, "control or form name")?;
        let event_name = string_arg(&args, 1, "event name")?;
        let event = EventKind::parse(&event_name).filter(|kind| *kind != EventKind::Tick).ok_or_else(|| {
            lua_error(format!(
                "forms.on: unknown event {event_name:?}; use click, change, mousedown, mousemove, mouseup, or close (for forms)"
            ))
        })?;
        let callback = function_arg(lua, &args, 2)?;
        let mut state = s.borrow_mut();
        let key = if event == EventKind::Close {
            WINDOW_KEY + state.resolve_window(&target)?
        } else {
            state.resolve(&target)?
        };
        state.handlers.entry((key, event)).or_default().push(callback);
        Ok(())
    });

    function!("get", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        let prop = string_arg(&args, 1, "property name")?;
        get_property(lua, &s.borrow(), &name, &prop)
    });

    function!("set", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        let prop = string_arg(&args, 1, "property name")?;
        let value = args.get(2).cloned().unwrap_or(Value::Nil);
        set_property(&mut s.borrow_mut(), &name, &prop, &value)
    });

    function!("click", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        let (backend, id) = {
            let state = s.borrow();
            let id = state.resolve(&name)?;
            if !matches!(
                state.control(id).kind,
                ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton
            ) {
                return Err(lua_error(format!(
                    "forms.click: {name} is not a button, check box or radio button"
                )));
            }
            (state.backend.clone(), id)
        };
        // No borrow is held: the click runs this control's handlers.
        backend.click(id);
        Ok(())
    });

    function!("controls", |lua, s, args| {
        let state = s.borrow();
        let window = match args.first() {
            Some(Value::String(form)) => state.resolve_window(&form.to_str()?)?,
            _ => 0,
        };
        let list = lua.create_table()?;
        for (_, live) in state.alive().filter(|(_, live)| live.window == window) {
            list.raw_set(list.raw_len() + 1, live.control.name.as_str())?;
        }
        Ok(list)
    });

    function!("exists", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        Ok(s.borrow().resolve(&name).is_ok())
    });

    function!("create", |lua, s, args| {
        let Some(Value::Table(spec)) = args.first() else {
            return Err(lua_error("forms.create expects a table, e.g. { kind = \"button\", text = \"OK\", x = 10, y = 10 }"));
        };
        create(&mut s.borrow_mut(), spec)
    });

    function!("destroy", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        let mut state = s.borrow_mut();
        let id = state.resolve(&name)?;
        state.destroy(id);
        Ok(())
    });

    function!("canvas", |lua, s, args| {
        let name = string_arg(&args, 0, "canvas name")?;
        let id = {
            let state = s.borrow();
            let id = state.resolve(&name)?;
            if state.control(id).kind != ControlKind::Canvas {
                return Err(lua_error(format!("forms.canvas: {name} is a {}, not a Canvas", state.control(id).kind.label())));
            }
            id
        };
        canvas_object(lua, s, id, name)
    });

    function!("forms", |lua, s, args| {
        let list = lua.create_table()?;
        for (index, window) in s.borrow().windows.iter().enumerate() {
            list.raw_set(index + 1, window.name.as_str())?;
        }
        Ok(list)
    });

    function!("open", |lua, s, args| {
        let name = string_arg(&args, 0, "form name")?;
        let mut state = s.borrow_mut();
        let window = state.resolve_window(&name)?;
        let modal = match args.get(1) {
            Some(Value::Nil) | None => state.windows[window].form.modal,
            Some(value) => truthy(value),
        };
        state.windows[window].open = true;
        state.backend.show_window(window, true, modal);
        Ok(())
    });

    function!("close", |lua, s, args| {
        let name = string_arg(&args, 0, "form name")?;
        let mut state = s.borrow_mut();
        let window = state.resolve_window(&name)?;
        if window == 0 {
            drop(state);
            s.borrow_mut().quit_requested = true;
            let backend = s.borrow().backend.clone();
            backend.quit();
            return Ok(());
        }
        state.windows[window].open = false;
        state.backend.show_window(window, false, false);
        Ok(())
    });

    function!("isOpen", |lua, s, args| {
        let name = string_arg(&args, 0, "form name")?;
        let state = s.borrow();
        let window = state.resolve_window(&name)?;
        Ok(state.windows[window].open)
    });

    function!("messageBox", |lua, s, args| {
        let text = value_to_string(args.first().unwrap_or(&Value::Nil))?;
        let title = match args.get(1) {
            Some(value) if !value.is_nil() => value_to_string(value)?,
            _ => s.borrow().windows[0].form.title.clone(),
        };
        if let Some(messages) = &mut s.borrow_mut().recorded_messages {
            println!("[messageBox] {title}: {text}");
            messages.push((title, text));
            return Ok(());
        }
        let backend = s.borrow().backend.clone();
        backend.message_box(&title, &text);
        Ok(())
    });

    function!("openFile", |lua, s, args| run_file_dialog(lua, s, FileDialogKind::Open, &args));
    function!("openFiles", |lua, s, args| run_file_dialog(lua, s, FileDialogKind::OpenMany, &args));
    function!("saveFile", |lua, s, args| run_file_dialog(lua, s, FileDialogKind::Save, &args));
    function!("pickFolder", |lua, s, args| run_file_dialog(lua, s, FileDialogKind::Folder, &args));

    function!("confirm", |lua, s, args| {
        let text = value_to_string(args.first().unwrap_or(&Value::Nil))?;
        let title = match args.get(1) {
            Some(value) if !value.is_nil() => value_to_string(value)?,
            _ => s.borrow().windows[0].form.title.clone(),
        };
        if let Some(answer) = scripted_answer(s, "confirm", &format!("{title}: {text}")) {
            return Ok(match answer {
                serde_json::Value::Bool(yes) => yes,
                serde_json::Value::String(word) => matches!(word.to_ascii_lowercase().as_str(), "yes" | "y" | "ok" | "true"),
                _ => false,
            });
        }
        let backend = s.borrow().backend.clone();
        Ok(backend.confirm(&title, &text))
    });

    function!("pickColor", |lua, s, args| {
        let initial = color_arg(&args, 0, [255, 255, 255, 255])?;
        let title = match args.get(1) {
            Some(value) if !value.is_nil() => value_to_string(value)?,
            _ => "Choose a color".to_string(),
        };
        let picked = match scripted_answer(s, "pickColor", &title) {
            Some(answer) => answer.as_str().and_then(bitmap::parse_color),
            None => {
                let backend = s.borrow().backend.clone();
                backend.pick_color(&title, initial)
            }
        };
        match picked {
            // "#rrggbb", or "#rrggbbaa" when the color is not opaque.
            Some(color) => {
                let mut text = bitmap::format_color(color);
                if color[3] == 255 {
                    text.truncate(7);
                }
                Ok(Value::String(lua.create_string(text)?))
            }
            None => Ok(Value::Nil),
        }
    });

    function!("setTitle", |lua, s, args| {
        let title = string_arg(&args, 0, "title")?;
        let mut state = s.borrow_mut();
        let window = match args.get(1) {
            Some(Value::String(form)) => state.resolve_window(&form.to_str()?)?,
            _ => 0,
        };
        state.backend.set_title(window, &title);
        state.windows[window].form.title = title;
        Ok(())
    });

    function!("quit", |lua, s, args| {
        s.borrow_mut().quit_requested = true;
        let backend = s.borrow().backend.clone();
        backend.quit();
        Ok(())
    });

    for (name, repeat) in [("every", true), ("after", false)] {
        let s = state.clone();
        forms.set(
            name,
            lua.create_function(move |lua, args: MultiValue| {
                let args = arguments(args);
                let seconds = number_arg(&args, 0, "seconds")?;
                if !seconds.is_finite() || seconds < 0.0 {
                    return Err(lua_error("forms: timer seconds must be a non-negative number"));
                }
                let callback = function_arg(lua, &args, 1)?;
                let interval = Duration::from_secs_f64(seconds.max(TICK_MS as f64 / 1000.0));
                let mut state = s.borrow_mut();
                let id = state.next_timer;
                state.next_timer += 1;
                state.timers.push(Timer {
                    id,
                    interval,
                    due: Instant::now() + interval,
                    repeat,
                    callback,
                });
                Ok(id)
            })?,
        )?;
    }

    function!("cancel", |lua, s, args| {
        let id = number_arg(&args, 0, "timer id")? as u64;
        s.borrow_mut().timers.retain(|timer| timer.id != id);
        Ok(())
    });

    lua.globals().set("forms", forms)
}
