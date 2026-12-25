//! Runs the commands that plugins add to the editor, and their libraries of
//! materials.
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

use mlua::{IntoLuaMulti, Lua, Table, Value};
use serde_json::{Map, Value as Json};

use super::{Plugin, packages};
use crate::scene::{Component, Scene, ScriptVar};

/// What a command is to do.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Job {
    pub(crate) root: PathBuf,
    pub(crate) plugin: String,
    pub(crate) task: Task,
}

/// `command` and `library` are places in the plugin's lists.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) enum Task {
    Command {
        command: usize,
        options: Map<String, Json>,
        selection: Vec<u64>,
    },
    SearchMaterials {
        library: usize,
        query: String,
        offset: usize,
    },
    InstallMaterial {
        library: usize,
        material: Json,
    },
}

/// A material of a library, as `search` describes it.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Material {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) details: String,
    /// The address of a small picture.
    pub(crate) preview: Option<String>,
    /// Where `install` puts it. It is not installed again if that exists.
    pub(crate) path: Option<String>,
    /// All of it, also what only the plugin knows, for `install`.
    #[serde(skip)]
    pub(crate) all: Json,
}

/// What a command did.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Outcome {
    pub(crate) error: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) selection: Option<Vec<u64>>,
    /// What a library of materials answered.
    #[serde(default)]
    pub(crate) answer: Json,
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

/// Asks a library of materials. Blocks until it answers.
fn ask(root: &Path, plugin: &str, task: Task) -> Result<Json, String> {
    let job = Job {
        root: root.to_owned(),
        plugin: plugin.to_owned(),
        task,
    };
    let (outcome, _) = run(&job, &Scene::default(), &Arc::default())?;
    match outcome.error {
        Some(error) => Err(error),
        None => Ok(outcome.answer),
    }
}

/// The materials that match `query`, after the first `offset` of them.
pub(crate) fn search_materials(
    root: &Path,
    plugin: &str,
    library: usize,
    query: &str,
    offset: usize,
) -> Result<Vec<Material>, String> {
    let task = Task::SearchMaterials {
        library,
        query: query.to_owned(),
        offset,
    };
    materials(ask(root, plugin, task)?)
}

fn materials(answer: Json) -> Result<Vec<Material>, String> {
    // An empty Luau table is not known to be a list.
    let Json::Array(list) = answer else {
        return Ok(Vec::new());
    };
    list.into_iter()
        .map(|all| {
            let mut material: Material = serde_json::from_value(all.clone())
                .map_err(|error| format!("search returned a wrong material: {error}"))?;
            if material.id.is_empty() {
                return Err("search returned a material without an id".into());
            }
            if material.name.is_empty() {
                material.name.clone_from(&material.id);
            }
            material.all = all;
            Ok(material)
        })
        .collect()
}

/// Puts a material in the project, and returns its path there.
pub(crate) fn install_material(
    root: &Path,
    plugin: &str,
    library: usize,
    material: &Material,
) -> Result<String, String> {
    let task = Task::InstallMaterial {
        library,
        material: material.all.clone(),
    };
    installed_path(root, &ask(root, plugin, task)?)
}

fn installed_path(root: &Path, answer: &Json) -> Result<String, String> {
    answer
        .as_str()
        .filter(|path| super::stays_inside(path) && root.join(path).is_file())
        .map(str::to_owned)
        .ok_or_else(|| "install did not return the path of a material in the project".into())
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
    let (options, selected) = match &job.task {
        Task::Command {
            options, selection, ..
        } => (options.clone(), selection.clone()),
        _ => Default::default(),
    };
    let edit = Rc::new(RefCell::new(Edit {
        root: job.root.clone(),
        scene,
        options,
        selected,
        temporary: folder.join("files"),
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
    let manifest = &plugin.manifest;
    let (script, function) = match &job.task {
        Task::Command { command, .. } => manifest
            .commands
            .get(*command)
            .map(|command| (&command.script, command.function.as_str())),
        Task::SearchMaterials { library, .. } => manifest
            .materials
            .get(*library)
            .map(|materials| (&materials.script, "search")),
        Task::InstallMaterial { library, .. } => manifest
            .materials
            .get(*library)
            .map(|materials| (&materials.script, "install")),
    }
    .ok_or("the plugin has no such command")?;
    // Tests share one process, and with it the current folder.
    #[cfg(not(test))]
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
    let answer = match &job.task {
        Task::Command { .. } => call(lua, &job.root, plugin, script, function, ()).map(|_| None),
        Task::SearchMaterials { query, offset, .. } => {
            let arguments = (query.as_str(), *offset);
            call(lua, &job.root, plugin, script, function, arguments).map(Some)
        }
        Task::InstallMaterial { material, .. } => to_lua(lua, material)
            .and_then(|material| call(lua, &job.root, plugin, script, function, material))
            .map(Some),
    };
    let answer = answer.and_then(|answer| answer.map(to_json).transpose());
    let answer = answer.map_err(|error| crate::lua_error::describe_lua_error(&error))?;
    edit.borrow_mut().outcome.answer = answer.unwrap_or_default();
    Ok(())
}

/// Calls a function of a script. No name stands for `run`.
fn call(
    lua: &Lua,
    root: &Path,
    plugin: &Plugin,
    path: &str,
    function: &str,
    arguments: impl IntoLuaMulti,
) -> mlua::Result<Value> {
    let root = dunce::canonicalize(root).map_err(mlua::Error::external)?;
    let script = super::load_script(lua, &root, &plugin.script_path(path))?;
    let name = if function.is_empty() { "run" } else { function };
    let missing = || mlua::Error::external(format!("{path} has no function {name}"));
    let function = match script {
        Value::Function(script) if function.is_empty() => script,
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
    function.call(arguments)
}

/// The scene a command works on.
struct Edit {
    root: PathBuf,
    scene: Scene,
    options: Map<String, Json>,
    selected: Vec<u64>,
    /// A folder that is deleted when the command is done.
    temporary: PathBuf,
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

    /// Where a command writes a file: somewhere in the project.
    fn target(&self, path: &str) -> Result<PathBuf, String> {
        if path.is_empty() || !super::stays_inside(path) || path.contains(':') {
            return Err(format!("{path:?} is not a path in the project"));
        }
        let target = self.root.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("{}: {error}", parent.display()))?;
        }
        Ok(target)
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

#[cfg(test)]
thread_local! {
    /// What addresses answer in tests.
    static TEST_PAGES: RefCell<std::collections::HashMap<String, Vec<u8>>> = RefCell::default();
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    return TEST_PAGES
        .with_borrow(|pages| pages.get(url).cloned())
        .ok_or_else(|| format!("{url}: HTTP 404"));
    #[cfg(not(test))]
    match crate::http::fetch_bytes_following_redirects(url) {
        Ok((200, body)) => Ok(body),
        Ok((status, _)) => Err(format!("{url}: HTTP {status}")),
        Err(error) => Err(format!("{url}: {error}")),
    }
}

/// Makes a picture whose channels come from other pictures. `channels` has `r`,
/// `g`, `b` and `a`, each the brightness of a picture or a number up to 255, and
/// `base`, a picture that the other channels come from.
fn pack_image(root: &Path, channels: &Json) -> Result<image::RgbaImage, String> {
    const NAMES: [&str; 4] = ["r", "g", "b", "a"];
    let channels = channels.as_object().ok_or("channels must be a table")?;
    if let Some(name) = channels
        .keys()
        .find(|name| *name != "base" && !NAMES.contains(&name.as_str()))
    {
        return Err(format!(
            "there is no channel {name}; use r, g, b, a or base"
        ));
    }
    let open =
        |path: &str| image::open(root.join(path)).map_err(|error| format!("{path}: {error}"));
    let base = match channels.get("base") {
        Some(Json::String(path)) => Some(open(path)?.to_rgba8()),
        Some(_) => return Err("base must be the path of a picture".into()),
        None => None,
    };
    enum Channel {
        Base,
        Constant(u8),
        Picture(image::GrayImage),
    }
    let mut sources = Vec::with_capacity(4);
    for name in NAMES {
        sources.push(match channels.get(name) {
            None if base.is_some() => Channel::Base,
            None => Channel::Constant(255),
            Some(Json::String(path)) => Channel::Picture(open(path)?.to_luma8()),
            Some(value) => Channel::Constant(
                value
                    .as_f64()
                    .filter(|value| (0.0..=255.0).contains(value))
                    .ok_or_else(|| format!("{name} must be a picture, or a number up to 255"))?
                    .round() as u8,
            ),
        });
    }
    let (width, height) = base
        .as_ref()
        .map(|base| base.dimensions())
        .or_else(|| {
            sources.iter().find_map(|source| match source {
                Channel::Picture(picture) => Some(picture.dimensions()),
                _ => None,
            })
        })
        .ok_or("at least one channel must be a picture")?;
    Ok(image::RgbaImage::from_fn(width, height, |x, y| {
        image::Rgba(std::array::from_fn(|channel| match &sources[channel] {
            Channel::Base => base
                .as_ref()
                .map_or(255, |base| base.get_pixel(x, y).0[channel]),
            Channel::Constant(value) => *value,
            Channel::Picture(picture) => {
                // Pictures of other sizes are stretched.
                let place = |at: u32, size: u32, of: u32| {
                    (u64::from(at) * u64::from(size) / u64::from(of)) as u32
                };
                let x = place(x, picture.width(), width);
                picture.get_pixel(x, place(y, picture.height(), height)).0[0]
            }
        }))
    }))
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
    function!("fetchJson", |lua, _edit, url| -> String {
        let page = fetch(&url)?;
        let page = serde_json::from_slice(&page).map_err(|error| format!("{url}: {error}"))?;
        to_lua(lua, &page).map_err(text)
    });
    function!("download", |_lua, edit, (url, path)| -> (String, String) {
        let target = edit.target(&path)?;
        std::fs::write(&target, fetch(&url)?).map_err(|error| format!("{path}: {error}"))
    });
    function!("unzip", |_lua, edit, (path, folder)| -> (String, String) {
        let archive =
            std::fs::read(edit.root.join(&path)).map_err(|error| format!("{path}: {error}"))?;
        packages::unzip(&archive, &edit.target(&folder)?)
            .map_err(|error| format!("{path}: {error}"))
            .map(|names| {
                names
                    .into_iter()
                    .map(|name| format!("{}/{name}", folder.trim_end_matches('/')))
                    .collect::<Vec<_>>()
            })
    });
    function!("packImage", |_lua,
                            edit,
                            (path, channels)|
     -> (String, Value) {
        let channels = to_json(channels).map_err(text)?;
        if !path.to_ascii_lowercase().ends_with(".png") {
            return Err(format!("{path}: the name must end in .png"));
        }
        let picture = pack_image(&edit.root, &channels)?;
        picture
            .save(edit.target(&path)?)
            .map_err(|error| format!("{path}: {error}"))
    });
    function!("temporaryFolder", |_lua, edit, ()| -> () {
        std::fs::create_dir_all(&edit.temporary).map_err(|error| error.to_string())?;
        let folder = dunce::canonicalize(&edit.temporary).map_err(|error| error.to_string())?;
        let root = dunce::canonicalize(&edit.root).map_err(|error| error.to_string())?;
        folder
            .strip_prefix(&root)
            .map(|folder| folder.to_string_lossy().replace('\\', "/"))
            .map_err(|error| error.to_string())
    });
    lua.globals().set("editor", module)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    struct Project(PathBuf);
    impl Project {
        /// With the plugin that is in `examples/plugins/<name>`.
        fn with_example(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("neolove-commands-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).expect("a folder");
            let root = dunce::canonicalize(root).expect("its path");
            std::fs::write(root.join("neolove.toml"), "[project]\n").expect("settings");
            let example = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("examples/plugins")
                .join(name);
            packages::add(
                &root,
                crate::plugins::Family::Plugin,
                &example.to_string_lossy(),
                false,
            )
            .expect("installed");
            Self(root)
        }
        /// Like `ask`, in this process.
        fn ask(&self, plugin: &str, task: Task) -> Result<Json, String> {
            let folder = self.0.join(".neolove/plugin-commands/test");
            std::fs::create_dir_all(&folder).expect("a folder");
            let job = Job {
                root: self.0.clone(),
                plugin: plugin.into(),
                task,
            };
            std::fs::write(folder.join("job"), serde_json::to_vec(&job).expect("a job"))
                .expect("a file");
            let scene = Scene::default().to_bytes().expect("a scene");
            std::fs::write(folder.join("scene"), scene).expect("a file");
            main(&folder).expect("an outcome");
            let outcome = std::fs::read(folder.join("outcome")).expect("an outcome");
            let outcome: Outcome = serde_json::from_slice(&outcome).expect("an outcome");
            std::fs::remove_dir_all(folder).expect("removed");
            outcome.error.map_or(Ok(outcome.answer), Err)
        }
        fn search(&self, query: &str, offset: usize) -> Result<Vec<Material>, String> {
            let query = query.to_owned();
            let task = Task::SearchMaterials {
                library: 0,
                query,
                offset,
            };
            materials(self.ask("ambientcg", task)?)
        }
        fn install(&self, material: &Material) -> Result<String, String> {
            let material = material.all.clone();
            let task = Task::InstallMaterial {
                library: 0,
                material,
            };
            installed_path(&self.0, &self.ask("ambientcg", task)?)
        }
    }
    impl Drop for Project {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn page(url: &str, body: impl Into<Vec<u8>>) {
        TEST_PAGES.with_borrow_mut(|pages| pages.insert(url.to_owned(), body.into()));
    }

    fn jpeg(size: u32, value: u8) -> Vec<u8> {
        let picture = image::GrayImage::from_pixel(size, size, image::Luma([value]));
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageLuma8(picture)
            .write_to(&mut out, image::ImageOutputFormat::Jpeg(95))
            .expect("a picture");
        out.into_inner()
    }

    fn archive(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, bytes) in files {
            writer
                .start_file(*name, zip::write::SimpleFileOptions::default())
                .expect("an entry");
            writer.write_all(bytes).expect("a file");
        }
        writer.finish().expect("an archive").into_inner()
    }

    const CATALOGUE: &str = "https://ambientcg.com/api/v2/full_json?type=Material&include=downloadData,previewData,dimensionsData&sort=Popular&limit=30";

    #[test]
    fn the_ambientcg_plugin_searches_and_installs_materials() {
        let project = Project::with_example("ambientcg");
        page(
            &format!("{CATALOGUE}&offset=30&q=red%20brick%26"),
            r#"{"foundAssets": [
                {"assetId": "Bricks105", "displayName": "Bricks \"105\"", "displayCategory": "Bricks",
                 "dimensionX": 200, "dimensionY": "100", "previewImage": {"128-PNG": "https://x/b.png"},
                 "downloadFolders": {"default": {"downloadFiletypeCategories": {"zip": {"downloads": [
                   {"attribute": "2K-JPG", "fullDownloadPath": "https://x/2k.zip", "size": 2},
                   {"attribute": "1K-JPG", "fullDownloadPath": "https://x/1k.zip", "size": 1048576}]}}}}},
                {"assetId": "Leaves001", "dimensionX": 0, "previewImage": null,
                 "downloadFolders": {"default": {"downloadFiletypeCategories": {"zip": {"downloads": [
                   {"attribute": "1K-JPG", "downloadLink": "https://x/leaves.zip"}]}}}}},
                {"assetId": "Gone001", "downloadFolders": []},
                {"assetId": "../.."}]}"#,
        );
        let found = project.search("red brick&", 30).expect("materials");
        assert_eq!(found.len(), 3);
        let bricks = &found[0];
        assert_eq!(bricks.details, "Bricks · 1.0 MB download · CC0");
        assert_eq!(bricks.preview.as_deref(), Some("https://x/b.png"));
        assert_eq!(
            (found[1].name.as_str(), &found[1].preview),
            ("Leaves001", &None)
        );
        page(&format!("{CATALOGUE}&offset=0"), r#"{"foundAssets": []}"#);
        assert!(project.search("", 0).expect("nothing").is_empty());
        let error = project.search("offline", 0).expect_err("no answer");
        assert!(error.contains("HTTP 404"), "{error}");

        page(
            "https://x/1k.zip",
            archive(&[
                ("Bricks105_1K-JPG_Color.jpg", jpeg(16, 200)),
                ("Bricks105_1K-JPG_NormalGL.jpg", jpeg(16, 128)),
                ("Bricks105_1K-JPG_NormalDX.jpg", jpeg(16, 1)),
                ("Bricks105_1K-JPG_Roughness.jpg", jpeg(16, 180)),
                ("Bricks105_1K-JPG.blend", vec![1, 2, 3]),
            ]),
        );
        let path = project.install(bricks).expect("installed");
        assert_eq!(
            path,
            "assets/materials/ambientcg/Bricks105/Bricks105.neomaterial"
        );
        assert_eq!(bricks.path.as_ref(), Some(&path));
        let folder = project.0.join(&path).with_file_name("");
        let mut names: Vec<_> = std::fs::read_dir(&folder)
            .expect("a folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            [
                "Bricks105.neomaterial",
                "Bricks105_color.jpg",
                "Bricks105_normal.jpg",
                "Bricks105_orm.png",
                "SOURCE.txt"
            ]
        );
        let read = |path: &str| -> crate::assets::Material3DFile {
            let bytes = std::fs::read(project.0.join(path)).expect("a material");
            serde_json::from_slice(&bytes).expect("a material")
        };
        let material = read(&path);
        assert_eq!(
            material.box_mapping.map(|mapping| mapping.tile),
            Some([2.0, 1.0])
        );
        assert!(material.normal_texture.is_some() && material.metallic_roughness_texture.is_some());
        let packed = image::open(folder.join("Bricks105_orm.png"))
            .expect("a picture")
            .to_rgba8();
        let [r, g, b, a] = packed.get_pixel(3, 3).0;
        assert_eq!((packed.dimensions(), r, b, a), ((16, 16), 255, 255, 255));
        assert!(g.abs_diff(180) < 4, "{g}");
        assert!(!project.0.join(".neolove/plugin-commands/test").exists());

        // Transparency goes into the color texture, also from a smaller picture.
        page(
            "https://x/leaves.zip",
            archive(&[
                ("Leaves001_1K-JPG_Color.jpg", jpeg(16, 90)),
                ("Leaves001_1K-JPG_Opacity.jpg", jpeg(8, 30)),
            ]),
        );
        let path = project.install(&found[1]).expect("installed");
        let bytes = std::fs::read_to_string(project.0.join(&path)).expect("a material");
        assert!(bytes.contains(r#""alpha_mode": "mask""#) && bytes.contains("Leaves001_color.png"));
        assert_eq!(
            read(&path).box_mapping.map(|mapping| mapping.tile),
            Some([2.0, 2.0])
        );
        let color = image::open(project.0.join(&path).with_file_name("Leaves001_color.png"))
            .expect("a picture")
            .to_rgba8();
        let [r, _, _, a] = color.get_pixel(15, 15).0;
        assert!(r.abs_diff(90) < 4 && a.abs_diff(30) < 4, "{r} {a}");

        let error = project.install(&found[2]).expect_err("no download");
        assert!(error.contains("no 1K download"), "{error}");
        page(
            "https://x/1k.zip",
            archive(&[("../../outside.jpg", vec![1])]),
        );
        let error = project.install(bricks).expect_err("a bad archive");
        assert!(error.contains("not a path in the archive"), "{error}");
    }

    #[test]
    fn commands_write_only_in_the_project() {
        let edit = Edit {
            root: std::env::temp_dir().join(format!("neolove-target-{}", uuid::Uuid::new_v4())),
            scene: Scene::default(),
            options: Map::new(),
            selected: Vec::new(),
            temporary: PathBuf::new(),
            outcome: Outcome::default(),
        };
        for path in ["", "../x", "/x", "a/../../x", "C:/x", "a\\x"] {
            assert!(edit.target(path).is_err(), "{path}");
        }
        let root = std::path::Path::new("");
        for (channels, reason) in [
            (serde_json::json!({"x": 1}), "no channel x"),
            (serde_json::json!({"r": 1}), "must be a picture"),
            (serde_json::json!({"r": 256}), "up to 255"),
            (serde_json::json!({"base": 1}), "path of a picture"),
            (serde_json::json!({"r": "missing.png"}), "missing.png"),
        ] {
            let error = pack_image(root, &channels).expect_err(reason);
            assert!(error.contains(reason), "{error}");
        }
    }

    #[test]
    fn wrong_answers_of_libraries_are_reported() {
        assert!(
            materials(serde_json::json!({}))
                .expect("nothing")
                .is_empty()
        );
        for answer in [
            serde_json::json!([{"name": "x"}]),
            serde_json::json!([3]),
            serde_json::json!([{"id": 3}]),
        ] {
            assert!(materials(answer).is_err());
        }
        for answer in ["", "../x", "missing.neomaterial"] {
            assert!(installed_path(Path::new("."), &answer.into()).is_err());
        }
        assert!(installed_path(Path::new("."), &Json::Null).is_err());
    }
}
