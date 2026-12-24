//! Runs the commands that plugins add to the editor.
//!
//! A command runs in a process of its own (`neolove plugin-command <job>`), on a
//! copy of the scene. The editor takes over the result when it is done, as one
//! step to undo, so a command that fails, crashes or never ends changes nothing.
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    process::{Child, Command as Process, Stdio},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use mlua::{Lua, Table, Value};
use serde_json::{Map, Value as Json};

use super::{Command, Plugin};
use crate::scene::{Component, Scene, ScriptVar};

/// What a command is to do.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Job {
    pub(crate) root: PathBuf,
    pub(crate) plugin: String,
    /// Its place in the plugin's list.
    pub(crate) command: usize,
    pub(crate) options: Map<String, Json>,
    pub(crate) selection: Vec<u64>,
}

/// What a command did.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Outcome {
    pub(crate) error: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) selection: Option<Vec<u64>>,
    /// What it printed.
    #[serde(default)]
    pub(crate) output: String,
}

// ---- In the editor ------------------------------------------------------------

/// Runs a command to its end, unless `cancel` becomes true. Returns the scene
/// if the command changed it.
pub(crate) fn run(
    job: &Job,
    scene: &Scene,
    cancel: &Arc<AtomicBool>,
) -> Result<(Outcome, Option<Scene>), String> {
    let folder = job
        .root
        .join(".neolove")
        .join("plugin-commands")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    let result = run_in(&folder, job, scene, cancel);
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// Never leaves the process behind.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run_in(
    folder: &Path,
    job: &Job,
    scene: &Scene,
    cancel: &Arc<AtomicBool>,
) -> Result<(Outcome, Option<Scene>), String> {
    let text = |error: std::io::Error| format!("could not run the command: {error}");
    let before = scene.to_bytes()?;
    std::fs::write(folder.join("scene"), &before).map_err(text)?;
    let job = serde_json::to_vec(job).map_err(|error| error.to_string())?;
    std::fs::write(folder.join("job"), job).map_err(text)?;
    let log = std::fs::File::create(folder.join("log")).map_err(text)?;
    let mut process = Process::new(std::env::current_exe().map_err(text)?);
    process
        .arg("plugin-command")
        .arg(folder)
        .env("NEOLOVE_MUTE", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(text)?)
        .stderr(log);
    crate::language_tools::hide_console(&mut process);
    let mut running = Running(process.spawn().map_err(text)?);
    let status = loop {
        if let Some(status) = running.0.try_wait().map_err(text)? {
            break status;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("canceled".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let output = std::fs::read(folder.join("log")).unwrap_or_default();
    let output = String::from_utf8_lossy(&output).into_owned();
    let outcome = std::fs::read(folder.join("outcome"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Outcome>(&bytes).ok());
    let Some(mut outcome) = outcome else {
        return Err(format!("the command stopped ({status})\n{output}"));
    };
    outcome.output = output;
    if outcome.error.is_some() {
        return Ok((outcome, None));
    }
    let after = std::fs::read(folder.join("scene")).map_err(text)?;
    let after = (after != before)
        .then(|| Scene::from_bytes(&after))
        .transpose()?;
    Ok((outcome, after))
}

// ---- In the command's process ---------------------------------------------------

/// `neolove plugin-command <folder>`
pub(crate) fn main(folder: &Path) -> Result<(), String> {
    let read = |name: &str| {
        std::fs::read(folder.join(name)).map_err(|error| format!("{}: {error}", folder.display()))
    };
    let job: Job = serde_json::from_slice(&read("job")?).map_err(|error| error.to_string())?;
    let scene = Scene::from_bytes(&read("scene")?)?;
    let edit = Rc::new(RefCell::new(Edit {
        root: job.root.clone(),
        scene,
        options: job.options.clone(),
        selected: job.selection.clone(),
        outcome: Outcome::default(),
    }));
    let result = perform(&job, &edit);
    let mut edit = edit.borrow_mut();
    if result.is_ok() {
        std::fs::write(folder.join("scene"), edit.scene.to_bytes()?)
            .map_err(|error| error.to_string())?;
    }
    edit.outcome.error = result.err();
    let outcome = serde_json::to_vec(&edit.outcome).map_err(|error| error.to_string())?;
    std::fs::write(folder.join("outcome"), outcome).map_err(|error| error.to_string())
}

fn perform(job: &Job, edit: &Rc<RefCell<Edit>>) -> Result<(), String> {
    let (plugins, _) = super::find(&job.root);
    let plugin = plugins
        .iter()
        .find(|plugin| plugin.manifest.name == job.plugin && plugin.enabled())
        .ok_or_else(|| format!("there is no plugin named {}", job.plugin))?;
    if let Some(reason) = plugin.manifest.unsupported() {
        return Err(reason);
    }
    let command = plugin
        .manifest
        .commands
        .get(job.command)
        .ok_or("the plugin has no such command")?;
    std::env::set_current_dir(&job.root).map_err(|error| error.to_string())?;
    let kind = edit.borrow().scene.kind;
    let mut runtime = crate::window::Runtime::new(job.root.clone());
    // The engine's modules, in a world of their own that nobody sees.
    let mut empty = Scene::default();
    empty.kind = kind;
    runtime
        .start_editor_scene(&empty)
        .map_err(|error| error.to_string())?;
    let lua = runtime.lua();
    install(lua, edit).map_err(|error| error.to_string())?;
    call(lua, &job.root, plugin, command)
        .map_err(|error| crate::lua_error::describe_lua_error(&error))
}

fn call(lua: &Lua, root: &Path, plugin: &Plugin, command: &Command) -> mlua::Result<()> {
    let root = dunce::canonicalize(root).map_err(mlua::Error::external)?;
    let script = super::load_script(lua, &root, &plugin.script_path(&command.script))?;
    let name = if command.function.is_empty() {
        "run"
    } else {
        &command.function
    };
    let missing = || mlua::Error::external(format!("{} has no function {name}", command.script));
    let function = match script {
        Value::Function(function) if command.function.is_empty() => function,
        Value::Table(table) => {
            // `Run` in C#, where methods are capitalized.
            let capitalized = name[..1].to_ascii_uppercase() + &name[1..];
            match table.get::<Option<mlua::Function>>(name)? {
                Some(function) => function,
                None => table
                    .get::<Option<mlua::Function>>(capitalized)?
                    .ok_or_else(missing)?,
            }
        }
        _ => return Err(missing()),
    };
    function.call(())
}

/// The scene a command works on.
struct Edit {
    root: PathBuf,
    scene: Scene,
    options: Map<String, Json>,
    selected: Vec<u64>,
    outcome: Outcome,
}

fn to_json(value: Value) -> mlua::Result<Json> {
    Ok(match value {
        Value::Nil => Json::Null,
        Value::Boolean(value) => value.into(),
        Value::Integer(value) => value.into(),
        // Whole numbers also go where only those are taken.
        Value::Number(value) if value.fract() == 0.0 && value.abs() < 1e15 => (value as i64).into(),
        Value::Number(value) => value.into(),
        Value::String(value) => value.to_str()?.to_owned().into(),
        Value::Table(table) => {
            // A Color4 is saved as four numbers.
            if let (Ok(Some(r)), Ok(Some(g)), Ok(Some(b))) = (
                table.get::<Option<f64>>("r"),
                table.get::<Option<f64>>("g"),
                table.get::<Option<f64>>("b"),
            ) {
                let a = table.get::<Option<f64>>("a")?.unwrap_or(255.0);
                return Ok([r, g, b, a]
                    .map(|channel| channel.clamp(0.0, 255.0).round() as u8)
                    .to_vec()
                    .into());
            }
            if table.raw_len() > 0 {
                table
                    .sequence_values()
                    .map(|value| to_json(value?))
                    .collect::<mlua::Result<Vec<_>>>()?
                    .into()
            } else {
                let mut map = Map::new();
                for pair in table.pairs::<String, Value>() {
                    let (key, value) = pair?;
                    // Objects of C# come with their methods.
                    if !value.is_function() {
                        map.insert(key, to_json(value)?);
                    }
                }
                map.into()
            }
        }
        other => {
            return Err(mlua::Error::external(format!(
                "a scene can't store a {}",
                other.type_name()
            )));
        }
    })
}

fn to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
    Ok(match value {
        Json::Null => Value::Nil,
        Json::Bool(value) => Value::Boolean(*value),
        Json::Number(value) => Value::Number(value.as_f64().unwrap_or(0.0)),
        Json::String(value) => Value::String(lua.create_string(value)?),
        Json::Array(values) => {
            let table = lua.create_table()?;
            for value in values {
                table.push(to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
        Json::Object(values) => {
            let table = lua.create_table()?;
            for (key, value) in values {
                table.set(key.as_str(), to_lua(lua, value)?)?;
            }
            Value::Table(table)
        }
    })
}

/// A component's name and properties, as `editor.entities` gives them.
fn component_to_lua(lua: &Lua, component: &Component) -> mlua::Result<Table> {
    let encode = |value: Result<Json, serde_json::Error>| value.map_err(mlua::Error::external);
    let properties = lua.create_table()?;
    let name = match component {
        Component::Core { name, props } => {
            for prop in props {
                let value = encode(serde_json::to_value(&prop.value))?;
                let value = value["v"]
                    .get("options")
                    .map_or(&value["v"], |_| &value["v"]["value"]);
                properties.set(prop.name.as_str(), to_lua(lua, value)?)?;
            }
            name
        }
        Component::Script {
            path, variables, ..
        } => {
            for variable in variables {
                let value = encode(serde_json::to_value(&variable.value))?;
                properties.set(variable.name.as_str(), to_lua(lua, &value["value"])?)?;
            }
            path
        }
    };
    let table = lua.create_table()?;
    table.set("name", name.as_str())?;
    table.set("properties", properties)?;
    Ok(table)
}

fn set_variables(variables: &mut [ScriptVar], path: &str, values: &Json) -> Result<(), String> {
    for (name, value) in values.as_object().into_iter().flatten() {
        let variable = variables
            .iter_mut()
            .find(|variable| variable.name == *name)
            .ok_or_else(|| format!("{path} has no Inspector field {name}"))?;
        let mut encoded =
            serde_json::to_value(&variable.value).map_err(|error| error.to_string())?;
        encoded["value"] = value.clone();
        variable.value =
            serde_json::from_value(encoded).map_err(|error| format!("{name}: {error}"))?;
    }
    Ok(())
}

fn set_properties(component: &mut Component, values: &Json) -> Result<(), String> {
    match component {
        Component::Script {
            path, variables, ..
        } => set_variables(variables, path, values),
        core => crate::mcp::set_properties(core, values),
    }
}

impl Edit {
    fn entity(&mut self, id: u64) -> Result<&mut crate::scene::Entity, String> {
        self.scene
            .entity_mut(id)
            .ok_or_else(|| format!("the scene has no entity {id}"))
    }

    fn component(&mut self, id: u64, place: usize) -> Result<&mut Component, String> {
        let entity = self.entity(id)?;
        let name = entity.name.clone();
        place
            .checked_sub(1)
            .and_then(|index| entity.components.get_mut(index))
            .ok_or_else(|| format!("{name} has no component {place}"))
    }

    fn set_parent(&mut self, id: u64, parent: Option<u64>) -> Result<(), String> {
        self.entity(id)?;
        if let Some(parent) = parent {
            self.entity(parent)?;
            if self.scene.would_cycle(id, parent) {
                return Err("an entity can't be inside itself".into());
            }
        }
        self.entity(id)?.parent = parent;
        Ok(())
    }

    fn create(&mut self, name: &str, fields: &Json, parent: Option<u64>) -> Result<u64, String> {
        let id = self.scene.add_entity(name, 0.0, 0.0).id;
        self.set_parent(id, parent)?;
        self.change(id, fields)?;
        Ok(id)
    }

    fn change(&mut self, id: u64, fields: &Json) -> Result<(), String> {
        let entity = self.entity(id)?;
        if fields.is_null() {
            Ok(())
        } else {
            crate::mcp::update_entity(entity, fields)
        }
    }

    fn add_component(&mut self, id: u64, name: &str, properties: &Json) -> Result<usize, String> {
        self.entity(id)?;
        let mut component = if crate::scene::CORE_COMPONENTS.contains(&name) {
            Component::core(name)
        } else if name.contains('.') {
            let path = self.root.join(name);
            let source =
                std::fs::read_to_string(&path).map_err(|error| format!("{name}: {error}"))?;
            Component::Script {
                path: name.replace('\\', "/"),
                enabled: true,
                variables: crate::editor::inspector::parse_inspector_variables(&source, name)?,
            }
        } else {
            return Err(format!(
                "{name} is neither an engine component nor the path of a script"
            ));
        };
        if !properties.is_null() {
            set_properties(&mut component, properties)?;
        }
        let components = &mut self.entity(id)?.components;
        components.push(component);
        Ok(components.len())
    }

    fn describe(&self, lua: &Lua, id: u64) -> mlua::Result<Option<Table>> {
        let Some(entity) = self.scene.entity(id) else {
            return Ok(None);
        };
        let table = lua.create_table()?;
        table.set("id", entity.id)?;
        table.set("name", entity.name.as_str())?;
        table.set("parent", entity.parent)?;
        table.set("x", entity.x)?;
        table.set("y", entity.y)?;
        table.set("position_z", entity.position_z)?;
        table.set("size_x", entity.size_x)?;
        table.set("size_y", entity.size_y)?;
        table.set("rotation", entity.rotation)?;
        table.set("enabled", entity.enabled)?;
        let components = lua.create_table()?;
        for component in &entity.components {
            components.push(component_to_lua(lua, component)?)?;
        }
        table.set("components", components)?;
        Ok(Some(table))
    }
}

/// Installs the `editor` module.
fn install(lua: &Lua, edit: &Rc<RefCell<Edit>>) -> mlua::Result<()> {
    let module = lua.create_table()?;
    macro_rules! function {
        ($name:literal, |$lua:ident, $edit:ident, $arguments:pat_param| -> $types:ty $body:block) => {{
            let shared = edit.clone();
            module.set(
                $name,
                lua.create_function(move |$lua, $arguments: $types| {
                    #[allow(unused_mut)]
                    let mut $edit = shared.borrow_mut();
                    let result: Result<_, String> = (|| $body)();
                    result.map_err(|error| {
                        mlua::Error::external(format!("editor.{}: {error}", $name))
                    })
                })?,
            )?;
        }};
    }
    let text = |error: mlua::Error| error.to_string();
    function!("option", |lua, edit, name| -> String {
        let value = edit
            .options
            .get(&name)
            .ok_or_else(|| format!("the command has no option {name}"))?;
        to_lua(lua, value).map_err(text)
    });
    function!("sceneKind", |_lua, edit, ()| -> () {
        Ok(if edit.scene.kind == crate::scene::SceneKind::ThreeD {
            "3d"
        } else {
            "2d"
        })
    });
    function!("selection", |_lua, edit, ()| -> () {
        Ok(edit.selected.clone())
    });
    function!("select", |_lua, edit, ids| -> Vec<u64> {
        for id in &ids {
            edit.entity(*id)?;
        }
        edit.selected.clone_from(&ids);
        edit.outcome.selection = Some(ids);
        Ok(())
    });
    function!("entities", |lua, edit, ()| -> () {
        edit.scene
            .entities
            .iter()
            .filter_map(|entity| edit.describe(lua, entity.id).transpose())
            .collect::<mlua::Result<Vec<_>>>()
            .map_err(text)
    });
    function!("entity", |lua, edit, id| -> u64 {
        edit.describe(lua, id).map_err(text)
    });
    function!("find", |_lua, edit, name| -> String {
        Ok(edit
            .scene
            .entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id))
    });
    function!("create", |_lua,
                         edit,
                         (name, fields, parent)|
     -> (String, Value, Option<u64>) {
        edit.create(&name, &to_json(fields).map_err(text)?, parent)
    });
    function!("change", |_lua, edit, (id, fields)| -> (u64, Value) {
        edit.change(id, &to_json(fields).map_err(text)?)
    });
    function!("setParent", |_lua,
                            edit,
                            (id, parent)|
     -> (u64, Option<u64>) {
        edit.set_parent(id, parent)
    });
    function!("remove", |_lua, edit, id| -> u64 {
        edit.entity(id)?;
        for entity in edit.scene.subtree(id) {
            edit.scene.remove_entity(entity.id);
            edit.selected.retain(|selected| *selected != entity.id);
        }
        Ok(())
    });
    function!("addComponent", |_lua,
                               edit,
                               (id, name, properties)|
     -> (u64, String, Value) {
        edit.add_component(id, &name, &to_json(properties).map_err(text)?)
    });
    function!("setComponent", |_lua,
                               edit,
                               (id, place, properties)|
     -> (u64, usize, Value) {
        let properties = to_json(properties).map_err(text)?;
        set_properties(edit.component(id, place)?, &properties)
    });
    function!("removeComponent", |_lua,
                                  edit,
                                  (id, place)|
     -> (u64, usize) {
        edit.component(id, place)?;
        edit.entity(id)?.components.remove(place - 1);
        edit.scene.adjust_component_references(id, place - 1);
        Ok(())
    });
    function!("message", |_lua, edit, message| -> String {
        edit.outcome.message = Some(message);
        Ok(())
    });
    lua.globals().set("editor", module)
}
