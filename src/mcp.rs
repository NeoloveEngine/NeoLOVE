//! Project-scoped MCP tools over stdio. Scene/prefab edits use the editor's
//! native model and serializer; screenshot workers use the real runtime.
use crate::scene::{self, Component, Entity, PropValue, Scene, SceneKind};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    path::{Component as PathComponent, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const MODERN: &str = "2026-07-28";
const LEGACY: &[&str] = &["2025-11-25", "2025-06-18", "2024-11-05"];
const MAX_MESSAGE: u64 = 10 * 1024 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;
const INSTRUCTIONS: &str = "Start with project_info: it says the project kind, language, entry script and a suggested workflow. Test changes with run_test (games: simulated input plus entity/log checks) or run_native_test (Native apps: clicks/typing plus control checks); both run headless and silently and report PASSED/FAILED first. Edit saved NeoLOVE project files using native scene/prefab tools. Read a scene before editing and pass its revision to edit_scene. edit_scene applies all operations atomically; create_entity aliases can be referenced by later operations in the same batch. component_schema lists supported components and property types. Take screenshots after edits. read_docs/search_docs and neolove://docs resources contain the built-in engine manual. Open editors automatically merge saved scene/prefab edits and refresh asset previews. Unsaved editor values win conflicts; read_scene describes the saved file. Native projects (project_info kind \"native\") are desktop apps with OS-native controls instead of scenes: use read_form/edit_form for forms/main.form.json, add_event_handler to add script handlers, and take_screenshot to see the form rendered by the real toolkit; scripts use the forms global (read_docs page native-apps).";

fn string<'a>(value: &'a Json, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Json::as_str)
        .ok_or_else(|| format!("{key} must be a string"))
}
fn integer(value: &Json, key: &str) -> Result<u64, String> {
    value
        .get(key)
        .and_then(Json::as_u64)
        .ok_or_else(|| format!("{key} must be a nonnegative integer"))
}
fn revision(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|error| format!("read {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!("file exceeds {limit} bytes"));
    }
    Ok(bytes)
}
fn json_content(value: Json) -> Json {
    json!({"content":[{"type":"text","text":value.to_string()}],"structuredContent":value})
}
fn tool_error(message: impl Into<String>) -> Json {
    json!({"isError":true,"content":[{"type":"text","text":message.into()}]})
}
fn rpc_error(id: Json, code: i64, message: &str) -> Json {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

struct Project {
    root: PathBuf,
}
impl Project {
    fn new(root: &Path) -> Result<Self, String> {
        let root = root
            .canonicalize()
            .map_err(|error| format!("project directory: {error}"))?;
        if !root.is_dir() {
            return Err("project must be a directory".into());
        }
        Ok(Self { root })
    }
    fn path(&self, relative: &str) -> Result<PathBuf, String> {
        if relative.is_empty() {
            return Err("path must not be empty".into());
        }
        let mut path = self.root.clone();
        for part in Path::new(relative).components() {
            match part {
                PathComponent::Normal(part) => path.push(part),
                PathComponent::CurDir => (),
                _ => return Err("paths must be project-relative and cannot contain '..'".into()),
            }
            if path.exists() || path.is_symlink() {
                let resolved = path
                    .canonicalize()
                    .map_err(|error| format!("resolve path: {error}"))?;
                if !resolved.starts_with(&self.root) {
                    return Err("path leaves the project through a symlink".into());
                }
            }
        }
        Ok(path)
    }
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }
    fn lock(&self) -> Result<File, String> {
        let path = self.path(".neolove/mcp/write.lock")?;
        fs::create_dir_all(path.parent().ok_or("lock has no parent")?)
            .map_err(|e| e.to_string())?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.lock()
            .map_err(|e| format!("lock project edits: {e}"))?;
        Ok(file)
    }
    fn check_revision(
        &self,
        path: &Path,
        expected: Option<&str>,
    ) -> Result<Option<String>, String> {
        if !path.exists() {
            if expected.is_some() {
                return Err("file no longer exists; read it again".into());
            }
            return Ok(None);
        }
        let current = revision(&read_bounded(path, MAX_FILE)?);
        if expected != Some(current.as_str()) {
            return Err(format!(
                "revision conflict for {}; read it again before editing (current revision {current})",
                self.relative(path)
            ));
        }
        Ok(Some(current))
    }
    fn write(&self, path: &Path, bytes: &[u8], expected: Option<&str>) -> Result<String, String> {
        self.check_revision(path, expected)?;
        let parent = path.parent().ok_or("file has no parent")?;
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        // Recheck parent symlinks after directory creation.
        self.path(&self.relative(path))?;
        let temp = parent.join(format!(".neolove-mcp-{}.tmp", uuid::Uuid::new_v4()));
        let result = (|| {
            let mut file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp)
                .map_err(|e| e.to_string())?;
            file.write_all(bytes)
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            self.check_revision(path, expected)?;
            fs::rename(&temp, path).map_err(|e| format!("save {}: {e}", path.display()))?;
            crate::project_changes::record_change(&self.root, path);
            Ok(revision(bytes))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result
    }
    fn load_scene(&self, relative: &str) -> Result<(PathBuf, Scene, String), String> {
        let path = self.path(relative)?;
        if path.extension().and_then(|s| s.to_str()) != Some("neoscene") {
            return Err("scene path must end in .neoscene".into());
        }
        let bytes = read_bounded(&path, MAX_FILE)?;
        let scene = Scene::from_bytes(&bytes)?;
        validate_scene(&scene)?;
        Ok((path, scene, revision(&bytes)))
    }
}

fn list_files(
    project: &Project,
    start: &Path,
    extension: Option<&str>,
    limit: usize,
) -> Result<Vec<Json>, String> {
    let mut pending = vec![start.to_path_buf()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        let mut entries = fs::read_dir(&directory)
            .map_err(|e| format!("list {}: {e}", directory.display()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            if kind.is_dir() {
                if !matches!(
                    name.to_str(),
                    Some(
                        ".git"
                            | ".neolove"
                            | "target"
                            | "node_modules"
                            | ".venv"
                            | "venv"
                            | "bin"
                            | "obj"
                    )
                ) {
                    pending.push(entry.path());
                }
            } else if kind.is_file()
                && extension.is_none_or(|ext| {
                    entry.path().extension().and_then(|s| s.to_str()) == Some(ext)
                })
            {
                files.push(json!({"path":project.relative(&entry.path()),"bytes":entry.metadata().map_err(|e| e.to_string())?.len()}));
                if files.len() >= limit {
                    return Ok(files);
                }
            }
        }
    }
    files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(files)
}

fn validate_scene(scene: &Scene) -> Result<(), String> {
    let ids: HashSet<_> = scene.entities.iter().map(|entity| entity.id).collect();
    if ids.len() != scene.entities.len() {
        return Err("scene has duplicate entity IDs".into());
    }
    for entity in &scene.entities {
        if entity.parent.is_some_and(|parent| !ids.contains(&parent)) {
            return Err(format!("entity {} has a missing parent", entity.id));
        }
        let mut parents = HashSet::new();
        let mut parent = Some(entity.id);
        while let Some(id) = parent {
            if !parents.insert(id) {
                return Err("entity parenting would create a cycle".into());
            }
            parent = scene.entity(id).and_then(|entity| entity.parent);
        }
        for number in [
            entity.x,
            entity.y,
            entity.z,
            entity.position_z,
            entity.size_x,
            entity.size_y,
            entity.rotation,
            entity.rotation_x,
            entity.rotation_y,
            entity.rotation_z,
            entity.scale,
            entity.scale_x,
            entity.scale_y,
            entity.scale_z,
            entity.anchor_x,
            entity.anchor_y,
        ] {
            if !number.is_finite() {
                return Err("entity transform values must be finite".into());
            }
        }
        for component in &entity.components {
            if let Component::Core { name, .. } = component {
                if scene::core_component_props(name).is_empty() {
                    return Err(format!("unknown core component {name}"));
                }
            }
        }
    }
    Ok(())
}
fn entity_id(value: &Json, scene: &Scene, aliases: &HashMap<String, u64>) -> Result<u64, String> {
    let id = if let Some(id) = value.as_u64() {
        id
    } else if let Some(alias) = value.as_str() {
        if let Some(id) = aliases.get(alias) {
            *id
        } else {
            let matches: Vec<_> = scene
                .entities
                .iter()
                .filter(|entity| entity.name == alias)
                .collect();
            if matches.len() != 1 {
                return Err(format!(
                    "entity '{alias}' must be a known alias or unique entity name"
                ));
            }
            matches[0].id
        }
    } else {
        return Err("entity must be an ID, alias, or unique name".into());
    };
    scene
        .entity(id)
        .ok_or_else(|| format!("entity {id} does not exist"))?;
    Ok(id)
}
pub(crate) fn update_entity(entity: &mut Entity, fields: &Json) -> Result<(), String> {
    let fields = fields.as_object().ok_or("fields must be an object")?;
    let mut value = serde_json::to_value(&*entity).map_err(|e| e.to_string())?;
    for (name, field) in fields {
        if !matches!(
            name.as_str(),
            "name"
                | "x"
                | "y"
                | "z"
                | "position_z"
                | "size_x"
                | "size_y"
                | "rotation"
                | "rotation_x"
                | "rotation_y"
                | "rotation_z"
                | "scale"
                | "scale_x"
                | "scale_y"
                | "scale_z"
                | "anchor_x"
                | "anchor_y"
                | "position_pivot"
                | "rotation_pivot"
                | "pivot_x"
                | "pivot_y"
                | "rotation_pivot_x"
                | "rotation_pivot_y"
                | "enabled"
                | "values"
        ) {
            return Err(format!(
                "unsupported entity field {name}; use reparent for parent changes and component operations for components"
            ));
        }
        value[name] = field.clone();
    }
    *entity = serde_json::from_value(value).map_err(|e| format!("invalid entity fields: {e}"))?;
    Ok(())
}
pub(crate) fn set_properties(component: &mut Component, properties: &Json) -> Result<(), String> {
    let properties = properties
        .as_object()
        .ok_or("properties must be an object")?;
    let Component::Core { props, .. } = component else {
        return Err("use variables for Script component fields".into());
    };
    for (name, value) in properties {
        let prop = props
            .iter_mut()
            .find(|prop| prop.name == *name)
            .ok_or_else(|| format!("unknown component property {name}"))?;
        let mut encoded = serde_json::to_value(&prop.value).map_err(|e| e.to_string())?;
        if let PropValue::Enum { options, .. } = &prop.value {
            let selected = value
                .as_str()
                .ok_or_else(|| format!("{name} must be a string"))?;
            if !options.iter().any(|option| option == selected) {
                return Err(format!("{name} must be one of {}", options.join(", ")));
            }
            encoded["v"]["value"] = value.clone();
        } else {
            encoded["v"] = value.clone();
        }
        prop.value = serde_json::from_value(encoded).map_err(|e| format!("invalid {name}: {e}"))?;
    }
    Ok(())
}
fn new_component(operation: &Json, project: &Project) -> Result<Component, String> {
    if operation.get("core").is_some() == operation.get("script").is_some() {
        return Err("specify exactly one of core or script".into());
    }
    if let Some(core) = operation.get("core").and_then(Json::as_str) {
        if !scene::CORE_COMPONENTS.contains(&core) {
            return Err(format!("unknown core component {core}"));
        }
        let mut component = Component::core(core);
        if let Some(properties) = operation.get("properties") {
            set_properties(&mut component, properties)?;
        }
        Ok(component)
    } else if let Some(script) = operation.get("script").and_then(Json::as_str) {
        let path = project.path(script)?;
        if !path.is_file() {
            return Err(format!("script does not exist: {script}"));
        }
        let variables = serde_json::from_value(
            operation
                .get("variables")
                .cloned()
                .unwrap_or_else(|| json!([])),
        )
        .map_err(|e| format!("invalid script variables: {e}"))?;
        Ok(Component::Script {
            path: script.replace('\\', "/"),
            enabled: true,
            variables,
        })
    } else {
        Err("add_component requires core or script".into())
    }
}
fn edit_scene(project: &Project, arguments: &Json) -> Result<Json, String> {
    let _lock = project.lock()?;
    let relative = string(arguments, "scene")?;
    let (path, mut scene, current) = project.load_scene(relative)?;
    if arguments.get("expected_revision").and_then(Json::as_str) != Some(current.as_str()) {
        return Err("scene revision conflict; call read_scene and retry".into());
    }
    let operations = arguments
        .get("operations")
        .and_then(Json::as_array)
        .ok_or("operations must be an array")?;
    if operations.len() > 1000 {
        return Err("at most 1000 operations per batch".into());
    }
    let mut aliases = HashMap::new();
    let mut results = Vec::new();
    for (index, operation) in operations.iter().enumerate() {
        let result = (|| -> Result<Json, String> {
            let op = string(operation, "op")?;
            if op == "create_entity" {
                let entity = scene.add_entity(
                    operation
                        .get("name")
                        .and_then(Json::as_str)
                        .unwrap_or("Entity"),
                    0.,
                    0.,
                );
                if let Some(alias) = operation.get("alias").and_then(Json::as_str) {
                    if aliases.insert(alias.to_string(), entity.id).is_some() {
                        return Err("duplicate entity alias".into());
                    }
                }
                if let Some(fields) = operation.get("fields") {
                    update_entity(
                        scene.entity_mut(entity.id).ok_or("new entity missing")?,
                        fields,
                    )?;
                }
                if let Some(parent) = operation.get("parent").filter(|p| !p.is_null()) {
                    let parent = entity_id(parent, &scene, &aliases)?;
                    scene
                        .entity_mut(entity.id)
                        .ok_or("new entity missing")?
                        .parent = Some(parent);
                }
                return Ok(json!({"entity":entity.id}));
            }
            let id = entity_id(&operation["entity"], &scene, &aliases)?;
            match op {
                "set_entity" => update_entity(
                    scene.entity_mut(id).ok_or("entity missing")?,
                    &operation["fields"],
                )?,
                "reparent" => {
                    let parent = operation
                        .get("parent")
                        .filter(|p| !p.is_null())
                        .map(|p| entity_id(p, &scene, &aliases))
                        .transpose()?;
                    if parent.is_some_and(|parent| scene.would_cycle(id, parent)) {
                        return Err("parenting would create a cycle".into());
                    }
                    scene.entity_mut(id).ok_or("entity missing")?.parent = parent;
                }
                "delete_entity" => {
                    let ids = if operation
                        .get("recursive")
                        .and_then(Json::as_bool)
                        .unwrap_or(true)
                    {
                        scene.subtree(id).into_iter().map(|e| e.id).collect()
                    } else {
                        vec![id]
                    };
                    for id in ids {
                        scene.remove_entity(id);
                    }
                }
                "add_component" => {
                    let component = new_component(operation, project)?;
                    let entity = scene.entity_mut(id).ok_or("entity missing")?;
                    let index = entity.components.len();
                    entity.components.push(component);
                    return Ok(json!({"entity":id,"component_index":index}));
                }
                "set_component" | "remove_component" => {
                    let component_index = integer(operation, "component_index")? as usize;
                    let entity = scene.entity_mut(id).ok_or("entity missing")?;
                    let component = entity
                        .components
                        .get_mut(component_index)
                        .ok_or("component index out of range")?;
                    if op == "remove_component" {
                        entity.components.remove(component_index);
                        scene.adjust_component_references(id, component_index);
                    } else {
                        if let Some(properties) = operation.get("properties") {
                            set_properties(component, properties)?;
                        }
                        if let Some(variables) = operation.get("variables") {
                            let Component::Script {
                                variables: target, ..
                            } = component
                            else {
                                return Err("variables require a Script component".into());
                            };
                            *target = serde_json::from_value(variables.clone())
                                .map_err(|e| format!("invalid script variables: {e}"))?;
                        }
                    }
                }
                _ => return Err(format!("unknown edit operation {op}")),
            }
            Ok(json!({"entity":id}))
        })()
        .map_err(|error| format!("operation {index}: {error}"))?;
        results.push(result);
    }
    validate_scene(&scene)?;
    let revision = project.write(&path, &scene.to_bytes()?, Some(&current))?;
    Ok(
        json!({"scene":relative,"revision":revision,"results":results,"aliases":aliases,"entity_count":scene.entities.len()}),
    )
}

fn schema(properties: Json, required: &[&str]) -> Json {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
fn tool(name: &str, description: &str, input: Json, readonly: bool) -> Json {
    json!({"name":name,"description":description,"inputSchema":input,"annotations":{"readOnlyHint":readonly,"destructiveHint":!readonly,"openWorldHint":name=="take_screenshot"}})
}
fn tools() -> Vec<Json> {
    let path = json!({"type":"string","minLength":1,"description":"Project-relative path"});
    let text = json!({"type":"string"});
    let id = json!({"anyOf":[{"type":"integer","minimum":0},{"type":"string","minLength":1}],"description":"Entity ID, batch alias, or unique entity name"});
    let index = json!({"type":"integer","minimum":0});
    let revision = json!({"type":"string","minLength":64,"maxLength":64});
    let object = json!({"type":"object"});
    let mut operations = Vec::new();
    for (name, properties, required) in [
        (
            "create_entity",
            json!({"name":text,"alias":text,"fields":object,"parent":{"anyOf":[id.clone(),{"type":"null"}]}}),
            vec![],
        ),
        (
            "set_entity",
            json!({"entity":id,"fields":object}),
            vec!["entity", "fields"],
        ),
        (
            "reparent",
            json!({"entity":id,"parent":{"anyOf":[id.clone(),{"type":"null"}]}}),
            vec!["entity", "parent"],
        ),
        (
            "delete_entity",
            json!({"entity":id,"recursive":{"type":"boolean","default":true}}),
            vec!["entity"],
        ),
        (
            "add_component",
            json!({"entity":id,"core":text,"script":path,"properties":object,"variables":{"type":"array"}}),
            vec!["entity"],
        ),
        (
            "set_component",
            json!({"entity":id,"component_index":index,"properties":object,"variables":{"type":"array"}}),
            vec!["entity", "component_index"],
        ),
        (
            "remove_component",
            json!({"entity":id,"component_index":index}),
            vec!["entity", "component_index"],
        ),
    ] {
        let mut properties = properties;
        properties["op"] = json!({"type":"string","enum":[name]});
        let mut required = required;
        required.push("op");
        operations.push(schema(properties, &required));
    }
    let mut definitions = vec![
        tool(
            "project_info",
            "Read project language/configuration, available scenes, and MCP workflow guidance.",
            schema(json!({}), &[]),
            true,
        ),
        tool(
            "list_files",
            "List project files recursively. Generated caches, VCS data, dependencies and symlinks are skipped.",
            schema(
                json!({"directory":path,"extension":text,"limit":{"type":"integer","minimum":1,"maximum":2000,"default":500}}),
                &[],
            ),
            true,
        ),
        tool(
            "read_file",
            "Read a UTF-8 project file with its revision. Use read_scene/read_prefab for binary native documents.",
            schema(json!({"path":path}), &["path"]),
            true,
        ),
        tool(
            "write_file",
            "Create or update a UTF-8 project script/config/doc. Existing files require the revision returned by read_file. Scene/prefab files use native tools.",
            schema(
                json!({"path":path,"text":text,"expected_revision":revision}),
                &["path", "text"],
            ),
            false,
        ),
        tool(
            "list_scenes",
            "List native .neoscene documents in this project.",
            schema(json!({}), &[]),
            true,
        ),
        tool(
            "read_scene",
            "Read a native scene as JSON, including entity IDs, hierarchy, transforms, typed properties and component indices, plus its revision.",
            schema(json!({"scene":path}), &["scene"]),
            true,
        ),
        tool(
            "create_scene",
            "Create a native scene. Empty by default; starter_content includes editor starter entities for the chosen dimensional mode.",
            schema(
                json!({"scene":path,"name":text,"kind":{"type":"string","enum":["2d","3d"],"default":"2d"},"starter_content":{"type":"boolean","default":false}}),
                &["scene"],
            ),
            false,
        ),
        tool(
            "edit_scene",
            "Apply an atomic native scene edit batch. Operations: create_entity (optional alias/parent/fields), set_entity (transform/name/enabled/values fields), reparent, delete_entity, add_component (core name plus natural JSON properties OR script path plus native variables), set_component, remove_component. IDs or aliases identify entities; components use zero-based indices. Read component_schema first. Failed operations leave the file unchanged. Requires read_scene revision.",
            schema(
                json!({"scene":path,"expected_revision":revision,"operations":{"type":"array","minItems":1,"maxItems":1000,"items":{"oneOf":operations}}}),
                &["scene", "expected_revision", "operations"],
            ),
            false,
        ),
        tool(
            "component_schema",
            "List core component names, or read a named component's native defaults, property types, enum options, and entity transform defaults. Supply natural JSON property values when editing.",
            schema(json!({"name":text}), &[]),
            true,
        ),
        tool(
            "read_prefab",
            "Read a native prefab's entity subtree and revision.",
            schema(json!({"path":path}), &["path"]),
            true,
        ),
        tool(
            "create_prefab",
            "Save an entity and its descendants as a native .neoprefab. Existing prefab files require their own expected_revision.",
            schema(
                json!({"scene":path,"entity":id,"path":path,"expected_revision":revision}),
                &["scene", "entity", "path"],
            ),
            false,
        ),
        tool(
            "instantiate_prefab",
            "Insert a linked native prefab into a scene, remapping IDs/references and optionally setting a parent/root fields. Requires the current scene revision.",
            schema(
                json!({"scene":path,"prefab":path,"expected_revision":revision,"parent":id,"fields":object}),
                &["scene", "prefab", "expected_revision"],
            ),
            false,
        ),
        tool(
            "import_asset",
            "Copy a local file or directory into the project. Use directories for models with external textures/dependencies. Source must be absolute; destination is project-relative. Existing file destinations require expected_revision; directory destinations must be new.",
            schema(
                json!({"source":text,"destination":path,"expected_revision":revision}),
                &["source", "destination"],
            ),
            false,
        ),
        tool(
            "take_screenshot",
            "Return a real engine-rendered PNG image and runtime entity snapshot. scene mode previews a saved scene with scripts/physics paused; game mode runs project code in an isolated capture worker. Software rendering supports 2D/3D without a display server. In Native projects it captures the form drawn by the real OS toolkit (scene/mode/size options are ignored). Optional output saves the PNG inside the project.",
            schema(
                json!({"scene":path,"mode":{"type":"string","enum":["scene","game"],"default":"scene"},"width":{"type":"integer","minimum":16,"maximum":2048,"default":960},"height":{"type":"integer","minimum":16,"maximum":2048,"default":540},"frames":{"type":"integer","minimum":1,"maximum":600,"default":1},"dt":{"type":"number","minimum":0,"maximum":1,"default":0.0166666667},"timeout_ms":{"type":"integer","minimum":100,"maximum":60000,"default":15000},"output":path}),
                &[],
            ),
            false,
        ),
        tool(
            "run_test",
            "Games: test the project headless and silently. Runs project code for `frames` frames (default 60) with simulated input, then checks entities and logs. Returns a PASSED/FAILED summary first. Script errors fail the test unless allow_errors. Native projects use run_native_test.",
            schema(
                json!({
                    "scene":{"type":"string","description":"Scene to start; default is the project's start scene"},
                    "frames":{"type":"integer","minimum":1,"maximum":600,"default":60},
                    "dt":{"type":"number","minimum":0,"maximum":1,"default":0.0166666667},
                    "width":{"type":"integer","minimum":16,"maximum":2048,"default":960},
                    "height":{"type":"integer","minimum":16,"maximum":2048,"default":540},
                    "inputs":{"type":"array","description":"Simulated input. Example: [{\"frame\":0,\"action\":\"key_down\",\"key\":\"right\"},{\"frame\":30,\"action\":\"key_up\",\"key\":\"right\"},{\"frame\":31,\"action\":\"key_press\",\"key\":\"space\"},{\"frame\":40,\"action\":\"click\",\"x\":100,\"y\":200}]","items":{"type":"object","properties":{"frame":{"type":"integer","minimum":0},"action":{"type":"string","enum":["key_down","key_up","key_press","mouse_move","mouse_down","mouse_up","click"]},"key":{"type":"string","description":"Key name as scripts see it, e.g. a, space, left, return, lshift"},"button":{"type":"string","enum":["left","right","middle"],"default":"left"},"x":{"type":"number"},"y":{"type":"number"}},"required":["action"],"additionalProperties":false}},
                    "expect":{"type":"array","description":"Checks after the last frame. Entity checks: {\"entity\":\"Player\",\"field\":\"x\",\"greater_than\":100}. field is x, y, rotation, scale, enabled, a public script field, or Component.field. Operators: equals (with tolerance), not_equals, greater_than, less_than, at_least, at_most, contains, exists. Log checks: {\"log_contains\":\"Game over\"}, {\"log_absent\":\"nil\"}.","items":{"type":"object"}},
                    "allow_errors":{"type":"boolean","default":false},
                    "screenshot":{"type":"boolean","default":false,"description":"Include a PNG of the last frame"},
                    "include_entities":{"type":"boolean","default":false,"description":"Include the full entity snapshot (large)"},
                    "output":{"type":"string","description":"Save the last frame as this project PNG"},
                    "timeout_ms":{"type":"integer","minimum":100,"maximum":120000,"default":15000}
                }),
                &[],
            ),
            false,
        ),
        tool(
            "run_native_test",
            "Native projects: run the app headless and silently with the real OS toolkit (no window appears). Performs steps like a user, in order, and checks control values. Message boxes are recorded, not shown. Returns a PASSED/FAILED summary, step results, script errors, print output and every control's final values.",
            schema(
                json!({
                    "steps":{"type":"array","description":"Example: [{\"action\":\"type\",\"control\":\"nameBox\",\"text\":\"Ada\"},{\"action\":\"click\",\"control\":\"helloButton\"},{\"action\":\"expect\",\"control\":\"output\",\"property\":\"text\",\"equals\":\"Hello, Ada!\"}]. Actions: click (Image/Canvas: at x, y); type (text, raises change); select (item or index, raises change); set (property + value, raises change for user-editable values); drag (Canvas: value [x1, y1, x2, y2, ...] as mousedown/mousemove/mouseup); open / close (form: a dialog, close acts like the user closing its window); wait (seconds); expect (property defaults to text; equals or contains; within = seconds to keep retrying for async work); expect_message (contains: a recorded message box); answer (value: the reply for the next forms.openFile/openFiles/saveFile/pickFolder/confirm/pickColor dialog — a path, a list of paths, true/false or a color; null or no answer queued = the user cancelled; queue it before the step that opens the dialog); expect_dialog (contains: dialog kind such as saveFile, or its title). Dialog controls are named form.control. Hidden or disabled controls refuse actions, as for a user. More actions: doubleclick / rightclick (x, y); key (text like \"Ctrl+S\"; without control, menu shortcuts work too); menu (item: a menu item's name); edit (table: index, column, text); drop (value: a path or list; control or x, y); resize (x, y: the form's new size); select also works on tables and trees; click on others raises mousedown and mouseup. openUrl, notify and setTray are recorded for expect_dialog, not done.","items":{"type":"object","properties":{"action":{"type":"string","enum":["click","doubleclick","rightclick","type","key","menu","select","set","edit","drag","drop","resize","open","close","answer","wait","expect","expect_message","expect_dialog"]},"control":{"type":"string"},"form":{"type":"string"},"property":{"type":"string"},"value":{},"text":{"type":"string"},"index":{"type":"integer"},"column":{"type":"integer"},"item":{"type":"string"},"seconds":{"type":"number","minimum":0},"equals":{},"contains":{"type":"string"},"within":{"type":"number","minimum":0},"x":{"type":"number"},"y":{"type":"number"}},"required":["action"],"additionalProperties":false}},
                    "arguments":{"type":"array","items":{"type":"string"},"description":"What forms.arguments() returns"},
                    "screenshot":{"type":"boolean","default":false,"description":"Include a PNG of the window after the last step"},
                    "output":{"type":"string","description":"Save that PNG in the project"},
                    "visible":{"type":"boolean","default":false,"description":"Linux: show the window while testing instead of rendering offscreen"},
                    "timeout_ms":{"type":"integer","minimum":100,"maximum":300000,"default":30000}
                }),
                &[],
            ),
            false,
        ),
        tool(
            "read_form",
            "Native projects: read a form as JSON with its revision, plus the list of forms. `form` names it (default main; others are dialog windows). Controls have name, kind, x, y, width, height, text, enabled, visible, checked, value, min, max, items, selected, group, parent (a container; x/y are then relative to it), image, fit, border and more; those with their usual value are left out. See edit_form.",
            schema(json!({"form":text,"path":path}), &[]),
            true,
        ),
        tool(
            "edit_form",
            "Native projects: apply an atomic form edit batch. Operations: set_form {fields: title/width/height/resizable/modal/unify/minWidth/minHeight/maxWidth/maxHeight/padding/icon/topmost/remember/state/acceptButton/cancelButton/statusBar/status (\"left | right\")/contextMenu, and menu/toolbar/contextMenus: lists of {name, text (\"-\": a line), shortcut, image, tooltip, checkable, checked, enabled, items}; contextMenus' outermost entries have a name and items}, add_control {control: {kind, name?, x?, y?, parent?, ...}}, set_control {name, fields}, remove_control {name} (also removes what is inside it). Kinds: label, button, textbox, textarea, checkbox, radiobutton, combobox, listbox, progressbar, slider, numberbox, groupbox, image (image: project-relative picture, fit: contain/cover/stretch/center), canvas, panel (border), scrollbox (border; scrolls when its contents extend past it), filepicker (text = path; mode: open/save/folder; filter: \"Images: png jpg | All files: *\"), tabs (items: the tabs), split (value: where the bar is; vertical), table (columns: [\"Title:width:align\"], rows: [[cell]], sortable, editable, multi), tree (items; two spaces in front: one level in), datepicker (text: yyyy-mm-dd), timepicker (HH:MM), link (url), separator, colorbutton (text: a color), toggle. All: anchor (\"left top right bottom\", all, none), dock (top/bottom/left/right/fill), page (which tab or pane, from 0), tooltip, font, fontSize, bold, italic, underline, color, background, align, cursor, tabIndex, contextMenu; inputs: placeholder, password, readOnly, maxLength, noWrap; numberbox: step, decimals; combobox: editable; slider/progressbar: vertical; progressbar: indeterminate. Put controls in a panel, group box, scroll box, tabs or split with parent; their x/y are relative to it. The result is validated; failures leave the file unchanged. Requires read_form revision.",
            schema(
                json!({"form":text,"path":path,"expected_revision":revision,"operations":{"type":"array","minItems":1,"maxItems":1000,"items":{"type":"object","properties":{"op":{"type":"string","enum":["set_form","add_control","set_control","remove_control"]},"name":text,"fields":object,"control":object},"required":["op"]}}}),
                &["expected_revision", "operations"],
            ),
            false,
        ),
        tool(
            "add_event_handler",
            "Native projects: add an event handler to the project's entry script, in the project's language (like double-clicking the control in the designer). Event defaults to the control's main event; control may also be a menu item (click). Mouse events pass x and y; forms.event() has the rest. For a form closing, omit control and pass form plus event closing (forms.cancelEvent() keeps it open) or close.",
            schema(
                json!({"control":text,"form":{"type":"string","default":"main"},"event":{"type":"string","enum":["click","change","doubleclick","rightclick","mousedown","mousemove","mouseup","mouseenter","mouseleave","wheel","keydown","keyup","focus","blur","drop","resize","columnclick","edit","closing","close"]}}),
                &[],
            ),
            false,
        ),
        tool(
            "create_form",
            "Native projects: add a form (a dialog window) as forms/<form>.form.json. Scripts show it with forms.open(\"<form>\") and hide it with forms.close. Edit it with edit_form {form}.",
            schema(
                json!({"form":text,"title":text,"modal":{"type":"boolean","default":true}}),
                &["form"],
            ),
            false,
        ),
        tool(
            "read_docs",
            "Read a page from the bundled NeoLOVE manual or an API definition (api/luau, api/python, api/csharp, api/typescript). Omit page to list pages. Line numbers are one-based.",
            schema(
                json!({"page":text,"start_line":{"type":"integer","minimum":1,"default":1},"line_count":{"type":"integer","minimum":1,"maximum":1000,"default":200}}),
                &[],
            ),
            true,
        ),
        tool(
            "search_docs",
            "Search bundled NeoLOVE documentation/API definitions and return matching page/line excerpts. All query words must match a line, ignoring case.",
            schema(
                json!({"query":{"type":"string","minLength":1,"maxLength":200},"limit":{"type":"integer","minimum":1,"maximum":100,"default":15}}),
                &["query"],
            ),
            true,
        ),
    ];
    for definition in &mut definitions {
        definition["inputSchema"]["properties"]["project"] = json!({"type":"string","description":"Optional game-project subdirectory beneath the configured server root. Paths in this call are relative to that project.","default":"."});
    }
    definitions
}

fn validate_arguments(value: &Json, schema: &Json, path: &str) -> Result<(), String> {
    if let Some(choices) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Json::as_array)
    {
        let count = choices
            .iter()
            .filter(|choice| validate_arguments(value, choice, path).is_ok())
            .count();
        if count == 0 || (schema.get("oneOf").is_some() && count != 1) {
            return Err(format!("{path} does not match an allowed argument shape"));
        }
    }
    if let Some(kind) = schema.get("type").and_then(Json::as_str) {
        let valid = match kind {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "integer" => value.as_i64().is_some() || value.as_u64().is_some(),
            "number" => value.is_number(),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => false,
        };
        if !valid {
            return Err(format!("{path} must be {kind}"));
        }
    }
    if let Some(options) = schema.get("enum").and_then(Json::as_array) {
        if !options.contains(value) {
            return Err(format!("{path} is not an allowed value"));
        }
    }
    if let Some(number) = value.as_f64() {
        if schema
            .get("minimum")
            .and_then(Json::as_f64)
            .is_some_and(|min| number < min)
            || schema
                .get("maximum")
                .and_then(Json::as_f64)
                .is_some_and(|max| number > max)
        {
            return Err(format!("{path} is out of range"));
        }
        if !number.is_finite() || number.abs() > f32::MAX as f64 {
            return Err(format!("{path} exceeds engine numeric range"));
        }
    }
    if let Some(text) = value.as_str() {
        let len = text.chars().count() as u64;
        if schema
            .get("minLength")
            .and_then(Json::as_u64)
            .is_some_and(|min| len < min)
            || schema
                .get("maxLength")
                .and_then(Json::as_u64)
                .is_some_and(|max| len > max)
        {
            return Err(format!("{path} has invalid length"));
        }
    }
    if let Some(items) = value.as_array() {
        let len = items.len() as u64;
        if schema
            .get("minItems")
            .and_then(Json::as_u64)
            .is_some_and(|min| len < min)
            || schema
                .get("maxItems")
                .and_then(Json::as_u64)
                .is_some_and(|max| len > max)
        {
            return Err(format!("{path} has invalid item count"));
        }
        for (index, item) in items.iter().enumerate() {
            validate_arguments(
                item,
                schema.get("items").unwrap_or(&Json::Null),
                &format!("{path}[{index}]"),
            )?;
        }
    }
    if let Some(object) = value.as_object() {
        if let Some(required) = schema.get("required").and_then(Json::as_array) {
            for name in required.iter().filter_map(Json::as_str) {
                if !object.contains_key(name) {
                    return Err(format!("{path}.{name} is required"));
                }
            }
        }
        for (name, item) in object {
            let property = schema.get("properties").and_then(|props| props.get(name));
            if property.is_none() && schema.get("additionalProperties") == Some(&Json::Bool(false))
            {
                return Err(format!("{path}.{name} is unknown"));
            }
            validate_arguments(
                item,
                property.unwrap_or(&Json::Null),
                &format!("{path}.{name}"),
            )?;
        }
    }
    Ok(())
}

#[derive(Clone)]
struct DocPage {
    name: String,
    title: String,
    text: &'static str,
}
fn docs() -> BTreeMap<String, DocPage> {
    let mut pages = BTreeMap::new();
    for source in crate::manual_source::pages() {
        pages.insert(
            source.slug.to_string(),
            DocPage {
                name: source.slug.to_string(),
                title: source.title.to_string(),
                text: source.body.trim(),
            },
        );
    }
    for (name, text) in [
        (
            "api/luau",
            include_str!("project_template/neolove_engine_api.d.luau"),
        ),
        ("api/python", include_str!("project_template/neolove.pyi")),
        ("api/csharp", include_str!("project_template/Engine.cs")),
        (
            "api/typescript",
            include_str!("project_template/neolove.d.ts"),
        ),
    ] {
        pages.insert(
            name.to_string(),
            DocPage {
                name: name.to_string(),
                title: name.to_string(),
                text,
            },
        );
    }
    pages
}
fn read_docs(arguments: &Json) -> Result<Json, String> {
    let pages = docs();
    let Some(name) = arguments.get("page").and_then(Json::as_str) else {
        return Ok(
            json!({"pages":pages.values().map(|page|json!({"page":page.name,"title":page.title,"uri":format!("neolove://docs/{}",page.name)})).collect::<Vec<_>>()}),
        );
    };
    let page = pages
        .get(name)
        .ok_or_else(|| format!("unknown documentation page {name}; omit page to list them"))?;
    let start = arguments
        .get("start_line")
        .and_then(Json::as_u64)
        .unwrap_or(1) as usize;
    let count = arguments
        .get("line_count")
        .and_then(Json::as_u64)
        .unwrap_or(200) as usize;
    let lines: Vec<_> = page.text.lines().collect();
    let text = lines
        .iter()
        .enumerate()
        .skip(start.saturating_sub(1))
        .take(count)
        .map(|(index, line)| format!("{}: {line}", index + 1))
        .collect::<Vec<_>>()
        .join("\n");
    Ok(
        json!({"page":name,"title":page.title,"start_line":start,"total_lines":lines.len(),"text":text}),
    )
}
fn search_docs(arguments: &Json) -> Result<Json, String> {
    let query = string(arguments, "query")?.to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    if words.is_empty() {
        return Err("query must contain a word".into());
    }
    let limit = arguments.get("limit").and_then(Json::as_u64).unwrap_or(15) as usize;
    let mut matches = Vec::new();
    'pages: for page in docs().values() {
        for (index, line) in page.text.lines().enumerate() {
            let lower = line.to_lowercase();
            if words.iter().all(|word| lower.contains(word)) {
                matches.push(json!({"page":page.name,"line":index+1,"text":line.chars().take(800).collect::<String>()}));
                if matches.len() >= limit {
                    break 'pages;
                }
            }
        }
    }
    Ok(json!({"query":query,"matches":matches}))
}

fn import_asset(project: &Project, arguments: &Json) -> Result<Json, String> {
    let source = PathBuf::from(string(arguments, "source")?);
    if !source.is_absolute() {
        return Err("source must be an absolute local path".into());
    }
    let source = source
        .canonicalize()
        .map_err(|e| format!("asset source: {e}"))?;
    let destination = project.path(string(arguments, "destination")?)?;
    let _lock = project.lock()?;
    if source.is_file() {
        let bytes = read_bounded(&source, MAX_FILE)?;
        let revision = project.write(
            &destination,
            &bytes,
            arguments.get("expected_revision").and_then(Json::as_str),
        )?;
        return Ok(
            json!({"path":project.relative(&destination),"bytes":bytes.len(),"revision":revision}),
        );
    }
    if !source.is_dir() {
        return Err("asset source must be a file or directory".into());
    }
    if destination.exists() {
        return Err("directory import requires a new destination".into());
    }
    if destination.starts_with(&source) {
        return Err("cannot import a directory into itself".into());
    }
    let parent = destination.parent().ok_or("destination has no parent")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    project.path(&project.relative(&destination))?;
    let actual_destination = parent
        .canonicalize()
        .map_err(|e| e.to_string())?
        .join(destination.file_name().ok_or("destination needs a name")?);
    if actual_destination.starts_with(&source) {
        return Err("cannot import a directory into itself through a symlink".into());
    }
    let staging = parent.join(format!(".neolove-mcp-import-{}", uuid::Uuid::new_v4()));
    let result = (|| {
        fs::create_dir(&staging).map_err(|e| e.to_string())?;
        let mut pending = vec![(source.clone(), staging.clone())];
        let mut count = 0usize;
        let mut total = 0u64;
        while let Some((directory, target)) = pending.pop() {
            for entry in fs::read_dir(directory).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let kind = entry.file_type().map_err(|e| e.to_string())?;
                if kind.is_symlink() {
                    return Err("asset directory imports cannot contain symlinks".into());
                }
                let target = target.join(entry.file_name());
                if kind.is_dir() {
                    fs::create_dir(&target).map_err(|e| e.to_string())?;
                    pending.push((entry.path(), target));
                } else if kind.is_file() {
                    let bytes = read_bounded(&entry.path(), MAX_FILE)?;
                    count += 1;
                    total += bytes.len() as u64;
                    if count > 5000 || total > 256 * 1024 * 1024 {
                        return Err("asset import exceeds 5000 files or 256 MiB".into());
                    }
                    fs::write(target, &bytes).map_err(|e| e.to_string())?;
                }
            }
        }
        if destination.exists() {
            return Err("destination appeared while importing".into());
        }
        fs::rename(&staging, &destination).map_err(|e| e.to_string())?;
        crate::project_changes::record_change(&project.root, &destination);
        Ok(json!({"path":project.relative(&destination),"files":count,"bytes":total}))
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptureJob {
    root: PathBuf,
    scene: Option<String>,
    mode: String,
    width: u32,
    height: u32,
    frames: u32,
    dt: f32,
    image: PathBuf,
    report: PathBuf,
    /// Simulated input, applied at the start of the given frames.
    #[serde(default)]
    inputs: Vec<InputEvent>,
    /// Test runs record a runtime error instead of failing the capture.
    #[serde(default)]
    test: bool,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct InputEvent {
    /// Zero-based frame the event happens on.
    #[serde(default)]
    frame: u32,
    /// key_down, key_up, key_press (down for one frame), mouse_move,
    /// mouse_down, mouse_up, click (move + press for one frame).
    action: String,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    button: Option<String>,
    #[serde(default)]
    x: Option<f32>,
    #[serde(default)]
    y: Option<f32>,
}

/// Expand presses/clicks into down and up events and check every event.
fn input_timeline(inputs: &[InputEvent], frames: u32) -> Result<Vec<InputEvent>, String> {
    let mut timeline = Vec::new();
    for (index, input) in inputs.iter().enumerate() {
        let fail = |message: &str| format!("inputs[{index}]: {message}");
        if input.frame >= frames {
            return Err(fail(&format!("frame {} is past the last frame ({})", input.frame, frames - 1)));
        }
        let key = || input.key.clone().filter(|key| !key.is_empty()).ok_or_else(|| fail("needs \"key\" (for example \"space\", \"a\", \"left\")"));
        let button = input.button.clone().unwrap_or_else(|| "left".into());
        let event = |frame: u32, action: &str, key: Option<String>, button: Option<String>| InputEvent {
            frame,
            action: action.into(),
            key,
            button,
            x: input.x,
            y: input.y,
        };
        match input.action.as_str() {
            "key_down" | "key_up" => timeline.push(event(input.frame, &input.action, Some(key()?), None)),
            "key_press" => {
                let key = key()?;
                timeline.push(event(input.frame, "key_down", Some(key.clone()), None));
                timeline.push(event(input.frame + 1, "key_up", Some(key), None));
            }
            "mouse_move" => {
                if input.x.is_none() || input.y.is_none() {
                    return Err(fail("mouse_move needs x and y"));
                }
                timeline.push(event(input.frame, "mouse_move", None, None));
            }
            "mouse_down" | "mouse_up" => {
                if input.x.is_some() != input.y.is_some() {
                    return Err(fail("give both x and y, or neither"));
                }
                timeline.push(event(input.frame, &input.action, None, Some(button)));
            }
            "click" => {
                if input.x.is_some() != input.y.is_some() {
                    return Err(fail("give both x and y, or neither"));
                }
                timeline.push(event(input.frame, "mouse_down", None, Some(button.clone())));
                timeline.push(event(input.frame + 1, "mouse_up", None, Some(button)));
            }
            other => {
                return Err(fail(&format!(
                    "unknown action {other:?}; use key_down, key_up, key_press, mouse_move, mouse_down, mouse_up or click"
                )));
            }
        }
    }
    timeline.sort_by_key(|event| event.frame);
    Ok(timeline)
}

fn apply_input(platform: &crate::platform::SharedPlatformState, event: &InputEvent) {
    let mut platform = crate::platform::lock_platform_state(platform);
    if let (Some(x), Some(y)) = (event.x, event.y) {
        platform.set_mouse_position(x, y);
    }
    let input = platform.input_mut();
    match event.action.as_str() {
        "key_down" => {
            let key = event.key.clone().unwrap_or_default();
            if input.keys_down.insert(key.clone()) {
                input.keys_pressed.insert(key.clone());
            }
            input.last_key_pressed = Some(key);
        }
        "key_up" => {
            let key = event.key.clone().unwrap_or_default();
            if input.keys_down.remove(&key) {
                input.keys_released.insert(key);
            }
        }
        "mouse_down" => {
            let button = event.button.clone().unwrap_or_default();
            if input.mouse_down.insert(button.clone()) {
                input.mouse_pressed.insert(button);
            }
        }
        "mouse_up" => {
            let button = event.button.clone().unwrap_or_default();
            if input.mouse_down.remove(&button) {
                input.mouse_released.insert(button);
            }
        }
        _ => {}
    }
}

struct CaptureFiles {
    paths: Vec<PathBuf>,
}
impl Drop for CaptureFiles {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = fs::remove_file(path);
        }
    }
}
struct CaptureChild(std::process::Child);
impl Drop for CaptureChild {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            unsafe extern "C" {
                fn kill(pid: i32, signal: i32) -> i32;
            }
            // The worker is spawned as leader of its own process group. Stop
            // its language workers too when a capture is cancelled/times out.
            unsafe {
                kill(-(self.0.id() as i32), 9);
            }
        }
        #[cfg(windows)]
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &self.0.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Internal CLI worker; stdout is detached by the parent MCP process.
pub(crate) fn render_capture(job_path: &Path) -> Result<(), String> {
    let job: CaptureJob = serde_json::from_slice(&read_bounded(job_path, 1024 * 1024)?)
        .map_err(|e| format!("capture job: {e}"))?;
    let project = Project::new(&job.root)?;
    // Match the desktop launcher's cwd in this isolated worker only.
    std::env::set_current_dir(&project.root).map_err(|e| e.to_string())?;
    render_job(job)
}

fn render_job(job: CaptureJob) -> Result<(), String> {
    if !(16..=2048).contains(&job.width)
        || !(16..=2048).contains(&job.height)
        || !(1..=600).contains(&job.frames)
        || !job.dt.is_finite()
        || !(0.0..=1.0).contains(&job.dt)
    {
        return Err("invalid capture dimensions/frame count/dt".into());
    }
    let project = Project::new(&job.root)?;
    let mut runtime = crate::window::Runtime::new(project.root.clone());
    let (tx, rx) = mpsc::channel();
    runtime.set_log_sink(tx);
    runtime.set_platform_window_state(job.width as f32, job.height as f32);
    match job.mode.as_str() {
        "scene" => {
            let scene = job
                .scene
                .as_deref()
                .ok_or("scene preview requires a scene path")?;
            let (_, scene, _) = project.load_scene(scene)?;
            runtime
                .start_editor_scene(&scene)
                .map_err(|e| e.to_string())?;
        }
        "game" => {
            if let Some(scene) = &job.scene {
                runtime.start_scene_file(scene).map_err(|e| e.to_string())?;
            } else {
                runtime.start().map_err(|e| e.to_string())?;
            }
        }
        _ => return Err("capture mode must be scene or game".into()),
    }
    let platform = runtime.platform_state();
    let state = runtime.render_state();
    let mut renderer = crate::renderer::SoftwareRenderer::new(job.width, job.height);
    let mut logs = Vec::new();
    let timeline = input_timeline(&job.inputs, job.frames)?;
    let mut runtime_error = None;
    let mut frames_run = 0;
    for frame in 0..job.frames {
        crate::platform::lock_platform_state(&platform).begin_frame();
        runtime.set_platform_window_state(job.width as f32, job.height as f32);
        for event in timeline.iter().filter(|event| event.frame == frame) {
            apply_input(&platform, event);
        }
        frames_run = frame + 1;
        if let Err(error) = runtime.update(job.dt) {
            if !job.test {
                return Err(error);
            }
            runtime_error = Some(json!({"frame":frame,"message":error}));
            for line in rx.try_iter() {
                if logs.len() < 1000 {
                    logs.push(line);
                }
            }
            break;
        }
        let clear = {
            let mut platform = crate::platform::lock_platform_state(&platform);
            renderer.set_antialiasing(platform.antialiasing());
            let clear = platform.clear_color();
            let premultiply = |value: u8| ((value as u16 * clear.a as u16 + 127) / 255) as u8;
            platform.set_clear_color(crate::platform::Color::rgba(
                premultiply(clear.r),
                premultiply(clear.g),
                premultiply(clear.b),
                clear.a,
            ));
            clear
        };
        let rendered = renderer.render(&platform, &state);
        crate::platform::lock_platform_state(&platform).set_clear_color(clear);
        rendered?;
        for line in rx.try_iter() {
            if logs.len() < 1000 {
                logs.push(line);
            }
        }
    }
    let mut pixels = renderer.pixels().to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = pixel[3] as u32;
        for channel in &mut pixel[..3] {
            *channel = if alpha == 0 {
                0
            } else {
                ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8
            };
        }
    }
    image::save_buffer_with_format(
        &job.image,
        &pixels,
        job.width,
        job.height,
        image::ColorType::Rgba8,
        image::ImageFormat::Png,
    )
    .map_err(|e| e.to_string())?;
    fs::write(&job.report,serde_json::to_vec(&json!({"width":job.width,"height":job.height,"frames":job.frames,"frames_run":frames_run,"dt":job.dt,"mode":job.mode,"scene":job.scene,"backend":"software","entities":runtime.snapshot_entities(),"logs":logs,"runtime_error":runtime_error})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    Ok(())
}

fn load_form(
    project: &Project,
    arguments: &Json,
) -> Result<(PathBuf, crate::native_app::form::Form, String), String> {
    let named;
    let relative = match (arguments.get("path").and_then(Json::as_str), arguments.get("form").and_then(Json::as_str)) {
        (Some(path), _) => path,
        (None, Some(form)) => {
            if !crate::native_app::form::is_valid_name(form) {
                return Err(format!("{form:?} is not a valid form name"));
            }
            named = format!("forms/{form}.form.json");
            &named
        }
        (None, None) => crate::native_app::form::MAIN_FORM,
    };
    let path = project.path(relative)?;
    if !path.exists() {
        let forms = crate::native_app::form::form_names(&project.root);
        return Err(format!("{relative} does not exist; forms: {} (create_form adds one)", forms.join(", ")));
    }
    let bytes = read_bounded(&path, MAX_FILE)?;
    let form: crate::native_app::form::Form =
        serde_json::from_slice(&bytes).map_err(|e| format!("{relative} is not a valid form: {e}"))?;
    Ok((path, form, revision(&bytes)))
}

/// Overlay JSON `fields` on a serializable value, keeping the type's validation.
/// `known` lists its fields; those with their usual value are not written out.
fn merge_fields<T: Serialize + serde::de::DeserializeOwned>(
    value: &T,
    fields: &Json,
    known: &[&str],
) -> Result<T, String> {
    let fields = fields.as_object().ok_or("fields must be an object")?;
    let mut merged = serde_json::to_value(value).map_err(|e| e.to_string())?;
    for (key, field) in fields {
        if !known.contains(&key.as_str()) {
            return Err(format!("unknown field {key:?}; the fields are {}", known.join(", ")));
        }
        merged[key] = field.clone();
    }
    serde_json::from_value(merged).map_err(|e| format!("invalid fields: {e}"))
}

fn edit_form(project: &Project, arguments: &Json) -> Result<Json, String> {
    use crate::native_app::form::{Control, ControlKind, Form};
    let _lock = project.lock()?;
    let (path, mut form, current) = load_form(project, arguments)?;
    if arguments.get("expected_revision").and_then(Json::as_str) != Some(current.as_str()) {
        return Err("form revision conflict; call read_form and retry".into());
    }
    let operations = arguments
        .get("operations")
        .and_then(Json::as_array)
        .ok_or("operations must be an array")?;
    let mut added = Vec::new();
    for (number, operation) in operations.iter().enumerate() {
        let fail = |message: String| format!("operation {number}: {message}");
        let find = |form: &crate::native_app::form::Form| {
            let name = string(operation, "name").map_err(&fail)?;
            form.find(name)
                .ok_or_else(|| fail(format!("no control named {name:?}")))
        };
        match operation.get("op").and_then(Json::as_str) {
            Some("set_form") => {
                let mut fields = operation.get("fields").cloned().unwrap_or(json!({}));
                if fields.get("controls").is_some() {
                    return Err(fail("use control operations to change controls".into()));
                }
                if let Some(object) = fields.as_object_mut() {
                    object.remove("controls");
                }
                form = merge_fields(&form, &fields, &Form::FIELDS).map_err(fail)?;
            }
            Some("add_control") => {
                let spec = operation.get("control").ok_or_else(|| fail("control is required".into()))?;
                let kind: ControlKind = serde_json::from_value(spec.get("kind").cloned().unwrap_or(Json::Null))
                    .map_err(|e| fail(format!("control.kind: {e}")))?;
                let name = spec
                    .get("name")
                    .and_then(Json::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| form.next_name(kind));
                let base = Control::new(kind, name.clone(), 0.0, 0.0);
                let mut fields = spec.clone();
                if let Some(object) = fields.as_object_mut() {
                    object.remove("kind");
                    object.remove("name");
                }
                let control = merge_fields(&base, &fields, &Control::FIELDS).map_err(fail)?;
                form.controls.push(control);
                added.push(name);
            }
            Some("set_control") => {
                let index = find(&form)?;
                let fields = operation.get("fields").ok_or_else(|| fail("fields is required".into()))?;
                let old_name = form.controls[index].name.clone();
                form.controls[index] = merge_fields(&form.controls[index], fields, &Control::FIELDS).map_err(fail)?;
                let new_name = form.controls[index].name.clone();
                if new_name != old_name {
                    for control in &mut form.controls {
                        if control.parent == old_name {
                            control.parent = new_name.clone();
                        }
                    }
                }
            }
            Some("remove_control") => {
                let index = find(&form)?;
                let mut doomed = form.subtree(index);
                doomed.sort_unstable();
                for index in doomed.into_iter().rev() {
                    form.controls.remove(index);
                }
            }
            other => return Err(fail(format!("unknown op {other:?}"))),
        }
    }
    form.validate()?;
    let text = serde_json::to_string_pretty(&form).map_err(|e| e.to_string())? + "\n";
    let revision = project.write(&path, text.as_bytes(), Some(&current))?;
    Ok(json!({"path":project.relative(&path),"revision":revision,"added":added,"controls":form.controls.len()}))
}

/// Native projects: capture the form with the host's real toolkit.
fn native_screenshot(project: &Project, arguments: &Json) -> Result<Json, String> {
    let (form_path, form, _) = load_form(project, arguments)?;
    let directory = project.path(".neolove/mcp/captures")?;
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let image = directory.join(format!("{}.png", uuid::Uuid::new_v4()));
    let _cleanup = CaptureFiles {
        paths: vec![image.clone()],
    };
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command
        .arg("native-snapshot")
        .arg(&form_path)
        .arg(&image)
        .current_dir(&project.root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    // Without a display server, Qt can still render offscreen.
    if cfg!(target_os = "linux")
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        command.env("QT_QPA_PLATFORM", "offscreen");
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("launch form capture: {e}"))?;
    let deadline = Instant::now()
        + Duration::from_millis(arguments.get("timeout_ms").and_then(Json::as_u64).unwrap_or(15000));
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("form capture timed out".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if !status.success() {
        let mut errors = String::new();
        if let Some(mut stderr) = child.stderr.take() {
            use std::io::Read;
            let _ = stderr.read_to_string(&mut errors);
        }
        return Err(format!("form capture failed ({status}): {}", errors.trim()));
    }
    let bytes = read_bounded(&image, MAX_FILE)?;
    let toolkit = if cfg!(windows) {
        "win32"
    } else if cfg!(target_os = "macos") {
        "appkit"
    } else {
        "qt"
    };
    let mut metadata = json!({
        "mode":"native",
        "form":project.relative(&form_path),
        "toolkit":toolkit,
        "title":form.title,
        "width":form.width,
        "height":form.height,
        "controls":form.controls.iter().map(|c| json!({"name":c.name,"kind":c.kind,"x":c.x,"y":c.y,"width":c.width,"height":c.height,"text":c.text,"visible":c.visible,"enabled":c.enabled})).collect::<Vec<_>>(),
    });
    if let Some(output) = arguments.get("output").and_then(Json::as_str) {
        let output = project.path(output)?;
        if output.extension().and_then(|s| s.to_str()) != Some("png") {
            return Err("screenshot output must end in .png".into());
        }
        let _lock = project.lock()?;
        project.write(&output, &bytes, None)?;
        metadata["output"] = json!(project.relative(&output));
    }
    Ok(json!({"content":[{"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(bytes)},{"type":"text","text":metadata.to_string()}],"structuredContent":metadata}))
}

fn screenshot(
    project: &Project,
    arguments: &Json,
    cancelled: &Arc<Mutex<HashSet<String>>>,
    request_id: &str,
    closed: &AtomicBool,
) -> Result<Json, String> {
    let (bytes, metadata) = capture(project, arguments, cancelled, request_id, closed, false)?;
    Ok(
        json!({"content":[{"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(bytes)},{"type":"text","text":metadata.to_string()}],"structuredContent":metadata}),
    )
}

fn capture(
    project: &Project,
    arguments: &Json,
    cancelled: &Arc<Mutex<HashSet<String>>>,
    request_id: &str,
    closed: &AtomicBool,
    test: bool,
) -> Result<(Vec<u8>, Json), String> {
    let directory = project.path(".neolove/mcp/captures")?;
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let stem = uuid::Uuid::new_v4().to_string();
    let job_path = directory.join(format!("{stem}.job.json"));
    let image = directory.join(format!("{stem}.png"));
    let report = directory.join(format!("{stem}.report.json"));
    let stderr = directory.join(format!("{stem}.stderr"));
    let _cleanup = CaptureFiles {
        paths: vec![
            job_path.clone(),
            image.clone(),
            report.clone(),
            stderr.clone(),
        ],
    };
    let mode = arguments
        .get("mode")
        .and_then(Json::as_str)
        .unwrap_or("scene");
    let mut scene = arguments
        .get("scene")
        .and_then(Json::as_str)
        .map(str::to_string);
    if scene.is_none() && mode == "scene" {
        scene = crate::parse_project_settings(&project.root).start_scene;
        if scene.is_none() {
            let files = list_files(project, &project.root, Some("neoscene"), 2)?;
            if files.len() == 1 {
                scene = files[0]["path"].as_str().map(str::to_string);
            }
        }
    }
    if mode == "scene" && scene.is_none() {
        return Err("specify scene, or configure project.start_scene".into());
    }
    if let Some(scene) = &scene {
        project.load_scene(scene)?;
    }
    let job = CaptureJob {
        root: project.root.clone(),
        scene,
        mode: mode.to_string(),
        width: arguments.get("width").and_then(Json::as_u64).unwrap_or(960) as u32,
        height: arguments
            .get("height")
            .and_then(Json::as_u64)
            .unwrap_or(540) as u32,
        frames: arguments.get("frames").and_then(Json::as_u64).unwrap_or(1) as u32,
        dt: arguments
            .get("dt")
            .and_then(Json::as_f64)
            .unwrap_or(1.0 / 60.0) as f32,
        image: image.clone(),
        report: report.clone(),
        inputs: match arguments.get("inputs") {
            Some(inputs) => serde_json::from_value(inputs.clone()).map_err(|e| format!("inputs: {e}"))?,
            None => Vec::new(),
        },
        test,
    };
    input_timeline(&job.inputs, job.frames.max(1))?;
    fs::write(
        &job_path,
        serde_json::to_vec(&job).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command
        .arg("mcp-render")
        .arg(&job_path)
        .current_dir(&project.root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(File::create(&stderr).map_err(|e| e.to_string())?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = CaptureChild(
        command
            .spawn()
            .map_err(|e| format!("launch screenshot worker: {e}"))?,
    );
    let deadline = Instant::now()
        + Duration::from_millis(
            arguments
                .get("timeout_ms")
                .and_then(Json::as_u64)
                .unwrap_or(15000),
        );
    loop {
        if cancelled
            .lock()
            .map_err(|_| "cancellation state poisoned")?
            .contains(request_id)
            || closed.load(Ordering::Relaxed)
        {
            return Err("screenshot cancelled".into());
        }
        if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                let errors = read_bounded(&stderr, 1024 * 1024)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default();
                return Err(format!(
                    "screenshot worker failed ({status}): {}",
                    errors
                        .chars()
                        .rev()
                        .take(8000)
                        .collect::<String>()
                        .chars()
                        .rev()
                        .collect::<String>()
                ));
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err("screenshot timed out; capture worker stopped".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let bytes = read_bounded(&image, MAX_FILE)?;
    let mut metadata: Json =
        serde_json::from_slice(&read_bounded(&report, MAX_FILE)?).map_err(|e| e.to_string())?;
    if let Some(output) = arguments.get("output").and_then(Json::as_str) {
        let output = project.path(output)?;
        if output.extension().and_then(|s| s.to_str()) != Some("png") {
            return Err("screenshot output must end in .png".into());
        }
        let _lock = project.lock()?;
        project.write(&output, &bytes, None)?;
        metadata["output"] = json!(project.relative(&output));
    }
    Ok((bytes, metadata))
}

/// Look up `field` on an entity snapshot: a top-level value (x, y, rotation,
/// scale, enabled, name, id), a public script field, or `Component.field`.
fn entity_field(entity: &Json, field: &str) -> Option<Json> {
    if let Some(value) = entity.get(field).filter(|value| !value.is_object() && !value.is_array()) {
        return Some(value.clone());
    }
    let parse = |text: &str| -> Json {
        let trimmed = text.trim().trim_matches('"');
        if let Ok(number) = trimmed.parse::<f64>() {
            json!(number)
        } else if let Ok(flag) = trimmed.parse::<bool>() {
            json!(flag)
        } else {
            json!(trimmed)
        }
    };
    let pairs = |fields: &Json, name: &str| {
        fields.as_array()?.iter().find_map(|pair| {
            (pair.get(0)?.as_str()? == name).then(|| parse(pair.get(1).and_then(Json::as_str).unwrap_or("")))
        })
    };
    if let Some(value) = pairs(&entity["fields"], field) {
        return Some(value);
    }
    let (component, name) = field.split_once('.')?;
    entity["components"].as_array()?.iter().find_map(|candidate| {
        let candidate_name = candidate["name"].as_str()?;
        let matches = candidate_name == component
            || candidate_name.rsplit(['/', ':']).next()?.trim_end_matches(".luau") == component;
        if matches { pairs(&candidate["fields"], name) } else { None }
    })
}

fn compare(actual: &Json, check: &Json) -> Result<(), String> {
    let number = |value: &Json| value.as_f64();
    let describe = |op: &str, expected: &Json| format!("is {actual}, expected {op} {expected}");
    if let Some(expected) = check.get("equals") {
        let equal = match (number(actual), number(expected)) {
            (Some(a), Some(b)) => (a - b).abs() <= check.get("tolerance").and_then(Json::as_f64).unwrap_or(1e-4),
            _ => actual == expected,
        };
        if !equal {
            return Err(describe("to equal", expected));
        }
    }
    if let Some(expected) = check.get("not_equals") {
        if actual == expected {
            return Err(describe("not to equal", expected));
        }
    }
    for (key, op, holds) in [
        ("greater_than", ">", (|a: f64, b: f64| a > b) as fn(f64, f64) -> bool),
        ("less_than", "<", |a, b| a < b),
        ("at_least", ">=", |a, b| a >= b),
        ("at_most", "<=", |a, b| a <= b),
    ] {
        if let Some(expected) = check.get(key) {
            match (number(actual), number(expected)) {
                (Some(a), Some(b)) if holds(a, b) => {}
                _ => return Err(describe(op, expected)),
            }
        }
    }
    if let Some(expected) = check.get("contains").and_then(Json::as_str) {
        let text = actual.as_str().map(str::to_string).unwrap_or_else(|| actual.to_string());
        if !text.contains(expected) {
            return Err(format!("is {actual}, expected it to contain {expected:?}"));
        }
    }
    Ok(())
}

/// Evaluate `expect` checks against a capture report.
fn evaluate_checks(report: &Json, checks: &[Json]) -> Vec<Json> {
    let entities = report["entities"].as_array().cloned().unwrap_or_default();
    let logs = report["logs"].as_array().cloned().unwrap_or_default();
    checks
        .iter()
        .enumerate()
        .map(|(index, check)| {
            let result: Result<Json, String> = (|| {
                if let Some(needle) = check.get("log_contains").and_then(Json::as_str) {
                    return logs
                        .iter()
                        .find(|line| line["message"].as_str().is_some_and(|m| m.contains(needle)))
                        .map(|line| line["message"].clone())
                        .ok_or_else(|| format!("no log line contains {needle:?}"));
                }
                if let Some(needle) = check.get("log_absent").and_then(Json::as_str) {
                    return match logs.iter().find(|line| line["message"].as_str().is_some_and(|m| m.contains(needle))) {
                        Some(line) => Err(format!("log line {} contains {needle:?}", line["message"])),
                        None => Ok(Json::Null),
                    };
                }
                let name = check
                    .get("entity")
                    .ok_or("a check needs entity (name or id), log_contains or log_absent")?;
                let entity = entities.iter().find(|entity| match name {
                    Json::String(name) => entity["name"].as_str() == Some(name.as_str()),
                    Json::Number(id) => entity["id"].as_u64() == id.as_u64(),
                    _ => false,
                });
                if let Some(exists) = check.get("exists").and_then(Json::as_bool) {
                    return match (entity.is_some(), exists) {
                        (true, true) | (false, false) => Ok(json!(entity.is_some())),
                        (false, true) => Err(format!("no entity named {name}")),
                        (true, false) => Err(format!("entity {name} still exists")),
                    };
                }
                let entity = entity.ok_or_else(|| {
                    let names: Vec<_> = entities.iter().filter_map(|e| e["name"].as_str()).take(40).collect();
                    format!("no entity {name}; entities: {}", names.join(", "))
                })?;
                let field = check.get("field").and_then(Json::as_str).ok_or("entity checks need field")?;
                let actual = entity_field(entity, field).ok_or_else(|| {
                    let fields: Vec<_> = entity["fields"]
                        .as_array()
                        .map(|pairs| pairs.iter().filter_map(|pair| pair[0].as_str()).collect())
                        .unwrap_or_default();
                    format!("{name} has no field {field:?}; it has x, y, rotation, scale, enabled, name, {}", fields.join(", "))
                })?;
                compare(&actual, check).map(|()| actual)
            })();
            match result {
                Ok(actual) => json!({"check":index,"ok":true,"actual":actual}),
                Err(message) => json!({"check":index,"ok":false,"message":message,"spec":check}),
            }
        })
        .collect()
}

/// Games: run the project headless with simulated input, then check entities
/// and logs. Script errors fail the test unless allow_errors is set.
fn run_test(
    project: &Project,
    arguments: &Json,
    cancelled: &Arc<Mutex<HashSet<String>>>,
    request_id: &str,
    closed: &AtomicBool,
) -> Result<Json, String> {
    if crate::parse_project_settings(&project.root).kind == crate::ProjectKind::Native {
        return Err("this is a Native project; use run_native_test".into());
    }
    let mut capture_arguments = arguments.clone();
    capture_arguments["mode"] = json!("game");
    if capture_arguments.get("frames").is_none() {
        capture_arguments["frames"] = json!(60);
    }
    let (bytes, report) = capture(project, &capture_arguments, cancelled, request_id, closed, true)?;
    let checks = arguments.get("expect").and_then(Json::as_array).cloned().unwrap_or_default();
    let results = evaluate_checks(&report, &checks);
    let errors: Vec<Json> = report["logs"]
        .as_array()
        .map(|logs| logs.iter().filter(|line| line["level"] == "error").cloned().collect())
        .unwrap_or_default();
    let allow_errors = arguments.get("allow_errors").and_then(Json::as_bool).unwrap_or(false);
    let failed = results.iter().filter(|result| result["ok"] != true).count();
    let crashed = !report["runtime_error"].is_null();
    let passed = failed == 0 && !crashed && (allow_errors || errors.is_empty());
    let mut summary = format!(
        "{} after {} of {} frames: {}/{} checks passed, {} script errors",
        if passed { "PASSED" } else { "FAILED" },
        report["frames_run"],
        report["frames"],
        results.len() - failed,
        results.len(),
        errors.len()
    );
    if crashed {
        summary += &format!("; runtime error on frame {}: {}", report["runtime_error"]["frame"], report["runtime_error"]["message"]);
    }
    for result in results.iter().filter(|result| result["ok"] != true) {
        summary += &format!("\n- check {}: {}", result["check"], result["message"].as_str().unwrap_or(""));
    }
    for error in errors.iter().take(5) {
        summary += &format!("\n- error: {}", error["message"].as_str().unwrap_or(""));
    }
    let include_entities = arguments.get("include_entities").and_then(Json::as_bool).unwrap_or(false);
    let mut structured = json!({
        "passed": passed,
        "frames": report["frames"],
        "frames_run": report["frames_run"],
        "checks": results,
        "errors": errors,
        "runtime_error": report["runtime_error"],
        // Drop empty fields so logs stay short for the reader.
        "logs": report["logs"].as_array().map(|logs| logs.iter().map(|line| {
            line.as_object().map(|fields| Json::Object(fields.iter().filter(|(_, value)| !value.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect())).unwrap_or_else(|| line.clone())
        }).collect::<Vec<_>>()).unwrap_or_default(),
    });
    if include_entities {
        structured["entities"] = report["entities"].clone();
    } else {
        structured["entity_names"] = json!(report["entities"].as_array().map(|entities| entities.iter().map(|e| e["name"].clone()).collect::<Vec<_>>()).unwrap_or_default());
    }
    if let Some(output) = report.get("output") {
        structured["output"] = output.clone();
    }
    let mut content = vec![json!({"type":"text","text":summary})];
    if arguments.get("screenshot").and_then(Json::as_bool).unwrap_or(false) {
        content.push(json!({"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(bytes)}));
    }
    content.push(json!({"type":"text","text":structured.to_string()}));
    Ok(json!({"content":content,"structuredContent":structured,"isError":false}))
}

/// Native projects: run the app headless with the real toolkit and scripted
/// user actions, then report expectations, control values and errors.
fn run_native_test(project: &Project, arguments: &Json) -> Result<Json, String> {
    if crate::parse_project_settings(&project.root).kind != crate::ProjectKind::Native {
        return Err("run_native_test is for Native projects; use run_test for games".into());
    }
    let directory = project.path(".neolove/mcp/captures")?;
    fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
    let stem = uuid::Uuid::new_v4().to_string();
    let job_path = directory.join(format!("{stem}.native-job.json"));
    let report_path = directory.join(format!("{stem}.native-report.json"));
    let image = directory.join(format!("{stem}.png"));
    let stdout = directory.join(format!("{stem}.stdout"));
    let stderr = directory.join(format!("{stem}.stderr"));
    let _cleanup = CaptureFiles {
        paths: vec![job_path.clone(), report_path.clone(), image.clone(), stdout.clone(), stderr.clone()],
    };
    let want_image = arguments.get("screenshot").and_then(Json::as_bool).unwrap_or(false)
        || arguments.get("output").is_some();
    let job = json!({"steps":arguments.get("steps").cloned().unwrap_or(json!([])),"arguments":arguments.get("arguments").cloned().unwrap_or(json!([])),"screenshot":want_image.then(|| image.clone())});
    // Reject malformed steps before starting a toolkit.
    serde_json::from_value::<crate::native_app::testing::Job>(job.clone()).map_err(|e| format!("steps: {e}"))?;
    fs::write(&job_path, job.to_string()).map_err(|e| e.to_string())?;
    let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
    command
        .arg("native-test")
        .arg(&project.root)
        .arg(&job_path)
        .arg(&report_path)
        .current_dir(&project.root)
        .env("NEOLOVE_MUTE", "1")
        .stdin(Stdio::null())
        .stdout(File::create(&stdout).map_err(|e| e.to_string())?)
        .stderr(File::create(&stderr).map_err(|e| e.to_string())?);
    if cfg!(target_os = "linux") && arguments.get("visible").and_then(Json::as_bool) != Some(true) {
        // Never flash a window on the user's desktop.
        command.env("QT_QPA_PLATFORM", "offscreen");
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = CaptureChild(command.spawn().map_err(|e| format!("launch native test: {e}"))?);
    let deadline = Instant::now()
        + Duration::from_millis(arguments.get("timeout_ms").and_then(Json::as_u64).unwrap_or(30000));
    let tail = |path: &Path| {
        read_bounded(path, MAX_FILE)
            .map(|bytes| {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let start = text.len().saturating_sub(8000);
                let start = (start..text.len()).find(|&i| text.is_char_boundary(i)).unwrap_or(text.len());
                text[start..].to_string()
            })
            .unwrap_or_default()
    };
    let status = loop {
        if let Some(status) = child.0.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "native test timed out (a step may be waiting forever); output so far:\n{}{}",
                tail(&stdout),
                tail(&stderr)
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let output = tail(&stdout);
    let errors_output = tail(&stderr);
    if !status.success() || !report_path.exists() {
        return Err(format!("native test failed to run ({status}):\n{errors_output}"));
    }
    let mut report: Json = serde_json::from_slice(&read_bounded(&report_path, MAX_FILE)?).map_err(|e| e.to_string())?;
    report["output"] = json!(output);
    let passed = report["passed"] == true;
    let steps = report["steps"].as_array().cloned().unwrap_or_default();
    let mut summary = format!(
        "{}: {}/{} steps passed, {} script errors",
        if passed { "PASSED" } else { "FAILED" },
        steps.iter().filter(|step| step["ok"] == true).count(),
        steps.len(),
        report["errors"].as_array().map_or(0, Vec::len)
    );
    if let Some(error) = report["startup_error"].as_str() {
        summary += &format!("\nthe app failed to start: {error}");
    }
    for step in steps.iter().filter(|step| step["ok"] != true) {
        summary += &format!("\n- step {} ({}): {}", step["step"], step["action"].as_str().unwrap_or(""), step["message"].as_str().unwrap_or(""));
    }
    for error in report["errors"].as_array().into_iter().flatten().take(5) {
        summary += &format!("\n- error: {}", error.as_str().unwrap_or(""));
    }
    let mut content = vec![json!({"type":"text","text":summary})];
    if want_image && image.exists() {
        let bytes = read_bounded(&image, MAX_FILE)?;
        if let Some(output) = arguments.get("output").and_then(Json::as_str) {
            let output = project.path(output)?;
            if output.extension().and_then(|s| s.to_str()) != Some("png") {
                return Err("output must end in .png".into());
            }
            let _lock = project.lock()?;
            project.write(&output, &bytes, None)?;
            report["output_image"] = json!(project.relative(&output));
        }
        if arguments.get("screenshot").and_then(Json::as_bool).unwrap_or(false) {
            content.push(json!({"type":"image","mimeType":"image/png","data":base64::engine::general_purpose::STANDARD.encode(bytes)}));
        }
    }
    content.push(json!({"type":"text","text":report.to_string()}));
    Ok(json!({"content":content,"structuredContent":report,"isError":false}))
}

fn execute(
    project: &Project,
    name: &str,
    arguments: &Json,
    cancelled: &Arc<Mutex<HashSet<String>>>,
    id: &str,
    closed: &AtomicBool,
) -> Result<Json, String> {
    let scoped;
    let project = if let Some(subdirectory) = arguments.get("project").and_then(Json::as_str) {
        scoped = Project::new(&project.path(subdirectory)?)?;
        &scoped
    } else {
        project
    };
    let data = match name {
        "project_info" => {
            let language = crate::project_language::ProjectLanguage::read(&project.root)
                .map(|l| l.as_str().to_string())
                .unwrap_or_else(|_| "unknown".into());
            let config = fs::read_to_string(project.root.join("neolove.toml")).ok();
            let kind = crate::parse_project_settings(&project.root).kind;
            let mut info = json!({"root":project.root,"kind":kind.as_str(),"language":language,"configuration":config,"scenes":list_files(project,&project.root,Some("neoscene"),500)?,"instructions":INSTRUCTIONS});
            if let Ok(language) = crate::project_language::ProjectLanguage::read(&project.root) {
                info["entry_script"] = json!(language.entry());
            }
            info["workflow"] = if kind == crate::ProjectKind::Native {
                info["form"] = json!(crate::native_app::form::MAIN_FORM);
                info["build_targets"] = json!(["desktop"]);
                json!([
                    "read_form to see the window's controls (names, kinds, positions)",
                    "edit_form to add, move or change controls; add_event_handler to add click/change handlers to the entry script",
                    "edit the entry script with read_file/write_file; scripts use the forms global (read_docs page native-apps)",
                    "run_native_test with steps (type, click, select, expect) to check behaviour; it reports script errors and final control values",
                    "take_screenshot to see the form drawn by the real OS toolkit"
                ])
            } else {
                json!([
                    "list_scenes and read_scene to understand the game; component_schema before adding components",
                    "edit scripts with read_file/write_file and scenes with edit_scene (pass the read revision)",
                    "run_test to run the game headless with simulated input (inputs) and checks (expect); it reports script errors first",
                    "take_screenshot (mode game or scene) to look at the result",
                    "search_docs / read_docs for the engine API"
                ])
            };
            info
        }
        "read_form" => {
            let (path, form, revision) = load_form(project, arguments)?;
            json!({"path":project.relative(&path),"form":form,"revision":revision,"forms":crate::native_app::form::form_names(&project.root)})
        }
        "create_form" => {
            let name = string(arguments, "form")?;
            if !crate::native_app::form::is_valid_name(name) {
                return Err(format!("{name:?} is not a valid form name (letters, digits, _)"));
            }
            let path = crate::native_app::form::form_path(&project.root, name);
            if path.exists() {
                return Err(format!("forms/{name}.form.json already exists"));
            }
            let form = crate::native_app::form::Form {
                title: arguments.get("title").and_then(Json::as_str).unwrap_or(name).to_string(),
                width: 360.0,
                height: 220.0,
                resizable: false,
                modal: arguments.get("modal").and_then(Json::as_bool).unwrap_or(true),
                ..Default::default()
            };
            let text = serde_json::to_string_pretty(&form).map_err(|e| e.to_string())? + "\n";
            let _lock = project.lock()?;
            let revision = project.write(&path, text.as_bytes(), None)?;
            json!({"path":project.relative(&path),"revision":revision,"open_with":format!("forms.open(\"{name}\")")})
        }
        "edit_form" => edit_form(project, arguments)?,
        "add_event_handler" => {
            let form_name = arguments.get("form").and_then(Json::as_str).unwrap_or("main").to_string();
            let language = crate::project_language::ProjectLanguage::read(&project.root)?;
            let (target, event, pointer) = match arguments.get("control").and_then(Json::as_str) {
                None => {
                    let event = arguments
                        .get("event")
                        .and_then(Json::as_str)
                        .filter(|event| matches!(*event, "close" | "closing"))
                        .ok_or("give control, or event \"closing\" or \"close\" with form for a window closing")?;
                    load_form(project, &json!({"form":form_name}))?;
                    (form_name.clone(), event.to_string(), false)
                }
                Some(control) => {
                    let (_, form, _) = load_form(project, &json!({"form":form_name}))?;
                    let event = arguments.get("event").and_then(Json::as_str);
                    let (event, pointer) = match form.find(control) {
                        Some(index) => {
                            let kind = form.controls[index].kind;
                            let event = event.or(kind.default_event()).unwrap_or("click");
                            if !kind.raises(event) {
                                return Err(format!(
                                    "{} controls raise {}, not {event:?}",
                                    kind.label(),
                                    [kind.events(), &crate::native_app::form::ControlKind::COMMON_EVENTS].concat().join(", ")
                                ));
                            }
                            (event.to_string(), kind.passes_position(event))
                        }
                        None if form.has_command(control) => match event.unwrap_or("click") {
                            "click" => ("click".to_string(), false),
                            other => return Err(format!("menu items raise click, not {other:?}")),
                        },
                        None => return Err(format!("the {form_name} form has no control or menu item named {control:?}")),
                    };
                    let target = if form_name == "main" { control.to_string() } else { format!("{form_name}.{control}") };
                    (target, event, pointer)
                }
            };
            let _lock = project.lock()?;
            let added = crate::native_app::templates::insert_handler(&project.root, language, &target, &event, pointer)?;
            json!({"script":language.entry(),"target":target,"event":event,"added":added == crate::native_app::templates::Inserted::Added})
        }
        "list_files" => {
            let start = project.path(
                arguments
                    .get("directory")
                    .and_then(Json::as_str)
                    .unwrap_or("."),
            )?;
            json!({"files":list_files(project,&start,arguments.get("extension").and_then(Json::as_str),arguments.get("limit").and_then(Json::as_u64).unwrap_or(500) as usize)?})
        }
        "list_scenes" => json!({"scenes":list_files(project,&project.root,Some("neoscene"),2000)?}),
        "read_file" => {
            let path = project.path(string(arguments, "path")?)?;
            let bytes = read_bounded(&path, MAX_FILE)?;
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| "file is not UTF-8; use native scene/prefab tools or asset import")?;
            json!({"path":project.relative(&path),"revision":revision(&bytes),"text":text})
        }
        "write_file" => {
            let path = project.path(string(arguments, "path")?)?;
            if matches!(
                path.extension().and_then(|s| s.to_str()),
                Some("neoscene" | "neoprefab")
            ) {
                return Err("use native scene/prefab tools for binary documents".into());
            }
            let _lock = project.lock()?;
            let revision = project.write(
                &path,
                string(arguments, "text")?.as_bytes(),
                arguments.get("expected_revision").and_then(Json::as_str),
            )?;
            json!({"path":project.relative(&path),"revision":revision})
        }
        "read_scene" => {
            let (_, scene, revision) = project.load_scene(string(arguments, "scene")?)?;
            json!({"scene":scene,"revision":revision})
        }
        "create_scene" => {
            let relative = string(arguments, "scene")?;
            let path = project.path(relative)?;
            if path.extension().and_then(|s| s.to_str()) != Some("neoscene") {
                return Err("scene path must end in .neoscene".into());
            }
            let _lock = project.lock()?;
            let kind = if arguments.get("kind").and_then(Json::as_str) == Some("3d") {
                SceneKind::ThreeD
            } else {
                SceneKind::TwoD
            };
            let mut scene = if arguments
                .get("starter_content")
                .and_then(Json::as_bool)
                .unwrap_or(false)
            {
                Scene::new_starter(kind)
            } else {
                Scene::from_prefab("Scene", Vec::new())
            };
            scene.kind = kind;
            scene.name = arguments
                .get("name")
                .and_then(Json::as_str)
                .unwrap_or("Scene")
                .to_string();
            let revision = project.write(&path, &scene.to_bytes()?, None)?;
            json!({"path":relative,"revision":revision,"scene":scene})
        }
        "edit_scene" => edit_scene(project, arguments)?,
        "component_schema" => {
            if let Some(name) = arguments.get("name").and_then(Json::as_str) {
                if !scene::CORE_COMPONENTS.contains(&name) {
                    return Err(format!("unknown core component {name}"));
                }
                json!({"component":Component::core(name),"entity_defaults":Entity::new(0,"Entity",0.,0.),"script_variable_example":{"name":"speed","value":{"type":"Number","value":10}}})
            } else {
                json!({"components":scene::CORE_COMPONENTS})
            }
        }
        "read_prefab" => {
            let path = project.path(string(arguments, "path")?)?;
            let bytes = read_bounded(&path, MAX_FILE)?;
            json!({"path":project.relative(&path),"revision":revision(&bytes),"entities":scene::prefab_from_bytes(&bytes)?})
        }
        "create_prefab" => {
            let _lock = project.lock()?;
            let (_, scene, _) = project.load_scene(string(arguments, "scene")?)?;
            let entity = entity_id(&arguments["entity"], &scene, &HashMap::new())?;
            let path = project.path(string(arguments, "path")?)?;
            if path.extension().and_then(|s| s.to_str()) != Some("neoprefab") {
                return Err("prefab path must end in .neoprefab".into());
            }
            let entities = scene.subtree(entity);
            let revision = project.write(
                &path,
                &scene::prefab_to_bytes(&entities)?,
                arguments.get("expected_revision").and_then(Json::as_str),
            )?;
            json!({"path":project.relative(&path),"revision":revision,"entity_count":entities.len()})
        }
        "instantiate_prefab" => {
            let _lock = project.lock()?;
            let (path, mut scene, current) = project.load_scene(string(arguments, "scene")?)?;
            if arguments.get("expected_revision").and_then(Json::as_str) != Some(current.as_str()) {
                return Err("scene revision conflict; read_scene and retry".into());
            }
            let prefab_relative = string(arguments, "prefab")?;
            let prefab_path = project.path(prefab_relative)?;
            let entities = scene::prefab_from_bytes(&read_bounded(&prefab_path, MAX_FILE)?)?;
            validate_scene(&Scene::from_prefab("Prefab", entities.clone()))?;
            let id = scene
                .instantiate_linked(entities, prefab_relative)
                .ok_or("prefab is empty or invalid")?;
            if let Some(parent) = arguments.get("parent") {
                let parent = entity_id(parent, &scene, &HashMap::new())?;
                scene.entity_mut(id).ok_or("prefab root missing")?.parent = Some(parent);
            }
            if let Some(fields) = arguments.get("fields") {
                update_entity(scene.entity_mut(id).ok_or("prefab root missing")?, fields)?;
            }
            validate_scene(&scene)?;
            let revision = project.write(&path, &scene.to_bytes()?, Some(&current))?;
            json!({"scene":project.relative(&path),"entity":id,"revision":revision})
        }
        "import_asset" => import_asset(project, arguments)?,
        "take_screenshot"
            if crate::parse_project_settings(&project.root).kind == crate::ProjectKind::Native =>
        {
            return native_screenshot(project, arguments);
        }
        "take_screenshot" => return screenshot(project, arguments, cancelled, id, closed),
        "run_test" => return run_test(project, arguments, cancelled, id, closed),
        "run_native_test" => return run_native_test(project, arguments),
        "read_docs" => read_docs(arguments)?,
        "search_docs" => search_docs(arguments)?,
        _ => return Err(format!("unknown tool {name}")),
    };
    Ok(json_content(data))
}

fn uri_path(path: &str) -> String {
    let mut result = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            result.push(byte as char)
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}
fn decode_uri(path: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    let raw = path.as_bytes();
    let mut index = 0;
    while index < raw.len() {
        if raw[index] == b'%' {
            let pair = raw.get(index + 1..index + 3).ok_or("invalid URI escape")?;
            let pair = std::str::from_utf8(pair).map_err(|_| "invalid URI escape")?;
            bytes.push(u8::from_str_radix(pair, 16).map_err(|_| "invalid URI escape")?);
            index += 3;
        } else {
            bytes.push(raw[index]);
            index += 1;
        }
    }
    String::from_utf8(bytes).map_err(|_| "URI path is not UTF-8".into())
}
struct Server {
    project: Project,
    tools: Vec<Json>,
    legacy: Option<String>,
    cancelled: Arc<Mutex<HashSet<String>>>,
    closed: Arc<AtomicBool>,
}
impl Server {
    fn new(root: &Path) -> Result<Self, String> {
        Ok(Self {
            project: Project::new(root)?,
            tools: tools(),
            legacy: None,
            cancelled: Arc::default(),
            closed: Arc::new(AtomicBool::new(false)),
        })
    }
    fn resources(&self) -> Result<Vec<Json>, String> {
        let mut resources = vec![
            json!({"uri":"neolove://project","name":"NeoLOVE project","mimeType":"application/json"}),
        ];
        for page in docs().values() {
            resources.push(json!({"uri":format!("neolove://docs/{}",page.name),"name":page.title,"mimeType":"text/plain","size":page.text.len()}));
        }
        for file in list_files(&self.project, &self.project.root, Some("neoscene"), 2000)? {
            if let Some(path) = file["path"].as_str() {
                resources.push(json!({"uri":format!("neolove://scene/{}",uri_path(path)),"name":path,"mimeType":"application/json"}));
            }
        }
        Ok(resources)
    }
    fn resource(&self, uri: &str) -> Result<Json, String> {
        let text = if uri == "neolove://project" {
            json!({"root":self.project.root,"scenes":list_files(&self.project,&self.project.root,Some("neoscene"),2000)?}).to_string()
        } else if let Some(name) = uri.strip_prefix("neolove://docs/") {
            docs()
                .get(name)
                .ok_or("documentation resource not found")?
                .text
                .to_string()
        } else if let Some(path) = uri.strip_prefix("neolove://scene/") {
            let (_, scene, revision) = self.project.load_scene(&decode_uri(path)?)?;
            json!({"scene":scene,"revision":revision}).to_string()
        } else if let Some(path) = uri.strip_prefix("neolove://prefab/") {
            let path = self.project.path(&decode_uri(path)?)?;
            let bytes = read_bounded(&path, MAX_FILE)?;
            json!({"entities":scene::prefab_from_bytes(&bytes)?,"revision":revision(&bytes)})
                .to_string()
        } else {
            return Err("unknown NeoLOVE resource URI".into());
        };
        Ok(
            json!({"contents":[{"uri":uri,"mimeType":if uri.starts_with("neolove://docs/"){"text/plain"}else{"application/json"},"text":text}]}),
        )
    }
    fn handle(&mut self, message: Json) -> Option<Json> {
        let id = message.get("id").cloned().unwrap_or(Json::Null);
        if !message.is_object()
            || message.get("jsonrpc").and_then(Json::as_str) != Some("2.0")
            || !message.get("method").is_some_and(Json::is_string)
        {
            return Some(rpc_error(id, -32600, "invalid JSON-RPC request"));
        }
        if message.get("id").is_none() {
            return None;
        }
        if !id.is_string() && !id.is_number() {
            return Some(rpc_error(
                id,
                -32600,
                "request ID must be a string or number",
            ));
        }
        let method = message["method"].as_str()?;
        let params = message.get("params").cloned().unwrap_or_else(|| json!({}));
        if !params.is_object() {
            return Some(rpc_error(id, -32602, "params must be an object"));
        }
        let protocol = params
            .get("_meta")
            .and_then(|m| m.get("io.modelcontextprotocol/protocolVersion"))
            .and_then(Json::as_str);
        let modern = protocol == Some(MODERN);
        if let Some(protocol) = protocol {
            if protocol != MODERN {
                let mut error = rpc_error(id, -32022, "unsupported MCP protocol version");
                error["error"]["data"] = json!({"supported":[MODERN],"requested":protocol});
                return Some(error);
            }
            if !params["_meta"]["io.modelcontextprotocol/clientCapabilities"].is_object() {
                return Some(rpc_error(
                    id,
                    -32602,
                    "modern requests require clientCapabilities metadata",
                ));
            }
        }
        if method == "server/discover" && !modern {
            return Some(rpc_error(
                id,
                -32602,
                "server/discover requires modern MCP request metadata",
            ));
        }
        if !modern && self.legacy.is_none() && method != "initialize" && method != "ping" {
            return Some(rpc_error(
                id,
                -32000,
                "initialize the legacy MCP connection before calling tools/resources",
            ));
        }
        let key = id.to_string();
        if self.cancelled.lock().ok()?.contains(&key) {
            return None;
        }
        let outcome: Result<Json, (i64, String)> = (|| match method {
            "initialize" => {
                let requested = params
                    .get("protocolVersion")
                    .and_then(Json::as_str)
                    .ok_or((-32602, "protocolVersion is required".into()))?;
                let selected = if LEGACY.contains(&requested) {
                    requested
                } else {
                    LEGACY[0]
                };
                self.legacy = Some(selected.to_string());
                Ok(
                    json!({"protocolVersion":selected,"capabilities":{"tools":{},"resources":{}},"serverInfo":{"name":"neolove","version":env!("CARGO_PKG_VERSION")},"instructions":INSTRUCTIONS}),
                )
            }
            "ping" => Ok(json!({})),
            "server/discover" => Ok(
                json!({"supportedVersions":[MODERN],"capabilities":{"tools":{},"resources":{}},"instructions":INSTRUCTIONS}),
            ),
            "tools/list" => {
                if params.get("cursor").is_some() {
                    return Err((-32602, "no additional tools page".into()));
                }
                Ok(json!({"tools":self.tools}))
            }
            "tools/call" => {
                let name = params
                    .get("name")
                    .and_then(Json::as_str)
                    .ok_or((-32602, "tool name is required".into()))?;
                let tool = self
                    .tools
                    .iter()
                    .find(|tool| tool["name"].as_str() == Some(name))
                    .ok_or((-32602, format!("unknown tool {name}")))?;
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if let Err(error) =
                    validate_arguments(&arguments, &tool["inputSchema"], "arguments")
                {
                    return Ok(tool_error(error));
                }
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    execute(
                        &self.project,
                        name,
                        &arguments,
                        &self.cancelled,
                        &key,
                        &self.closed,
                    )
                }));
                Ok(match result {
                    Ok(Ok(value)) => value,
                    Ok(Err(error)) => tool_error(error),
                    Err(_) => tool_error(
                        "NeoLOVE tool failed internally; the current edit batch was not committed",
                    ),
                })
            }
            "resources/list" => {
                if params.get("cursor").is_some() {
                    return Err((-32602, "no additional resources page".into()));
                }
                self.resources()
                    .map(|resources| json!({"resources":resources}))
                    .map_err(|e| (-32603, e))
            }
            "resources/templates/list" => Ok(
                json!({"resourceTemplates":[{"uriTemplate":"neolove://scene/{+path}","name":"Native scene JSON","mimeType":"application/json"},{"uriTemplate":"neolove://prefab/{+path}","name":"Native prefab JSON","mimeType":"application/json"}]}),
            ),
            "resources/read" => {
                let uri = params
                    .get("uri")
                    .and_then(Json::as_str)
                    .ok_or((-32602, "resource URI is required".into()))?;
                self.resource(uri)
                    .map_err(|e| (if modern { -32602 } else { -32002 }, e))
            }
            _ => Err((-32601, format!("method not found: {method}"))),
        })();
        if self.cancelled.lock().ok()?.remove(&key) {
            return None;
        }
        Some(match outcome {
            Ok(mut result) => {
                if modern {
                    result["resultType"] = json!("complete");
                    result["_meta"] = json!({"io.modelcontextprotocol/serverInfo":{"name":"neolove","version":env!("CARGO_PKG_VERSION")}});
                    if matches!(
                        method,
                        "server/discover"
                            | "tools/list"
                            | "resources/list"
                            | "resources/templates/list"
                            | "resources/read"
                    ) {
                        result["ttlMs"] = json!(if method == "tools/list" { 3600000 } else { 0 });
                        result["cacheScope"] = json!("private");
                    }
                }
                json!({"jsonrpc":"2.0","id":id,"result":result})
            }
            Err((code, error)) => rpc_error(id, code, &error),
        })
    }
}

pub(crate) fn run(root: &Path) -> Result<(), String> {
    let mut server = Server::new(root)?;
    let cancelled = server.cancelled.clone();
    let closed = server.closed.clone();
    let (tx, rx) = mpsc::sync_channel(32);
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        let mut reader = BufReader::new(stdin.lock());
        loop {
            let mut line = Vec::new();
            let read = reader
                .by_ref()
                .take(MAX_MESSAGE + 1)
                .read_until(b'\n', &mut line);
            match read {
                Ok(0) => break,
                Ok(_) if line.len() as u64 > MAX_MESSAGE => {
                    let _ = tx.send(Err("MCP input message exceeds 10 MiB".to_string()));
                    break;
                }
                Ok(_) => {
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    let message: Result<Json, _> = serde_json::from_slice(&line);
                    if let Ok(message) = &message {
                        if message.get("method").and_then(Json::as_str)
                            == Some("notifications/cancelled")
                            && message.get("id").is_none()
                        {
                            if let Some(id) = message.get("params").and_then(|p| p.get("requestId"))
                            {
                                if let Ok(mut cancelled) = cancelled.lock() {
                                    cancelled.insert(id.to_string());
                                }
                            }
                            continue;
                        }
                    }
                    if tx
                        .send(message.map_err(|e| format!("invalid JSON: {e}")))
                        .is_err()
                    {
                        break;
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(format!("read MCP input: {error}")));
                    break;
                }
            }
        }
        closed.store(true, Ordering::Relaxed);
    });
    let stdout = std::io::stdout();
    let mut writer = std::io::BufWriter::new(stdout.lock());
    for input in rx {
        let response = match input {
            Ok(message) => server.handle(message),
            Err(error) => Some(rpc_error(Json::Null, -32700, &error)),
        };
        if let Some(response) = response {
            serde_json::to_writer(&mut writer, &response).map_err(|e| e.to_string())?;
            writer
                .write_all(b"\n")
                .and_then(|_| writer.flush())
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub(crate) fn command(args: &[String]) -> Result<(), String> {
    let root = match args {
        [] => std::env::current_dir().map_err(|e| e.to_string())?,
        [flag, path] if flag == "--project" => PathBuf::from(path),
        [path] if !path.starts_with('-') => PathBuf::from(path),
        _ => return Err("usage: neolove mcp [--project PROJECT_DIRECTORY]".into()),
    };
    run(&root)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        root: PathBuf,
        server: Server,
        next: u64,
    }
    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("neolove_mcp_{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&root).unwrap();
            let mut server = Server::new(&root).unwrap();
            let response=server.handle(json!({"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"test","version":"1"},"capabilities":{}}})).unwrap();
            assert_eq!(response["result"]["protocolVersion"], "2025-11-25");
            Self {
                root,
                server,
                next: 1,
            }
        }
        fn result(&mut self, name: &str, args: Json) -> Json {
            self.next += 1;
            let response=self.server.handle(json!({"jsonrpc":"2.0","id":self.next,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap();
            assert!(response.get("error").is_none(), "{response}");
            response["result"].clone()
        }
        fn call(&mut self, name: &str, args: Json) -> Json {
            let result = self.result(name, args);
            assert_ne!(result["isError"], true, "{result}");
            result["structuredContent"].clone()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn scenes_with_advanced_components_can_be_read_and_edited() {
        let mut fixture = Fixture::new();
        let mut scene = Scene::default();
        for name in scene::ADVANCED_COMPONENTS.iter().chain(&["Tag3D", "Skybox3D"]) {
            scene.entities[0].components.push(Component::core(name));
        }
        scene.save(&fixture.root.join("ropes.neoscene")).unwrap();
        let read = fixture.call("read_scene", json!({"scene":"ropes.neoscene"}));
        fixture.call(
            "edit_scene",
            json!({"scene":"ropes.neoscene","expected_revision":read["revision"],
                "operations":[{"op":"set_entity","entity":scene.entities[0].id,"fields":{"x":7}}]}),
        );
        let edited = Scene::load(&fixture.root.join("ropes.neoscene")).unwrap();
        assert_eq!(edited.entities[0].x, 7.0);
        assert!(validate_scene(&edited).is_ok());
        scene.entities[0].components.push(Component::core("Nonsense"));
        assert!(validate_scene(&scene).is_err());
    }

    #[test]
    fn test_inputs_expand_and_reject_mistakes() {
        let inputs: Vec<InputEvent> = serde_json::from_value(json!([
            {"frame":5,"action":"key_press","key":"space"},
            {"frame":1,"action":"click","x":3,"y":4}
        ]))
        .unwrap();
        let timeline = input_timeline(&inputs, 10).unwrap();
        let actions: Vec<_> = timeline.iter().map(|e| (e.frame, e.action.as_str())).collect();
        assert_eq!(actions, [(1, "mouse_down"), (2, "mouse_up"), (5, "key_down"), (6, "key_up")]);
        for bad in [
            json!([{"frame":10,"action":"key_down","key":"a"}]),
            json!([{"action":"key_down"}]),
            json!([{"action":"jump"}]),
            json!([{"action":"mouse_move","x":1}]),
        ] {
            let inputs: Vec<InputEvent> = serde_json::from_value(bad).unwrap();
            assert!(input_timeline(&inputs, 10).is_err());
        }
    }

    #[test]
    fn game_tests_simulate_input_and_record_runtime_errors() {
        let f = Fixture::new();
        fs::write(f.root.join("neolove.toml"), "[project]\nkind = \"2d\"\nlanguage = \"luau\"\n").unwrap();
        fs::write(
            f.root.join("main.luau"),
            "local player = ecs.newEntity(\"Player\", nil, 0, 0)\nplayer.jumps = 0\nlocal frames = 0\necs.addSystem({ update = function(self, dt)\n  frames += 1\n  if input.isKeyDown(\"right\") then player.x += 1 end\n  if input.isKeyPressed(\"space\") then player.jumps += 1 end\n  if frames == 20 then error(\"boom\") end\nend })\n",
        )
        .unwrap();
        let report_path = f.root.join("report.json");
        let inputs: Vec<InputEvent> = serde_json::from_value(json!([
            {"frame":0,"action":"key_down","key":"right"},
            {"frame":5,"action":"key_up","key":"right"},
            {"frame":8,"action":"key_press","key":"space"}
        ]))
        .unwrap();
        render_job(CaptureJob {
            root: f.root.clone(),
            scene: None,
            mode: "game".into(),
            width: 32,
            height: 32,
            frames: 30,
            dt: 1. / 60.,
            image: f.root.join("frame.png"),
            report: report_path.clone(),
            inputs,
            test: true,
        })
        .unwrap();
        let report: Json = serde_json::from_slice(&fs::read(report_path).unwrap()).unwrap();
        assert_eq!(report["frames_run"], 20);
        assert!(report["runtime_error"]["message"].as_str().unwrap().contains("boom"));
        let results = evaluate_checks(&report, &[
            json!({"entity":"Player","field":"x","equals":5}),
            json!({"entity":"Player","field":"jumps","equals":1}),
        ]);
        assert!(results.iter().all(|r| r["ok"] == true), "{results:?}");
    }

    #[test]
    fn test_checks_read_entities_fields_and_logs() {
        let report = json!({
            "entities":[{"id":2,"name":"Player","x":120.0,"y":5.0,"enabled":true,
                "fields":[["score","3"],["state","\"running\""]],
                "components":[{"name":"script:scripts/health.luau","fields":[["hp","90"]]}]}],
            "logs":[{"level":"info","message":"Game over"}]
        });
        let results = evaluate_checks(&report, &[
            json!({"entity":"Player","field":"x","greater_than":100}),
            json!({"entity":2,"field":"score","equals":3}),
            json!({"entity":"Player","field":"state","equals":"running"}),
            json!({"entity":"Player","field":"health.hp","at_least":90}),
            json!({"log_contains":"Game over"}),
            json!({"entity":"Enemy","exists":false}),
            json!({"entity":"Player","field":"y","less_than":1}),
            json!({"entity":"Player","field":"missing","equals":1}),
            json!({"log_absent":"over"}),
        ]);
        let ok: Vec<bool> = results.iter().map(|r| r["ok"] == true).collect();
        assert_eq!(ok, [true, true, true, true, true, true, false, false, false]);
        assert!(results[7]["message"].as_str().unwrap().contains("score"));
    }

    #[test]
    fn native_app_form_tools_edit_validate_and_add_handlers() {
        let mut f = Fixture::new();
        crate::create_project_at(
            &f.root.join("app"),
            "App",
            crate::ProjectKind::Native,
            crate::ProjectLanguage::Luau,
            false,
        )
        .unwrap();
        let info = f.call("project_info", json!({"project":"app"}));
        assert_eq!(info["kind"], "native");
        assert_eq!(info["form"], "forms/main.form.json");
        let read = f.call("read_form", json!({"project":"app"}));
        assert_eq!(read["form"]["controls"].as_array().unwrap().len(), 4);
        let edited = f.call(
            "edit_form",
            json!({"project":"app","expected_revision":read["revision"],"operations":[
                {"op":"set_form","fields":{"title":"Edited","width":800}},
                {"op":"add_control","control":{"kind":"checkbox","x":24,"y":140,"text":"Remember me"}},
                {"op":"set_control","name":"helloButton","fields":{"text":"Greet"}},
                {"op":"remove_control","name":"greeting"}
            ]}),
        );
        assert_eq!(edited["added"], json!(["checkBox1"]));
        let form = f.call("read_form", json!({"project":"app"}));
        assert_eq!(form["form"]["title"], "Edited");
        assert_eq!(form["form"]["controls"][1]["text"], "Greet");
        // Invalid batches leave the file untouched.
        let duplicate = f.result(
            "edit_form",
            json!({"project":"app","expected_revision":form["revision"],"operations":[
                {"op":"add_control","control":{"kind":"button","name":"nameBox"}}
            ]}),
        );
        assert_eq!(duplicate["isError"], true);
        let bad_field = f.result(
            "edit_form",
            json!({"project":"app","expected_revision":form["revision"],"operations":[
                {"op":"set_control","name":"nameBox","fields":{"colour":"red"}}
            ]}),
        );
        assert_eq!(bad_field["isError"], true);
        assert_eq!(f.call("read_form", json!({"project":"app"}))["revision"], form["revision"]);
        let handler = f.call("add_event_handler", json!({"project":"app","control":"checkBox1"}));
        assert_eq!(handler["event"], "click");
        assert_eq!(handler["added"], true);
        let script = fs::read_to_string(f.root.join("app/main.luau")).unwrap();
        assert!(script.contains("forms.on(\"checkBox1\", \"click\""));
        assert!(f.result("add_event_handler", json!({"project":"app","control":"missing"}))["isError"] == true);
    }

    #[test]
    fn native_scene_edit_prefab_and_reference_workflow() {
        let mut f = Fixture::new();
        let created = f.call(
            "create_scene",
            json!({"scene":"levels/main.neoscene","name":"MCP scene"}),
        );
        let edited=f.call("edit_scene",json!({"scene":"levels/main.neoscene","expected_revision":created["revision"],"operations":[
            {"op":"create_entity","alias":"player","name":"Player","fields":{"x":20,"y":10,"size_x":40,"size_y":30}},
            {"op":"add_component","entity":"player","core":"Rect2D","properties":{"color":[255,0,0,255]}},
            {"op":"create_entity","alias":"child","name":"Child","parent":"player"}
        ]}));
        let player = edited["aliases"]["player"].as_u64().unwrap();
        let child = edited["aliases"]["child"].as_u64().unwrap();
        assert_eq!(edited["entity_count"], 2);
        let bytes = fs::read(f.root.join("levels/main.neoscene")).unwrap();
        assert!(bytes.starts_with(b"NEOLSCN1"));
        let scene = Scene::load(&f.root.join("levels/main.neoscene")).unwrap();
        assert_eq!(scene.entity(child).unwrap().parent, Some(player));
        assert_eq!(scene.entity(player).unwrap().x, 20.);
        let prefab=f.call("create_prefab",json!({"scene":"levels/main.neoscene","entity":player,"path":"prefabs/player.neoprefab"}));
        assert_eq!(prefab["entity_count"], 2);
        assert!(
            fs::read(f.root.join("prefabs/player.neoprefab"))
                .unwrap()
                .starts_with(b"NEOLPFB1")
        );
        let inserted=f.call("instantiate_prefab",json!({"scene":"levels/main.neoscene","prefab":"prefabs/player.neoprefab","expected_revision":edited["revision"],"fields":{"x":90}}));
        let new_id = inserted["entity"].as_u64().unwrap();
        assert_ne!(new_id, player);
        let scene = Scene::load(&f.root.join("levels/main.neoscene")).unwrap();
        assert_eq!(scene.entities.len(), 4);
        assert_eq!(scene.entity(new_id).unwrap().x, 90.);
        assert_eq!(
            scene.entity(new_id).unwrap().prefab_source.as_deref(),
            Some("prefabs/player.neoprefab")
        );
        assert_eq!(scene.children_of(Some(new_id)).len(), 1);
        let result=f.call("edit_scene",json!({"scene":"levels/main.neoscene","expected_revision":inserted["revision"],"operations":[{"op":"remove_component","entity":player,"component_index":0},{"op":"delete_entity","entity":new_id}]}));
        assert_eq!(result["entity_count"], 2);
        assert!(
            Scene::load(&f.root.join("levels/main.neoscene"))
                .unwrap()
                .entity(player)
                .unwrap()
                .components
                .is_empty()
        );
    }

    #[test]
    fn scene_errors_roll_back_and_stale_revisions_never_clobber() {
        let mut f = Fixture::new();
        let created = f.call("create_scene", json!({"scene":"scene.neoscene"}));
        let before = fs::read(f.root.join("scene.neoscene")).unwrap();
        for operations in [
            json!([{"op":"create_entity","alias":"a"},{"op":"create_entity","parent":"a","alias":"b"},{"op":"reparent","entity":"a","parent":"b"}]),
            json!([{"op":"create_entity","alias":"a"},{"op":"add_component","entity":"a","core":"NotAComponent"}]),
            json!([{"op":"create_entity","alias":"a"},{"op":"set_entity","entity":"a","fields":{"x":"invalid"}}]),
            json!([{"op":"create_entity","alias":"a"},{"op":"delete_entity","entity":"a","recursive":"false"}]),
        ] {
            let result=f.result("edit_scene",json!({"scene":"scene.neoscene","expected_revision":created["revision"],"operations":operations}));
            assert_eq!(result["isError"], true, "{result}");
            assert_eq!(fs::read(f.root.join("scene.neoscene")).unwrap(), before);
        }
        let edited=f.call("edit_scene",json!({"scene":"scene.neoscene","expected_revision":created["revision"],"operations":[{"op":"create_entity","name":"Kept"}]}));
        let result=f.result("edit_scene",json!({"scene":"scene.neoscene","expected_revision":created["revision"],"operations":[{"op":"create_entity","name":"Lost"}]}));
        assert_eq!(result["isError"], true);
        let read = f.call("read_scene", json!({"scene":"scene.neoscene"}));
        assert_eq!(read["revision"], edited["revision"]);
        assert_eq!(read["scene"]["entities"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn project_files_imports_subprojects_and_scoped_paths() {
        let mut f = Fixture::new();
        fs::create_dir_all(f.root.join("game")).unwrap();
        let write = f.call(
            "write_file",
            json!({"project":"game","path":"scripts/main.luau","text":"return 42"}),
        );
        assert!(f.root.join("game/scripts/main.luau").is_file());
        assert_eq!(
            f.result(
                "write_file",
                json!({"project":"game","path":"scripts/main.luau","text":"stale"})
            )["isError"],
            true
        );
        f.call("write_file",json!({"project":"game","path":"scripts/main.luau","text":"return 43","expected_revision":write["revision"]}));
        assert_eq!(
            f.call(
                "read_file",
                json!({"project":"game","path":"scripts/main.luau"})
            )["text"],
            "return 43"
        );
        for path in ["../escape.txt", "/tmp/escape.txt"] {
            assert_eq!(
                f.result("write_file", json!({"path":path,"text":"bad"}))["isError"],
                true
            );
        }
        let source = f.root.join("import_source");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("asset.bin"), [0, 255, 128]).unwrap();
        let imported = f.call(
            "import_asset",
            json!({"source":source,"destination":"game/assets"}),
        );
        assert_eq!(imported["files"], 1);
        assert_eq!(
            fs::read(f.root.join("game/assets/asset.bin")).unwrap(),
            vec![0, 255, 128]
        );
        assert_eq!(
            f.result(
                "import_asset",
                json!({"source":f.root.join("import_source"),"destination":"import_source/nested"})
            )["isError"],
            true
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(std::env::temp_dir(), f.root.join("outside")).unwrap();
            assert_eq!(
                f.result(
                    "write_file",
                    json!({"path":"outside/escape.txt","text":"bad"})
                )["isError"],
                true
            );
            std::os::unix::fs::symlink(&source, f.root.join("inside")).unwrap();
            assert_eq!(
                f.result(
                    "import_asset",
                    json!({"source":source,"destination":"inside/nested"})
                )["isError"],
                true
            );
        }
    }

    #[test]
    fn docs_resources_modern_and_legacy_protocol() {
        let mut f = Fixture::new();
        assert!(
            !f.call("read_docs", json!({}))["pages"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        assert!(
            f.call(
                "read_docs",
                json!({"page":"programming-languages","line_count":20})
            )["text"]
                .as_str()
                .unwrap()
                .contains("NeoLOVE")
        );
        assert!(
            !f.call("search_docs", json!({"query":"newEntity"}))["matches"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let modern = json!({"io.modelcontextprotocol/protocolVersion":MODERN,"io.modelcontextprotocol/clientCapabilities":{}});
        for method in [
            "server/discover",
            "tools/list",
            "resources/list",
            "resources/templates/list",
        ] {
            let response=f.server.handle(json!({"jsonrpc":"2.0","id":"modern","method":method,"params":{"_meta":modern}})).unwrap();
            assert!(response.get("error").is_none(), "{response}");
            assert_eq!(response["result"]["resultType"], "complete");
            assert!(response["result"]["ttlMs"].is_number());
        }
        let response=f.server.handle(json!({"jsonrpc":"2.0","id":11,"method":"resources/read","params":{"uri":"neolove://docs/api/typescript","_meta":modern}})).unwrap();
        assert!(
            response["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Entity")
        );
        let invalid=f.server.handle(json!({"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"does_not_exist"}})).unwrap();
        assert_eq!(invalid["error"]["code"], -32602);
        let invalid=f.server.handle(json!({"jsonrpc":"2.0","id":13,"method":"tools/list","params":{"_meta":{"io.modelcontextprotocol/protocolVersion":"2099-01-01"}}})).unwrap();
        assert_eq!(invalid["error"]["code"], -32022);
        assert!(
            f.server
                .handle(json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                .is_none()
        );
    }

    #[test]
    fn screenshot_uses_real_runtime_pixels() {
        let f = Fixture::new();
        let mut scene = Scene::from_prefab("Preview", Vec::new());
        scene.background = [120, 80, 40, 128];
        let mut entity = scene.add_entity("Red", 8., 8.);
        entity.size_x = 16.;
        entity.size_y = 16.;
        let mut component = Component::core("Rect2D");
        set_properties(&mut component, &json!({"color":[255,0,0,255]})).unwrap();
        entity.components.push(component);
        scene.replace_entity(entity.id, entity);
        scene.save(&f.root.join("scene.neoscene")).unwrap();
        let image = f.root.join("preview.png");
        let report = f.root.join("report.json");
        render_job(CaptureJob {
            root: f.root.clone(),
            scene: Some("scene.neoscene".into()),
            mode: "scene".into(),
            width: 32,
            height: 32,
            frames: 4,
            dt: 1. / 60.,
            image: image.clone(),
            report: report.clone(),
            inputs: Vec::new(),
            test: false,
        })
        .unwrap();
        let pixels = image::open(image).unwrap().to_rgba8();
        assert_eq!(pixels.dimensions(), (32, 32));
        assert_eq!(pixels.get_pixel(16, 16).0, [255, 0, 0, 255]);
        for (actual, expected) in pixels.get_pixel(0, 0).0.into_iter().zip([120, 80, 40, 255]) {
            assert!((actual as i16 - expected).abs() <= 1);
        }
        let report: Json = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
        assert!(
            report["entities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entity| entity["name"] == "Red")
        );
    }
}
