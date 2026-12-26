//! Runs the commands that plugins add to the editor, and the scripts of their
//! [`libraries`].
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

use super::{
    AssetType, Plugin,
    libraries::{self, LicenseFilter},
    windows,
};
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
    Search {
        library: usize,
        kind: AssetType,
        license: LicenseFilter,
        query: String,
        offset: usize,
    },
    Details {
        library: usize,
        asset: Json,
    },
    Install {
        library: usize,
        kind: AssetType,
        asset: Json,
    },
    /// A function that a window's script calls in the background.
    Call {
        script: String,
        function: String,
        argument: Json,
    },
    /// Shows a window until it is closed. See [`windows`].
    Window {
        window: usize,
        port: u16,
        secret: String,
    },
}

/// How far the downloads of a command are, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Progress {
    /// Of all files.
    pub(crate) received: u64,
    /// Of the current file, and its size if that is known.
    pub(crate) current: u64,
    pub(crate) size: Option<u64>,
}

/// What a command did.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Outcome {
    pub(crate) error: Option<String>,
    pub(crate) message: Option<String>,
    pub(crate) selection: Option<Vec<u64>>,
    /// What a library answered.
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
    run_watched(job, scene, cancel, &|_| ())
}

/// Like [`run`], and tells `watch` about downloads.
pub(super) fn run_watched(
    job: &Job,
    scene: &Scene,
    cancel: &Arc<AtomicBool>,
    watch: &dyn Fn(Progress),
) -> Result<(Outcome, Option<Scene>), String> {
    let folder = new_folder(&job.root)?;
    let result = run_in(&folder, job, scene, cancel, watch);
    let _ = std::fs::remove_dir_all(&folder);
    result
}

/// A folder for the files of one process.
pub(super) fn new_folder(root: &Path) -> Result<PathBuf, String> {
    let folder = root
        .join(".neolove")
        .join("plugin-commands")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    Ok(folder)
}

/// Writes what the process reads, and returns the file for what it prints.
pub(super) fn prepare(folder: &Path, job: &Job, scene: &[u8]) -> Result<std::fs::File, String> {
    let text = |error: std::io::Error| format!("could not run the command: {error}");
    std::fs::write(folder.join("scene"), scene).map_err(text)?;
    let job = serde_json::to_vec(job).map_err(|error| error.to_string())?;
    std::fs::write(folder.join("job"), job).map_err(text)?;
    std::fs::File::create(folder.join("log")).map_err(text)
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
    watch: &dyn Fn(Progress),
) -> Result<(Outcome, Option<Scene>), String> {
    let text = |error: std::io::Error| format!("could not run the command: {error}");
    let before = scene.to_bytes()?;
    let log = prepare(folder, job, &before)?;
    let mut process = Process::new(crate::editor::own_executable().map_err(text)?);
    process
        .arg("plugin-command")
        .arg(folder)
        .env("NEOLOVE_MUTE", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(text)?)
        .stderr(log);
    crate::language_tools::hide_console(&mut process);
    let mut running = Running(process.spawn().map_err(text)?);
    let mut progress = Progress::default();
    let status = loop {
        if let Some(status) = running.0.try_wait().map_err(text)? {
            break status;
        }
        if cancel.load(Ordering::Relaxed) {
            return Err("canceled".into());
        }
        if let Some(now) = read_progress(folder)
            && now != progress
        {
            progress = now;
            watch(now);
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

/// Runs a job in this process.
#[cfg(test)]
pub(super) fn run_here(job: &Job) -> Result<Json, String> {
    let folder = new_folder(&job.root)?;
    prepare(&folder, job, &Scene::default().to_bytes()?)?;
    main(&folder)?;
    let outcome = std::fs::read(folder.join("outcome")).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_dir_all(folder);
    let outcome: Outcome = serde_json::from_slice(&outcome).map_err(|error| error.to_string())?;
    outcome.error.map_or(Ok(outcome.answer), Err)
}

/// Three numbers and a dot; without the dot it is still being written.
fn read_progress(folder: &Path) -> Option<Progress> {
    let text = std::fs::read_to_string(folder.join("progress")).ok()?;
    let mut numbers = text
        .strip_suffix('.')?
        .split(' ')
        .map(|number| number.parse().ok());
    Some(Progress {
        received: numbers.next()??,
        current: numbers.next()??,
        size: numbers.next()?,
    })
}

// ---- In the command's process ---------------------------------------------------

/// `neolove plugin-command <folder>`
pub(crate) fn main(folder: &Path) -> Result<(), String> {
    let read = |name: &str| {
        std::fs::read(folder.join(name)).map_err(|error| format!("{}: {error}", folder.display()))
    };
    let job: Job = serde_json::from_slice(&read("job")?).map_err(|error| error.to_string())?;
    let scene = match &job.task {
        // It asks for the scene of the editor when it wants to know it.
        Task::Window { .. } => Scene::default(),
        _ => Scene::from_bytes(&read("scene")?)?,
    };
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
        progress: folder.join("progress"),
        finished: 0,
        outcome: Outcome::default(),
    }));
    let result = perform(&job, &edit);
    if matches!(job.task, Task::Window { .. }) {
        let _ = std::fs::remove_dir_all(folder);
        return result;
    }
    let mut edit = edit.borrow_mut();
    if result.is_ok() {
        std::fs::write(folder.join("scene"), edit.scene.to_bytes()?)
            .map_err(|error| error.to_string())?;
    }
    edit.outcome.error = result.err();
    let outcome = serde_json::to_vec(&edit.outcome).map_err(|error| error.to_string())?;
    std::fs::write(folder.join("outcome"), outcome).map_err(|error| error.to_string())
}

fn library_script<'a>(
    manifest: &'a super::Manifest,
    library: usize,
    function: &'static str,
) -> Option<(&'a String, &'static str)> {
    Some((&manifest.libraries.get(library)?.script, function))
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
        Task::Search { library, .. } => library_script(manifest, *library, "search"),
        Task::Details { library, .. } => library_script(manifest, *library, "details"),
        Task::Install { library, .. } => library_script(manifest, *library, "install"),
        Task::Call {
            script, function, ..
        } => (super::script_language(script).is_some() || script == super::NATIVE)
            .then_some((script, function.as_str())),
        Task::Window { window, .. } => manifest
            .windows
            .get(*window)
            .map(|window| (&window.script, window.function.as_str())),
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
    let window = match &job.task {
        Task::Window { port, secret, .. } => Some(windows::connect(
            &job.root,
            &job.plugin,
            script,
            *port,
            secret.clone(),
        )?),
        _ => None,
    };
    runtime
        .start_editor_scene(&empty)
        .map_err(|error| error.to_string())?;
    let lua = runtime.lua();
    install(lua, edit, window.as_ref()).map_err(|error| error.to_string())?;
    if let Some(window) = &window {
        let function = if function.is_empty() {
            "draw"
        } else {
            function
        };
        windows::serve(lua, plugin, window, edit, || {
            function_of(lua, &job.root, plugin, script, function)
                .map_err(|error| crate::lua_error::describe_lua_error(&error))
        });
        return Ok(());
    }
    let answer = match &job.task {
        Task::Command { .. } => call(lua, &job.root, plugin, script, function, ()).map(|_| None),
        Task::Window { .. } => Ok(None),
        Task::Call { argument, .. } => to_lua(lua, argument)
            .and_then(|argument| call(lua, &job.root, plugin, script, function, argument))
            .map(Some),
        Task::Search {
            kind,
            license,
            query,
            offset,
            ..
        } => {
            let options = serde_json::json!({ "type": kind, "license": license });
            to_lua(lua, &options).and_then(|options| {
                let arguments = (query.as_str(), *offset, options);
                call(lua, &job.root, plugin, script, function, arguments).map(Some)
            })
        }
        Task::Details { asset, .. } => to_lua(lua, asset)
            .and_then(|asset| call(lua, &job.root, plugin, script, function, asset))
            .map(Some),
        Task::Install { kind, asset, .. } => {
            // The script fills a folder that becomes the asset's own at the end.
            let staging = edit.borrow().temporary.join("asset");
            std::fs::create_dir_all(&staging)
                .map_err(|error| format!("{}: {error}", staging.display()))?;
            let mut asset = asset.clone();
            if let Some(fields) = asset.as_object_mut() {
                fields.insert("folder".into(), edit.borrow().relative(&staging)?.into());
                fields.insert("type".into(), serde_json::json!(kind));
            }
            to_lua(lua, &asset)
                .and_then(|asset| call(lua, &job.root, plugin, script, function, asset))
                .map(Some)
        }
    };
    let answer = answer.and_then(|answer| answer.map(to_json).transpose());
    let mut answer = answer
        .map_err(|error| crate::lua_error::describe_lua_error(&error))?
        .unwrap_or_default();
    if let Task::Install {
        library,
        kind,
        asset,
    } = &job.task
    {
        let title = &manifest.libraries[*library].title;
        let staging = edit.borrow().temporary.join("asset");
        answer =
            libraries::finish(&job.root, &staging, title, *kind, asset.clone(), &answer)?.into();
    }
    edit.borrow_mut().outcome.answer = answer;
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
    let name = if function.is_empty() { "run" } else { function };
    function_of(lua, root, plugin, path, name)?.call(arguments)
}

/// A function of a script. A script that is a function itself stands for `run`
/// and `draw`.
pub(super) fn function_of(
    lua: &Lua,
    root: &Path,
    plugin: &Plugin,
    path: &str,
    name: &str,
) -> mlua::Result<mlua::Function> {
    let root = dunce::canonicalize(root).map_err(mlua::Error::external)?;
    let script = super::load_script(lua, &root, &plugin.script_path(path))?;
    let missing = || mlua::Error::external(format!("{path} has no function {name}"));
    Ok(match script {
        Value::Function(script) if matches!(name, "run" | "draw") => script,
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
    })
}

/// The scene a command works on.
pub(super) struct Edit {
    root: PathBuf,
    pub(super) scene: Scene,
    options: Map<String, Json>,
    pub(super) selected: Vec<u64>,
    /// A folder that is deleted when the command is done.
    temporary: PathBuf,
    /// Where the editor looks how far the downloads are.
    progress: PathBuf,
    /// The bytes of the downloads that are done.
    finished: u64,
    pub(super) outcome: Outcome,
}

pub(super) fn to_json(value: Value) -> mlua::Result<Json> {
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

pub(super) fn to_lua(lua: &Lua, value: &Json) -> mlua::Result<Value> {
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

    /// The path of a file in the project, as scripts write it.
    fn relative(&self, path: &Path) -> Result<String, String> {
        let text = |error: std::io::Error| error.to_string();
        let path = dunce::canonicalize(path).map_err(text)?;
        path.strip_prefix(dunce::canonicalize(&self.root).map_err(text)?)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .map_err(|error| error.to_string())
    }

    /// Gets what is at `url`, or what was there not longer ago than `cache`
    /// says.
    fn fetch(&mut self, url: &str, options: &FetchOptions) -> Result<Vec<u8>, String> {
        let kept = (options.cache > 0.0).then(|| {
            let headers: String = options
                .headers
                .iter()
                .map(|(name, value)| format!("\n{name}: {value}"))
                .collect();
            libraries::cache_file(&self.root, &format!("{url}{headers}"))
        });
        if let Some(kept) = &kept {
            let age = |file: &Path| file.metadata().ok()?.modified().ok()?.elapsed().ok();
            if age(kept).is_some_and(|age| age.as_secs_f64() < options.cache)
                && let Ok(bytes) = std::fs::read(kept)
            {
                return Ok(bytes);
            }
        }
        let finished = self.finished;
        let mut told = std::time::Instant::now() - Duration::from_secs(1);
        let mut received = 0;
        let bytes = fetch(url, &options.headers, &mut |now, size| {
            received = now;
            let done = size == Some(now);
            if done || told.elapsed() > Duration::from_millis(80) {
                told = std::time::Instant::now();
                let size = size.map_or(String::new(), |size| size.to_string());
                let _ = std::fs::write(&self.progress, format!("{} {now} {size}.", finished + now));
            }
            now <= MAX_DOWNLOAD
        })?;
        self.finished += received;
        if let Some(kept) = kept {
            if let Some(folder) = kept.parent() {
                let _ = std::fs::create_dir_all(folder);
                let week = Duration::from_secs(7 * 24 * 3600);
                for old in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                    let age = old
                        .metadata()
                        .ok()
                        .and_then(|file| file.modified().ok()?.elapsed().ok());
                    if age.is_some_and(|age| age > week) {
                        let _ = std::fs::remove_file(old.path());
                    }
                }
            }
            let _ = std::fs::write(kept, &bytes);
        }
        Ok(bytes)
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
    pub(super) static TEST_PAGES: RefCell<std::collections::HashMap<String, Vec<u8>>> = RefCell::default();
}

/// More than any file that belongs in a game.
const MAX_DOWNLOAD: u64 = 1 << 30;

/// The last argument of the functions that get something from the internet.
#[derive(Debug, Default)]
struct FetchOptions {
    headers: Vec<(String, String)>,
    /// For how many seconds an earlier answer will do.
    cache: f64,
}

impl FetchOptions {
    fn read(options: Value) -> Result<Self, String> {
        let options = to_json(options).map_err(|error| error.to_string())?;
        let mut read = Self::default();
        let fields = match &options {
            Json::Null => return Ok(read),
            Json::Object(fields) => fields,
            Json::Array(list) if list.is_empty() => return Ok(read),
            _ => return Err("options must be a table".into()),
        };
        for (name, value) in fields {
            match (name.as_str(), value) {
                (_, Json::Null) => {}
                ("cache", value) => {
                    read.cache = value
                        .as_f64()
                        .filter(|seconds| *seconds >= 0.0)
                        .ok_or("cache must be a number of seconds")?;
                }
                ("headers", Json::Object(headers)) => {
                    for (name, value) in headers {
                        let value = match value {
                            Json::String(value) => value.clone(),
                            Json::Number(value) => value.to_string(),
                            _ => return Err(format!("the header {name} must be a text")),
                        };
                        read.headers.push((name.clone(), value));
                    }
                }
                ("headers", _) => return Err("headers must be a table of names and texts".into()),
                _ => return Err(format!("there is no option {name}; use headers or cache")),
            }
        }
        Ok(read)
    }
}

fn fetch(
    url: &str,
    headers: &[(String, String)],
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<Vec<u8>, String> {
    #[cfg(test)]
    let answer: Result<_, String> = {
        let _ = headers;
        TEST_PAGES.with_borrow(|pages| match pages.get(url) {
            Some(page) => {
                progress(page.len() as u64, Some(page.len() as u64));
                Ok((200, page.clone()))
            }
            None => Ok((404, Vec::new())),
        })
    };
    #[cfg(not(test))]
    let answer = crate::http::fetch(url, headers, progress);
    let site = url.split('/').nth(2).unwrap_or(url);
    match answer {
        Ok((200, body)) => Ok(body),
        Ok((404 | 410, _)) => Err(format!("{site} no longer has this (HTTP 404): {url}")),
        Ok((403 | 429, _)) => Err(format!("{site} does not answer now; try again later")),
        Ok((status @ 500.., _)) => Err(format!("{site} has a problem (HTTP {status})")),
        Ok((status, _)) => Err(format!("{url}: HTTP {status}")),
        Err(error) => Err(format!("could not reach {site}: {error}")),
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

/// Installs the `editor` module, and `panel` for windows.
pub(super) fn install(
    lua: &Lua,
    edit: &Rc<RefCell<Edit>>,
    window: Option<&windows::Shared>,
) -> mlua::Result<()> {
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
    // The same, for functions that look at the scene.
    macro_rules! scene_function {
        ($name:literal, |$lua:ident, $edit:ident, $arguments:pat_param| -> $types:ty $body:block) => {{
            let (shared, window) = (edit.clone(), window.cloned());
            module.set(
                $name,
                lua.create_function(move |$lua, $arguments: $types| {
                    let result: Result<_, String> = (|| {
                        windows::scene_for(window.as_ref(), &shared)?;
                        #[allow(unused_mut)]
                        let mut $edit = shared.borrow_mut();
                        $body
                    })();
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
    scene_function!("select", |_lua, edit, ids| -> Vec<u64> {
        for id in &ids {
            edit.entity(*id)?;
        }
        edit.selected.clone_from(&ids);
        edit.outcome.selection = Some(ids);
        Ok(())
    });
    scene_function!("entities", |lua, edit, ()| -> () {
        edit.scene
            .entities
            .iter()
            .filter_map(|entity| edit.describe(lua, entity.id).transpose())
            .collect::<mlua::Result<Vec<_>>>()
            .map_err(text)
    });
    scene_function!("entity", |lua, edit, id| -> u64 {
        edit.describe(lua, id).map_err(text)
    });
    scene_function!("find", |_lua, edit, name| -> String {
        Ok(edit
            .scene
            .entities
            .iter()
            .find(|entity| entity.name == name)
            .map(|entity| entity.id))
    });
    scene_function!("create", |_lua,
                               edit,
                               (name, fields, parent)|
     -> (String, Value, Option<u64>) {
        edit.create(&name, &to_json(fields).map_err(text)?, parent)
    });
    scene_function!("change", |_lua, edit, (id, fields)| -> (u64, Value) {
        edit.change(id, &to_json(fields).map_err(text)?)
    });
    scene_function!("setParent", |_lua,
                                  edit,
                                  (id, parent)|
     -> (u64, Option<u64>) {
        edit.set_parent(id, parent)
    });
    scene_function!("remove", |_lua, edit, id| -> u64 {
        edit.entity(id)?;
        for entity in edit.scene.subtree(id) {
            edit.scene.remove_entity(entity.id);
            edit.selected.retain(|selected| *selected != entity.id);
        }
        Ok(())
    });
    scene_function!("addComponent", |_lua,
                                     edit,
                                     (id, name, properties)|
     -> (u64, String, Value) {
        edit.add_component(id, &name, &to_json(properties).map_err(text)?)
    });
    scene_function!("setComponent", |_lua,
                                     edit,
                                     (id, place, properties)|
     -> (u64, usize, Value) {
        let properties = to_json(properties).map_err(text)?;
        set_properties(edit.component(id, place)?, &properties)
    });
    scene_function!("removeComponent", |_lua,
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
    function!("fetchJson", |lua,
                            edit,
                            (url, options)|
     -> (String, Value) {
        let page = edit.fetch(&url, &FetchOptions::read(options)?)?;
        let page = serde_json::from_slice(&page).map_err(|error| format!("{url}: {error}"))?;
        to_lua(lua, &page).map_err(text)
    });
    function!("fetchText", |_lua,
                            edit,
                            (url, options)|
     -> (String, Value) {
        let page = edit.fetch(&url, &FetchOptions::read(options)?)?;
        Ok(String::from_utf8_lossy(&page).into_owned())
    });
    function!("download", |_lua,
                           edit,
                           (url, path, options)|
     -> (String, String, Value) {
        let target = edit.target(&path)?;
        let file = edit.fetch(&url, &FetchOptions::read(options)?)?;
        std::fs::write(&target, file).map_err(|error| format!("{path}: {error}"))
    });
    function!("unzip", |_lua, edit, (path, folder)| -> (String, String) {
        let archive =
            std::fs::read(edit.root.join(&path)).map_err(|error| format!("{path}: {error}"))?;
        libraries::unzip(&archive, &edit.target(&folder)?)
            .map_err(|error| format!("{path}: {error}"))
            .map(|names| {
                names
                    .into_iter()
                    .map(|name| format!("{}/{name}", folder.trim_end_matches('/')))
                    .collect::<Vec<_>>()
            })
    });
    function!("convertImage", |_lua,
                               edit,
                               (path, target)|
     -> (String, String) {
        libraries::convert_image(&edit.root.join(&path), &edit.target(&target)?)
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
        edit.relative(&edit.temporary)
    });
    let root = edit.borrow().root.clone();
    windows::install(lua, &module, window, &root)?;
    lua.globals().set("editor", module)
}

/// For a script that a test runs.
#[cfg(test)]
pub(super) fn test_edit(root: &Path) -> Edit {
    Edit {
        root: root.to_owned(),
        scene: Scene::default(),
        options: Map::new(),
        selected: Vec::new(),
        temporary: root.join(".neolove/files"),
        progress: root.join(".neolove/progress"),
        finished: 0,
        outcome: Outcome::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_write_only_in_the_project() {
        let edit = Edit {
            root: std::env::temp_dir().join(format!("neolove-target-{}", uuid::Uuid::new_v4())),
            scene: Scene::default(),
            options: Map::new(),
            selected: Vec::new(),
            temporary: PathBuf::new(),
            progress: PathBuf::new(),
            finished: 0,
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
    fn options_of_downloads_are_checked_and_answers_are_kept_for_a_while() {
        let lua = Lua::new();
        let read = |code: &str| FetchOptions::read(lua.load(code).eval().expect("a value"));
        assert!(read("nil").expect("nothing").headers.is_empty());
        let options = read(r#"{ headers = { Accept = "text/html", Page = 2 }, cache = 60 }"#)
            .expect("options");
        assert_eq!((options.headers.len(), options.cache), (2, 60.0));
        for (code, reason) in [
            ("3", "must be a table"),
            ("{ cache = -1 }", "seconds"),
            ("{ headers = 3 }", "headers must be"),
            ("{ header = {} }", "no option header"),
        ] {
            let error = read(code).expect_err(reason);
            assert!(error.contains(reason), "{error}");
        }

        let root = std::env::temp_dir().join(format!("neolove-cache-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).expect("a folder");
        let mut edit = Edit {
            root: root.clone(),
            scene: Scene::default(),
            options: Map::new(),
            selected: Vec::new(),
            temporary: PathBuf::new(),
            progress: root.join("progress"),
            finished: 0,
            outcome: Outcome::default(),
        };
        let page = |body: &[u8]| {
            TEST_PAGES.with_borrow_mut(|pages| pages.insert("https://x/list".into(), body.into()))
        };
        page(b"first");
        let kept = FetchOptions {
            cache: 60.0,
            ..Default::default()
        };
        assert_eq!(
            edit.fetch("https://x/list", &kept).expect("a page"),
            b"first"
        );
        assert_eq!(
            read_progress(&root),
            Some(Progress {
                received: 5,
                current: 5,
                size: Some(5)
            })
        );
        page(b"second");
        assert_eq!(
            edit.fetch("https://x/list", &kept).expect("a page"),
            b"first"
        );
        let fresh = FetchOptions::default();
        assert_eq!(
            edit.fetch("https://x/list", &fresh).expect("a page"),
            b"second"
        );
        assert_eq!(
            read_progress(&root).map(|progress| progress.received),
            Some(11)
        );
        let error = edit
            .fetch("https://x/gone", &kept)
            .expect_err("nothing there");
        assert!(error.contains("404"), "{error}");
        std::fs::write(root.join("progress"), "12 3").expect("half a line");
        assert_eq!(read_progress(&root), None);
        std::fs::remove_dir_all(root).expect("removed");
    }
}
