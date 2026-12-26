//! The `forms` global that scripts in every language use.

use super::bitmap::{self, Canvas};
use super::form::{ControlKind, Platform};
use super::state::{State, Target};
use super::{EventKind, FileDialog, FileDialogKind, Shared, TICK_MS, Timer, Tray, events, lua_error, properties, system};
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

pub(super) fn string_arg(values: &[Value], index: usize, what: &str) -> mlua::Result<String> {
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

pub(super) fn number_arg(values: &[Value], index: usize, what: &str) -> mlua::Result<f64> {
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

pub(super) fn truthy(value: &Value) -> bool {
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

pub(super) fn string_list(value: &Value) -> mlua::Result<Vec<String>> {
    match value {
        Value::Table(table) => table
            .sequence_values::<Value>()
            .map(|item| item.and_then(|item| value_to_string(&item)))
            .collect(),
        Value::Nil => Ok(Vec::new()),
        _ => Err(lua_error("forms: items must be a list of strings")),
    }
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
    type Draw = fn(&mut Canvas, &[Value], &mut State) -> mlua::Result<Value>;
    let methods: [(&str, Draw); 17] = [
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
        // To the clipboard, and from it: false when it holds no picture.
        ("copy", |canvas, _, state| {
            state.clipboard.set_picture(canvas.bitmap()).map_err(lua_error)?;
            Ok(Value::Nil)
        }),
        ("paste", |canvas, args, state| {
            let Some(picture) = state.clipboard.picture().map_err(lua_error)? else {
                return Ok(Value::Boolean(false));
            };
            let picture = bitmap::pixmap_of(picture).ok_or_else(|| lua_error("forms canvas: the picture is empty"))?;
            let (x, y) = (optional_number(args, 0, "x", 0.0)?, optional_number(args, 1, "y", 0.0)?);
            canvas.draw_image(&picture, x as f32, y as f32, None);
            Ok(Value::Boolean(true))
        }),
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

/// Controls that `forms.click` presses.
pub(super) fn clicks(kind: ControlKind) -> bool {
    kind.has_checked() || matches!(kind, ControlKind::Button | ControlKind::Link | ControlKind::ColorButton)
}

/// The form named by an argument that may be left out: the main one then.
fn optional_window(state: &State, values: &[Value], index: usize) -> mlua::Result<usize> {
    match values.get(index) {
        None | Some(Value::Nil) => Ok(0),
        _ => state.resolve_window(&string_arg(values, index, "form name")?),
    }
}

/// Note something headless tests can look for instead of doing it. False when
/// not testing.
fn record(state: &Shared, what: &str, title: &str) -> bool {
    let mut state = state.borrow_mut();
    let Some(script) = state.dialog_script.as_mut() else {
        return false;
    };
    println!("[{what}] {title}");
    script.shown.push(serde_json::json!({ "dialog": what, "title": title, "answer": null }));
    true
}

/// Open a web address, or a file or folder of the project or anywhere else.
pub(super) fn open_target(state: &Shared, target: &str) -> mlua::Result<()> {
    let target = if system::is_address(target) {
        target.to_string()
    } else {
        let path = state.borrow().picture_path(target);
        if !path.exists() {
            return Err(lua_error(format!("forms.openUrl: {} does not exist", path.display())));
        }
        path.to_string_lossy().into_owned()
    };
    if record(state, "openUrl", &target) {
        return Ok(());
    }
    system::open(&target).map_err(|error| lua_error(format!("forms.openUrl: {error}")))
}

/// The color picker's answer: "#rrggbb", or "#rrggbbaa" when the color is not
/// opaque.
pub(super) fn ask_color(state: &Shared, title: &str, initial: [u8; 4]) -> Option<String> {
    let color = match scripted_answer(state, "pickColor", title) {
        Some(answer) => answer.as_str().and_then(bitmap::parse_color),
        None => {
            let backend = state.borrow().backend.clone();
            backend.pick_color(title, initial)
        }
    }?;
    let mut text = bitmap::format_color(color);
    if color[3] == 255 {
        text.truncate(7);
    }
    Some(text)
}

/// `forms.setTray({ icon = ..., tooltip = ..., menu = ... })`; nil removes it.
fn set_tray(state: &Shared, options: Option<&Value>) -> mlua::Result<()> {
    let options = match options {
        None | Some(Value::Nil) => {
            let backend = state.borrow().backend.clone();
            // Without a tray there is nothing to take away.
            let _ = backend.set_tray(None);
            return Ok(());
        }
        Some(Value::Table(options)) => options,
        Some(_) => return Err(lua_error("forms.setTray: use a table like { icon = \"assets/tray.png\", menu = \"trayMenu\" }")),
    };
    let tray = {
        let mut state = state.borrow_mut();
        let icon = match options.get::<Option<String>>("icon")? {
            Some(icon) => icon,
            None if !state.windows[0].form.icon.is_empty() => state.windows[0].form.icon.clone(),
            None => state.icon.clone(),
        };
        if icon.is_empty() {
            return Err(lua_error("forms.setTray: icon is required, e.g. { icon = \"assets/tray.png\" }"));
        }
        let picture = bitmap::load_image(&state.picture_path(&icon)).map_err(lua_error)?;
        let menu = match options.get::<Option<String>>("menu")? {
            Some(name) => state
                .context_menu(0, &name)
                .ok_or_else(|| lua_error(format!("forms.setTray: the main form has no context menu named {name:?}")))?,
            None => Vec::new(),
        };
        Tray {
            icon: bitmap::fit_image(&picture, 32.0, 32.0, super::form::Fit::Contain),
            tooltip: match options.get::<Option<String>>("tooltip")? {
                Some(tooltip) => tooltip,
                None => state.windows[0].form.title.clone(),
            },
            menu,
        }
    };
    if record(state, "setTray", &tray.tooltip) {
        return Ok(());
    }
    let backend = state.borrow().backend.clone();
    backend.set_tray(Some(&tray)).map_err(|error| lua_error(format!("forms.setTray: {error}")))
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
                    #[allow(unused_variables)]
                    let $state = &s;
                    #[allow(unused_variables)]
                    let $lua = $lua;
                    $body
                })?,
            )?;
        }};
    }

    function!("on", |lua, s, args| {
        let target = string_arg(&args, 0, "control, form or menu item name")?;
        let event_name = string_arg(&args, 1, "event name")?;
        let event = EventKind::parse(&event_name).ok_or_else(|| {
            lua_error(format!(
                "forms.on: unknown event {event_name:?}; use click, change, doubleclick, rightclick, mousedown, mousemove, mouseup, mouseenter, mouseleave, wheel, keydown, keyup, focus, blur, drop, resize, columnclick, edit, or closing and close (for forms)"
            ))
        })?;
        let callback = function_arg(lua, &args, 2)?;
        let mut state = s.borrow_mut();
        let key = if matches!(event, EventKind::Close | EventKind::Closing) {
            Target::Window(state.resolve_window(&target)?).key()
        } else {
            state.target(&target)?.key()
        };
        state.handlers.entry((key, event)).or_default().push(callback);
        Ok(())
    });

    // Details of the event being handled.
    function!("event", |lua, s, args| {
        let Some(current) = s.borrow().current.clone() else {
            return Ok(Value::Nil);
        };
        let table = lua.create_table()?;
        table.set("event", current.kind.name())?;
        table.set("control", current.name.as_str())?;
        table.set("x", current.x)?;
        table.set("y", current.y)?;
        table.set("text", current.text.as_str())?;
        table.set("row", current.row)?;
        table.set("column", current.column)?;
        let keyboard = matches!(current.kind, EventKind::KeyDown | EventKind::KeyUp);
        let shortcut = keyboard.then(|| super::menu::Shortcut::parse(&current.text).ok()).flatten();
        table.set("key", shortcut.as_ref().map_or("", |shortcut| shortcut.key.as_str()))?;
        table.set("ctrl", shortcut.as_ref().is_some_and(|shortcut| shortcut.ctrl))?;
        table.set("shift", shortcut.as_ref().is_some_and(|shortcut| shortcut.shift))?;
        table.set("alt", shortcut.as_ref().is_some_and(|shortcut| shortcut.alt))?;
        let wheel = if current.kind == EventKind::Wheel { current.text.parse().unwrap_or(0.0) } else { 0.0 };
        table.set("wheel", wheel)?;
        let files = lua.create_table()?;
        if current.kind == EventKind::Drop {
            for path in current.text.lines() {
                files.raw_push(path)?;
            }
        }
        table.set("files", files)?;
        Ok(Value::Table(table))
    });

    function!("cancelEvent", |lua, s, args| {
        s.borrow_mut().cancelled = true;
        Ok(())
    });

    function!("get", |lua, s, args| {
        let name = string_arg(&args, 0, "control, form or menu item name")?;
        let prop = string_arg(&args, 1, "property name")?;
        properties::get_property(lua, &mut s.borrow_mut(), &name, &prop)
    });

    function!("set", |lua, s, args| {
        let name = string_arg(&args, 0, "control, form or menu item name")?;
        let prop = string_arg(&args, 1, "property name")?;
        let value = args.get(2).cloned().unwrap_or(Value::Nil);
        properties::set_property(&mut s.borrow_mut(), &name, &prop, &value)?;
        events::tell_resized(s);
        Ok(())
    });

    function!("click", |lua, s, args| {
        let name = string_arg(&args, 0, "control or menu item name")?;
        let target = s.borrow_mut().target(&name)?;
        // No borrow is held below: the click runs this control's handlers.
        match target {
            Target::Command(command) => {
                events::choose_command(s, command);
                return Ok(());
            }
            Target::Control(id) if clicks(s.borrow().control(id).kind) => {
                let backend = s.borrow().backend.clone();
                backend.click(id);
                return Ok(());
            }
            _ => {}
        }
        Err(lua_error(format!(
            "forms.click: {name} is not a button, check box, radio button, toggle, link or menu item"
        )))
    });

    function!("focus", |lua, s, args| {
        let name = string_arg(&args, 0, "control name")?;
        let id = s.borrow().resolve(&name)?;
        let backend = s.borrow().backend.clone();
        backend.focus(id);
        Ok(())
    });

    function!("focused", |lua, s, args| {
        let state = s.borrow();
        match state.backend.focused().filter(|&id| state.live(id).is_some_and(|live| live.part.is_none())) {
            Some(id) => Ok(Value::String(lua.create_string(state.display_name(id))?)),
            None => Ok(Value::Nil),
        }
    });

    // Rows of tables, items of lists, combo boxes, trees and tabs.
    for (name, what) in [("addRow", "table name"), ("addItem", "control name")] {
        let s = state.clone();
        forms.set(
            name,
            lua.create_function(move |_, args: MultiValue| {
                let args = arguments(args);
                let control = string_arg(&args, 0, what)?;
                let index = match args.get(2) {
                    None | Some(Value::Nil) => None,
                    _ => Some(number_arg(&args, 2, "index")?),
                };
                let value = args.get(1).cloned().unwrap_or(Value::Nil);
                properties::add_item(&mut s.borrow_mut(), &control, &value, index)
            })?,
        )?;
    }
    for (name, what) in [("removeRow", "table name"), ("removeItem", "control name")] {
        let s = state.clone();
        forms.set(
            name,
            lua.create_function(move |_, args: MultiValue| {
                let args = arguments(args);
                let control = string_arg(&args, 0, what)?;
                properties::remove_item(&mut s.borrow_mut(), &control, number_arg(&args, 1, "index")?)
            })?,
        )?;
    }

    function!("getCell", |lua, s, args| {
        let name = string_arg(&args, 0, "table name")?;
        properties::get_cell(&s.borrow(), &name, number_arg(&args, 1, "row")?, number_arg(&args, 2, "column")?)
    });

    function!("setCell", |lua, s, args| {
        let name = string_arg(&args, 0, "table name")?;
        let text = value_to_string(args.get(3).unwrap_or(&Value::Nil))?;
        let (row, column) = (number_arg(&args, 1, "row")?, number_arg(&args, 2, "column")?);
        properties::set_cell(&mut s.borrow_mut(), &name, row, column, text)
    });

    function!("sort", |lua, s, args| {
        let name = string_arg(&args, 0, "table name")?;
        let descending = args.get(2).is_some_and(truthy);
        properties::sort_named(&mut s.borrow_mut(), &name, number_arg(&args, 1, "column")?, descending)
    });

    function!("setMenu", |lua, s, args| {
        let mut state = s.borrow_mut();
        let window = optional_window(&state, &args, 1)?;
        properties::set_menu(&mut state, window, args.first().unwrap_or(&Value::Nil))
    });

    function!("popup", |lua, s, args| {
        let menu = string_arg(&args, 0, "context menu name")?;
        let window = optional_window(&s.borrow(), &args, 1)?;
        if !events::popup(s, window, &menu) {
            return Err(lua_error(format!("forms.popup: the form has no context menu named {menu:?}")));
        }
        Ok(())
    });

    function!("getClipboard", |lua, s, args| s.borrow_mut().clipboard.text().map_err(lua_error));

    function!("setClipboard", |lua, s, args| {
        let text = value_to_string(args.first().unwrap_or(&Value::Nil))?;
        s.borrow_mut().clipboard.set_text(&text).map_err(lua_error)
    });

    function!("openUrl", |lua, s, args| {
        let target = string_arg(&args, 0, "address or file")?;
        open_target(s, &target)
    });

    function!("notify", |lua, s, args| {
        let text = value_to_string(args.first().unwrap_or(&Value::Nil))?;
        let title = match args.get(1) {
            Some(value) if !value.is_nil() => value_to_string(value)?,
            _ => s.borrow().windows[0].form.title.clone(),
        };
        if !record(s, "notify", &format!("{title}: {text}")) {
            let backend = s.borrow().backend.clone();
            backend.notify(&title, &text);
        }
        Ok(())
    });

    function!("setTray", |lua, s, args| set_tray(s, args.first()));

    function!("run", |lua, s, args| {
        let program = string_arg(&args, 0, "program")?;
        let list = string_list(args.get(1).unwrap_or(&Value::Nil))
            .map_err(|_| lua_error("forms.run: the arguments are a list of strings"))?;
        let callback = match args.get(2) {
            None | Some(Value::Nil) => None,
            _ => Some(function_arg(lua, &args, 2)?),
        };
        let mut state = s.borrow_mut();
        let id = state.next_timer;
        state.next_timer += 1;
        let process = system::start(id, &program, &list, &state.root, callback)
            .map_err(|error| lua_error(format!("forms.run: {error}")))?;
        state.processes.push(process);
        Ok(id)
    });

    function!("stopRun", |lua, s, args| {
        let id = number_arg(&args, 0, "run id")? as u64;
        if let Some(process) = s.borrow().processes.iter().find(|process| process.id == id) {
            process.stop();
        }
        Ok(())
    });

    function!("arguments", |lua, s, args| Ok(system::arguments()));

    function!("theme", |lua, s, args| {
        Ok(if s.borrow().backend.dark() { "dark" } else { "light" })
    });

    function!("controls", |lua, s, args| {
        let state = s.borrow();
        let window = optional_window(&state, &args, 0)?;
        let list = lua.create_table()?;
        for (_, live) in state.alive().filter(|(_, live)| live.window == window && live.part.is_none()) {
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
        properties::create(&mut s.borrow_mut(), spec)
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
        state.open_window(window, modal);
        Ok(())
    });

    function!("close", |lua, s, args| {
        let name = string_arg(&args, 0, "form name")?;
        let mut state = s.borrow_mut();
        let window = state.resolve_window(&name)?;
        if window == 0 {
            state.remember_places();
            state.quit_requested = true;
            drop(state);
            let backend = s.borrow().backend.clone();
            backend.quit();
            return Ok(());
        }
        state.remember_places();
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
        match ask_color(s, &title, initial) {
            Some(color) => Ok(Value::String(lua.create_string(color)?)),
            None => Ok(Value::Nil),
        }
    });

    function!("setTitle", |lua, s, args| {
        let title = string_arg(&args, 0, "title")?;
        let mut state = s.borrow_mut();
        let window = optional_window(&state, &args, 1)?;
        state.backend.set_title(window, &title);
        state.windows[window].form.title = title;
        Ok(())
    });

    function!("quit", |lua, s, args| {
        {
            let mut state = s.borrow_mut();
            state.remember_places();
            state.quit_requested = true;
        }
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
