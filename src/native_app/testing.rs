//! Headless, scripted tests for Native apps.
//!
//! `neolove native-test <project> <job.json> <report.json>` starts the app with
//! the real toolkit (Qt renders offscreen without a display), runs the job's
//! steps like a user would (click, type, select, wait) and checks expectations
//! against live control values. Message boxes are recorded instead of shown, so
//! nothing blocks. The MCP `run_native_test` tool drives this command.

use super::properties::{from_json, get_property, set_property};
use super::state::Target;
use super::{App, ERRORS, Event, EventKind, EventSink, Scripts, Shared, dispatch};
use crate::native_app::form::ControlKind;
use mlua::{Lua, Value};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Job {
    #[serde(default)]
    pub steps: Vec<Step>,
    /// What `forms.arguments()` returns.
    #[serde(default)]
    pub arguments: Vec<String>,
    /// Save a PNG of the window after the last step.
    #[serde(default)]
    pub screenshot: Option<PathBuf>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(crate) struct Step {
    pub action: String,
    #[serde(default)]
    pub control: Option<String>,
    #[serde(default)]
    pub property: Option<String>,
    #[serde(default)]
    pub value: Option<Json>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub index: Option<i64>,
    /// For edit: the table's column, from 0.
    #[serde(default)]
    pub column: Option<i64>,
    #[serde(default)]
    pub item: Option<String>,
    #[serde(default)]
    pub seconds: Option<f64>,
    #[serde(default)]
    pub equals: Option<Json>,
    #[serde(default)]
    pub contains: Option<String>,
    /// For expectations: keep retrying for this many seconds (async work).
    #[serde(default)]
    pub within: Option<f64>,
    /// Click position inside an Image or Canvas (logical pixels).
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    /// For open/close: the form's name.
    #[serde(default)]
    pub form: Option<String>,
}

struct Driver {
    steps: Vec<Step>,
    index: usize,
    wait_until: Option<Instant>,
    results: Vec<Json>,
    screenshot: Option<PathBuf>,
    report: Option<Json>,
}

pub(crate) fn run(project_root: &Path, job: Job, report_path: &Path) -> Result<(), String> {
    super::set_arguments(job.arguments);
    let report = match App::start(project_root, None, true) {
        Err(error) => json!({
            "passed": false,
            "startup_error": error,
            "steps": [],
            "errors": take_errors(),
        }),
        Ok(app) => {
            let driver = Rc::new(RefCell::new(Driver {
                steps: job.steps,
                index: 0,
                wait_until: None,
                results: Vec::new(),
                screenshot: job.screenshot,
                report: None,
            }));
            let (lua, state, scripts) = (app.lua.clone(), app.state.clone(), app.scripts.clone());
            let sink_driver = driver.clone();
            let sink: EventSink = Rc::new(move |event: Event| {
                let kind = event.kind;
                let go_on = dispatch(&lua, &state, &scripts, event);
                if kind == EventKind::Tick {
                    advance(&lua, &state, &scripts, &sink_driver);
                }
                go_on
            });
            let (lua, state) = (app.lua.clone(), app.state.clone());
            let result = app.run(sink);
            let mut driver = driver.borrow_mut();
            match driver.report.take() {
                Some(report) => report,
                None => {
                    // The app closed itself (forms.quit) or the toolkit failed.
                    let quit = state.borrow().quit_requested;
                    let reason = match &result {
                        Err(error) => format!("the app stopped: {error}"),
                        Ok(()) if quit => "the app called forms.quit()".to_string(),
                        Ok(()) => "the window closed".to_string(),
                    };
                    for step in driver.index..driver.steps.len() {
                        let action = driver.steps[step].action.clone();
                        driver.results.push(json!({"step":step,"action":action,"ok":false,"message":format!("not run: {reason}")}));
                    }
                    finish(&lua, &state, &mut driver, Some(reason))
                }
            }
        }
    };
    let text = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    std::fs::write(report_path, text).map_err(|e| format!("write test report: {e}"))
}

fn take_errors() -> Vec<String> {
    ERRORS.with(|errors| std::mem::take(&mut *errors.borrow_mut()))
}

/// Run steps until one needs time to pass. One user action runs per tick so the
/// toolkit and timers get to process it, like a person clicking.
fn advance(lua: &Lua, state: &Shared, scripts: &Scripts, driver: &Rc<RefCell<Driver>>) {
    loop {
        let (step, index) = {
            let mut driver = driver.borrow_mut();
            if driver.report.is_some() {
                return;
            }
            if driver.index >= driver.steps.len() {
                let report = finish(lua, state, &mut driver, None);
                driver.report = Some(report);
                let backend = state.borrow().backend.clone();
                drop(driver);
                backend.quit();
                return;
            }
            (driver.steps[driver.index].clone(), driver.index)
        };
        let now = Instant::now();
        let outcome = match step.action.as_str() {
            "wait" => {
                let mut driver = driver.borrow_mut();
                let until = *driver.wait_until.get_or_insert_with(|| {
                    now + Duration::from_secs_f64(step.seconds.unwrap_or(0.0).clamp(0.0, 600.0))
                });
                if now < until {
                    return;
                }
                driver.wait_until = None;
                Outcome::Done(Ok(json!(null)))
            }
            "answer" => {
                // Queue the reply for the next file, confirm or color dialog.
                let answer = step.value.clone().unwrap_or(Json::Null);
                let mut state = state.borrow_mut();
                let script = state.dialog_script.get_or_insert_with(Default::default);
                script.answers.push_back(answer.clone());
                Outcome::Done(Ok(answer))
            }
            "expect" | "expect_message" | "expect_dialog" => {
                let result = match step.action.as_str() {
                    "expect" => expect(lua, state, &step),
                    "expect_message" => expect_message(state, &step),
                    _ => expect_dialog(state, &step),
                };
                let mut driver = driver.borrow_mut();
                match result {
                    Ok(actual) => {
                        driver.wait_until = None;
                        Outcome::Done(Ok(actual))
                    }
                    Err((message, actual)) => {
                        let deadline = *driver.wait_until.get_or_insert_with(|| {
                            now + Duration::from_secs_f64(step.within.unwrap_or(0.0).clamp(0.0, 600.0))
                        });
                        if now < deadline {
                            return;
                        }
                        driver.wait_until = None;
                        Outcome::Done(Err((message, actual)))
                    }
                }
            }
            _ => Outcome::Action(act(lua, state, scripts, &step)),
        };
        let mut driver = driver.borrow_mut();
        let (ok, result) = match outcome {
            Outcome::Done(result) | Outcome::Action(result) => (result.is_ok(), result),
        };
        let mut entry = json!({"step":index,"action":step.action,"ok":ok});
        if let Some(control) = &step.control {
            entry["control"] = json!(control);
        }
        match result {
            Ok(Json::Null) => {}
            Ok(actual) => entry["actual"] = actual,
            Err((message, actual)) => {
                entry["message"] = json!(message);
                if !actual.is_null() {
                    entry["actual"] = actual;
                }
            }
        }
        driver.results.push(entry);
        driver.index += 1;
        if matches!(step.action.as_str(), "click" | "type" | "set" | "select" | "drag" | "close" | "open" | "menu" | "key" | "doubleclick" | "rightclick" | "drop" | "resize" | "edit") {
            // Let the toolkit and timers settle before the next step.
            return;
        }
    }
}

enum Outcome {
    Done(Result<Json, (String, Json)>),
    Action(Result<Json, (String, Json)>),
}

fn control<'a>(step: &'a Step) -> Result<&'a str, (String, Json)> {
    step.control
        .as_deref()
        .ok_or_else(|| (format!("{} needs \"control\"", step.action), Json::Null))
}

fn lua_error(error: mlua::Error) -> (String, Json) {
    (crate::lua_error::describe_lua_error(&error), Json::Null)
}

/// Perform a user action and raise the events the toolkit would.
fn act(lua: &Lua, state: &Shared, scripts: &Scripts, step: &Step) -> Result<Json, (String, Json)> {
    let raise = |event: Event| dispatch(lua, state, scripts, event);
    if matches!(step.action.as_str(), "menu" | "drop" | "resize") || (step.action == "key" && step.control.is_none()) {
        return act_on_window(state, step, &raise);
    }
    if matches!(step.action.as_str(), "open" | "close") {
        let form = step
            .form
            .as_deref()
            .ok_or_else(|| (format!("{} needs \"form\"", step.action), Json::Null))?;
        let window = state.borrow().resolve_window(form).map_err(lua_error)?;
        if step.action == "open" {
            let modal = state.borrow().windows[window].form.modal;
            state.borrow_mut().open_window(window, modal);
        } else {
            // The user closing the window with its title-bar button.
            if window == 0 {
                return Err(("use forms.quit to end the app; closing main ends the test".into(), Json::Null));
            }
            if !raise(Event::window(window, EventKind::Closing)) {
                return Err((format!("{form} refused to close"), Json::Null));
            }
            let backend = state.borrow().backend.clone();
            backend.show_window(window, false, false);
            raise(Event::window(window, EventKind::Close));
        }
        return Ok(Json::Null);
    }
    let name = control(step)?;
    let id = state.borrow().resolve(name).map_err(lua_error)?;
    let kind = state.borrow().control(id).kind;
    let (usable, shown) = (state.borrow().usable(id), state.borrow().shown(id));
    if !usable {
        return Err((format!("{name} is disabled; a user could not use it"), Json::Null));
    }
    if !shown {
        return Err((format!("{name} is hidden; a user could not use it"), Json::Null));
    }
    let (property, value) = match step.action.as_str() {
        "click" if kind.is_bitmap() => {
            let (x, y) = (step.x.unwrap_or(0.0), step.y.unwrap_or(0.0));
            for kind in [EventKind::MouseDown, EventKind::MouseUp, EventKind::Click] {
                raise(Event::new(id, kind).at(x, y));
            }
            return Ok(Json::Null);
        }
        "doubleclick" | "rightclick" => {
            let event = if step.action == "doubleclick" { EventKind::DoubleClick } else { EventKind::RightClick };
            raise(Event::new(id, event).at(step.x.unwrap_or(0.0), step.y.unwrap_or(0.0)));
            return Ok(Json::Null);
        }
        "key" => {
            let key = key(step)?;
            raise(Event::new(id, EventKind::KeyDown).with_text(key.as_str()));
            raise(Event::new(id, EventKind::KeyUp).with_text(key));
            return Ok(Json::Null);
        }
        "edit" => {
            if kind != ControlKind::Table || !state.borrow().control(id).editable {
                return Err((format!("{name} is not an editable table"), Json::Null));
            }
            let (Some(row), Some(column), Some(text)) = (step.index, step.column, step.text.as_ref()) else {
                return Err(("edit needs \"index\" (the row), \"column\" and \"text\"".into(), Json::Null));
            };
            raise(Event::new(id, EventKind::Edit).at(row as f64, column as f64).with_text(text));
            return Ok(Json::Null);
        }
        "click" => {
            if kind == ControlKind::FilePicker {
                // Presses Browse...; queue the chosen path with an answer step.
                raise(Event::new(id, EventKind::Click));
                return Ok(Json::Null);
            }
            if !super::api::clicks(kind) {
                for kind in [EventKind::MouseDown, EventKind::MouseUp] {
                    raise(Event::new(id, kind).at(step.x.unwrap_or(0.0), step.y.unwrap_or(0.0)));
                }
                return Ok(Json::Null);
            }
            let backend = state.borrow().backend.clone();
            backend.click(id);
            return Ok(Json::Null);
        }
        "drag" => {
            if !matches!(kind, ControlKind::Canvas | ControlKind::Split) {
                return Err(("drag works on Canvas and Split Panes controls".into(), Json::Null));
            }
            let points = step
                .value
                .as_ref()
                .and_then(Json::as_array)
                .map(|items| items.iter().filter_map(Json::as_f64).collect::<Vec<_>>())
                .filter(|numbers| numbers.len() >= 4 && numbers.len() % 2 == 0)
                .ok_or_else(|| ("drag needs value: [x1, y1, x2, y2, ...]".to_string(), Json::Null))?;
            let count = points.len() / 2;
            for (index, pair) in points.chunks(2).enumerate() {
                let kind = match index {
                    0 => EventKind::MouseDown,
                    _ => EventKind::MouseMove,
                };
                raise(Event::new(id, kind).at(pair[0], pair[1]));
                if index == count - 1 {
                    raise(Event::new(id, EventKind::MouseUp).at(pair[0], pair[1]));
                }
            }
            return Ok(Json::Null);
        }
        "type" => {
            let text = step.text.clone().or_else(|| step.value.as_ref().and_then(Json::as_str).map(str::to_string));
            let text = text.ok_or_else(|| ("type needs \"text\"".to_string(), Json::Null))?;
            ("text".to_string(), Value::String(lua.create_string(&text).map_err(lua_error)?))
        }
        "select" => {
            if !kind.has_selection() {
                return Err((format!("{} controls have no items", kind.label()), Json::Null));
            }
            let index = match (&step.item, step.index) {
                (Some(item), _) => item_texts(&state.borrow(), id)
                    .iter()
                    .position(|candidate| candidate == item)
                    .ok_or_else(|| (format!("{name} has no item {item:?}"), json!(state.borrow().control(id).items)))?
                    as i64,
                (None, Some(index)) => index,
                (None, None) => return Err(("select needs \"item\" or \"index\"".into(), Json::Null)),
            };
            ("selectedIndex".to_string(), Value::Integer(index))
        }
        "set" => {
            let property = step
                .property
                .clone()
                .ok_or_else(|| ("set needs \"property\"".to_string(), Json::Null))?;
            let value = step.value.clone().unwrap_or(Json::Null);
            (property, from_json(lua, &value).map_err(lua_error)?)
        }
        other => {
            return Err((
                format!("unknown action {other:?}; use click, doubleclick, rightclick, type, key, set, select, edit, drag, menu, drop, resize, open, close, answer, wait, expect, expect_message, expect_dialog"),
                Json::Null,
            ));
        }
    };
    set_property(&mut state.borrow_mut(), name, &property, &value).map_err(lua_error)?;
    super::events::tell_resized(state);
    if matches!(property.as_str(), "text" | "checked" | "value" | "selectedIndex" | "selected" | "selectedItem") {
        raise(Event::new(id, if kind.has_checked() { EventKind::Click } else { EventKind::Change }));
    }
    state.borrow_mut().flush();
    Ok(Json::Null)
}

fn key(step: &Step) -> Result<String, (String, Json)> {
    let text = step.text.as_deref().unwrap_or_default();
    super::menu::Shortcut::parse(text)
        .map(|shortcut| shortcut.to_string())
        .map_err(|error| (format!("key needs \"text\" like \"Ctrl+S\": {error}"), Json::Null))
}

/// Steps that are for a window: `form`, else the main one.
fn act_on_window(state: &Shared, step: &Step, raise: &dyn Fn(Event) -> bool) -> Result<Json, (String, Json)> {
    let window = match &step.form {
        Some(form) => state.borrow().resolve_window(form).map_err(lua_error)?,
        None => 0,
    };
    match step.action.as_str() {
        "menu" => {
            let item = step.item.as_deref().ok_or_else(|| ("menu needs \"item\"".to_string(), Json::Null))?;
            let target = state.borrow_mut().target(item).map_err(lua_error)?;
            let Target::Command(command) = target else {
                return Err((format!("{item} is not a menu item"), Json::Null));
            };
            if !state.borrow().command_item(command).is_some_and(|item| item.enabled) {
                return Err((format!("{item} is disabled; a user could not choose it"), Json::Null));
            }
            let id = state.borrow_mut().command_choice(command);
            if let Some(id) = id {
                raise(Event::new(id, EventKind::Menu));
            }
        }
        "key" => {
            let key = key(step)?;
            // Without a control the shortcuts of the menu bar work too.
            let choice = state.borrow_mut().menu_bar_shortcut(window, &key);
            match choice {
                Some(id) => drop(raise(Event::new(id, EventKind::Menu))),
                None => {
                    raise(Event::window(window, EventKind::KeyDown).with_text(key.as_str()));
                    raise(Event::window(window, EventKind::KeyUp).with_text(key));
                }
            }
        }
        "drop" => {
            let files = match &step.value {
                Some(Json::String(path)) => vec![path.clone()],
                Some(Json::Array(paths)) => paths.iter().filter_map(Json::as_str).map(str::to_string).collect(),
                _ => Vec::new(),
            };
            if files.is_empty() {
                return Err(("drop needs value: a path or a list of paths".into(), Json::Null));
            }
            let files: Vec<String> = files
                .iter()
                .map(|path| state.borrow().picture_path(path).to_string_lossy().into_owned())
                .collect();
            let mut place = (step.x.unwrap_or(0.0), step.y.unwrap_or(0.0));
            if let Some(control) = &step.control {
                let state = state.borrow();
                let rect = state.window_rect(state.resolve(control).map_err(lua_error)?);
                place = (place.0 + rect.x as f64 + 1.0, place.1 + rect.y as f64 + 1.0);
            }
            raise(Event::window(window, EventKind::Drop).at(place.0, place.1).with_text(files.join("\n")));
        }
        _ => {
            let size = state.borrow().windows[window].size;
            let size = (step.x.unwrap_or(size.0 as f64) as f32, step.y.unwrap_or(size.1 as f64) as f32);
            state.borrow_mut().move_window(window, None, size);
            super::events::tell_resized(state);
            let name = state.borrow().windows[window].name.clone();
            let event = Event::window(window, EventKind::Resize).at(size.0 as f64, size.1 as f64);
            super::events::call_handlers(state, &Target::Window(window), EventKind::Resize, &name, &event, false);
        }
    }
    Ok(Json::Null)
}

/// What `select` can name: items, or the first cell of each row.
fn item_texts(state: &super::state::State, id: usize) -> Vec<String> {
    let control = state.control(id);
    match control.kind {
        ControlKind::Table => control.rows.iter().map(|row| row.first().cloned().unwrap_or_default()).collect(),
        ControlKind::Tree => super::form::tree_items(&control.items)
            .into_iter()
            .map(|item| item.1.to_string())
            .collect(),
        _ => control.items.clone(),
    }
}

fn expect(lua: &Lua, state: &Shared, step: &Step) -> Result<Json, (String, Json)> {
    let name = control(step)?;
    let property = step.property.as_deref().unwrap_or("text");
    let actual = get_property(lua, &mut state.borrow_mut(), name, property).map_err(lua_error)?;
    let actual = to_json(&actual);
    if let Some(expected) = &step.equals {
        if !same(&actual, expected) {
            return Err((format!("{name}.{property} is {actual}, expected {expected}"), actual));
        }
    }
    if let Some(needle) = &step.contains {
        let haystack = match &actual {
            Json::String(text) => text.clone(),
            other => other.to_string(),
        };
        if !haystack.contains(needle.as_str()) {
            return Err((format!("{name}.{property} is {actual}, expected it to contain {needle:?}"), actual));
        }
    }
    Ok(actual)
}

/// A file, confirm or color dialog was shown whose kind or title contains
/// `contains`.
fn expect_dialog(state: &Shared, step: &Step) -> Result<Json, (String, Json)> {
    let shown = state
        .borrow()
        .dialog_script
        .as_ref()
        .map(|script| script.shown.clone())
        .unwrap_or_default();
    let needle = step.contains.as_deref().unwrap_or("");
    shown
        .iter()
        .rev()
        .find(|dialog| {
            ["dialog", "title"]
                .iter()
                .any(|key| dialog[key].as_str().is_some_and(|text| text.contains(needle)))
        })
        .cloned()
        .ok_or_else(|| (format!("no dialog matches {needle:?}"), json!(shown)))
}

fn expect_message(state: &Shared, step: &Step) -> Result<Json, (String, Json)> {
    let messages = state.borrow().recorded_messages.clone().unwrap_or_default();
    let needle = step.contains.as_deref().unwrap_or("");
    messages
        .iter()
        .rev()
        .find(|(title, text)| text.contains(needle) || title.contains(needle))
        .map(|(title, text)| json!({"title":title,"text":text}))
        .ok_or_else(|| {
            (
                format!("no message box contains {needle:?}"),
                json!(messages.iter().map(|(title, text)| json!({"title":title,"text":text})).collect::<Vec<_>>()),
            )
        })
}

fn same(actual: &Json, expected: &Json) -> bool {
    match (actual.as_f64(), expected.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-9,
        _ => actual == expected,
    }
}

fn finish(lua: &Lua, state: &Shared, driver: &mut Driver, stopped: Option<String>) -> Json {
    let screenshot = driver.screenshot.as_ref().map(|path| {
        let backend = state.borrow().backend.clone();
        match backend.snapshot(0, path) {
            Ok(()) => json!({"ok":true}),
            Err(error) => json!({"ok":false,"error":error}),
        }
    });
    let listed: Vec<(usize, String, super::form::Control)> = {
        let state = state.borrow();
        state
            .alive()
            .filter(|(_, live)| live.part.is_none())
            .map(|(id, live)| (id, state.display_name(id), live.control.clone()))
            .collect()
    };
    let mut controls = serde_json::Map::new();
    for (id, display, control) in listed {
        let mut values = serde_json::Map::new();
        values.insert("kind".into(), json!(control.kind));
        if !state.borrow().shown(id) && control.visible {
            values.insert("hidden_by_container".into(), json!(true));
        }
        let mut properties = vec!["text", "enabled", "visible"];
        if control.kind.is_bitmap() {
            properties.extend(["width", "height"]);
        }
        if control.kind.has_checked() {
            properties.push("checked");
        }
        if control.kind.has_range() {
            properties.extend(["value", "min", "max"]);
        }
        if control.kind.has_items() {
            properties.push("items");
        }
        if control.kind == ControlKind::Table {
            properties.extend(["columns", "rows"]);
        }
        if control.kind.has_selection() {
            properties.extend(["selectedIndex", "selectedItem"]);
        }
        for property in properties {
            if let Ok(value) = get_property(lua, &mut state.borrow_mut(), &display, property) {
                values.insert(property.into(), to_json(&value));
            }
        }
        controls.insert(display, Json::Object(values));
    }
    let state_ref = state.borrow();
    let open_forms: Vec<_> = state_ref.windows.iter().filter(|w| w.open).map(|w| w.name.clone()).collect();
    let errors = take_errors();
    let passed = errors.is_empty() && driver.results.iter().all(|entry| entry["ok"] == true);
    let mut report = json!({
        "passed": passed,
        "steps": driver.results,
        "errors": errors,
        "dialogs": state_ref.dialog_script.as_ref().map(|script| script.shown.clone()).unwrap_or_default(),
        "messages": state_ref.recorded_messages.clone().unwrap_or_default().iter().map(|(title, text)| json!({"title":title,"text":text})).collect::<Vec<_>>(),
        "controls": controls,
        "open_forms": open_forms,
    });
    if let Some(stopped) = stopped {
        report["stopped"] = json!(stopped);
    }
    if let Some(screenshot) = screenshot {
        report["screenshot"] = screenshot;
    }
    report
}

fn to_json(value: &Value) -> Json {
    match value {
        Value::Nil => Json::Null,
        Value::Boolean(flag) => json!(flag),
        Value::Integer(integer) => json!(integer),
        Value::Number(number) => json!(number),
        Value::String(text) => json!(text.to_string_lossy()),
        Value::Table(table) => Json::Array(
            table
                .sequence_values::<Value>()
                .filter_map(Result::ok)
                .map(|value| to_json(&value))
                .collect(),
        ),
        other => json!(format!("{other:?}")),
    }
}
