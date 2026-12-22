//! Headless, scripted tests for Native apps.
//!
//! `neolove native-test <project> <job.json> <report.json>` starts the app with
//! the real toolkit (Qt renders offscreen without a display), runs the job's
//! steps like a user would (click, type, select, wait) and checks expectations
//! against live control values. Message boxes are recorded instead of shown, so
//! nothing blocks. The MCP `run_native_test` tool drives this command.

use super::api::{get_property, set_property};
use super::{App, ERRORS, Event, EventKind, EventSink, Shared, dispatch};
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
                dispatch(&lua, &state, &scripts, event);
                if event.kind == EventKind::Tick {
                    advance(&lua, &state, &sink_driver);
                }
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
fn advance(lua: &Lua, state: &Shared, driver: &Rc<RefCell<Driver>>) {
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
            _ => Outcome::Action(act(lua, state, &step)),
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
        if matches!(step.action.as_str(), "click" | "type" | "set" | "select" | "drag" | "close" | "open") {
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
fn act(lua: &Lua, state: &Shared, step: &Step) -> Result<Json, (String, Json)> {
    if matches!(step.action.as_str(), "open" | "close") {
        let form = step
            .form
            .as_deref()
            .ok_or_else(|| (format!("{} needs \"form\"", step.action), Json::Null))?;
        let window = state.borrow().resolve_window(form).map_err(lua_error)?;
        if step.action == "open" {
            let modal = state.borrow().windows[window].form.modal;
            state.borrow_mut().windows[window].open = true;
            let backend = state.borrow().backend.clone();
            backend.show_window(window, true, modal);
        } else {
            // The user closing the window with its title-bar button.
            if window == 0 {
                return Err(("use forms.quit to end the app; closing main ends the test".into(), Json::Null));
            }
            let backend = state.borrow().backend.clone();
            backend.show_window(window, false, false);
            dispatch_event(lua, state, Event::new(window, EventKind::Close));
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
                dispatch_event(lua, state, Event { control: id, kind, x, y });
            }
            return Ok(Json::Null);
        }
        "click" => {
            if kind == ControlKind::FilePicker {
                // Presses Browse...; queue the chosen path with an answer step.
                if super::browse(state, id) {
                    dispatch_event(lua, state, Event::new(id, EventKind::Change));
                }
                return Ok(Json::Null);
            }
            if !matches!(kind, ControlKind::Button | ControlKind::CheckBox | ControlKind::RadioButton) {
                return Err((format!("{} controls cannot be clicked", kind.label()), Json::Null));
            }
            let backend = state.borrow().backend.clone();
            backend.click(id);
            return Ok(Json::Null);
        }
        "drag" => {
            if kind != ControlKind::Canvas {
                return Err(("drag works on Canvas controls".into(), Json::Null));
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
                dispatch_event(lua, state, Event { control: id, kind, x: pair[0], y: pair[1] });
                if index == count - 1 {
                    dispatch_event(lua, state, Event { control: id, kind: EventKind::MouseUp, x: pair[0], y: pair[1] });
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
            if !kind.has_items() {
                return Err((format!("{} controls have no items", kind.label()), Json::Null));
            }
            let index = match (&step.item, step.index) {
                (Some(item), _) => state.borrow().control(id).items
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
            (property, to_lua(lua, &value).map_err(lua_error)?)
        }
        other => {
            return Err((
                format!("unknown action {other:?}; use click, type, set, select, drag, open, close, answer, wait, expect, expect_message, expect_dialog"),
                Json::Null,
            ));
        }
    };
    set_property(&mut state.borrow_mut(), name, &property, &value).map_err(lua_error)?;
    if matches!(property.as_str(), "text" | "checked" | "value" | "selectedIndex" | "selected" | "selectedItem") {
        let event = if kind.has_checked() { EventKind::Click } else { EventKind::Change };
        if kind == ControlKind::RadioButton {
            super::select_radio(state, id);
        }
        super::call_handlers(state, id, event, name, None);
        if event == EventKind::Click {
            super::call_handlers(state, id, EventKind::Change, name, None);
        }
    }
    state.borrow_mut().flush();
    Ok(Json::Null)
}

/// Raise an event without a running scripts handle: handlers only.
fn dispatch_event(lua: &Lua, state: &Shared, event: Event) {
    let _ = lua;
    match event.kind {
        EventKind::Close => {
            let name = {
                let mut state = state.borrow_mut();
                state.windows[event.control].open = false;
                state.windows[event.control].name.clone()
            };
            super::call_handlers(state, super::WINDOW_KEY + event.control, EventKind::Close, &name, None);
        }
        kind => {
            let name = state.borrow().display_name(event.control);
            let position = state
                .borrow()
                .control(event.control)
                .kind
                .is_bitmap()
                .then_some((event.x, event.y));
            super::call_handlers(state, event.control, kind, &name, position);
        }
    }
    state.borrow_mut().flush();
}

fn expect(lua: &Lua, state: &Shared, step: &Step) -> Result<Json, (String, Json)> {
    let name = control(step)?;
    let property = step.property.as_deref().unwrap_or("text");
    let actual = get_property(lua, &state.borrow(), name, property).map_err(lua_error)?;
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
    let state_ref = state.borrow();
    let mut controls = serde_json::Map::new();
    for (id, live) in state_ref.alive() {
        let control = &live.control;
        let display = state_ref.display_name(id);
        let mut values = serde_json::Map::new();
        values.insert("kind".into(), json!(control.kind));
        if !state_ref.shown(id) && control.visible {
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
            properties.extend(["items", "selectedIndex", "selectedItem"]);
        }
        for property in properties {
            if let Ok(value) = get_property(lua, &state_ref, &display, property) {
                values.insert(property.into(), to_json(&value));
            }
        }
        controls.insert(display, Json::Object(values));
    }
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

fn to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(flag) => Value::Boolean(*flag),
        Json::Number(number) => match number.as_i64() {
            Some(integer) => Value::Integer(integer),
            None => Value::Number(number.as_f64().unwrap_or(0.0)),
        },
        Json::String(text) => Value::String(lua.create_string(text)?),
        Json::Array(items) => {
            let table = lua.create_table()?;
            for (index, item) in items.iter().enumerate() {
                table.raw_set(index + 1, to_lua(lua, item)?)?;
            }
            Value::Table(table)
        }
        Json::Object(_) => return Err(mlua::Error::external("objects are not control values")),
    })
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
