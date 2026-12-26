use mlua::{
    Compiler, Function, Lua, MultiValue, RegistryKey, Table, TextRequirer, Thread, ThreadStatus,
    Value,
};
use rapier2d::prelude::{
    CCDSolver, ColliderBuilder, ColliderHandle, ColliderSet, DefaultBroadPhase,
    GenericJointBuilder, ImpulseJointHandle, ImpulseJointSet, IntegrationParameters, IslandManager,
    JointAxesMask, JointAxis, MultibodyJointSet, NarrowPhase, PhysicsPipeline, RigidBodyBuilder,
    RigidBodyHandle, RigidBodySet, RopeJointBuilder, nalgebra, point, vector,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
#[cfg(target_os = "emscripten")]
use std::ffi::{CString, c_char};
use std::fs;
use std::hash::{Hash, Hasher};
use std::num::NonZeroUsize;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
#[cfg(target_os = "emscripten")]
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::hierarchy;
use crate::lua_error::{describe_lua_error, protect_lua_call, protect_lua_call_with};
use crate::platform::{
    Antialiasing, Color as PlatformColor, SharedPlatformState, WindowState, lock_platform_state,
    new_shared_platform_state,
};
use crate::renderer::{SharedRenderState, new_shared_render_state};

mod component_queries;
#[cfg(test)]
mod gameplay_tests;
mod physics2d;

pub struct Runtime {
    /// Authored Scene View uses the real component/render pipeline, with game
    /// behaviour and physics paused and navigation owned by the editor.
    editor_preview: bool,
    editor_hud_layout: bool,
    editor_camera_3d: Option<crate::render3d::Camera3D>,
    editor_camera_2d: Option<crate::renderer::Vec2>,
    #[cfg(all(
        feature = "scripting",
        not(target_arch = "wasm32"),
        not(target_os = "android")
    ))]
    script_runtime: Option<crate::script_runtime::ProjectRuntime>,
    /// Runtimes of other languages, started when a plugin's script needs one.
    #[cfg(all(
        feature = "scripting",
        not(target_arch = "wasm32"),
        not(target_os = "android")
    ))]
    other_runtimes: Rc<RefCell<Vec<Rc<crate::script_runtime::ProjectRuntime>>>>,
    /// Seconds the game has run, which shaders read as `time`.
    shader_time: f64,
    /// The project's Rust/C/C++ library (`native/`), built on first use. Web
    /// exports link it into the engine instead.
    #[cfg(all(
        any(feature = "scripting", target_arch = "wasm32"),
        not(target_os = "android")
    ))]
    native_modules: Option<Rc<crate::native_module::NativeModules>>,
    viewport_scene: Option<String>,
    viewport_depth: usize,
    entities: Rc<RefCell<hierarchy::EntityMap>>,
    entity_listeners: Rc<RefCell<HashMap<u64, EntityListener>>>,
    next_entity_listener_id: Rc<RefCell<u64>>,
    hovered_entity_ids: Rc<RefCell<HashSet<usize>>>,
    entity_hover_initialized: Rc<Cell<bool>>,
    systems: Rc<RefCell<Vec<RegistryKey>>>,
    pending_component_awakes: Rc<RefCell<Vec<PendingComponentAwake>>>,
    environment: PathBuf,
    data_root: PathBuf,
    lua: Lua,
    #[cfg(not(neolove_2d))]
    mesh_renderer_update: Option<Function>,
    #[cfg(not(neolove_2d))]
    static_mesh_cache: crate::core::static_mesh_cache::StaticMeshCache,
    drawable_updates: Option<crate::core::drawables::DrawableUpdates>,
    /// The `update` functions of 2D bodies and colliders.
    idle_updates: Vec<Function>,
    physics_access: Option<PhysicsAccess>,
    /// The entities of the last physics step, sorted by id.
    physics_infos: Vec<EntityPhysicsInfo>,
    /// Kept for its capacity.
    cached_commands: Vec<crate::renderer::DrawCommand>,
    drawables: crate::core::drawables::Drawables,
    /// Set once any entity asks for `clip_children`.
    clipping_used: bool,
    /// Every entity in last frame's draw order.
    entity_order: Vec<hierarchy::EntityId>,
    entity_max: usize,
    exit_requested: Rc<RefCell<bool>>,
    exit_reason: Rc<RefCell<Option<String>>>,
    physics_world: physics2d::SharedPhysicsWorld,
    physics_signature: u64,
    /// Cheap no-physics guard. Once set it intentionally stays set; the full
    /// marker scan remains authoritative after a project has used physics.
    physics_ever_registered: Rc<Cell<bool>>,
    platform: SharedPlatformState,
    render_state: SharedRenderState,
    root_table: Option<Table>,
    mouse_table_key: Option<RegistryKey>,
    window_table_key: Option<RegistryKey>,
    app_table_key: Option<RegistryKey>,
    max_fps_state: Rc<RefCell<Option<f32>>>,
    show_fps_state: Rc<RefCell<Option<bool>>>,
    async_tasks: Rc<RefCell<Vec<AsyncTask>>>,
    async_cancelled: Rc<RefCell<HashSet<u64>>>,
    next_async_id: Rc<Cell<u64>>,
    /// Optional sink that mirrors `print`/error output to an external observer
    /// (the editor's live logger window). `None` for a normal standalone run.
    log_sink: Rc<RefCell<Option<std::sync::mpsc::Sender<RuntimeLogLine>>>>,
}

struct ViewportScene {
    owner: usize,
    path: String,
    runtime: Runtime,
    renderer: crate::renderer::SoftwareRenderer,
    image: crate::assets::ImageHandle,
    rendered: bool,
}

impl mlua::UserData for ViewportScene {}

struct PendingComponentAwake {
    entity: Table,
    component: Table,
}

/// A single line of runtime output, forwarded to the editor's logger window.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct RuntimeLogLine {
    pub level: String,
    pub message: String,
    #[serde(default)]
    pub entity_id: Option<usize>,
    #[serde(default)]
    pub component_index: Option<usize>,
    #[serde(default)]
    pub component: Option<String>,
    #[serde(default)]
    pub property: Option<String>,
    #[serde(default)]
    pub asset: Option<String>,
    #[serde(default)]
    pub script: Option<String>,
    #[serde(default)]
    pub line: Option<u32>,
}

/// A flattened, serializable view of one live entity, sent to the editor's
/// logger window so it can show the running scene's hierarchy and inspector.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct EntitySnapshot {
    pub id: usize,
    /// Stable authored scene id carried by editor-generated 3D scene loaders.
    /// Runtime allocation ids are deliberately separate because deletion,
    /// inactive entities, prefabs, and scripts can change allocation order.
    #[serde(default)]
    pub source_id: Option<u64>,
    pub name: String,
    pub parent: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale: f32,
    pub enabled: bool,
    /// Every public field on the live entity table, excluding hierarchy and
    /// component containers which have dedicated snapshot representations.
    #[serde(default)]
    pub fields: Vec<(String, String)>,
    pub components: Vec<ComponentSnapshot>,
}

/// One component on a snapshotted entity, with its public fields
/// pre-stringified for display.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ComponentSnapshot {
    pub name: String,
    /// Stable authored component slot for editor-generated 3D scenes.
    #[serde(default)]
    pub source_index: Option<usize>,
    /// Exact authored component identity (`core:<name>` or `script:<path>`).
    #[serde(default)]
    pub source_key: Option<String>,
    pub fields: Vec<(String, String)>,
}

#[derive(Clone)]
struct AsyncTask {
    id: u64,
    thread: Thread,
    handle: Table,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum EntityListenEvent {
    LeftClick,
    RightClick,
    MiddleClick,
    ScrollUp,
    ScrollDown,
    MouseEntered,
    MouseExited,
}

impl EntityListenEvent {
    fn from_name(raw: &str) -> Option<Self> {
        match raw
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .map(|ch| ch.to_ascii_lowercase())
            .collect::<String>()
            .as_str()
        {
            "leftclick" | "leftmouse" | "leftbutton" | "left" | "lmb" => Some(Self::LeftClick),
            "rightclick" | "rightmouse" | "rightbutton" | "right" | "rmb" => Some(Self::RightClick),
            "middleclick" | "middlemouse" | "middlebutton" | "middle" | "mmb" | "wheelclick" => {
                Some(Self::MiddleClick)
            }
            "scrollup" | "wheelup" => Some(Self::ScrollUp),
            "scrolldown" | "wheeldown" => Some(Self::ScrollDown),
            "mouseenter" | "mouseentered" | "mouseover" | "hoverenter" | "entered" | "enter" => {
                Some(Self::MouseEntered)
            }
            "mouseexit" | "mouseexited" | "mouseleave" | "mouseleft" | "hoverexit"
            | "hoverleave" | "exited" | "exit" => Some(Self::MouseExited),
            _ => None,
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::LeftClick => "leftClick",
            Self::RightClick => "rightClick",
            Self::MiddleClick => "middleClick",
            Self::ScrollUp => "scrollUp",
            Self::ScrollDown => "scrollDown",
            Self::MouseEntered => "mouseEntered",
            Self::MouseExited => "mouseExited",
        }
    }

    fn is_hover_edge(self) -> bool {
        matches!(self, Self::MouseEntered | Self::MouseExited)
    }

    fn button(self) -> Option<&'static str> {
        match self {
            Self::LeftClick => Some("left"),
            Self::RightClick => Some("right"),
            Self::MiddleClick => Some("middle"),
            Self::ScrollUp | Self::ScrollDown | Self::MouseEntered | Self::MouseExited => None,
        }
    }
}

struct EntityListener {
    entity_id: usize,
    event: EntityListenEvent,
    callback: RegistryKey,
    connected: Rc<Cell<bool>>,
}

fn color4_table(lua: &Lua, r: u8, g: u8, b: u8, a: u8) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("r", r)?;
    t.set("g", g)?;
    t.set("b", b)?;
    t.set("a", a)?;
    Ok(t)
}

fn table_color_channel(table: &Table, primary: &str, legacy: &str, default: f32) -> f32 {
    table
        .raw_get::<f32>(primary)
        .or_else(|_| table.raw_get::<f32>(legacy))
        .unwrap_or(default)
}

fn table_to_platform_color(table: &Table) -> PlatformColor {
    let r = table_color_channel(table, "r", "R", 255.0);
    let g = table_color_channel(table, "g", "G", 255.0);
    let b = table_color_channel(table, "b", "B", 255.0);
    let a = table_color_channel(table, "a", "A", 255.0);
    PlatformColor::rgba(
        r.clamp(0.0, 255.0) as u8,
        g.clamp(0.0, 255.0) as u8,
        b.clamp(0.0, 255.0) as u8,
        a.clamp(0.0, 255.0) as u8,
    )
}

fn deep_copy_table(lua: &Lua, table: &Table) -> mlua::Result<Table> {
    let mut seen = HashMap::<usize, Table>::new();
    deep_copy_table_inner(lua, table, &mut seen)
}

fn deep_copy_table_inner(
    lua: &Lua,
    table: &Table,
    seen: &mut HashMap<usize, Table>,
) -> mlua::Result<Table> {
    let identity = table.to_pointer() as usize;
    if let Some(existing) = seen.get(&identity) {
        return Ok(existing.clone());
    }

    let copy = lua.create_table()?;
    seen.insert(identity, copy.clone());
    for pair in table.pairs::<Value, Value>() {
        let (key, value) = pair?;
        let copied_value = match value {
            Value::Table(t) => Value::Table(deep_copy_table_inner(lua, &t, seen)?),
            other => other,
        };
        copy.set(key, copied_value)?;
    }
    Ok(copy)
}

fn disconnect_entity_listener(
    lua: &Lua,
    listeners: &Rc<RefCell<HashMap<u64, EntityListener>>>,
    listener_id: u64,
) -> mlua::Result<bool> {
    let removed = listeners.borrow_mut().remove(&listener_id);
    let Some(listener) = removed else {
        return Ok(false);
    };
    listener.connected.set(false);
    lua.remove_registry_value(listener.callback)?;
    Ok(true)
}

fn disconnect_entity_listeners_for_entities(
    lua: &Lua,
    listeners: &Rc<RefCell<HashMap<u64, EntityListener>>>,
    entity_ids: &[usize],
) -> mlua::Result<()> {
    if entity_ids.is_empty() {
        return Ok(());
    }

    let entity_ids: HashSet<usize> = entity_ids.iter().copied().collect();
    let listener_ids: Vec<u64> = {
        let listeners = listeners.borrow();
        listeners
            .iter()
            .filter_map(|(listener_id, listener)| {
                entity_ids
                    .contains(&listener.entity_id)
                    .then_some(*listener_id)
            })
            .collect()
    };

    for listener_id in listener_ids {
        let _ = disconnect_entity_listener(lua, listeners, listener_id)?;
    }

    Ok(())
}

/// Runs component destroy hooks for an entity tree collected parent-first
/// (`tree[0]` is the root). Hooks run children-first, last component first,
/// exactly as RemoveComponent runs them, so engine components unregister
/// colliders, triggers, audio voices and so on. A failing hook does not stop
/// the others; the first error is returned for the caller to raise once the
/// deletion has finished.
fn run_entity_tree_destroy_hooks(tree: &[Table]) -> mlua::Result<Option<mlua::Error>> {
    // Entities whose hooks are already running (a hook deleted an ancestor)
    // are skipped, so each hook runs at most once.
    let tree = tree
        .iter()
        .filter(|entity| {
            !entity
                .raw_get::<bool>("__neolove_deleting")
                .unwrap_or(false)
        })
        .cloned()
        .collect::<Vec<_>>();
    for current in &tree {
        current.raw_set("__neolove_deleting", true)?;
    }
    let mut first_error: Option<mlua::Error> = None;
    for current in tree.iter().rev() {
        let Ok(components) = current.get::<Table>("components") else {
            continue;
        };
        let components = components
            .sequence_values::<Table>()
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        for component in components.iter().rev() {
            let hook = component
                .get::<Function>("destroy")
                .map(|hook| ("destroy", hook))
                .or_else(|_| {
                    component
                        .get::<Function>("onDestroy")
                        .map(|hook| ("onDestroy", hook))
                });
            if let Ok((hook_name, hook)) = hook {
                let component_name = describe_component_name(component, Some(current));
                if let Err(error) = protect_lua_call(
                    &format!("running component {hook_name} callback ({component_name})"),
                    || hook.call::<()>((current, component)),
                ) {
                    first_error.get_or_insert(error);
                }
            }
            component.set("entity", Value::Nil)?;
        }
    }
    Ok(first_error)
}

/// Collects an entity and its descendants, parent-first.
fn collect_entity_tree(root: &Table) -> Vec<Table> {
    let mut tree = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(current) = stack.pop() {
        if let Ok(children) = current.get::<Table>("children") {
            for child in children.sequence_values::<Table>().filter_map(Result::ok) {
                stack.push(child);
            }
        }
        tree.push(current);
    }
    tree
}

fn clear_scene_entities(
    lua: &Lua,
    entities: &Rc<RefCell<hierarchy::EntityMap>>,
    entity_listeners: &Rc<RefCell<HashMap<u64, EntityListener>>>,
    pending_component_awakes: &Rc<RefCell<Vec<PendingComponentAwake>>>,
    hovered_entity_ids: &Rc<RefCell<HashSet<usize>>>,
    entity_hover_initialized: &Rc<Cell<bool>>,
    root_table: &Table,
) -> mlua::Result<Option<mlua::Error>> {
    // Run destroy hooks for every entity under the root before the registry
    // forgets them, so a scene switch releases the same resources deleteEntity does.
    // Hooks can create more entities, which have to go too. The limit is for
    // hooks that always do.
    let mut first_error = None;
    for _ in 0..4 {
        let mut tree = Vec::new();
        if let Ok(children) = root_table.get::<Table>("children") {
            for child in children.sequence_values::<Table>().filter_map(Result::ok) {
                tree.extend(collect_entity_tree(&child));
            }
        }
        tree.retain(|entity| !entity.raw_get("__neolove_deleting").unwrap_or(false));
        if tree.is_empty() {
            break;
        }
        let error = run_entity_tree_destroy_hooks(&tree)?;
        first_error = first_error.or(error);
    }

    let ids_to_remove: Vec<usize> = {
        let entities = entities.try_borrow().map_err(|_| {
            mlua::Error::external("cannot clear scene while the entity registry is being changed")
        })?;
        entities.keys().copied().filter(|id| *id != 0).collect()
    };
    let removed_ids: HashSet<usize> = ids_to_remove.iter().copied().collect();

    {
        let mut entities = entities.try_borrow_mut().map_err(|_| {
            mlua::Error::external("cannot clear scene while the entity registry is being read")
        })?;
        for id in &ids_to_remove {
            entities.remove(id);
        }
    }

    disconnect_entity_listeners_for_entities(lua, entity_listeners, &ids_to_remove)?;

    pending_component_awakes.borrow_mut().retain(|pending| {
        pending
            .entity
            .get::<usize>("id")
            .is_ok_and(|id| !removed_ids.contains(&id))
    });
    hovered_entity_ids.borrow_mut().clear();
    entity_hover_initialized.set(false);
    root_table.set("children", lua.create_table()?)?;

    Ok(first_error)
}

fn create_entity_listener_connection(
    lua: &Lua,
    listeners: Rc<RefCell<HashMap<u64, EntityListener>>>,
    listener_id: u64,
    connected: Rc<Cell<bool>>,
    registry_lua: Lua,
) -> mlua::Result<Table> {
    let connection = lua.create_table()?;

    let disconnect_listeners = listeners.clone();
    let disconnect_connected = connected.clone();
    let disconnect_registry_lua = registry_lua;
    let disconnect = lua.create_function(move |_lua, _self: Table| {
        let removed = disconnect_entity_listener(
            &disconnect_registry_lua,
            &disconnect_listeners,
            listener_id,
        )?;
        if removed {
            disconnect_connected.set(false);
        }
        Ok(removed)
    })?;
    connection.set("Disconnect", disconnect.clone())?;
    connection.set("disconnect", disconnect)?;

    let connected_reader = connected;
    let is_connected = lua.create_function(move |_lua, _self: Table| Ok(connected_reader.get()))?;
    connection.set("IsConnected", is_connected.clone())?;
    connection.set("isConnected", is_connected)?;

    Ok(connection)
}

fn create_entity_listener_event(
    lua: &Lua,
    event: EntityListenEvent,
    mouse_x: f32,
    mouse_y: f32,
    local_x: f32,
    local_y: f32,
    wheel_x: f32,
    wheel_y: f32,
) -> mlua::Result<Table> {
    let payload = lua.create_table()?;
    payload.set("kind", event.kind())?;
    payload.set("type", event.kind())?;
    payload.set("x", mouse_x)?;
    payload.set("y", mouse_y)?;
    payload.set("mouseX", mouse_x)?;
    payload.set("mouseY", mouse_y)?;
    payload.set("localX", local_x)?;
    payload.set("localY", local_y)?;
    payload.set("local_x", local_x)?;
    payload.set("local_y", local_y)?;
    payload.set("wheelX", wheel_x)?;
    payload.set("wheelY", wheel_y)?;

    match event.button() {
        Some(button) => payload.set("button", button)?,
        None => payload.set("button", Value::Nil)?,
    }

    let amount = match event {
        EntityListenEvent::ScrollUp => wheel_y.max(0.0),
        EntityListenEvent::ScrollDown => (-wheel_y).max(0.0),
        EntityListenEvent::LeftClick
        | EntityListenEvent::RightClick
        | EntityListenEvent::MiddleClick
        | EntityListenEvent::MouseEntered
        | EntityListenEvent::MouseExited => 0.0,
    };
    payload.set("amount", amount)?;

    Ok(payload)
}

fn describe_component_name(component: &Table, entity: Option<&Table>) -> String {
    let component_name = component
        .get::<String>("__neolove_component")
        .ok()
        .or_else(|| component.get::<String>("name").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());
    let entity_name = entity
        .and_then(|entity| entity.get::<String>("name").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty());

    // A script from a scene knows its file. An entity can have the same script
    // twice, so say which one, and which references it is missing.
    if component_name.is_none()
        && let Ok(script) = component.raw_get::<String>("__neolove_script")
        && let Some(entity_name) = &entity_name
    {
        let mut description = format!("script '{script}' on entity '{entity_name}'");
        if let Some(components) =
            entity.and_then(|entity| entity.raw_get::<Table>("components").ok())
        {
            let count = components.raw_len();
            let place = (1..=count).find(|&index| {
                components
                    .raw_get::<Table>(index)
                    .is_ok_and(|other| other == *component)
            });
            if let Some(place) = place {
                description.push_str(&format!(", component {place} of {count}"));
            }
        }
        let empty = component
            .raw_get::<String>("__neolove_empty_references")
            .unwrap_or_default();
        for name in empty.lines() {
            if matches!(component.get::<Value>(name), Ok(Value::Nil)) {
                description.push_str(&format!(
                    "; nothing is assigned to its '{name}' in the Inspector"
                ));
            }
        }
        return description;
    }

    match (component_name, entity_name) {
        (Some(component), Some(entity)) => {
            format!("component '{component}' on entity '{entity}'")
        }
        (Some(component), None) => format!("component '{component}'"),
        (None, Some(entity)) => format!("anonymous component on entity '{entity}'"),
        (None, None) => "anonymous component".to_string(),
    }
}

/// Best-effort source location (`file:line`) for a component table.
///
/// Component tables don't record where they were authored, but any Luau
/// function they define does. We inspect the component's fields for a function
/// and read its debug info, preferring `update` itself when present, otherwise
/// falling back to the first function we find (a sibling callback that lives in
/// the same source file). Luau debug info only tracks line numbers, not
/// columns, so no character offset is available.
fn describe_component_source(component: &Table) -> Option<String> {
    fn format_info(func: &Function) -> Option<String> {
        let info = func.info();
        if info.what != "Lua" {
            // C functions (engine built-ins) have no useful source location.
            return None;
        }
        let source = info.short_src.or_else(|| {
            info.source
                .map(|s| s.trim_start_matches(['@', '=']).to_string())
        })?;
        let source = source.trim();
        if source.is_empty() {
            return None;
        }
        Some(match info.line_defined {
            Some(line) => format!("{source}:{line}"),
            None => source.to_string(),
        })
    }

    if let Ok(Value::Function(update)) = component.get::<Value>("update") {
        if let Some(location) = format_info(&update) {
            return Some(location);
        }
    }

    for pair in component.pairs::<Value, Value>() {
        let Ok((_, Value::Function(func))) = pair else {
            continue;
        };
        if let Some(location) = format_info(&func) {
            return Some(location);
        }
    }

    None
}

/// Whether a component is switched off and has nothing left to do.
fn component_is_off(component: &Table) -> bool {
    crate::core::component_disabled(component)
        && !(component
            .get::<bool>("__neolove_core_component")
            .unwrap_or(false)
            && component
                .get::<String>("__neolove_component")
                .is_ok_and(|name| crate::core::updates_while_disabled(&name)))
}

/// Shared with the Lua state so that prefabs, which attach components without
/// `ecs.addComponent`, can also start the 2D physics.
struct PhysicsEverRegistered(Rc<Cell<bool>>);

pub(crate) fn expect_physics(lua: &Lua) {
    if let Some(registered) = lua.app_data_ref::<PhysicsEverRegistered>() {
        registered.0.set(true);
    }
}

fn component_is_attached_to_entity(entity: &Table, component: &Table) -> bool {
    let Ok(owner) = component.raw_get::<Table>("entity") else {
        return false;
    };
    if owner != entity.clone() {
        return false;
    }
    let Ok(components) = entity.raw_get::<Table>("components") else {
        return false;
    };
    for index in 1..=components.raw_len() {
        if components
            .raw_get::<Table>(index)
            .is_ok_and(|attached| attached == component.clone())
        {
            return true;
        }
    }
    false
}

#[cfg(target_os = "emscripten")]
unsafe extern "C" {
    fn neolove_web_debug_log(message: *const c_char);
}

#[cfg(target_os = "emscripten")]
fn web_debug_log(message: &str) {
    let Ok(message) = CString::new(message) else {
        return;
    };

    unsafe {
        neolove_web_debug_log(message.as_ptr());
    }
}

#[cfg(not(target_os = "emscripten"))]
fn web_debug_log(_message: &str) {}

#[cfg(target_os = "emscripten")]
fn next_web_update_index() -> usize {
    static UPDATE_LOG_COUNT: AtomicUsize = AtomicUsize::new(0);
    UPDATE_LOG_COUNT.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(not(target_os = "emscripten"))]
fn next_web_update_index() -> usize {
    0
}

#[cfg(target_os = "emscripten")]
fn web_update_trace(index: usize) -> Option<usize> {
    // Opt in when debugging startup. Per-component browser console logging
    // is expensive and can keep frame allocations alive in DevTools.
    const WEB_UPDATE_TRACE_LIMIT: usize = 0;
    if index <= WEB_UPDATE_TRACE_LIMIT {
        Some(index)
    } else {
        None
    }
}

#[cfg(not(target_os = "emscripten"))]
fn web_update_trace(_index: usize) -> Option<usize> {
    None
}

fn entity_has_tag(entity: &Table, query: &str) -> mlua::Result<bool> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(false);
    }
    let components: Table = entity.get("components")?;
    for component in components.sequence_values::<Table>() {
        let component = component?;
        if component
            .get::<String>("__neolove_component")
            .is_ok_and(|name| matches!(name.as_str(), "Tag" | "Tag3D"))
            && component.get::<bool>("enabled").unwrap_or(true)
            && component
                .get::<String>("tag")
                .is_ok_and(|tag| tag.trim() == query)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn entity_is_in_layer(entity: &Table, query: i64) -> mlua::Result<bool> {
    let components: Table = entity.get("components")?;
    for component in components.sequence_values::<Table>() {
        let component = component?;
        if component
            .get::<String>("__neolove_component")
            .is_ok_and(|name| matches!(name.as_str(), "Layer" | "Layer3D"))
            && component.get::<bool>("enabled").unwrap_or(true)
            && component.get::<i64>("layer").unwrap_or(0) == query
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn attach_entity_methods(lua: &Lua, entity: &Table) -> mlua::Result<()> {
    let listen = lua.create_function(
        move |lua, (entity, event_name, callback): (Table, String, Function)| {
            let listen_impl: Function = lua
                .globals()
                .get("__neolove_entity_listen_impl")
                .map_err(|_| mlua::Error::external("entity listeners are unavailable"))?;
            listen_impl.call::<Table>((entity, event_name, callback))
        },
    )?;
    entity.set("listen", listen.clone())?;
    entity.set("Listen", listen)?;

    let delete = lua.create_function(move |lua, entity: Table| {
        let ecs: Table = lua.globals().get("ecs")?;
        let delete_entity: Function = ecs.get("deleteEntity")?;
        delete_entity.call::<()>(entity)
    })?;
    entity.set("delete", delete.clone())?;
    entity.set("Delete", delete)?;

    let add_component = lua.create_function(move |lua, (entity, component): (Table, Value)| {
        let ecs: Table = lua.globals().get("ecs")?;
        let add_component: Function = ecs.get("addComponent")?;
        add_component.call::<Value>((entity, component))
    })?;
    entity.set("addComponent", add_component.clone())?;
    entity.set("AddComponent", add_component)?;

    let remove_component = lua.create_function(move |lua, (entity, target): (Table, Value)| {
        let ecs: Table = lua.globals().get("ecs")?;
        let remove_component: Function = ecs.get("removeComponent")?;
        remove_component.call::<bool>((entity, target))
    })?;
    entity.set("removeComponent", remove_component.clone())?;
    entity.set("RemoveComponent", remove_component)?;

    for (name, method) in component_queries::methods(lua)? {
        entity.set(name, method)?;
    }

    let duplicate = lua.create_function(move |lua, (entity, parent): (Table, Option<Table>)| {
        let ecs: Table = lua.globals().get("ecs")?;
        let duplicate_entity: Function = ecs.get("duplicateEntity")?;
        let parent = match parent {
            Some(parent) => parent,
            None => entity
                .get::<Option<Table>>("parent")?
                .unwrap_or(ecs.get::<Table>("root")?),
        };
        duplicate_entity.call::<Table>((entity, parent))
    })?;
    entity.set("duplicate", duplicate.clone())?;
    entity.set("Duplicate", duplicate)?;

    let find_first_child = lua.create_function(move |lua, (entity, name): (Table, String)| {
        let ecs: Table = lua.globals().get("ecs")?;
        let find_first_child: Function = ecs.get("findFirstChild")?;
        find_first_child.call::<Option<Table>>((entity, name))
    })?;
    entity.set("findFirstChild", find_first_child.clone())?;
    entity.set("FindFirstChild", find_first_child)?;

    let has_tag =
        lua.create_function(|_lua, (entity, tag): (Table, String)| entity_has_tag(&entity, &tag))?;
    entity.set("hasTag", has_tag.clone())?;
    entity.set("HasTag", has_tag.clone())?;
    // Compatibility aliases for scenes/scripts authored while these shared
    // metadata components were briefly exposed as 3D-only.
    entity.set("hasTag3D", has_tag.clone())?;
    entity.set("HasTag3D", has_tag)?;

    let is_in_layer = lua.create_function(|_lua, (entity, layer): (Table, i64)| {
        entity_is_in_layer(&entity, layer)
    })?;
    entity.set("isInLayer", is_in_layer.clone())?;
    entity.set("IsInLayer", is_in_layer.clone())?;
    entity.set("isInLayer3D", is_in_layer.clone())?;
    entity.set("IsInLayer3D", is_in_layer)?;

    let get_world_position = lua.create_function(move |lua, entity: Table| {
        let transform: Table = lua.globals().get("transform")?;
        let get_world_position: Function = transform.get("getWorldPosition")?;
        get_world_position.call::<(f32, f32)>(entity)
    })?;
    entity.set("getWorldPosition", get_world_position.clone())?;
    entity.set("GetWorldPosition", get_world_position)?;

    let get_world_rotation = lua.create_function(move |lua, entity: Table| {
        let transform: Table = lua.globals().get("transform")?;
        let get_world_rotation: Function = transform.get("getWorldRotation")?;
        get_world_rotation.call::<f32>(entity)
    })?;
    entity.set("getWorldRotation", get_world_rotation.clone())?;
    entity.set("GetWorldRotation", get_world_rotation)?;

    let get_world_position_3d = lua.create_function(move |lua, entity: Table| {
        let transform: Table = lua.globals().get("transform")?;
        let function: Function = transform.get("getWorldPosition3D")?;
        function.call::<(f32, f32, f32)>(entity)
    })?;
    entity.set("getWorldPosition3D", get_world_position_3d.clone())?;
    entity.set("GetWorldPosition3D", get_world_position_3d)?;

    let get_world_rotation_3d = lua.create_function(move |lua, entity: Table| {
        let transform: Table = lua.globals().get("transform")?;
        let function: Function = transform.get("getWorldRotation3D")?;
        function.call::<(f32, f32, f32)>(entity)
    })?;
    entity.set("getWorldRotation3D", get_world_rotation_3d.clone())?;
    entity.set("GetWorldRotation3D", get_world_rotation_3d)?;

    let is_inside =
        lua.create_function(move |_lua, (entity, world_x, world_y): (Table, f32, f32)| {
            point_hits_entity(&entity, world_x, world_y)
        })?;
    entity.set("isInside", is_inside.clone())?;
    entity.set("IsInside", is_inside)?;
    if crate::pose::finish_entity(lua, entity)? {
        return Ok(());
    }
    let methods = lua.create_table()?;
    for pair in entity.clone().pairs::<String, Value>() {
        let (key, value) = pair?;
        if matches!(value, Value::Function(_)) {
            methods.set(key, true)?;
        }
    }
    entity.raw_set("__neolove_bound_methods", methods)?;

    Ok(())
}

pub(crate) fn attach_component_methods(lua: &Lua, component: &Table) -> mlua::Result<()> {
    let remove = lua.create_function(move |lua, component: Table| {
        let Some(entity) = component.get::<Option<Table>>("entity")? else {
            return Ok(false);
        };
        let ecs: Table = lua.globals().get("ecs")?;
        let remove_component: Function = ecs.get("removeComponent")?;
        remove_component.call::<bool>((entity, component))
    })?;
    component.set("remove", remove.clone())?;
    component.set("Remove", remove)?;

    let get_entity = lua
        .create_function(move |_lua, component: Table| component.get::<Option<Table>>("entity"))?;
    component.set("getEntity", get_entity.clone())?;
    component.set("GetEntity", get_entity)?;
    let methods = lua.create_table()?;
    for key in ["remove", "Remove", "getEntity", "GetEntity"] {
        methods.set(key, true)?;
    }
    if component.raw_get::<String>("__neolove_component").is_ok() {
        for pair in component.clone().pairs::<String, Value>() {
            let (key, value) = pair?;
            if matches!(value, Value::Function(_))
                && !matches!(
                    key.as_str(),
                    "awake" | "update" | "draw" | "destroy" | "onDestroy"
                )
            {
                methods.set(key, true)?;
            }
        }
    }
    component.raw_set("__neolove_bound_methods", methods)?;

    Ok(())
}

pub(crate) fn create_entity_table(
    lua: &Lua,
    name: &str,
    x: f64,
    y: f64,
    parent: Option<Table>,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    table.set("name", name)?;
    table.set("x", x)?;
    table.set("y", y)?;
    table.set("position_z", 0.0)?;
    table.set("rotation", 0.0)?;
    table.set("rotation_x", 0.0)?;
    table.set("rotation_y", 0.0)?;
    table.set("rotation_z", 0.0)?;
    table.set("rotation_pivot", "topleft")?;
    table.set("rotation_pivot_x", Value::Nil)?;
    table.set("rotation_pivot_y", Value::Nil)?;
    table.set("z", 0.0)?;
    table.set("size_x", 32.0)?;
    table.set("size_y", 32.0)?;
    table.set("scale", 1.0)?;
    table.set("scale_x", 1.0)?;
    table.set("scale_y", 1.0)?;
    table.set("scale_z", 1.0)?;
    table.set("anchor_x", 0.0)?;
    table.set("anchor_y", 0.0)?;
    table.set("pivot_x", Value::Nil)?;
    table.set("pivot_y", Value::Nil)?;
    table.set("components", lua.create_table()?)?;
    if let Some(par) = parent {
        table.set("parent", &par)?;
        let children: Table = par.get("children")?;
        children.push(&table)?;
    }
    table.set("children", lua.create_table()?)?;
    attach_entity_methods(lua, &table)?;
    Ok(table)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
            Component::RootDir | Component::Prefix(_) => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn resolve_project_path(root: &Path, input: &str) -> PathBuf {
    let path = PathBuf::from(input);
    let candidate = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    normalize_path(&candidate)
}

fn resolve_existing_softrequire_path(root: &Path, input: &str) -> Result<Option<PathBuf>, String> {
    let path = PathBuf::from(input);
    let candidate = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    let mut resolved = normalize_path(&candidate);
    if resolved.extension().is_none() && !resolved.exists() {
        let with_luau = resolved.with_extension("luau");
        if with_luau.exists() {
            resolved = with_luau;
        } else {
            let with_lua = resolved.with_extension("lua");
            if with_lua.exists() {
                resolved = with_lua;
            }
        }
    }
    if resolved.is_dir() {
        resolved = resolved.join("init.luau");
    }
    if !resolved.exists() {
        return Ok(None);
    }
    let canonical = dunce::canonicalize(&resolved)
        .map_err(|e| format!("failed to resolve softrequire path '{}': {e}", input))?;
    if !crate::fs_module::is_inside(root, &canonical) {
        return Err(format!("softrequire path escapes project root: {}", input));
    }
    Ok(Some(canonical))
}

fn softrequire_source_cache_key(source: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    format!("softrequire:text:{}:{}", source.len(), hasher.finish())
}

fn create_softrequire_sandbox(lua: &Lua, allowed: Option<Table>) -> mlua::Result<Table> {
    let globals = lua.globals();
    let sandbox = lua.create_table()?;
    sandbox.set("_G", sandbox.clone())?;

    for name in [
        "assert",
        "error",
        "getmetatable",
        "ipairs",
        "next",
        "pairs",
        "pcall",
        "rawequal",
        "rawget",
        "rawlen",
        "rawset",
        "select",
        "setmetatable",
        "tonumber",
        "tostring",
        "type",
        "unpack",
        "xpcall",
    ] {
        if let Ok(value) = globals.get::<Value>(name) {
            sandbox.set(name, value)?;
        }
    }

    for lib in ["math", "string", "table", "utf8"] {
        if let Ok(value) = globals.get::<Value>(lib) {
            sandbox.set(lib, value)?;
        }
    }

    if let Some(allowed) = allowed {
        for pair in allowed.pairs::<Value, Value>() {
            let (key, value) = pair?;
            match (key, value) {
                (Value::Integer(_), Value::String(name)) => {
                    if let Ok(name) = name.to_str() {
                        let name = name.to_string();
                        if let Ok(global_value) = globals.get::<Value>(name.as_str()) {
                            if !matches!(global_value, Value::Nil) {
                                sandbox.set(name, global_value)?;
                            }
                        }
                    }
                }
                (Value::String(name), value) => {
                    if let Ok(name) = name.to_str() {
                        sandbox.set(name, value)?;
                    }
                }
                _ => {}
            }
        }
    }

    Ok(sandbox)
}

fn load_softrequire_chunk(
    lua: &Lua,
    source: &str,
    chunk_name: &str,
    allowed: Option<Table>,
) -> mlua::Result<Function> {
    let sandbox = create_softrequire_sandbox(lua, allowed)?;
    lua.load(source)
        .set_name(chunk_name.to_string())
        .set_environment(sandbox)
        .into_function()
}

fn rotate_point(x: f32, y: f32, rotation: f32) -> (f32, f32) {
    let (sin_r, cos_r) = rotation.sin_cos();
    (x * cos_r - y * sin_r, x * sin_r + y * cos_r)
}

fn collect_ignored_ids(value: Value, ignored_ids: &mut HashSet<usize>) -> mlua::Result<()> {
    match value {
        Value::Table(table) => {
            if let Ok(id) = table.get::<usize>("id") {
                ignored_ids.insert(id);
                return Ok(());
            }

            for item in table.sequence_values::<Value>() {
                collect_ignored_ids(item?, ignored_ids)?;
            }
        }
        Value::Nil => {}
        _ => {}
    }

    Ok(())
}

fn look_at_rotation(from_x: f32, from_y: f32, to_x: f32, to_y: f32) -> f32 {
    (to_y - from_y).atan2(to_x - from_x)
}

fn raycast_aabb(
    origin_x: f32,
    origin_y: f32,
    dir_x: f32,
    dir_y: f32,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
    max_distance: f32,
) -> Option<(f32, f32, f32, f32, f32)> {
    let mut t_min = 0.0f32;
    let mut t_max = max_distance;

    if dir_x.abs() < f32::EPSILON {
        if origin_x < min_x || origin_x > max_x {
            return None;
        }
    } else {
        let inv_x = 1.0 / dir_x;
        let mut tx1 = (min_x - origin_x) * inv_x;
        let mut tx2 = (max_x - origin_x) * inv_x;
        if tx1 > tx2 {
            std::mem::swap(&mut tx1, &mut tx2);
        }
        t_min = t_min.max(tx1);
        t_max = t_max.min(tx2);
        if t_max < t_min {
            return None;
        }
    }

    if dir_y.abs() < f32::EPSILON {
        if origin_y < min_y || origin_y > max_y {
            return None;
        }
    } else {
        let inv_y = 1.0 / dir_y;
        let mut ty1 = (min_y - origin_y) * inv_y;
        let mut ty2 = (max_y - origin_y) * inv_y;
        if ty1 > ty2 {
            std::mem::swap(&mut ty1, &mut ty2);
        }
        t_min = t_min.max(ty1);
        t_max = t_max.min(ty2);
        if t_max < t_min {
            return None;
        }
    }

    let distance = t_min;
    if !distance.is_finite() || distance < 0.0 || distance > max_distance {
        return None;
    }

    let hit_x = origin_x + dir_x * distance;
    let hit_y = origin_y + dir_y * distance;
    let eps = 0.01f32;
    let (mut normal_x, mut normal_y) = (0.0f32, 0.0f32);

    if (hit_x - min_x).abs() <= eps {
        normal_x = -1.0;
    } else if (hit_x - max_x).abs() <= eps {
        normal_x = 1.0;
    } else if (hit_y - min_y).abs() <= eps {
        normal_y = -1.0;
    } else if (hit_y - max_y).abs() <= eps {
        normal_y = 1.0;
    }

    Some((distance, hit_x, hit_y, normal_x, normal_y))
}

fn uses_middle_rotation_pivot(entity: &Table) -> bool {
    let pivot = entity
        .get::<Option<String>>("rotation_pivot")
        .ok()
        .flatten()
        .or_else(|| entity.get::<Option<String>>("rotationPivot").ok().flatten());
    if let Some(pivot) = pivot {
        return pivot.eq_ignore_ascii_case("middle") || pivot.eq_ignore_ascii_case("center");
    }

    entity.get::<bool>("rotation_pivot_middle").unwrap_or(false)
}

fn read_entity_scale(entity: &Table) -> f32 {
    let scale = entity.get::<f32>("scale").unwrap_or(1.0);
    if scale.is_finite() { scale } else { 1.0 }
}

fn read_optional_f32(entity: &Table, snake_case: &str, camel_case: &str) -> Option<f32> {
    entity
        .get::<Option<f32>>(snake_case)
        .ok()
        .flatten()
        .or_else(|| entity.get::<Option<f32>>(camel_case).ok().flatten())
        .filter(|value| value.is_finite())
}

fn get_local_anchor_offset(entity: &Table) -> mlua::Result<(f32, f32)> {
    let anchor_x = read_optional_f32(entity, "anchor_x", "anchorX").unwrap_or(0.0);
    let anchor_y = read_optional_f32(entity, "anchor_y", "anchorY").unwrap_or(0.0);
    if anchor_x == 0.0 && anchor_y == 0.0 {
        return Ok((0.0, 0.0));
    }

    let Some(parent) = entity.get::<Option<Table>>("parent")? else {
        return Ok((0.0, 0.0));
    };

    let parent_w: f32 = parent.get("size_x")?;
    let parent_h: f32 = parent.get("size_y")?;
    Ok((parent_w * anchor_x, parent_h * anchor_y))
}

fn get_local_position_pivot_offset(entity: &Table, local_scale: f32) -> mlua::Result<(f32, f32)> {
    let w: f32 = entity.get("size_x")?;
    let h: f32 = entity.get("size_y")?;
    let scale = local_scale.max(0.0);

    let pivot_x = read_optional_f32(entity, "pivot_x", "pivotX")
        .or_else(|| read_optional_f32(entity, "position_pivot_x", "positionPivotX"));
    let pivot_y = read_optional_f32(entity, "pivot_y", "pivotY")
        .or_else(|| read_optional_f32(entity, "position_pivot_y", "positionPivotY"));
    if pivot_x.is_some() || pivot_y.is_some() {
        return Ok((
            w * scale * pivot_x.unwrap_or(0.0),
            h * scale * pivot_y.unwrap_or(0.0),
        ));
    }

    let pivot = entity
        .get::<Option<String>>("position_pivot")
        .ok()
        .flatten()
        .or_else(|| entity.get::<Option<String>>("positionPivot").ok().flatten());
    match pivot.as_deref() {
        Some(pivot) if pivot.eq_ignore_ascii_case("center") => {
            Ok((w * scale * 0.5, h * scale * 0.5))
        }
        Some(pivot)
            if pivot.eq_ignore_ascii_case("top_right")
                || pivot.eq_ignore_ascii_case("topright") =>
        {
            Ok((w * scale, 0.0))
        }
        _ => Ok((0.0, 0.0)),
    }
}

fn get_local_rotation_pivot(entity: &Table, local_scale: f32) -> mlua::Result<(f32, f32)> {
    let w: f32 = entity.get("size_x")?;
    let h: f32 = entity.get("size_y")?;
    let scale = local_scale.max(0.0);
    let (pivot_x, pivot_y) = physics_pivot_fraction(entity);
    Ok((w * scale * pivot_x, h * scale * pivot_y))
}

pub fn get_global_scale(entity: &Table) -> mlua::Result<f32> {
    let mut chain = Vec::<Table>::new();
    let mut current_entity = entity.clone();

    loop {
        chain.push(current_entity.clone());

        if let Ok(Some(parent)) = current_entity.get::<Option<Table>>("parent") {
            current_entity = parent;
        } else {
            break;
        }
    }

    let mut scale = 1.0f32;
    for current in chain.into_iter().rev() {
        scale *= read_entity_scale(&current);
    }
    Ok(scale.max(0.0))
}

pub fn get_global_size(entity: &Table) -> mlua::Result<(f32, f32)> {
    if let Some(placement) = entity_placement(entity) {
        return Ok(placement.size);
    }
    let w: f32 = entity.get("size_x")?;
    let h: f32 = entity.get("size_y")?;
    let scale = get_global_scale(entity)?;
    Ok((w * scale, h * scale))
}

use crate::core::component_scan::{self, CachedKind, ComponentRecord, ScanKeys, UpdateKind};
use crate::entity_placement::{Level, PlacementKeys};
use crate::physics2d_fields::{ColliderFields, EntityFields, Found, PhysicsAccess};
use crate::raw_table::{Key, KeySet, RawTable};

/// A component to render this frame, in draw order.
enum RenderingComponent {
    /// Entity id, one-based position, entity, component and `update`.
    Other(usize, usize, Table, Table, Function),
    /// Drawn without creating Lua references unless something changed.
    Cached(ComponentRecord),
}

/// How many entities ahead memory is asked for.
const LOOKAHEAD: usize = 16;

/// An entity's `z`. `None` if the entity's table is gone.
fn entity_z(lua: &Lua, keys: &ScanKeys, entity: &hierarchy::Entity) -> Option<f64> {
    let table = entity.table();
    let z = table.get(&keys.z);
    if table.is_plain() && (z.is_nil() || z.number().is_some()) {
        return Some(z.number().unwrap_or(0.0));
    }
    let table = lua.registry_value::<Table>(&entity.luau_key).ok()?;
    Some(table.get::<f64>("z").unwrap_or(0.0))
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct GlobalTransform3D {
    pub model: crate::render3d::Mat4,
    pub position: crate::render3d::Vec3,
    pub scale: crate::render3d::Vec3,
    /// How it is turned in the world: Euler angles in degrees, near the sum of
    /// its own and its parents'. Unlike the model matrix, without any scale.
    pub euler: crate::render3d::Vec3,
}

#[cfg(test)]
impl GlobalTransform3D {
    pub(crate) fn identity() -> Self {
        Self {
            model: crate::render3d::Mat4::identity(),
            position: crate::render3d::Vec3::ZERO,
            scale: crate::render3d::Vec3::new(1.0, 1.0, 1.0),
            euler: crate::render3d::Vec3::ZERO,
        }
    }
}

const TRANSFORM_FIELDS_3D: [&str; 9] = [
    "x",
    "y",
    "position_z",
    "rotation_x",
    "rotation_y",
    "rotation_z",
    "scale_x",
    "scale_y",
    "scale_z",
];

fn finite_entity_number(entity: &Table, field: &str, default: f32) -> f32 {
    entity
        .get::<f32>(field)
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(default)
}

pub(crate) fn get_global_transform_3d(entity: &Table) -> mlua::Result<GlobalTransform3D> {
    let mut chain = Vec::<Table>::new();
    let mut current = entity.clone();
    loop {
        chain.push(current.clone());
        if let Ok(Some(parent)) = current.get::<Option<Table>>("parent") {
            current = parent;
        } else {
            break;
        }
    }

    // Outermost first.
    let levels = chain.into_iter().rev().map(|current| {
        TRANSFORM_FIELDS_3D.map(|field| finite_entity_number(&current, field, f32::NAN))
    });
    Ok(compose_levels_3d(levels).expect("an entity is a level"))
}

/// The world transform of an entity from the position, rotation and scale of
/// each level, outermost first. `None` without levels.
pub(crate) fn compose_levels_3d(
    levels: impl Iterator<Item = [f32; 9]>,
) -> Option<GlobalTransform3D> {
    levels.fold(None, |parent, mut level| {
        for (index, value) in level.iter_mut().enumerate() {
            if !value.is_finite() {
                *value = if index < 6 { 0.0 } else { 1.0 };
            }
        }
        Some(compose_transform_3d(level, parent))
    })
}

/// Resolve a 3D transform while sharing already-computed ancestors across a
/// rendering pass. Use table identity because Lua can edit the public id.
/// Transform field keys interned once per Lua state (see
/// `get_global_transform_3d_cached`).
struct TransformKeys3D {
    parent: mlua::String,
    fields: [mlua::String; 9],
}

pub(crate) fn get_global_transform_3d_cached(
    lua: &Lua,
    entity: &Table,
    cache: &mut HashMap<usize, GlobalTransform3D>,
) -> mlua::Result<GlobalTransform3D> {
    if entity.has_metatable() {
        return get_global_transform_3d(entity);
    }
    let identity = entity.to_pointer() as usize;
    if let Some(transform) = cache.get(&identity).copied() {
        return Ok(transform);
    }

    let existing = lua
        .app_data_ref::<std::rc::Rc<TransformKeys3D>>()
        .map(|keys| std::rc::Rc::clone(&keys));
    let keys = match existing {
        Some(keys) => keys,
        None => {
            let key = |name: &str| lua.create_string(name);
            let keys = std::rc::Rc::new(TransformKeys3D {
                parent: key("parent")?,
                fields: [
                    key("x")?,
                    key("y")?,
                    key("position_z")?,
                    key("rotation_x")?,
                    key("rotation_y")?,
                    key("rotation_z")?,
                    key("scale_x")?,
                    key("scale_y")?,
                    key("scale_z")?,
                ],
            });
            lua.set_app_data(std::rc::Rc::clone(&keys));
            keys
        }
    };
    // Plain tables only reach this point, so raw reads with interned keys are
    // equivalent to ordinary field access and avoid re-interning each name.
    let parent = entity.raw_get::<Option<Table>>(&keys.parent).ok().flatten();
    let values: [f32; 9] = std::array::from_fn(|index| {
        let default = if index >= 6 { 1.0 } else { 0.0 };
        entity
            .raw_get::<f32>(&keys.fields[index])
            .ok()
            .filter(|value| value.is_finite())
            .unwrap_or(default)
    });
    let parent_transform = match parent {
        Some(parent) => Some(get_global_transform_3d_cached(lua, &parent, cache)?),
        None => None,
    };
    let transform = compose_transform_3d(values, parent_transform);
    cache.insert(identity, transform);
    Ok(transform)
}

/// The angles of `child`, turned by `parent`.
fn compose_euler_degrees(
    parent: crate::render3d::Vec3,
    child: crate::render3d::Vec3,
) -> crate::render3d::Vec3 {
    use crate::render3d::{Mat4, Vec3};

    let sum = Vec3::new(parent.x + child.x, parent.y + child.y, parent.z + child.z);
    // Z turns last and X first. Angles add up where the same axes meet.
    if (parent.x == 0.0 && parent.y == 0.0)
        || (child.y == 0.0 && child.z == 0.0)
        || (parent.x == 0.0 && child.z == 0.0)
    {
        return sum;
    }
    Mat4::rotation_euler_degrees(parent)
        .mul(Mat4::rotation_euler_degrees(child))
        .euler_degrees_near(sum)
}

/// A world transform from an entity's own fields and its parent's transform.
/// `local` is position, Euler rotation in degrees, then scale.
pub(crate) fn compose_transform_3d(
    local: [f32; 9],
    parent: Option<GlobalTransform3D>,
) -> GlobalTransform3D {
    use crate::render3d::{Mat4, Vec3};

    let position = Vec3::new(local[0], local[1], local[2]);
    let euler = Vec3::new(local[3], local[4], local[5]);
    let scale = Vec3::new(local[6], local[7], local[8]);
    let local_model = Mat4::trs(position, euler, scale);
    let (model, world_euler) = match parent {
        Some(parent) => (
            parent.model.mul(local_model),
            compose_euler_degrees(parent.euler, euler),
        ),
        None => (local_model, euler),
    };
    let values = model.values;
    let axis_length = |column: usize| {
        (values[0][column] * values[0][column]
            + values[1][column] * values[1][column]
            + values[2][column] * values[2][column])
            .sqrt()
    };
    GlobalTransform3D {
        position: model.transform_point(Vec3::ZERO),
        scale: Vec3::new(axis_length(0), axis_length(1), axis_length(2)),
        model,
        euler: world_euler,
    }
}

pub fn get_global_transform(entity: &Table) -> mlua::Result<(f32, f32, f32)> {
    if let Some(placement) = entity_placement(entity) {
        return Ok(placement.transform);
    }
    get_global_transform_2d::<false>(entity).map(|(transform, _)| transform)
}

/// An entity's top-left corner and rotation in the world, and its scaled size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    pub transform: (f32, f32, f32),
    pub size: (f32, f32),
    pub scale: f32,
    pub middle_pivot: bool,
}

/// `None` if the entity or a parent needs the field by field readers.
fn entity_placement(entity: &Table) -> Option<Placement> {
    crate::entity_placement::with_levels(entity, |levels| {
        let mut world = Transform2D::default();
        for (index, level) in levels.iter().enumerate().rev() {
            world = world.with_level(level, levels.get(index + 1));
        }
        Placement::of(world, &levels[0])
    })
}

impl Placement {
    /// Whether a point in the world is clearly outside. False if it is close to
    /// the edge, where rounding matters.
    fn is_away_from(&self, x: f32, y: f32) -> bool {
        let (left, top, rotation) = self.transform;
        let (x, y) = rotate_point(x - left, y - top, -rotation);
        let (w, h) = self.size;
        // Coordinates are less exact far from the origin.
        let margin = 1.0 + (left.abs() + top.abs() + w + h) * 1e-3;
        x < -margin || y < -margin || x > w + margin || y > h + margin
    }

    fn of(world: Transform2D, level: &Level) -> Self {
        let (w, h) = level.size();
        let scale = world.size_scale.max(0.0);
        Self {
            transform: world.position_rotation(),
            size: (w * scale, h * scale),
            scale,
            middle_pivot: level.middle_pivot(),
        }
    }
}

/// Where entities with children are. Each is only worked out once until
/// something may have moved.
#[derive(Default)]
pub(crate) struct PlacedParents {
    /// By the address of their tables.
    placed: IdMap<(Transform2D, Level)>,
}

impl PlacedParents {
    pub(crate) fn clear(&mut self) {
        self.placed.clear();
    }

    /// Where an entity in the world is. `None` if it is an element of the
    /// screen, or if it or a parent needs the field by field readers.
    pub(crate) fn place(&mut self, entity: RawTable, keys: &PlacementKeys) -> Option<Placement> {
        let (world, level) = self.resolve(entity, keys, 1)?;
        Some(Placement::of(world, &level))
    }

    fn resolve(
        &mut self,
        entity: RawTable,
        keys: &PlacementKeys,
        depth: usize,
    ) -> Option<(Transform2D, Level)> {
        if depth > crate::entity_placement::MAX_LEVELS || entity.get(&keys.screen_space).truthy() {
            return None;
        }
        let level = Level::read(entity, keys)?;
        let parent = match crate::entity_placement::parent(entity, keys)? {
            None => None,
            Some(parent) => Some(match self.placed.get(&parent.address()) {
                Some(placed) => *placed,
                None => {
                    let placed = self.resolve(parent, keys, depth + 1)?;
                    self.placed.insert(parent.address(), placed);
                    placed
                }
            }),
        };
        let world = parent
            .map_or_else(Transform2D::default, |(world, _)| world)
            .with_level(&level, parent.as_ref().map(|(_, level)| level));
        Some((world, level))
    }
}

pub(crate) fn get_placement(entity: &Table) -> mlua::Result<Placement> {
    if let Some(placement) = entity_placement(entity) {
        return Ok(placement);
    }
    let (transform, size) = get_global_transform_and_size(entity)?;
    Ok(Placement {
        transform,
        size,
        scale: get_global_scale(entity)?,
        middle_pivot: uses_middle_rotation_pivot(entity),
    })
}

pub(crate) fn get_global_transform_and_size(
    entity: &Table,
) -> mlua::Result<((f32, f32, f32), (f32, f32))> {
    if let Some(placement) = entity_placement(entity) {
        return Ok((placement.transform, placement.size));
    }
    let (transform, scale) = get_global_transform_2d::<true>(entity)?;
    let size = if let Some(scale) = scale {
        let w: f32 = entity.get("size_x")?;
        let h: f32 = entity.get("size_y")?;
        (w * scale, h * scale)
    } else {
        get_global_size(entity)?
    };
    Ok((transform, size))
}

#[derive(Clone, Copy)]
struct Transform2D {
    x: f32,
    y: f32,
    rotation: f32,
    scale: f32,
    size_scale: f32,
}

impl Default for Transform2D {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            rotation: 0.0,
            scale: 1.0,
            size_scale: 1.0,
        }
    }
}

impl Transform2D {
    fn with_entity(self, entity: &Table, scale: f32) -> mlua::Result<Self> {
        let parent_scale = self.scale.max(0.0);
        let local_scale = scale.max(0.0);
        let local_x: f32 = entity.get("x")?;
        let local_y: f32 = entity.get("y")?;
        let (anchor_x, anchor_y) = get_local_anchor_offset(entity)?;
        let (pos_pivot_x, pos_pivot_y) = get_local_position_pivot_offset(entity, local_scale)?;
        let local_origin_x = anchor_x + local_x - pos_pivot_x;
        let local_origin_y = anchor_y + local_y - pos_pivot_y;
        let local_rotation: f32 = entity.get("rotation").unwrap_or(0.0);
        let (pivot_x, pivot_y) = get_local_rotation_pivot(entity, local_scale)?;
        let (rp_x, rp_y) = rotate_point(pivot_x, pivot_y, local_rotation);
        let origin_shift_x = (local_origin_x + pivot_x - rp_x) * parent_scale;
        let origin_shift_y = (local_origin_y + pivot_y - rp_y) * parent_scale;
        let (rx, ry) = rotate_point(origin_shift_x, origin_shift_y, self.rotation);
        Ok(Self {
            x: self.x + rx,
            y: self.y + ry,
            rotation: self.rotation + local_rotation,
            scale: parent_scale * local_scale,
            size_scale: self.size_scale * scale,
        })
    }

    /// [`Self::with_entity`] with fields that were already read.
    fn with_level(self, level: &Level, parent: Option<&Level>) -> Self {
        let parent_scale = self.scale.max(0.0);
        let local_scale = level.scale().max(0.0);
        let ((x, y), (w, h)) = (level.position(), level.size());
        let (anchor_x, anchor_y) = level.anchor();
        let (parent_w, parent_h) = parent.map_or((0.0, 0.0), |parent| parent.size());
        // Without an anchor even an infinitely large parent adds nothing.
        let anchored = parent.is_some() && (anchor_x != 0.0 || anchor_y != 0.0);
        let (anchor_x, anchor_y) = if anchored {
            (parent_w * anchor_x, parent_h * anchor_y)
        } else {
            (0.0, 0.0)
        };
        let (position_x, position_y) = level.position_pivot();
        let local_origin_x = anchor_x + x - w * local_scale * position_x;
        let local_origin_y = anchor_y + y - h * local_scale * position_y;
        let (pivot_x, pivot_y) = level.rotation_pivot();
        let (pivot_x, pivot_y) = (w * local_scale * pivot_x, h * local_scale * pivot_y);
        let (rp_x, rp_y) = rotate_point(pivot_x, pivot_y, level.rotation());
        let origin_shift_x = (local_origin_x + pivot_x - rp_x) * parent_scale;
        let origin_shift_y = (local_origin_y + pivot_y - rp_y) * parent_scale;
        let (rx, ry) = rotate_point(origin_shift_x, origin_shift_y, self.rotation);
        Self {
            x: self.x + rx,
            y: self.y + ry,
            rotation: self.rotation + level.rotation(),
            scale: parent_scale * local_scale,
            size_scale: self.size_scale * level.scale(),
        }
    }

    fn position_rotation(self) -> (f32, f32, f32) {
        (self.x, self.y, self.rotation)
    }
}

/// A screen-space root and its descendants use logical pixels, independently of the 2D camera.
pub(crate) fn entity_screen_space(entity: &Table) -> bool {
    let mut current = Some(entity.clone());
    while let Some(entity) = current {
        if entity.get::<bool>("screen_space").unwrap_or(false) {
            return true;
        }
        current = entity.get::<Option<Table>>("parent").ok().flatten();
    }
    false
}

fn get_global_transform_2d<const SIZE: bool>(
    entity: &Table,
) -> mlua::Result<((f32, f32, f32), Option<f32>)> {
    let mut chain = Vec::<Table>::new();
    let mut current_entity = entity.clone();

    loop {
        chain.push(current_entity.clone());

        if let Ok(Some(parent)) = current_entity.get::<Option<Table>>("parent") {
            current_entity = parent;
        } else {
            break;
        }
    }

    let mut world = Transform2D::default();
    let mut cache_size = SIZE;
    for current in chain.into_iter().rev() {
        let scale = read_entity_scale(&current);
        // A metatable can resolve scale differently on a later read.
        cache_size = cache_size && !current.has_metatable();
        world = world.with_entity(&current, scale)?;
    }

    Ok((
        world.position_rotation(),
        cache_size.then(|| world.size_scale.max(0.0)),
    ))
}

/// Share ancestor transforms between hit tests in a single pointer scan.
/// A metatable can run Lua and mutate even unrelated entities, so callers
/// fall back to uncached reads when any ancestor uses one.
fn pointer_transform_2d(
    entity: &Table,
    cache: &mut HashMap<usize, Transform2D>,
    depth: usize,
) -> mlua::Result<Option<Transform2D>> {
    if entity.has_metatable() || depth >= 64 {
        return Ok(None);
    }
    let id = entity.to_pointer() as usize;
    if let Some(transform) = cache.get(&id).copied() {
        return Ok(Some(transform));
    }
    let parent = match entity.raw_get::<Option<Table>>("parent").ok().flatten() {
        Some(parent) => match pointer_transform_2d(&parent, cache, depth + 1)? {
            Some(transform) => transform,
            None => return Ok(None),
        },
        None => Transform2D::default(),
    };
    let transform = parent.with_entity(entity, read_entity_scale(entity))?;
    cache.insert(id, transform);
    Ok(Some(transform))
}

fn pointer_hits_entity(
    entity: &Table,
    x: f32,
    y: f32,
    cache: &mut HashMap<usize, Transform2D>,
) -> mlua::Result<bool> {
    if !entity.has_metatable() {
        let width = entity.raw_get::<f32>("size_x")?;
        let height = entity.raw_get::<f32>("size_y")?;
        if width <= 0.0 || height <= 0.0 {
            return Ok(false);
        }
        // Use the original size-first path on malformed entity data.
        if let Ok(Some(transform)) = pointer_transform_2d(entity, cache, 0) {
            let scale = transform.size_scale.max(0.0);
            let width = width * scale;
            let height = height * scale;
            if width <= 0.0 || height <= 0.0 {
                return Ok(false);
            }
            let (lx, ly) = rotate_point(x - transform.x, y - transform.y, -transform.rotation);
            return Ok(lx >= 0.0
                && lx <= width
                && ly >= 0.0
                && ly <= height
                && !point_is_clipped(entity, x, y)?);
        }
    }
    cache.clear();
    point_hits_entity(entity, x, y)
}

pub fn get_global_position(entity: &Table) -> mlua::Result<(f32, f32)> {
    let (x, y, _) = get_global_transform(entity)?;
    Ok((x, y))
}

pub fn get_global_rotation(entity: &Table) -> mlua::Result<f32> {
    let (_, _, r) = get_global_transform(entity)?;
    Ok(r)
}

pub fn uses_middle_pivot(entity: &Table) -> bool {
    uses_middle_rotation_pivot(entity)
}

pub fn get_global_rotation_pivot(entity: &Table) -> mlua::Result<(f32, f32)> {
    let (x, y, r) = get_global_transform(entity)?;
    let (px, py) = if uses_middle_rotation_pivot(entity) {
        let (w, h) = get_global_size(entity)?;
        (w * 0.5, h * 0.5)
    } else {
        (0.0, 0.0)
    };
    let (rx, ry) = rotate_point(px, py, r);
    Ok((x + rx, y + ry))
}

/// Convert a world-space point into the entity's rendered local rectangle.
///
/// `get_global_transform` already returns the transformed top-left corner after
/// position and rotation-pivot compensation. Inverting the accumulated world
/// rotation around that corner therefore mirrors the renderer exactly, while
/// also covering custom pivots and rotated parent chains without rebuilding a
/// second (and subtly divergent) pivot transform just for pointer listeners.
fn entity_local_point(entity: &Table, point_x: f32, point_y: f32) -> mlua::Result<(f32, f32)> {
    let (origin_x, origin_y, rotation) = get_global_transform(entity)?;
    Ok(rotate_point(
        point_x - origin_x,
        point_y - origin_y,
        -rotation,
    ))
}

fn point_hits_entity(entity: &Table, point_x: f32, point_y: f32) -> mlua::Result<bool> {
    let (width, height) = get_global_size(entity)?;
    if width <= 0.0 || height <= 0.0 {
        return Ok(false);
    }

    let (local_x, local_y) = entity_local_point(entity, point_x, point_y)?;
    Ok(local_x >= 0.0
        && local_x <= width
        && local_y >= 0.0
        && local_y <= height
        && !point_is_clipped(entity, point_x, point_y)?)
}

fn clips_children(entity: &Table) -> bool {
    matches!(
        entity.get::<Value>("clip_children"),
        Ok(Value::Boolean(true))
    )
}

/// Whether an ancestor with `clip_children` hides this point of the entity.
fn point_is_clipped(entity: &Table, point_x: f32, point_y: f32) -> mlua::Result<bool> {
    let mut current = entity.get::<Option<Table>>("parent")?;
    while let Some(ancestor) = current {
        if clips_children(&ancestor) {
            let bounds = entity_world_bounds(&ancestor)?;
            if point_x < bounds.x
                || point_y < bounds.y
                || point_x > bounds.x + bounds.w
                || point_y > bounds.y + bounds.h
            {
                return Ok(true);
            }
        }
        current = ancestor.get::<Option<Table>>("parent")?;
    }
    Ok(false)
}

/// The upright rectangle around an entity, after its rotation.
fn entity_world_bounds(entity: &Table) -> mlua::Result<crate::renderer::Rect> {
    let ((x, y, rotation), (width, height)) = get_global_transform_and_size(entity)?;
    let (mut left, mut top, mut right, mut bottom) = (x, y, x, y);
    for corner in [(width, 0.0), (width, height), (0.0, height)] {
        let (dx, dy) = rotate_point(corner.0, corner.1, rotation);
        left = left.min(x + dx);
        top = top.min(y + dy);
        right = right.max(x + dx);
        bottom = bottom.max(y + dy);
    }
    Ok(crate::renderer::Rect {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    })
}

/// The area an entity can draw in: every ancestor with `clip_children` limits it.
fn inherited_clip(
    entity: &Table,
    cache: &mut HashMap<usize, Option<crate::renderer::Rect>>,
) -> mlua::Result<Option<crate::renderer::Rect>> {
    let Some(parent) = entity.get::<Option<Table>>("parent")? else {
        return Ok(None);
    };
    let id = parent.get::<usize>("id")?;
    if let Some(clip) = cache.get(&id) {
        return Ok(*clip);
    }
    let mut clip = inherited_clip(&parent, cache)?;
    if clips_children(&parent) {
        let bounds = entity_world_bounds(&parent)?;
        clip = Some(clip.map_or(bounds, |clip| clip.intersection(bounds)));
    }
    cache.insert(id, clip);
    Ok(clip)
}

/// Accumulated depth of an entity, summed up the parent chain. 2D transforms
/// never rotate around x or y, so a plain sum matches how the renderer layers
/// entities and keeps a flat quad in the plane its author expects.
fn world_position_z(entity: &Table) -> f32 {
    let mut depth = 0.0;
    let mut current = entity.clone();
    loop {
        depth += finite_entity_number(&current, "position_z", 0.0);
        match current.get::<Option<Table>>("parent") {
            Ok(Some(parent)) => current = parent,
            _ => break,
        }
    }
    depth
}

/// A world-space oriented box, used to answer overlap queries for both
/// dimensions with one comparison routine.
///
/// A 2D entity becomes a zero-depth quad sitting in its own `position_z` plane:
/// two of them compare as rotated rectangles, and one measured against a 3D box
/// behaves like the flat surface it actually is.
#[derive(Clone, Copy, Debug)]
struct OverlapBox {
    center: crate::render3d::Vec3,
    /// Unit axes matching `half_extents`, in local x/y/z order.
    axes: [crate::render3d::Vec3; 3],
    half_extents: crate::render3d::Vec3,
    /// Set for boxes built from a 2D transform. A pair of them ignores depth
    /// entirely, so existing 2D games keep their footprint-only answers.
    planar: bool,
}

/// The first enabled component on `entity` whose name is in `names`.
fn enabled_component(entity: &Table, names: &[&str]) -> Option<Table> {
    let components: Table = entity.get("components").ok()?;
    for component in components.sequence_values::<Table>() {
        let Ok(component) = component else { continue };
        let is_match = component
            .get::<String>("__neolove_component")
            .is_ok_and(|name| names.contains(&name.as_str()));
        if !is_match {
            continue;
        }
        // `get::<bool>` follows Lua truthiness, so a component that never set
        // `enabled` would read as disabled; ask for the optional value instead.
        let enabled = component
            .get::<Option<bool>>("enabled")
            .ok()
            .flatten()
            .unwrap_or(true);
        if enabled {
            return Some(component);
        }
    }
    None
}

/// Local-space bounds of a component's resolved mesh handle. Primitives are
/// generated into the same field, so this covers authored primitives, imported
/// models and meshes built from script alike.
fn mesh_handle_local_box(
    component: &Table,
) -> Option<(crate::render3d::Vec3, crate::render3d::Vec3)> {
    use crate::render3d::Vec3;

    let Ok(Value::UserData(userdata)) = component.get::<Value>("mesh") else {
        return None;
    };
    let handle = userdata.borrow::<crate::mesh::MeshHandle>().ok()?;
    let bounds = handle.with_read(|mesh, _| mesh.bounds).ok()?;
    let half = Vec3::new(
        (bounds.max[0] - bounds.min[0]) * 0.5,
        (bounds.max[1] - bounds.min[1]) * 0.5,
        (bounds.max[2] - bounds.min[2]) * 0.5,
    );
    if !half.x.is_finite() || !half.y.is_finite() || !half.z.is_finite() {
        return None;
    }
    Some((
        Vec3::new(bounds.center[0], bounds.center[1], bounds.center[2]),
        half,
    ))
}

/// Local box of a `Collider3D`, matching the extents the 3D physics world
/// builds from the same fields. Spheres and capsules report their bounding box.
fn collider_3d_local_box(
    component: &Table,
) -> Option<(crate::render3d::Vec3, crate::render3d::Vec3)> {
    use crate::render3d::Vec3;

    let offset = Vec3::new(
        finite_entity_number(component, "offset_x", 0.0),
        finite_entity_number(component, "offset_y", 0.0),
        finite_entity_number(component, "offset_z", 0.0),
    );
    let shape = component
        .get::<String>("shape")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let radius = finite_entity_number(component, "radius", 0.5).abs();
    let half = match shape.as_str() {
        "sphere" | "ball" => Vec3::new(radius, radius, radius),
        "capsule" => {
            let half_height = finite_entity_number(component, "height", 1.0).abs() * 0.5;
            Vec3::new(radius, half_height + radius, radius)
        }
        "mesh" => {
            let (center, half) = mesh_handle_local_box(component)?;
            return Some((center.add(offset), half));
        }
        _ => Vec3::new(
            finite_entity_number(component, "size_x", 1.0).abs() * 0.5,
            finite_entity_number(component, "size_y", 1.0).abs() * 0.5,
            finite_entity_number(component, "size_z", 1.0).abs() * 0.5,
        ),
    };
    Some((offset, half))
}

/// Local box of a `MeshRenderer3D`. The generated mesh is preferred; the
/// authored primitive fields answer for the frames before it is built.
fn mesh_renderer_local_box(
    component: &Table,
) -> Option<(crate::render3d::Vec3, crate::render3d::Vec3)> {
    use crate::render3d::Vec3;

    if let Some(local) = mesh_handle_local_box(component) {
        return Some(local);
    }

    let primitive = component
        .get::<String>("primitive")
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase()
        .replace(['-', '_', ' '], "");
    let size = Vec3::new(
        finite_entity_number(component, "primitive_size_x", 1.0).abs() * 0.5,
        finite_entity_number(component, "primitive_size_y", 1.0).abs() * 0.5,
        finite_entity_number(component, "primitive_size_z", 1.0).abs() * 0.5,
    );
    let radius = finite_entity_number(component, "primitive_radius", 0.5).abs();
    let half_height = finite_entity_number(component, "primitive_height", 1.0).abs() * 0.5;
    let half = match primitive.as_str() {
        "cube" | "box" => size,
        "plane" | "quad" => Vec3::new(size.x, 0.0, size.z),
        "sphere" | "uvsphere" => Vec3::new(radius, radius, radius),
        "cylinder" | "capsule" | "cone" => Vec3::new(radius, half_height, radius),
        _ => return None,
    };
    Some((crate::render3d::Vec3::ZERO, half))
}

/// The local 3D box an entity occupies, or `None` when it carries no 3D
/// geometry and should be measured as a 2D rectangle instead.
fn local_box_3d(entity: &Table) -> Option<(crate::render3d::Vec3, crate::render3d::Vec3)> {
    use crate::render3d::Vec3;

    if let Some(collider) = enabled_component(entity, &["Collider3D", "Trigger3D"])
        && let Some(local) = collider_3d_local_box(&collider)
    {
        return Some(local);
    }
    if let Some(renderer) = enabled_component(entity, &["MeshRenderer3D"])
        && let Some(local) = mesh_renderer_local_box(&renderer)
    {
        return Some(local);
    }

    // An explicit `size_z` is the escape hatch for entities that describe their
    // own volume: sizes are centred on the entity, as 3D geometry is.
    let size_z = read_optional_f32(entity, "size_z", "sizeZ")?;
    Some((
        Vec3::ZERO,
        Vec3::new(
            finite_entity_number(entity, "size_x", 0.0).abs() * 0.5,
            finite_entity_number(entity, "size_y", 0.0).abs() * 0.5,
            size_z.abs() * 0.5,
        ),
    ))
}

/// Build the world-space box an entity occupies, honouring anchors, pivots and
/// the full rotation of every ancestor in either dimension.
fn entity_overlap_box(entity: &Table) -> mlua::Result<OverlapBox> {
    use crate::render3d::Vec3;

    if let Some((local_center, local_half)) = local_box_3d(entity) {
        let transform = get_global_transform_3d(entity)?;
        let values = transform.model.values;
        let column = |index: usize| Vec3::new(values[0][index], values[1][index], values[2][index]);
        // The model's columns carry rotation and scale together: normalising
        // them leaves unit axes, and their lengths scale the local extents.
        let scale = transform.scale;
        return Ok(OverlapBox {
            center: transform.model.transform_point(local_center),
            axes: [
                column(0).normalized(),
                column(1).normalized(),
                column(2).normalized(),
            ],
            half_extents: Vec3::new(
                local_half.x * scale.x,
                local_half.y * scale.y,
                local_half.z * scale.z,
            ),
            planar: false,
        });
    }

    // 2D: `get_global_transform` already resolves anchors and position/rotation
    // pivots into the rendered top-left corner plus the accumulated rotation,
    // exactly as the hit tests and the renderer read it.
    let (origin_x, origin_y, rotation) = get_global_transform(entity)?;
    let (width, height) = get_global_size(entity)?;
    let (offset_x, offset_y) = rotate_point(width * 0.5, height * 0.5, rotation);
    let (cos_r, sin_r) = (rotation.cos(), rotation.sin());
    Ok(OverlapBox {
        center: Vec3::new(
            origin_x + offset_x,
            origin_y + offset_y,
            world_position_z(entity),
        ),
        axes: [
            Vec3::new(cos_r, sin_r, 0.0),
            Vec3::new(-sin_r, cos_r, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ],
        half_extents: Vec3::new(width.max(0.0) * 0.5, height.max(0.0) * 0.5, 0.0),
        planar: true,
    })
}

/// Half the box's shadow on `axis`, which must be a unit vector.
fn projected_radius(shape: &OverlapBox, axis: crate::render3d::Vec3) -> f32 {
    shape.half_extents.x * shape.axes[0].dot(axis).abs()
        + shape.half_extents.y * shape.axes[1].dot(axis).abs()
        + shape.half_extents.z * shape.axes[2].dot(axis).abs()
}

/// Separating axis test. Touching counts as separated, matching the strict
/// comparisons the axis-aligned version used before.
fn separated_on_axis(
    first: &OverlapBox,
    second: &OverlapBox,
    between: crate::render3d::Vec3,
    axis: crate::render3d::Vec3,
) -> bool {
    if axis.length_squared() <= 1e-12 {
        return false;
    }
    let axis = axis.normalized();
    between.dot(axis).abs() >= projected_radius(first, axis) + projected_radius(second, axis)
}

/// Do two world boxes intersect? Two 2D boxes are compared as rectangles so
/// depth never separates them; any pair involving a 3D box uses the full
/// fifteen-axis test.
fn boxes_overlap(first: &OverlapBox, second: &OverlapBox) -> bool {
    use crate::render3d::Vec3;

    let planar_pair = first.planar && second.planar;
    let between = if planar_pair {
        Vec3::new(
            second.center.x - first.center.x,
            second.center.y - first.center.y,
            0.0,
        )
    } else {
        second.center.sub(first.center)
    };

    let face_axes = if planar_pair { 2 } else { 3 };
    for index in 0..face_axes {
        if separated_on_axis(first, second, between, first.axes[index])
            || separated_on_axis(first, second, between, second.axes[index])
        {
            return false;
        }
    }
    if planar_pair {
        return true;
    }

    for first_axis in first.axes {
        for second_axis in second.axes {
            if separated_on_axis(first, second, between, first_axis.cross(second_axis)) {
                return false;
            }
        }
    }
    true
}

fn compare_entity_order(a_z: f64, a_id: usize, b_z: f64, b_id: usize) -> std::cmp::Ordering {
    match a_z.partial_cmp(&b_z).unwrap_or(std::cmp::Ordering::Equal) {
        std::cmp::Ordering::Equal => a_id.cmp(&b_id),
        other => other,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TriangleCorner {
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

#[derive(Clone, Copy)]
enum ColliderShape {
    Box,
    Circle,
    Capsule,
    RightTriangle(TriangleCorner),
}

fn parse_triangle_corner(raw: &str) -> TriangleCorner {
    match raw.to_ascii_lowercase().as_str() {
        "bl" | "bottomleft" | "leftbottom" => TriangleCorner::BottomLeft,
        "br" | "bottomright" | "rightbottom" => TriangleCorner::BottomRight,
        "tl" | "topleft" | "lefttop" => TriangleCorner::TopLeft,
        "tr" | "topright" | "righttop" => TriangleCorner::TopRight,
        _ => TriangleCorner::BottomLeft,
    }
}

fn parse_collider_shape(raw_shape: &str, raw_corner: &str) -> ColliderShape {
    match raw_shape.to_ascii_lowercase().as_str() {
        "circle" => ColliderShape::Circle,
        "capsule" => ColliderShape::Capsule,
        "triangle" | "right_triangle" | "righttriangle" | "rightangledtriangle" => {
            ColliderShape::RightTriangle(parse_triangle_corner(raw_corner))
        }
        _ => ColliderShape::Box,
    }
}

struct RapierBodySync {
    entity_id: usize,
    /// Position in the list of entities with physics, which stays the same
    /// until the world is rebuilt.
    info: usize,
    entity: Table,
    rigidbody: Option<Table>,
    body_handle: RigidBodyHandle,
    shape: Cell<physics2d::EntityShape>,
    // Last authored world pose after write-back. Comparing world poses also
    // detects script-driven ancestor motion, which must move descendant bodies.
    last_sync_pose: Cell<Option<(f32, f32, f32)>>,
    last_acceleration: Cell<Option<(f32, f32)>>,
    last_mass: Cell<(f32, f32)>,
    /// What the component's velocities were set to after the last step. A
    /// script set them if they are something else now.
    last_velocity: Cell<Option<(f32, f32, f32)>>,
    /// The velocities a script gave a kinematic body.
    drive: Cell<(f32, f32, f32)>,
}

struct RapierColliderSync {
    entity_id: usize,
    /// Like [`RapierBodySync::info`].
    info: usize,
    owner_id: usize,
    handle: ColliderHandle,
    collider: Table,
    is_trigger: bool,
    one_way: bool,
    /// What the shape was made for.
    key: Option<physics2d::ShapeKey>,
    /// Where the shape is from the rotation pivot of its entity.
    place: nalgebra::Isometry2<f32>,
}

struct RapierRopeSync {
    rope: Table,
    body_a: RigidBodyHandle,
    body_b: RigidBodyHandle,
    anchor_a: nalgebra::Point2<f32>,
    anchor_b: nalgebra::Point2<f32>,
    joint_handle: ImpulseJointHandle,
}

struct RapierBoltSync {
    bolt: Table,
    joint_handle: ImpulseJointHandle,
}

struct AttachedCollider2D {
    /// Position in `PhysicsWorld::collider_sync`.
    collider: usize,
    entity: Table,
    owner: Table,
    owner_id: usize,
}

struct PhysicsWorld {
    pipeline: PhysicsPipeline,
    attached_colliders: Vec<AttachedCollider2D>,
    joint_handles: IdMap<(ImpulseJointHandle, rapier2d::prelude::GenericJoint)>,
    body_sync_index: IdMap<usize>,
    islands: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd_solver: CCDSolver,
    body_sync: Vec<RapierBodySync>,
    collider_sync: Vec<RapierColliderSync>,
    collider_map: HashMap<ColliderHandle, usize, BuildIdHasher>,
    /// Positions in `collider_sync`.
    collider_by_entity_id: IdMap<usize>,
    body_by_entity_id: IdMap<RigidBodyHandle>,
    entity_by_id: IdMap<Table>,
    /// Finds colliders for scripts. Made when one asks after a step.
    queries: RefCell<Option<rapier2d::prelude::QueryPipeline>>,
}

impl PhysicsWorld {
    fn body_for_entity(&self, entity: &Table) -> mlua::Result<Option<RigidBodyHandle>> {
        let mut current = Some(entity.clone());
        while let Some(entity) = current {
            if let Some(&handle) = self
                .body_by_entity_id
                .get(&entity.get::<usize>("id").unwrap_or(0))
            {
                return Ok(Some(handle));
            }
            current = entity.get::<Option<Table>>("parent")?;
        }
        Ok(None)
    }

    fn joint_frame(
        &self,
        entity: &Table,
        handle: RigidBodyHandle,
        offset_x: f32,
        offset_y: f32,
    ) -> mlua::Result<nalgebra::Isometry2<f32>> {
        let owner_id = self.bodies[handle].user_data as usize;
        let owner = self
            .entity_by_id
            .get(&owner_id)
            .ok_or_else(|| mlua::Error::external("joint body owner is missing"))?;
        let scale = get_global_scale(entity)?;
        if owner.to_pointer() == entity.to_pointer() {
            return Ok(nalgebra::Isometry2::new(
                vector![offset_x * scale, offset_y * scale],
                0.0,
            ));
        }
        let (w, h) = get_global_size(entity)?;
        let (x, y, r, _, _) = physics_body_pose_from_entity(entity, w, h)?;
        let (dx, dy) = rotate_point(offset_x * scale, offset_y * scale, r);
        let (ow, oh) = get_global_size(owner)?;
        let (ox, oy, or, _, _) = physics_body_pose_from_entity(owner, ow, oh)?;
        // Use the owner's authored frame, including its kinematic target,
        // rather than adding this frame's movement into the local anchor.
        let (ax, ay) = rotate_point(x + dx - ox, y + dy - oy, -or);
        Ok(nalgebra::Isometry2::new(vector![ax, ay], r - or))
    }

    fn joint_anchor(
        &self,
        entity: &Table,
        handle: RigidBodyHandle,
        offset_x: f32,
        offset_y: f32,
    ) -> mlua::Result<nalgebra::Point2<f32>> {
        Ok(self
            .joint_frame(entity, handle, offset_x, offset_y)?
            .translation
            .vector
            .into())
    }

    fn sync_joint(
        &mut self,
        key: usize,
        a: RigidBodyHandle,
        b: RigidBodyHandle,
        data: impl Into<rapier2d::prelude::GenericJoint>,
    ) -> ImpulseJointHandle {
        let mut data = data.into();
        if let Some(&(handle, authored)) = self.joint_handles.get(&key) {
            if let Some(joint) = self.impulse_joints.get(handle) {
                if joint.body1 == a && joint.body2 == b {
                    // World/local round trips introduce sub-pixel noise on
                    // rotating ancestors. Preserve warm starts and sleep for
                    // unchanged socket anchors; real edits still wake the joint.
                    for (frame, previous) in [
                        (&mut data.local_frame1, &authored.local_frame1),
                        (&mut data.local_frame2, &authored.local_frame2),
                    ] {
                        if (frame.translation.vector - previous.translation.vector).norm_squared()
                            <= 1e-6
                        {
                            frame.translation = previous.translation;
                        }
                        if (frame.rotation / previous.rotation).angle().abs() <= 1e-5 {
                            frame.rotation = previous.rotation;
                        }
                    }
                    if authored != data {
                        if let Some(joint) = self.impulse_joints.get_mut(handle, true) {
                            joint.data = data;
                        }
                        self.joint_handles.insert(key, (handle, data));
                    }
                    return handle;
                }
            }
            self.impulse_joints.remove(handle, true);
        }
        let handle = self.impulse_joints.insert(a, b, data, true);
        self.joint_handles.insert(key, (handle, data));
        handle
    }
}

struct EntityPhysicsInfo {
    entity_id: usize,
    entity: Table,
    rigidbody: Option<Table>,
    collider: Option<Table>,
    ropes: Vec<Table>,
    bolts: Vec<Table>,
    legacy_bolts: Vec<Table>,
    fields: EntityFields,
}

fn extract_physics_components(
    components: &Table,
) -> mlua::Result<(
    Option<Table>,
    Option<Table>,
    Vec<Table>,
    Vec<Table>,
    Vec<Table>,
)> {
    let mut rigidbody: Option<Table> = None;
    let mut collider: Option<Table> = None;
    let mut ropes: Vec<Table> = Vec::new();
    let mut bolts: Vec<Table> = Vec::new();
    let mut legacy_bolts: Vec<Table> = Vec::new();

    for component in components.sequence_values::<Table>() {
        let component = match component {
            Ok(value) => value,
            Err(_) => continue,
        };
        let tag = component
            .get::<String>("__neolove_component")
            .ok()
            .unwrap_or_default();
        match tag.as_str() {
            "Rigidbody2D" => {
                if rigidbody.is_none() {
                    rigidbody = Some(component);
                }
            }
            "Collider2D" => {
                if collider.is_none() {
                    collider = Some(component);
                }
            }
            "Rope2D" => ropes.push(component),
            "Bolt2D" => bolts.push(component),
            "LegacyBolt2D" => legacy_bolts.push(component),
            _ => {}
        }
    }

    Ok((rigidbody, collider, ropes, bolts, legacy_bolts))
}

fn snapshot_value(
    lua: &Lua,
    value: Value,
    depth: usize,
    seen: &mut HashSet<usize>,
) -> Option<String> {
    match value {
        Value::Nil => Some("nil".to_string()),
        Value::Boolean(value) => Some(value.to_string()),
        Value::Integer(value) => Some(value.to_string()),
        Value::Number(value) => Some(value.to_string()),
        Value::String(value) => Some(value.to_string_lossy()),
        Value::Function(_) | Value::Thread(_) => None,
        Value::Table(table) => {
            if let (Ok(id), Ok(_)) = (
                table.raw_get::<usize>("id"),
                table.raw_get::<Table>("components"),
            ) {
                let name = table.raw_get::<String>("name").unwrap_or_default();
                return Some(if name.is_empty() {
                    format!("Entity({id})")
                } else {
                    format!("Entity(\"{name}\", {id})")
                });
            }
            if let Ok(name) = table.raw_get::<String>("__neolove_component") {
                return Some(format!("Component(\"{name}\")"));
            }
            if let (Ok(r), Ok(g), Ok(b)) = (
                table.raw_get::<f64>("r"),
                table.raw_get::<f64>("g"),
                table.raw_get::<f64>("b"),
            ) {
                let a = table.raw_get::<f64>("a").unwrap_or(255.0);
                return Some(format!("Color4({r}, {g}, {b}, {a})"));
            }
            if depth >= 2 {
                return Some("{...}".to_string());
            }
            let pointer = table.to_pointer() as usize;
            if !seen.insert(pointer) {
                return Some("<cycle>".to_string());
            }
            let mut entries = Vec::new();
            for pair in table.pairs::<Value, Value>() {
                let Ok((key, value)) = pair else { continue };
                let key = match key {
                    Value::String(key) => {
                        let key = key.to_string_lossy();
                        if key.starts_with("__") {
                            continue;
                        }
                        key
                    }
                    Value::Integer(key) => key.to_string(),
                    Value::Number(key) => key.to_string(),
                    Value::Boolean(key) => key.to_string(),
                    _ => continue,
                };
                if let Some(value) = snapshot_value(lua, value, depth + 1, seen) {
                    entries.push((key, value));
                }
            }
            seen.remove(&pointer);
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let truncated = entries.len() > 16;
            entries.truncate(16);
            let mut rendered = entries
                .into_iter()
                .map(|(key, value)| format!("{key} = {value}"))
                .collect::<Vec<_>>();
            if truncated {
                rendered.push("...".to_string());
            }
            Some(format!("{{{}}}", rendered.join(", ")))
        }
        other => {
            let tostring = lua.globals().get::<Function>("tostring").ok()?;
            tostring.call::<String>(other).ok()
        }
    }
}

/// Collect public fields for the logger's inspector, skipping internal markers,
/// methods and fields represented separately by the snapshot schema.
fn snapshot_table_fields(lua: &Lua, table: &Table, excluded: &[&str]) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for pair in table.pairs::<Value, Value>() {
        let Ok((key, value)) = pair else {
            continue;
        };
        let Value::String(name) = key else {
            continue;
        };
        let name = name.to_string_lossy();
        if name.starts_with("__") || excluded.contains(&name.as_str()) {
            continue;
        }
        let Some(rendered) = snapshot_value(lua, value, 0, &mut HashSet::new()) else {
            continue;
        };
        fields.push((name, rendered));
        if fields.len() >= 256 {
            break;
        }
    }
    fields.sort_by(|a, b| a.0.cmp(&b.0));
    fields
}

fn snapshot_component_name(component: &Table) -> String {
    component
        .raw_get::<String>("__neolove_component")
        .ok()
        .or_else(|| component.raw_get::<String>("name").ok())
        .map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Script Component".to_string())
}

pub(crate) fn is_physics_component_name(name: &str) -> bool {
    matches!(
        name,
        "Rigidbody2D" | "Collider2D" | "Rope2D" | "Bolt2D" | "LegacyBolt2D"
    )
}

/// Changes when bodies or colliders come, go or get another parent.
fn physics_topology_signature(physics_infos: &[EntityPhysicsInfo]) -> u64 {
    let mut hasher = hierarchy::IdHasher::default();
    physics_infos.len().hash(&mut hasher);

    for info in physics_infos {
        info.entity_id.hash(&mut hasher);
        info.entity.to_pointer().hash(&mut hasher);
        info.rigidbody
            .as_ref()
            .map(|value| value.to_pointer())
            .hash(&mut hasher);
        info.collider
            .as_ref()
            .map(|value| value.to_pointer())
            .hash(&mut hasher);
        if info.fields.levels.is_empty() {
            let mut parent = info.entity.get::<Option<Table>>("parent").ok().flatten();
            while let Some(entity) = parent {
                entity.get::<usize>("id").unwrap_or(0).hash(&mut hasher);
                parent = entity.get::<Option<Table>>("parent").ok().flatten();
            }
        } else {
            info.fields.parent_ids.hash(&mut hasher);
        }
    }

    hasher.finish()
}

fn physics_pivot_fraction(entity: &Table) -> (f32, f32) {
    let pivot_x = read_optional_f32(entity, "rotation_pivot_x", "rotationPivotX")
        .or_else(|| read_optional_f32(entity, "pivot_x", "pivotX"));
    let pivot_y = read_optional_f32(entity, "rotation_pivot_y", "rotationPivotY")
        .or_else(|| read_optional_f32(entity, "pivot_y", "pivotY"));
    // Match rendering and editor transforms: specifying either numeric axis
    // overrides the named pivot, and an unspecified axis is zero.
    if pivot_x.is_some() || pivot_y.is_some() {
        return (pivot_x.unwrap_or(0.0), pivot_y.unwrap_or(0.0));
    }
    if uses_middle_rotation_pivot(entity) {
        (0.5, 0.5)
    } else {
        (0.0, 0.0)
    }
}

fn physics_pivot_local_from_top_left(entity: &Table, width: f32, height: f32) -> (f32, f32) {
    let (pivot_x, pivot_y) = physics_pivot_fraction(entity);
    (width * pivot_x, height * pivot_y)
}

fn physics_body_pose_from_entity(
    entity: &Table,
    width: f32,
    height: f32,
) -> mlua::Result<(f32, f32, f32, f32, f32)> {
    let (origin_x, origin_y, rotation) = get_global_transform(entity)?;
    let (pivot_x, pivot_y) = physics_pivot_local_from_top_left(entity, width, height);
    let (rx, ry) = rotate_point(pivot_x, pivot_y, rotation);
    Ok((origin_x + rx, origin_y + ry, rotation, pivot_x, pivot_y))
}

impl EntityPhysicsInfo {
    /// Where the entity's body is; see [`physics_body_pose_from_entity`].
    fn body_pose(&self, width: f32, height: f32) -> mlua::Result<(f32, f32, f32)> {
        let levels = &self.fields.levels;
        if let Some(level) = levels.first() {
            return Ok(PlacedBody::new(levels).pose(level, width, height));
        }
        let (x, y, rotation, _, _) = physics_body_pose_from_entity(&self.entity, width, height)?;
        Ok((x, y, rotation))
    }
}

/// An entity with a body, from levels read at once.
struct PlacedBody {
    /// Everything above the entity.
    parent: Option<(Transform2D, Level)>,
}

impl PlacedBody {
    /// From the levels of an entity and its parents, outermost last.
    fn new(levels: &[Level]) -> Self {
        let parents = &levels[1..];
        let mut world = Transform2D::default();
        for (index, level) in parents.iter().enumerate().rev() {
            world = world.with_level(level, parents.get(index + 1));
        }
        Self {
            parent: parents.first().map(|level| (world, *level)),
        }
    }

    fn pose(&self, level: &Level, width: f32, height: f32) -> (f32, f32, f32) {
        let world = self
            .parent
            .map_or_else(Transform2D::default, |(world, _)| world)
            .with_level(level, self.parent.as_ref().map(|(_, level)| level));
        let (x, y, rotation) = world.position_rotation();
        let (pivot_x, pivot_y) = level.rotation_pivot();
        let (rx, ry) = rotate_point(width * pivot_x, height * pivot_y, rotation);
        (x + rx, y + ry, rotation)
    }

    /// See [`physics_entity_position_from_body`].
    fn entity_position(&self, level: &Level, body_x: f32, body_y: f32) -> (f32, f32) {
        let scale = level.scale().max(0.0);
        let (w, h) = level.size();
        let (pivot_x, pivot_y) = level.rotation_pivot();
        let (pivot_x, pivot_y) = (w.max(0.0) * scale * pivot_x, h.max(0.0) * scale * pivot_y);
        let (position_x, position_y) = level.position_pivot();
        let (position_x, position_y) = (w * scale * position_x, h * scale * position_y);
        let mut anchor = (0.0, 0.0);
        let (mut x, mut y) = (body_x, body_y);
        if let Some((world, parent)) = &self.parent {
            let (anchor_x, anchor_y) = level.anchor();
            if anchor_x != 0.0 || anchor_y != 0.0 {
                let (parent_w, parent_h) = parent.size();
                anchor = (parent_w * anchor_x, parent_h * anchor_y);
            }
            let scale = world.size_scale.max(0.0001);
            let (rx, ry) = rotate_point(body_x - world.x, body_y - world.y, -world.rotation);
            (x, y) = (rx / scale, ry / scale);
        }
        (
            x - anchor.0 + position_x - pivot_x,
            y - anchor.1 + position_y - pivot_y,
        )
    }

    fn parent_rotation(&self) -> f32 {
        self.parent.map_or(0.0, |(world, _)| world.rotation)
    }
}

fn physics_entity_position_from_body(
    entity: &Table,
    body_x: f32,
    body_y: f32,
) -> mlua::Result<(f32, f32)> {
    let local_scale = read_entity_scale(entity).max(0.0);
    let width = entity.get::<f32>("size_x").unwrap_or(0.0).max(0.0) * local_scale;
    let height = entity.get::<f32>("size_y").unwrap_or(0.0).max(0.0) * local_scale;
    let (pivot_x, pivot_y) = physics_pivot_local_from_top_left(entity, width, height);
    let (pos_pivot_x, pos_pivot_y) = get_local_position_pivot_offset(entity, local_scale)?;
    let (anchor_x, anchor_y) = get_local_anchor_offset(entity)?;

    let (parent_x, parent_y) = if let Some(parent) = entity.get::<Option<Table>>("parent")? {
        let (parent_origin_x, parent_origin_y, parent_rotation) = get_global_transform(&parent)?;
        let parent_scale = get_global_scale(&parent)?.max(0.0001);
        let (rx, ry) = rotate_point(
            body_x - parent_origin_x,
            body_y - parent_origin_y,
            -parent_rotation,
        );
        (rx / parent_scale, ry / parent_scale)
    } else {
        (body_x, body_y)
    };

    Ok((
        parent_x - anchor_x + pos_pivot_x - pivot_x,
        parent_y - anchor_y + pos_pivot_y - pivot_y,
    ))
}

fn physics_body_position_from_entity_position(
    entity: &Table,
    local_x: f32,
    local_y: f32,
) -> mlua::Result<(f32, f32)> {
    let local_scale = read_entity_scale(entity).max(0.0);
    let width = entity.get::<f32>("size_x").unwrap_or(0.0).max(0.0) * local_scale;
    let height = entity.get::<f32>("size_y").unwrap_or(0.0).max(0.0) * local_scale;
    let (pivot_x, pivot_y) = physics_pivot_local_from_top_left(entity, width, height);
    let (pos_pivot_x, pos_pivot_y) = get_local_position_pivot_offset(entity, local_scale)?;
    let (anchor_x, anchor_y) = get_local_anchor_offset(entity)?;
    let local_pivot_x = anchor_x + local_x - pos_pivot_x + pivot_x;
    let local_pivot_y = anchor_y + local_y - pos_pivot_y + pivot_y;

    if let Some(parent) = entity.get::<Option<Table>>("parent")? {
        let (parent_origin_x, parent_origin_y, parent_rotation) = get_global_transform(&parent)?;
        let parent_scale = get_global_scale(&parent)?.max(0.0);
        let (rx, ry) = rotate_point(
            local_pivot_x * parent_scale,
            local_pivot_y * parent_scale,
            parent_rotation,
        );
        Ok((parent_origin_x + rx, parent_origin_y + ry))
    } else {
        Ok((local_pivot_x, local_pivot_y))
    }
}

fn triangle_local_points(
    corner: TriangleCorner,
    pivot_x: f32,
    pivot_y: f32,
    offset_x: f32,
    offset_y: f32,
    collider_w: f32,
    collider_h: f32,
) -> ((f32, f32), (f32, f32), (f32, f32)) {
    let x0 = offset_x - pivot_x;
    let y0 = offset_y - pivot_y;
    let x1 = x0 + collider_w;
    let y1 = y0 + collider_h;

    match corner {
        TriangleCorner::BottomLeft => ((x0, y1), (x0, y0), (x1, y1)),
        TriangleCorner::BottomRight => ((x1, y1), (x1, y0), (x0, y1)),
        TriangleCorner::TopLeft => ((x0, y0), (x1, y0), (x0, y1)),
        TriangleCorner::TopRight => ((x1, y0), (x0, y0), (x1, y1)),
    }
}

/// Values by entity id.
type IdMap<V> = HashMap<usize, V, BuildIdHasher>;
type IdSet = HashSet<usize, BuildIdHasher>;
type BuildIdHasher = std::hash::BuildHasherDefault<hierarchy::IdHasher>;

fn read_id_set_from_table(table: &Table) -> IdSet {
    RawTable::new(table)
        .number_keys()
        .filter(|id| id.is_finite() && *id >= 1.0 && id.fract() == 0.0)
        .map(|id| id as usize)
        .collect()
}

fn write_id_set_to_table(lua: &Lua, ids: &IdSet) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    for id in ids {
        table.set(*id, true)?;
    }
    Ok(table)
}

fn runtime_luau_compiler() -> Compiler {
    Compiler::new()
        .set_optimization_level(2)
        .set_debug_level(1)
        .set_type_info_level(1)
}

#[cfg(any(test, target_os = "emscripten"))]
#[derive(Default)]
struct WebSceneCache {
    entries: std::collections::VecDeque<(PathBuf, Vec<u8>, Rc<[u8]>)>,
}

#[cfg(any(test, target_os = "emscripten"))]
impl WebSceneCache {
    fn load(&mut self, path: PathBuf, source: Vec<u8>) -> mlua::Result<Rc<[u8]>> {
        if let Some(index) = self
            .entries
            .iter()
            .position(|entry| entry.0 == path && entry.1 == source)
        {
            let entry = self
                .entries
                .remove(index)
                .expect("existing web scene cache entry");
            let bytecode = entry.2.clone();
            self.entries.push_back(entry);
            return Ok(bytecode);
        }
        let scene = crate::scene::Scene::from_bytes(&source)
            .map_err(|error| mlua::Error::RuntimeError(format!("loadScene: {error}")))?;
        let bytecode: Rc<[u8]> = runtime_luau_compiler()
            .compile(scene.to_luau_runtime())?
            .into();
        // Keep recently visited scenes bounded and compare file bytes on every
        // load so writes to the browser filesystem still take effect.
        self.entries.retain(|entry| entry.0 != path);
        if source.len().saturating_add(bytecode.len()) <= 512 * 1024 {
            if self.entries.len() == 8 {
                self.entries.pop_front();
            }
            self.entries.push_back((path, source, bytecode.clone()));
        }
        Ok(bytecode)
    }
}

#[cfg(test)]
#[test]
fn web_scene_cache_reuses_bytecode_and_honors_file_changes() {
    let mut cache = WebSceneCache::default();
    let path = PathBuf::from("menu.neoscene");
    let mut scene = crate::scene::Scene::default();
    let source = scene.to_bytes().unwrap();
    let first = cache.load(path.clone(), source.clone()).unwrap();
    let cached = cache.load(path.clone(), source).unwrap();
    assert!(Rc::ptr_eq(&first, &cached));

    scene.background = [10, 20, 30, 255];
    let updated = cache.load(path, scene.to_bytes().unwrap()).unwrap();
    assert_ne!(first.as_ref(), updated.as_ref());
    assert_eq!(cache.entries.len(), 1);
}

impl Runtime {
    #[cfg(not(neolove_packaged))]
    pub(crate) fn lua(&self) -> &Lua {
        &self.lua
    }

    pub fn new(env: PathBuf) -> Runtime {
        Self::with_data_root(env.clone(), env)
    }

    pub fn with_data_root(env: PathBuf, data_root: PathBuf) -> Runtime {
        Runtime {
            editor_preview: false,
            editor_hud_layout: false,
            editor_camera_3d: None,
            editor_camera_2d: None,
            #[cfg(all(
                feature = "scripting",
                not(target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            script_runtime: None,
            #[cfg(all(
                feature = "scripting",
                not(target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            other_runtimes: Rc::default(),
            shader_time: 0.0,
            #[cfg(all(
                any(feature = "scripting", target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            native_modules: None,
            viewport_scene: None,
            viewport_depth: 0,
            entities: Rc::new(RefCell::new(Default::default())),
            entity_listeners: Rc::new(RefCell::new(HashMap::new())),
            next_entity_listener_id: Rc::new(RefCell::new(1)),
            hovered_entity_ids: Rc::new(RefCell::new(HashSet::new())),
            entity_hover_initialized: Rc::new(Cell::new(false)),
            systems: Rc::new(RefCell::new(Vec::new())),
            pending_component_awakes: Rc::new(RefCell::new(Vec::new())),
            environment: env,
            data_root,
            lua: Lua::new(),
            #[cfg(not(neolove_2d))]
            mesh_renderer_update: None,
            #[cfg(not(neolove_2d))]
            static_mesh_cache: Default::default(),
            drawable_updates: None,
            idle_updates: Vec::new(),
            physics_access: None,
            physics_infos: Vec::new(),
            cached_commands: Vec::new(),
            drawables: Default::default(),
            clipping_used: false,
            entity_order: Vec::new(),
            entity_max: 1,
            exit_requested: Rc::new(RefCell::new(false)),
            exit_reason: Rc::new(RefCell::new(None)),
            physics_world: Default::default(),
            physics_signature: 0,
            physics_ever_registered: Rc::new(Cell::new(false)),
            platform: new_shared_platform_state(),
            render_state: new_shared_render_state(),
            root_table: None,
            mouse_table_key: None,
            window_table_key: None,
            app_table_key: None,
            max_fps_state: Rc::new(RefCell::new(None)),
            show_fps_state: Rc::new(RefCell::new(None)),
            async_tasks: Rc::new(RefCell::new(Vec::new())),
            async_cancelled: Rc::new(RefCell::new(HashSet::new())),
            next_async_id: Rc::new(Cell::new(1)),
            log_sink: Rc::new(RefCell::new(None)),
        }
    }

    /// Mirror runtime `print`/error output to `sink` (in addition to stdout) so
    /// the editor's logger window can display it live.
    pub fn set_log_sink(&self, sink: std::sync::mpsc::Sender<RuntimeLogLine>) {
        *self.log_sink.borrow_mut() = Some(sink);
    }

    /// Push a line to the log sink if one is installed. Never fails the caller —
    /// a disconnected observer simply drops the line.
    fn forward_log(
        log_sink: &Rc<RefCell<Option<std::sync::mpsc::Sender<RuntimeLogLine>>>>,
        level: &str,
        message: String,
    ) {
        if let Some(sink) = log_sink.borrow().as_ref() {
            let _ = sink.send(RuntimeLogLine {
                level: level.to_string(),
                message,
                ..RuntimeLogLine::default()
            });
        }
    }

    /// Walk the live entity tree into a serializable snapshot for the editor's
    /// logger window. Reads the authoritative live Lua entity/component tables.
    /// Best-effort: anything unreadable is skipped.
    pub fn snapshot_entities(&self) -> Vec<EntitySnapshot> {
        let entities = self.entities.borrow();
        let mut out = Vec::with_capacity(entities.len());
        for entity in entities.values() {
            let Ok(table) = self.lua.registry_value::<Table>(&entity.luau_key) else {
                continue;
            };
            let read_f32 = |key: &str| {
                table
                    .get::<f32>(key)
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or(0.0)
            };
            let components = table
                .raw_get::<Table>("components")
                .ok()
                .map(|components| {
                    components
                        .sequence_values::<Table>()
                        .filter_map(Result::ok)
                        .map(|component| ComponentSnapshot {
                            name: snapshot_component_name(&component),
                            source_index: component
                                .raw_get::<usize>("__neolove_editor_component_index")
                                .ok(),
                            source_key: component
                                .raw_get::<String>("__neolove_editor_component_key")
                                .ok(),
                            fields: snapshot_table_fields(&self.lua, &component, &["entity"]),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let parent = table
                .raw_get::<Table>("parent")
                .ok()
                .and_then(|parent| parent.raw_get::<usize>("id").ok());
            let mut fields = snapshot_table_fields(
                &self.lua,
                &table,
                &["id", "name", "parent", "children", "components"],
            );
            if !fields.iter().any(|(name, _)| name == "enabled") {
                fields.push(("enabled".to_string(), "true".to_string()));
                fields.sort_by(|a, b| a.0.cmp(&b.0));
            }
            out.push(EntitySnapshot {
                id: entity.id,
                source_id: table.raw_get::<u64>("__neolove_editor_source_id").ok(),
                name: table.get::<String>("name").unwrap_or_default(),
                parent,
                x: read_f32("x"),
                y: read_f32("y"),
                rotation: read_f32("rotation"),
                scale: table
                    .get::<f32>("scale")
                    .ok()
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.0),
                enabled: table.get::<bool>("enabled").unwrap_or(true),
                fields,
                components,
            });
        }
        out.sort_by_key(|entity| entity.id);
        out
    }

    pub(crate) fn platform_state(&self) -> SharedPlatformState {
        self.platform.clone()
    }

    pub(crate) fn render_state(&self) -> SharedRenderState {
        self.render_state.clone()
    }

    pub fn set_platform_window_state(&self, width: f32, height: f32) {
        let width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        let height = if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        };
        let mut platform = lock_platform_state(&self.platform);
        platform.set_window(WindowState { width, height });
    }

    pub fn add_platform_raw_mouse_motion(&self, dx: f32, dy: f32) {
        lock_platform_state(&self.platform).add_raw_mouse_motion(dx, dy);
    }

    pub fn set_platform_mouse_state(&self, x: f32, y: f32) {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = if y.is_finite() { y } else { 0.0 };
        let mut platform = lock_platform_state(&self.platform);
        platform.set_mouse_position(x, y);
    }

    pub fn max_fps(&self) -> Option<f32> {
        #[cfg(target_os = "emscripten")]
        {
            return *self.max_fps_state.borrow();
        }

        #[cfg(not(target_os = "emscripten"))]
        self.resolve_app_max_fps().ok().flatten()
    }

    pub fn show_fps(&self) -> bool {
        #[cfg(target_os = "emscripten")]
        {
            return (*self.show_fps_state.borrow()).unwrap_or(true);
        }

        #[cfg(not(target_os = "emscripten"))]
        self.resolve_app_show_fps().unwrap_or(true)
    }

    #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
    pub(crate) fn shutdown_steam(&self) {
        if let Err(error) = crate::servers::shutdown_steam(&self.lua) {
            eprintln!("Steam shutdown failed: {error}");
        }
        crate::discord::shutdown(&self.lua);
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn steam_overlay_active(&self) -> bool {
        crate::servers::steam_overlay_active(&self.lua)
    }

    /// True while the Steam or Discord overlay is open over the game.
    pub(crate) fn platform_overlay_active(&self) -> bool {
        #[cfg(target_os = "linux")]
        if self.steam_overlay_active() {
            return true;
        }
        crate::discord::overlay_active(&self.lua)
    }

    pub fn exit_requested(&self) -> bool {
        *self.exit_requested.borrow()
    }

    pub fn exit_reason(&self) -> Option<String> {
        self.exit_reason.borrow().clone()
    }

    #[cfg(not(target_os = "emscripten"))]
    fn ensure_runtime_table(
        lua: &Lua,
        globals: &Table,
        key_slot: &mut Option<RegistryKey>,
        global_name: &str,
    ) -> mlua::Result<Table> {
        if let Some(key) = key_slot.as_ref() {
            return lua.registry_value(key);
        }

        let table = lua.create_table()?;
        globals.set(global_name, table.clone())?;
        *key_slot = Some(lua.create_registry_value(table.clone())?);
        Ok(table)
    }

    #[cfg(target_os = "emscripten")]
    fn install_mouse_table_proxy(&mut self) -> mlua::Result<()> {
        if self.mouse_table_key.is_some() {
            return Ok(());
        }

        let table = self.lua.create_table()?;
        let metatable = self.lua.create_table()?;
        let platform = self.platform.clone();
        let index = self
            .lua
            .create_function(move |_lua, (_table, key): (Table, String)| {
                let mouse = lock_platform_state(&platform).mouse();
                Ok(match key.as_str() {
                    "x" => Value::Number(mouse.x as f64),
                    "y" => Value::Number(mouse.y as f64),
                    "dx" | "delta_x" | "deltaX" => Value::Number(mouse.delta_x as f64),
                    "dy" | "delta_y" | "deltaY" => Value::Number(mouse.delta_y as f64),
                    _ => Value::Nil,
                })
            })?;
        metatable.raw_set("__index", index)?;
        table.set_metatable(Some(metatable))?;
        table.set_readonly(true);
        let globals = self.lua.globals();
        globals.raw_set("mouse", table.clone())?;
        self.mouse_table_key = Some(self.lua.create_registry_value(table)?);
        Ok(())
    }

    #[cfg(target_os = "emscripten")]
    fn install_window_table_proxy(&mut self) -> mlua::Result<()> {
        if self.window_table_key.is_some() {
            return Ok(());
        }

        let table = self.lua.create_table()?;
        let metatable = self.lua.create_table()?;
        let platform = self.platform.clone();
        let index = self
            .lua
            .create_function(move |_lua, (_table, key): (Table, String)| {
                let window = lock_platform_state(&platform).window();
                Ok(match key.as_str() {
                    "x" | "width" => Value::Number(window.width as f64),
                    "y" | "height" => Value::Number(window.height as f64),
                    _ => Value::Nil,
                })
            })?;
        metatable.raw_set("__index", index)?;
        // Scripts may assign the size, as on desktop, where the real size replaces
        // it in the next frame. Here the browser decides it from the start.
        let new_index =
            self.lua
                .create_function(|_lua, (table, key, value): (Table, Value, Value)| {
                    let is_size = key.as_string().is_some_and(|key| {
                        matches!(&*key.as_bytes(), b"x" | b"y" | b"width" | b"height")
                    });
                    if is_size {
                        Ok(())
                    } else {
                        table.raw_set(key, value)
                    }
                })?;
        metatable.raw_set("__newindex", new_index)?;
        table.set_metatable(Some(metatable))?;
        let globals = self.lua.globals();
        globals.raw_set("window", table.clone())?;
        self.window_table_key = Some(self.lua.create_registry_value(table)?);
        Ok(())
    }

    fn set_mouse_table(&mut self) -> mlua::Result<()> {
        #[cfg(target_os = "emscripten")]
        self.install_mouse_table_proxy()?;

        #[cfg(not(target_os = "emscripten"))]
        {
            let mouse = lock_platform_state(&self.platform).mouse();
            let globals = self.lua.globals();
            let mouse_table = Self::ensure_runtime_table(
                &self.lua,
                &globals,
                &mut self.mouse_table_key,
                "mouse",
            )?;
            mouse_table.raw_set("x", mouse.x)?;
            mouse_table.raw_set("y", mouse.y)?;
        }
        Ok(())
    }

    fn install_window_controls(&self) -> mlua::Result<()> {
        let window: Table = self.lua.globals().get("window")?;
        let platform = self.platform.clone();
        window.set(
            "setPosition",
            self.lua.create_function(move |_, (x, y): (f64, f64)| {
                if !x.is_finite()
                    || !y.is_finite()
                    || x.abs() > i32::MAX as f64
                    || y.abs() > i32::MAX as f64
                {
                    return Err(mlua::Error::external(
                        "window position must contain finite screen coordinates",
                    ));
                }
                let mut state = lock_platform_state(&platform);
                if !state.allow_window_movement {
                    return Ok(false);
                }
                state.requested_window_position = Some((x, y));
                Ok(true)
            })?,
        )?;
        let platform = self.platform.clone();
        window.set(
            "getPosition",
            self.lua.create_function(move |_, ()| {
                let position = lock_platform_state(&platform).window_position;
                Ok((position.map(|p| p.0), position.map(|p| p.1)))
            })?,
        )?;
        let platform = self.platform.clone();
        window.set(
            "setDecorations",
            self.lua.create_function(move |_, enabled: bool| {
                lock_platform_state(&platform).requested_decorations = Some(enabled);
                Ok(())
            })?,
        )?;
        let platform = self.platform.clone();
        window.set(
            "setFullscreen",
            self.lua.create_function(move |_, enabled: bool| {
                let mut state = lock_platform_state(&platform);
                state.requested_fullscreen = Some(enabled);
                // Report the new state straight away so a toggle pressed twice in one
                // frame doesn't read the old value.
                state.window_fullscreen = enabled;
                Ok(())
            })?,
        )?;
        let platform = self.platform.clone();
        window.set(
            "isFullscreen",
            self.lua.create_function(move |_, ()| {
                Ok(lock_platform_state(&platform).window_fullscreen)
            })?,
        )?;
        Ok(())
    }

    fn install_viewport_component(&self) -> mlua::Result<()> {
        let component = self.lua.create_table()?;
        component.set("__neolove_core_component", true)?;
        component.set("NEOLOVE_RENDERING", true)?;
        component.set(
            "awake",
            self.lua
                .create_function(|_, (_, component): (Table, Table)| {
                    component.set("__neolove_component", "Viewport2D")?;
                    component.set("scene", "")?;
                    component.set("visible", true)?;
                    component.set("paused", false)?;
                    component.set("input_enabled", false)?;
                    component.set("mouse_input", true)?;
                    component.set("keyboard_input", true)?;
                    component.set("focus_on_click", true)?;
                    component.set("focused", false)?;
                    component.set("resolution_x", 320.0)?;
                    component.set("resolution_y", 180.0)?;
                    component.raw_set("__viewport_state", Value::Nil)?;
                    Ok(())
                })?,
        )?;
        let root = self.environment.clone();
        let data_root = self.data_root.clone();
        let depth = self.viewport_depth;
        let platform = self.platform.clone();
        let render_state = self.render_state.clone();
        component.set("update", self.lua.create_function(move |lua, (entity, component, dt): (Table, Table, f32)| {
            use crate::renderer::{DrawCommand, Rect, Vec2, TextureFilter};
            let scene = component.get::<String>("scene")?;
            if scene.trim().is_empty() {
                component.raw_set("__viewport_state", Value::Nil)?;
                return Ok(());
            }
            if !component.get::<bool>("visible").unwrap_or(true) { return Ok(()); }
            let (w, h) = get_global_size(&entity)?;
            if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 { return Ok(()); }
            let resolution = |key| -> mlua::Result<u32> {
                let value = component.get::<f32>(key)?;
                if !value.is_finite() { return Err(mlua::Error::external("Viewport2D resolution must be finite")); }
                Ok(value.clamp(1.0, 2048.0).round() as u32)
            };
            let rw = resolution("resolution_x")?;
            let rh = resolution("resolution_y")?;
            let mut stored = component.raw_get::<Option<mlua::AnyUserData>>("__viewport_state")?;
            let reload = match &stored {
                Some(value) => {
                    let state = value.borrow::<ViewportScene>()?;
                    state.path != scene || state.owner != component.to_pointer() as usize
                },
                None => true,
            };
            if reload {
                if depth >= 8 { return Err(mlua::Error::external("Viewport2D scene nesting exceeds 8 levels (check for recursive scenes)")); }
                let mut runtime = Runtime::with_data_root(root.clone(), data_root.clone());
                runtime.viewport_scene = Some(scene.clone());
                runtime.viewport_depth = depth + 1;
                runtime.set_platform_window_state(rw as f32, rh as f32);
                runtime.start()?;
                let value = lua.create_userdata(ViewportScene {
                    owner: component.to_pointer() as usize,
                    path: scene,
                    runtime,
                    renderer: crate::renderer::SoftwareRenderer::new(rw, rh),
                    image: crate::assets::ImageHandle::from_rgba_image(image::RgbaImage::new(rw, rh)),
                    rendered: false,
                })?;
                component.raw_set("__viewport_state", value.clone())?;
                stored = Some(value);
            }
            let stored = stored.expect("viewport initialized");
            let mut viewport = stored.borrow_mut::<ViewportScene>()?;
            let (x, y, rotation) = get_global_transform(&entity)?;
            let (px, py) = get_global_rotation_pivot(&entity)?;
            let (x, y, pivot) = if uses_middle_pivot(&entity) {
                (px - w * 0.5, py - h * 0.5, Vec2 { x: px, y: py })
            } else { (x, y, Vec2 { x, y }) };
            let paused = component.get::<bool>("paused").unwrap_or(false);
            let resized = viewport.renderer.dimensions() != (rw, rh);
            let advance = !paused || !viewport.rendered || resized;
            let (mouse, input, offset) = {
                let state = lock_platform_state(&platform);
                let offset = render_state.lock().map_err(|_| mlua::Error::external("render lock poisoned"))?.draw_camera_offset();
                (state.mouse(), state.input().clone(), offset)
            };
            // Undo the parent camera and entity rotation before scaling into scene coordinates.
            let dx = mouse.x - offset.x - pivot.x;
            let dy = mouse.y - offset.y - pivot.y;
            let (sin, cos) = rotation.sin_cos();
            let lx = dx * cos + dy * sin + pivot.x - x;
            let ly = -dx * sin + dy * cos + pivot.y - y;
            let inside = lx >= 0.0 && ly >= 0.0 && lx < w && ly < h;
            let enabled = component.get::<bool>("input_enabled").unwrap_or(false);
            let mut focused = component.get::<bool>("focused").unwrap_or(false);
            if component.get::<bool>("focus_on_click").unwrap_or(true) && !input.mouse_pressed.is_empty() {
                focused = inside && enabled;
                component.set("focused", focused)?;
            }
            let pointer = enabled && inside && component.get::<bool>("mouse_input").unwrap_or(true);
            let keyboard = enabled && focused && component.get::<bool>("keyboard_input").unwrap_or(true);
            if advance {
                let mut state = lock_platform_state(&viewport.runtime.platform);
                let previous = state.input().clone();
                state.begin_frame();
                state.set_mouse_position(if pointer { lx * rw as f32 / w } else { -1.0 }, if pointer { ly * rh as f32 / h } else { -1.0 });
                let target = state.input_mut();
                *target = crate::platform::InputState::default();
                if pointer {
                    target.mouse_down = input.mouse_down.clone();
                    target.mouse_pressed = input.mouse_pressed.clone();
                    target.wheel_x = input.wheel_x;
                    target.wheel_y = input.wheel_y;
                }
                if keyboard {
                    target.keys_down = input.keys_down.clone();
                    target.keys_pressed = input.keys_pressed.clone();
                    target.last_key_pressed = input.last_key_pressed.clone();
                    target.char_pressed = input.char_pressed.clone();
                }
                target.mouse_released = previous.mouse_down.difference(&target.mouse_down).cloned().collect();
                target.keys_released = previous.keys_down.difference(&target.keys_down).cloned().collect();
                if pointer { target.mouse_released.extend(input.mouse_released.iter().cloned()); }
                if keyboard { target.keys_released.extend(input.keys_released.iter().cloned()); }
            }
            viewport.runtime.set_platform_window_state(rw as f32, rh as f32);
            if advance {
                viewport.runtime.update(if paused { 0.0 } else { dt }).map_err(mlua::Error::external)?;
                viewport.renderer.resize(rw, rh);
                let child_platform = viewport.runtime.platform_state();
                let child_render = viewport.runtime.render_state();
                {
                    let mut state = lock_platform_state(&child_platform);
                    let clear = state.clear_color();
                    let premultiply = |value: u8| ((value as u16 * clear.a as u16 + 127) / 255) as u8;
                    state.set_clear_color(PlatformColor::rgba(premultiply(clear.r), premultiply(clear.g), premultiply(clear.b), clear.a));
                }
                viewport.renderer.render(&child_platform, &child_render).map_err(mlua::Error::external)?;
                // Software blending produces premultiplied pixels; image commands expect straight RGBA.
                let mut pixels = viewport.renderer.pixels().to_vec();
                for pixel in pixels.chunks_exact_mut(4) {
                    let alpha = pixel[3] as u32;
                    for channel in &mut pixel[..3] {
                        *channel = if alpha == 0 { 0 } else { ((*channel as u32 * 255 + alpha / 2) / alpha).min(255) as u8 };
                    }
                }
                let pixels = image::RgbaImage::from_raw(rw, rh, pixels).expect("RGBA viewport buffer");
                viewport.image.replace_rgba_image(pixels)?;
                viewport.rendered = true;
            }
            // Viewports stay pixel-crisp unless the component asks otherwise;
            // "inherit" follows the project-wide `app.textureFilter`.
            let viewport_filter = match component.get::<Option<String>>("filter").ok().flatten() {
                Some(name) if name.trim().eq_ignore_ascii_case("inherit") => crate::core::app_texture_filter(lua),
                Some(name) => TextureFilter::parse(&name).unwrap_or(TextureFilter::Nearest),
                None => TextureFilter::Nearest,
            };
            render_state.lock().map_err(|_| mlua::Error::external("render lock poisoned"))?.queue(DrawCommand::Image {
                image: viewport.image.clone(), dest: Rect { x, y, w, h }, source: None,
                rotation, pivot, tint: PlatformColor::rgba(255, 255, 255, 255),
                filter: viewport_filter, shader: None,
            });
            Ok(())
        })?)?;
        self.lua
            .globals()
            .get::<Table>("core")?
            .set("Viewport2D", component)?;
        Ok(())
    }

    fn set_window_table(&mut self) -> mlua::Result<()> {
        #[cfg(target_os = "emscripten")]
        self.install_window_table_proxy()?;

        #[cfg(not(target_os = "emscripten"))]
        {
            let window = lock_platform_state(&self.platform).window();
            let globals = self.lua.globals();
            let table = Self::ensure_runtime_table(
                &self.lua,
                &globals,
                &mut self.window_table_key,
                "window",
            )?;
            table.raw_set("x", window.width)?;
            table.raw_set("y", window.height)?;

            if let Some(root) = self.root_table.as_ref() {
                root.raw_set("size_x", window.width)?;
                root.raw_set("size_y", window.height)?;
            }
        }
        Ok(())
    }

    fn app_table(&self) -> mlua::Result<Table> {
        match self.lua.globals().raw_get::<Value>("app")? {
            Value::Table(app) => Ok(app),
            _ => {
                if let Some(key) = &self.app_table_key {
                    return self.lua.registry_value(key);
                }
                Err(mlua::Error::RuntimeError(
                    "global app table is missing".to_string(),
                ))
            }
        }
    }

    fn resolve_app_clear_color(&self) -> mlua::Result<PlatformColor> {
        if lock_platform_state(&self.platform).transparent_window {
            return Ok(PlatformColor::rgba(0, 0, 0, 0));
        }
        let app = self.app_table()?;
        let bg = match app.raw_get::<Value>("bg")? {
            Value::Table(bg) => Some(bg),
            _ => self.lua.globals().get::<Table>("bg").ok(),
        };
        let Some(bg) = bg else {
            return Ok(PlatformColor::WHITE);
        };
        Ok(table_to_platform_color(&bg))
    }

    fn resolve_app_antialiasing(&self) -> mlua::Result<Antialiasing> {
        let app = self.app_table()?;
        let value = app
            .raw_get::<Option<String>>("antiAliasing")?
            .or_else(|| app.raw_get::<Option<String>>("antialiasing").ok().flatten())
            .unwrap_or_else(|| "high".to_string());
        Ok(Antialiasing::parse(&value))
    }

    fn resolve_app_nearest_neighbor_scaling(&self) -> mlua::Result<bool> {
        let app = self.app_table()?;
        if let Some(filter) = app
            .raw_get::<Option<String>>("textureFilter")?
            .and_then(|value| crate::renderer::TextureFilter::parse(&value))
        {
            return Ok(filter == crate::renderer::TextureFilter::Nearest);
        }
        Ok(app
            .raw_get::<Option<bool>>("nearestNeighborScaling")?
            .unwrap_or(true))
    }

    #[cfg(not(target_os = "emscripten"))]
    fn resolve_app_max_fps(&self) -> mlua::Result<Option<f32>> {
        let app = self.app_table()?;
        Ok(app
            .raw_get::<Option<f32>>("maxFps")?
            .filter(|fps| fps.is_finite() && *fps > 0.0))
    }

    #[cfg(not(target_os = "emscripten"))]
    fn resolve_app_show_fps(&self) -> mlua::Result<bool> {
        let app = self.app_table()?;
        Ok(app.raw_get::<Option<bool>>("showFps")?.unwrap_or(true))
    }

    fn install_async_module(&self) -> mlua::Result<()> {
        self.async_tasks.borrow_mut().clear();
        self.async_cancelled.borrow_mut().clear();
        self.next_async_id.set(1);

        let module = self.lua.create_table()?;
        let metatable = self.lua.create_table()?;
        let tasks = self.async_tasks.clone();
        let cancelled = self.async_cancelled.clone();
        let next_id = self.next_async_id.clone();
        let call =
            self.lua
                .create_function(move |lua, (_module, callback): (Table, Function)| {
                    let id = next_id.get();
                    next_id.set(id.saturating_add(1));

                    let handle = lua.create_table()?;
                    handle.raw_set("id", id)?;
                    handle.raw_set("done", false)?;
                    handle.raw_set("cancelled", false)?;
                    handle.raw_set("status", "queued")?;
                    handle.raw_set("error", Value::Nil)?;
                    handle.raw_set("result", Value::Nil)?;
                    handle.raw_set("results", lua.create_table()?)?;

                    let is_done =
                        lua.create_function(|_lua, handle: Table| handle.raw_get::<bool>("done"))?;
                    handle.raw_set("isDone", is_done.clone())?;
                    handle.raw_set("IsDone", is_done)?;

                    let task_cancelled = cancelled.clone();
                    let cancel = lua.create_function(move |_lua, handle: Table| {
                        if handle.raw_get::<bool>("done")? {
                            return Ok(false);
                        }
                        task_cancelled.borrow_mut().insert(id);
                        handle.raw_set("done", true)?;
                        handle.raw_set("cancelled", true)?;
                        handle.raw_set("status", "cancelled")?;
                        Ok(true)
                    })?;
                    handle.raw_set("cancel", cancel.clone())?;
                    handle.raw_set("Cancel", cancel)?;

                    let get_status = lua.create_function(|_lua, handle: Table| {
                        handle.raw_get::<String>("status")
                    })?;
                    handle.raw_set("getStatus", get_status.clone())?;
                    handle.raw_set("GetStatus", get_status)?;

                    let get_error = lua.create_function(|_lua, handle: Table| {
                        handle.raw_get::<Option<String>>("error")
                    })?;
                    handle.raw_set("getError", get_error.clone())?;
                    handle.raw_set("GetError", get_error)?;

                    let get_result = lua.create_function(|_lua, handle: Table| {
                        let results = handle.raw_get::<Table>("results")?;
                        let mut values = Vec::with_capacity(results.raw_len());
                        for index in 1..=results.raw_len() {
                            values.push(results.raw_get::<Value>(index)?);
                        }
                        Ok(MultiValue::from_vec(values))
                    })?;
                    handle.raw_set("getResult", get_result.clone())?;
                    handle.raw_set("GetResult", get_result)?;

                    tasks.borrow_mut().push(AsyncTask {
                        id,
                        thread: lua.create_thread(callback)?,
                        handle: handle.clone(),
                    });
                    Ok(handle)
                })?;
        metatable.raw_set("__call", call)?;
        module.set_metatable(Some(metatable))?;

        let yield_now: Function = self
            .lua
            .load("return function(...) return coroutine.yield(...) end")
            .eval()?;
        module.raw_set("yield", yield_now)?;

        let tasks = self.async_tasks.clone();
        module.raw_set(
            "count",
            self.lua.create_function(move |_lua, ()| {
                Ok(tasks
                    .borrow()
                    .iter()
                    .filter(|task| !task.handle.raw_get::<bool>("done").unwrap_or(true))
                    .count())
            })?,
        )?;

        let tasks = self.async_tasks.clone();
        let cancelled = self.async_cancelled.clone();
        module.raw_set(
            "cancelAll",
            self.lua.create_function(move |_lua, ()| {
                let mut count = 0;
                for task in tasks.borrow().iter() {
                    if !task.handle.raw_get::<bool>("done")? {
                        cancelled.borrow_mut().insert(task.id);
                        task.handle.raw_set("done", true)?;
                        task.handle.raw_set("cancelled", true)?;
                        task.handle.raw_set("status", "cancelled")?;
                        count += 1;
                    }
                }
                Ok(count)
            })?,
        )?;

        self.lua.globals().raw_set("async", module)
    }

    fn poll_async_tasks(&self) {
        // Tasks stay in the list while they run: they may count or cancel others.
        let tasks = self.async_tasks.borrow().clone();
        let cancelled = |id| self.async_cancelled.borrow().contains(&id);

        for task in tasks {
            if cancelled(task.id) {
                continue;
            }

            let _ = task.handle.raw_set("status", "running");
            let result = task.thread.resume::<MultiValue>(());
            if result.is_ok() && cancelled(task.id) {
                let _ = task.handle.raw_set("status", "cancelled");
                continue;
            }
            match result {
                Ok(_values) if task.thread.status() == ThreadStatus::Resumable => {
                    let _ = task.handle.raw_set("status", "suspended");
                }
                Ok(values) => {
                    let values = values.into_vec();
                    let results = match task.handle.raw_get::<Table>("results") {
                        Ok(results) => results,
                        Err(error) => {
                            eprintln!(
                                "\x1b[31mLua async task error:\x1b[0m Failed to store result: {}",
                                describe_lua_error(&error)
                            );
                            continue;
                        }
                    };
                    for (index, value) in values.iter().cloned().enumerate() {
                        let _ = results.raw_set(index + 1, value);
                    }
                    let _ = task
                        .handle
                        .raw_set("result", values.first().cloned().unwrap_or(Value::Nil));
                    let _ = task.handle.raw_set("status", "completed");
                    let _ = task.handle.raw_set("done", true);
                }
                Err(error) => {
                    let message = describe_lua_error(&error);
                    let _ = task.handle.raw_set("error", message.clone());
                    let _ = task.handle.raw_set("status", "error");
                    let _ = task.handle.raw_set("done", true);
                    eprintln!("\x1b[31mLua async task error:\x1b[0m\n{message}");
                }
            }
        }

        self.async_tasks
            .borrow_mut()
            .retain(|task| !task.handle.raw_get::<bool>("done").unwrap_or(true));
        self.async_cancelled.borrow_mut().clear();
    }

    /// The tables of a component found by the entity scan, if it still exists.
    fn resolve_component_record(
        &self,
        record: &ComponentRecord,
    ) -> mlua::Result<Option<RenderingComponent>> {
        let entities = self.entities.borrow();
        let Some(entity) = entities.get(&record.entity) else {
            return Ok(None);
        };
        let entity: Table = self.lua.registry_value(&entity.luau_key)?;
        drop(entities);
        let Ok(components) = entity.get::<Table>("components") else {
            return Ok(None);
        };
        let is_record = |component: &Table| component.to_pointer() as usize == record.address;
        // Usually still in place; otherwise a script removed one before it.
        let component = components
            .get::<Table>(record.index)
            .ok()
            .filter(&is_record)
            .or_else(|| {
                components
                    .sequence_values::<Table>()
                    .flatten()
                    .find(&is_record)
            });
        Ok(component.and_then(|component| {
            let update = component.get::<Function>("update").ok()?;
            Some(RenderingComponent::Other(
                record.entity,
                record.index,
                entity,
                component,
                update,
            ))
        }))
    }

    fn has_pending_component_awakes(&self) -> bool {
        !self.pending_component_awakes.borrow().is_empty()
    }

    fn drain_pending_component_awakes(&self) -> mlua::Result<()> {
        loop {
            let pending = std::mem::take(&mut *self.pending_component_awakes.borrow_mut());
            if pending.is_empty() {
                return Ok(());
            }

            for PendingComponentAwake { entity, component } in pending {
                if self.editor_preview
                    && !component.get::<bool>("NEOLOVE_RENDERING").unwrap_or(false)
                {
                    continue;
                }
                if !component_is_attached_to_entity(&entity, &component) {
                    continue;
                }
                let Ok(awake) = component.get::<Function>("awake") else {
                    continue;
                };
                let component_name = describe_component_name(&component, Some(&entity));
                protect_lua_call(
                    &format!("running component awake callback ({component_name})"),
                    || awake.call::<()>((&entity, &component)),
                )?;
            }
        }
    }

    /// Replace `print` with one that still writes to stdout but also mirrors
    /// each line to the optional log sink (the editor's logger window).
    fn install_log_forwarder(&self) -> mlua::Result<()> {
        let log_sink = self.log_sink.clone();
        let print = self
            .lua
            .create_function(move |lua, args: mlua::Variadic<Value>| {
                // Mirror Luau's `print`: tab-separated `tostring` of each arg.
                let tostring: mlua::Function = lua.globals().get("tostring")?;
                let mut parts = Vec::with_capacity(args.len());
                for value in args {
                    parts.push(tostring.call::<String>(value)?);
                }
                let line = parts.join("\t");
                println!("{line}");
                Runtime::forward_log(&log_sink, "info", line);
                Ok(())
            })?;
        self.lua.globals().set("print", print)?;
        Ok(())
    }

    pub fn start(&mut self) -> mlua::Result<()> {
        self.start_with_source(None)
    }

    #[cfg(not(neolove_packaged))]
    pub(crate) fn start_scene_file(&mut self, scene: &str) -> mlua::Result<()> {
        self.viewport_scene = Some(scene.to_string());
        self.start()
    }

    /// Initialize the normal engine modules and authored core components, but
    /// never execute the project's entry point or behaviour scripts in Edit.
    #[cfg(not(neolove_packaged))]
    pub(crate) fn start_editor_scene(&mut self, scene: &crate::scene::Scene) -> mlua::Result<()> {
        self.editor_preview = true;
        let mut authored = scene.clone();
        for entity in &mut authored.entities {
            for component in &mut entity.components {
                if matches!(component, crate::scene::Component::Script { .. }) {
                    // Keep authored component indices stable for references.
                    *component = crate::scene::Component::Core {
                        name: "__EditorPausedBehaviour".into(),
                        props: Vec::new(),
                    };
                }
            }
        }
        self.start_with_source(Some(&authored.to_luau_runtime()))
    }

    /// Write authored transform fields straight into live entities of the
    /// edit-mode preview, keyed by editor source id, so moving parts doesn't
    /// rebuild the whole preview world. Returns false unless every id was
    /// found and written (the caller then rebuilds).
    #[cfg(not(neolove_packaged))]
    pub(crate) fn set_editor_entity_fields(
        &self,
        updates: &HashMap<u64, Vec<(&'static str, f32)>>,
    ) -> bool {
        if updates.is_empty() {
            return true;
        }
        let entities = self.entities.borrow();
        let mut written = 0;
        for entity in entities.values() {
            let Ok(table) = self.lua.registry_value::<Table>(&entity.luau_key) else {
                continue;
            };
            let Some(fields) = table
                .raw_get::<u64>("__neolove_editor_source_id")
                .ok()
                .and_then(|id| updates.get(&id))
            else {
                continue;
            };
            if !fields
                .iter()
                .all(|(key, value)| table.set(*key, *value).is_ok())
            {
                return false;
            }
            written += 1;
        }
        written == updates.len()
    }

    /// Draw the meshes of the editor entities in `ids` at `alpha` (0..1) of
    /// their colour's opacity, and restore every other entity's. The editor
    /// ghosts parts this way while they are dragged. Each renderer keeps its
    /// own colour under `__neolove_editor_color` until it is restored, so a
    /// colour table shared between parts is never modified.
    #[cfg(not(neolove_packaged))]
    pub(crate) fn set_editor_entity_ghosts(
        &self,
        ids: &std::collections::HashSet<u64>,
        alpha: f32,
    ) {
        const SAVED: &str = "__neolove_editor_color";
        const GHOSTED: &str = "__neolove_editor_ghosted";
        let entities = self.entities.borrow();
        for entity in entities.values() {
            let Ok(table) = self.lua.registry_value::<Table>(&entity.luau_key) else {
                continue;
            };
            let ghost = table
                .raw_get::<u64>("__neolove_editor_source_id")
                .is_ok_and(|id| ids.contains(&id));
            let Ok(components) = table.raw_get::<Table>("components") else {
                continue;
            };
            for component in components.sequence_values::<Table>().flatten() {
                let is_mesh = component
                    .get::<String>("__neolove_component")
                    .is_ok_and(|name| name == "MeshRenderer3D");
                if !is_mesh {
                    continue;
                }
                let ghosted = component.raw_get::<bool>(GHOSTED).unwrap_or(false);
                if ghosted && !ghost {
                    let original = component.raw_get::<Value>(SAVED).unwrap_or(Value::Nil);
                    let _ = component.set("color", original);
                    let _ = component.raw_set(SAVED, Value::Nil);
                    let _ = component.raw_set(GHOSTED, Value::Nil);
                } else if ghost && !ghosted {
                    let original = component.get::<Value>("color").unwrap_or(Value::Nil);
                    let channel = |key: &str, fallback: f32| match &original {
                        Value::Table(color) => color.get::<f32>(key).unwrap_or(fallback),
                        _ => fallback,
                    };
                    let Ok(faded) = self.lua.create_table() else {
                        continue;
                    };
                    let _ = faded.set("r", channel("r", 255.0));
                    let _ = faded.set("g", channel("g", 255.0));
                    let _ = faded.set("b", channel("b", 255.0));
                    let _ = faded.set("a", (channel("a", 255.0) * alpha.clamp(0.0, 1.0)).round());
                    if let Value::Table(color) = &original {
                        let _ = faded.set_metatable(color.metatable());
                    }
                    let _ = component.raw_set(SAVED, original);
                    let _ = component.raw_set(GHOSTED, true);
                    let _ = component.set("color", faded);
                }
            }
        }
    }

    /// The HUD layout preview renders only screen-space UI with the editor's
    /// navigation transform, while retaining real authored hierarchy and references.
    #[cfg(not(neolove_packaged))]
    pub(crate) fn set_editor_hud_layout(&mut self, active: bool) {
        self.editor_hud_layout = active;
    }

    #[cfg(not(neolove_packaged))]
    pub(crate) fn set_editor_camera(
        &mut self,
        camera: Option<crate::render3d::Camera3D>,
        offset: Option<crate::renderer::Vec2>,
    ) {
        self.editor_camera_3d = camera;
        self.editor_camera_2d = offset;
    }

    fn start_with_source(&mut self, editor_source: Option<&str>) -> mlua::Result<()> {
        self.lua.set_compiler(runtime_luau_compiler());

        let require = self.lua.create_require_function(TextRequirer::new())?;
        self.lua.globals().set("require", require)?;

        self.install_log_forwarder()?;
        crate::pathfinding::install(&self.lua)?;

        self.set_mouse_table()?;
        self.set_window_table()?;
        self.install_window_controls()?;

        // App
        {
            *self.max_fps_state.borrow_mut() = None;
            *self.show_fps_state.borrow_mut() = Some(true);
            let app = self.lua.create_table()?;
            app.set("bg", color4_table(&self.lua, 255, 255, 255, 255)?)?;
            app.set("maxFps", Value::Nil)?;
            app.set("showFps", true)?;
            app.set("nearestNeighborScaling", true)?;
            app.set("antiAliasing", "high")?;
            {
                let mut platform = lock_platform_state(&self.platform);
                platform.set_clear_color(PlatformColor::WHITE);
            }

            let _max_fps_state = self.max_fps_state.clone();
            let set_max_fps = self.lua.create_function(move |lua, fps: Option<f32>| {
                let normalized = fps.filter(|fps| fps.is_finite() && *fps > 0.0);
                #[cfg(target_os = "emscripten")]
                {
                    *_max_fps_state.borrow_mut() = normalized;
                }
                let app: Table = lua.globals().get("app")?;
                match normalized {
                    Some(fps) => app.raw_set("maxFps", fps)?,
                    None => app.raw_set("maxFps", Value::Nil)?,
                }
                Ok(())
            })?;
            app.set("setMaxFps", set_max_fps)?;

            let _max_fps_state = self.max_fps_state.clone();
            let get_max_fps = self.lua.create_function(move |_lua, ()| {
                #[cfg(target_os = "emscripten")]
                {
                    Ok(*_max_fps_state.borrow())
                }
                #[cfg(not(target_os = "emscripten"))]
                {
                    let app: Table = _lua.globals().get("app")?;
                    Ok(app
                        .raw_get::<Option<f32>>("maxFps")?
                        .filter(|fps| fps.is_finite() && *fps > 0.0))
                }
            })?;
            app.set("getMaxFps", get_max_fps)?;

            let _show_fps_state = self.show_fps_state.clone();
            let set_show_fps = self
                .lua
                .create_function(move |lua, enabled: Option<bool>| {
                    let enabled = enabled.unwrap_or(true);
                    #[cfg(target_os = "emscripten")]
                    {
                        *_show_fps_state.borrow_mut() = Some(enabled);
                    }
                    let app: Table = lua.globals().get("app")?;
                    app.raw_set("showFps", enabled)?;
                    Ok(())
                })?;
            app.set("setShowFps", set_show_fps)?;

            let _show_fps_state = self.show_fps_state.clone();
            let get_show_fps = self.lua.create_function(move |_lua, ()| {
                #[cfg(target_os = "emscripten")]
                {
                    Ok((*_show_fps_state.borrow()).unwrap_or(true))
                }
                #[cfg(not(target_os = "emscripten"))]
                {
                    let app: Table = _lua.globals().get("app")?;
                    Ok(app.raw_get::<Option<bool>>("showFps")?.unwrap_or(true))
                }
            })?;
            app.set("getShowFps", get_show_fps)?;

            let set_nearest_neighbor_scaling =
                self.lua
                    .create_function(move |lua, enabled: Option<bool>| {
                        let app: Table = lua.globals().get("app")?;
                        let enabled = enabled.unwrap_or(true);
                        app.set("nearestNeighborScaling", enabled)?;
                        // Keep the newer three-way setting in step.
                        app.set("textureFilter", if enabled { "nearest" } else { "linear" })?;
                        Ok(())
                    })?;
            app.set("setNearestNeighborScaling", set_nearest_neighbor_scaling)?;

            let get_nearest_neighbor_scaling = self.lua.create_function(move |lua, ()| {
                let app: Table = lua.globals().get("app")?;
                if let Some(filter) = app
                    .get::<Option<String>>("textureFilter")?
                    .and_then(|value| crate::renderer::TextureFilter::parse(&value))
                {
                    return Ok(filter == crate::renderer::TextureFilter::Nearest);
                }
                Ok(app.get::<bool>("nearestNeighborScaling").unwrap_or(true))
            })?;
            app.set("getNearestNeighborScaling", get_nearest_neighbor_scaling)?;

            let set_texture_filter = self.lua.create_function(move |lua, mode: Option<String>| {
                let mode = mode.unwrap_or_else(|| "nearest".to_string());
                let filter = crate::renderer::TextureFilter::parse(&mode).ok_or_else(|| {
                    mlua::Error::external(format!(
                        "unknown texture filter '{mode}' (expected \"nearest\", \"linear\" or \"smooth\")"
                    ))
                })?;
                let app: Table = lua.globals().get("app")?;
                app.set("textureFilter", filter.as_str())?;
                app.set(
                    "nearestNeighborScaling",
                    filter == crate::renderer::TextureFilter::Nearest,
                )
            })?;
            app.set("setTextureFilter", set_texture_filter)?;

            let get_texture_filter = self.lua.create_function(move |lua, ()| {
                let app: Table = lua.globals().get("app")?;
                if let Some(filter) = app
                    .get::<Option<String>>("textureFilter")?
                    .and_then(|value| crate::renderer::TextureFilter::parse(&value))
                {
                    return Ok(filter.as_str());
                }
                Ok(
                    if app.get::<bool>("nearestNeighborScaling").unwrap_or(true) {
                        "nearest"
                    } else {
                        "linear"
                    },
                )
            })?;
            app.set("getTextureFilter", get_texture_filter)?;

            let set_antialiasing = self.lua.create_function(move |lua, mode: Option<String>| {
                let mode = mode.unwrap_or_else(|| "high".to_string());
                let normalized = Antialiasing::parse(&mode).as_str();
                let app: Table = lua.globals().get("app")?;
                app.set("antiAliasing", normalized)
            })?;
            app.set("setAntiAliasing", set_antialiasing)?;

            let get_antialiasing = self.lua.create_function(move |lua, ()| {
                let app: Table = lua.globals().get("app")?;
                Ok(app
                    .get::<Option<String>>("antiAliasing")?
                    .unwrap_or_else(|| "high".to_string()))
            })?;
            app.set("getAntiAliasing", get_antialiasing)?;

            self.app_table_key = Some(self.lua.create_registry_value(app.clone())?);
            self.lua.globals().set("app", app)?;
        }

        // Not `\\?\C:\...`, which compilers and language runtimes mishandle.
        let env_root = dunce::canonicalize(&self.environment).map_err(mlua::Error::external)?;
        fs::create_dir_all(&self.data_root).map_err(mlua::Error::external)?;
        let data_root = dunce::canonicalize(&self.data_root).map_err(mlua::Error::external)?;

        {
            let softrequire_root = env_root.clone();
            let softrequire_cache = Rc::new(RefCell::new(HashMap::<String, RegistryKey>::new()));
            let softrequire_registry_lua = self.lua.clone();
            let softrequire = self.lua.create_function(
                move |lua, (module_input, allowed): (String, Option<Table>)| {
                    if let Some(path) = resolve_existing_softrequire_path(
                        &softrequire_root,
                        &module_input,
                    )
                    .map_err(mlua::Error::external)?
                    {
                        let path_key = path.to_string_lossy().to_string();

                        {
                            let cache = softrequire_cache.borrow();
                            if let Some(registry_key) = cache.get(&path_key) {
                                let cached: Value =
                                    softrequire_registry_lua.registry_value(registry_key)?;
                                return Ok(cached);
                            }
                        }

                        let source = fs::read_to_string(&path).map_err(mlua::Error::external)?;
                        let function = load_softrequire_chunk(
                            lua,
                            source.as_str(),
                            &format!("@{}", path.display()),
                            allowed,
                        )?;
                        let result: Value = function.call(())?;

                        let registry_key =
                            softrequire_registry_lua.create_registry_value(result.clone())?;
                        softrequire_cache
                            .borrow_mut()
                            .insert(path_key, registry_key);
                        return Ok(result);
                    }

                    let source_key = softrequire_source_cache_key(&module_input);
                    {
                        let cache = softrequire_cache.borrow();
                        if let Some(registry_key) = cache.get(&source_key) {
                            let cached: Value =
                                softrequire_registry_lua.registry_value(registry_key)?;
                            return Ok(cached);
                        }
                    }

                    let chunk_name = format!("@<{}>", source_key);
                    let function = match load_softrequire_chunk(
                        lua,
                        module_input.as_str(),
                        chunk_name.as_str(),
                        allowed,
                    ) {
                        Ok(function) => function,
                        Err(error) => {
                            return Err(mlua::Error::external(format!(
                                "softrequire could not resolve the input as a project module path, and inline source compilation failed: {error}"
                            )));
                        }
                    };
                    let result: Value = function.call(())?;

                    let registry_key =
                        softrequire_registry_lua.create_registry_value(result.clone())?;
                    softrequire_cache
                        .borrow_mut()
                        .insert(source_key, registry_key);
                    Ok(result)
                },
            )?;
            self.lua.globals().set("softrequire", softrequire)?;
        }

        crate::user_input::add_user_input_module(&self.lua, self.platform.clone())?;
        crate::audio_system::add_audio_module(&self.lua)?;
        crate::assets::add_assets_module_with_data_root(
            &self.lua,
            env_root.clone(),
            data_root.clone(),
            self.platform.clone(),
            self.render_state.clone(),
        )?;
        crate::fs_module::add_fs_module_with_data_root(
            &self.lua,
            env_root.clone(),
            data_root.clone(),
        )?;
        crate::saves::add_saves_module(&self.lua, &env_root, &data_root)?;
        crate::android_module::add_android_module(&self.lua)?;
        crate::mobile_module::add_mobile_module(&self.lua, self.platform.clone())?;
        crate::media::add_media_module(&self.lua)?;
        crate::http::add_http_module(&self.lua)?;
        crate::websocket::add_websocket_module(&self.lua)?;
        #[cfg(all(not(target_os = "emscripten"), not(target_os = "android")))]
        crate::self_update::add_updater_module(&self.lua)?;
        crate::servers::add_servers_module(&self.lua, env_root.clone())?;
        crate::discord::add_discord_module(&self.lua, env_root.clone(), data_root)?;
        crate::commands::add_commands_module(&self.lua, env_root.clone())?;
        crate::shader::add_shader_module(&self.lua, env_root.clone())?;
        crate::gpu_compute::add_gpu_module(&self.lua, env_root.clone())?;
        crate::tweening::add_tweening_module(&self.lua)?;
        crate::timers::add_timers_module(&self.lua)?;
        crate::animation::add_animation_module(&self.lua, env_root.clone())?;
        self.install_async_module()?;

        // Inspector declarations are editor metadata. At runtime they evaluate
        // to their first/default argument so component code remains ordinary
        // Luau with no wrapper objects involved.
        let inspector = self.lua.create_function(|_lua, arguments: MultiValue| {
            Ok(arguments.into_iter().next().unwrap_or(Value::Nil))
        })?;
        self.lua.globals().set("Inspector", inspector)?;

        // The 3D editor stages an unsaved scene and a generated entry point in
        // a project-local preview directory. Only an explicitly launched
        // editor runtime receives this override; ordinary runs and packaged
        // games continue loading the project's real `main.luau`.
        let language = if editor_source.is_some() {
            crate::project_language::ProjectLanguage::Luau
        } else {
            crate::project_language::ProjectLanguage::read(&env_root)
                .map_err(mlua::Error::external)?
        };
        let entry_file = std::env::var_os("NEOLOVE_EDITOR_ENTRY")
            .map(PathBuf::from)
            .unwrap_or_else(|| env_root.join(language.entry()));

        let entry_parent = entry_file
            .parent()
            .ok_or_else(|| mlua::Error::external("main.luau has no parent dir"))?;
        let entry_stem = entry_file
            .file_stem()
            .ok_or_else(|| mlua::Error::external("main.luau has no file_stem"))?;
        let entry_module = entry_parent.join(entry_stem);

        let ecs = self.lua.create_table()?;
        let transforms = self.lua.create_table()?;

        let exit_requested = self.exit_requested.clone();
        let exit_reason = self.exit_reason.clone();
        let die = self
            .lua
            .create_function(move |_lua, reason: Option<String>| {
                let reason = reason
                    .map(|reason| reason.trim().to_string())
                    .filter(|reason| !reason.is_empty())
                    .unwrap_or_else(|| "die() called".to_string());
                #[cfg(target_os = "emscripten")]
                web_debug_log(&format!("die() called: {reason}"));
                *exit_reason.borrow_mut() = Some(reason);
                *exit_requested.borrow_mut() = true;
                Ok(())
            })?;

        self.lua.globals().set("die", die)?;

        let listener_state = self.entity_listeners.clone();
        let next_listener_id = self.next_entity_listener_id.clone();
        let listener_registry_lua = self.lua.clone();
        let listen_impl = self.lua.create_function(
            move |lua, (entity, event_name, callback): (Table, String, Function)| {
                let event = EntityListenEvent::from_name(&event_name).ok_or_else(|| {
                    mlua::Error::external(
                        "entity listen event must be one of leftClick, rightClick, middleClick, scrollUp, scrollDown, mouseEntered, or mouseExited",
                    )
                })?;
                let entity_id = entity
                    .get::<usize>("id")
                    .map_err(|_| mlua::Error::external("entity listener target has no id"))?;
                let listener_id = {
                    let mut next_listener_id = next_listener_id.borrow_mut();
                    let listener_id = *next_listener_id;
                    *next_listener_id = next_listener_id.saturating_add(1);
                    listener_id
                };
                let connected = Rc::new(Cell::new(true));
                let callback_key = listener_registry_lua.create_registry_value(callback)?;

                listener_state.borrow_mut().insert(
                    listener_id,
                    EntityListener {
                        entity_id,
                        event,
                        callback: callback_key,
                        connected: connected.clone(),
                    },
                );

                create_entity_listener_connection(
                    lua,
                    listener_state.clone(),
                    listener_id,
                    connected,
                    listener_registry_lua.clone(),
                )
            },
        )?;
        self.lua
            .globals()
            .set("__neolove_entity_listen_impl", listen_impl)?;

        // Transforms
        {
            let raycast_registry_lua = self.lua.clone();
            let get_world_position = self.lua.create_function(move |_lua, entity: Table| {
                let (x, y) = get_global_position(&entity)?;
                Ok((x, y))
            })?;
            let get_world_rotation = self.lua.create_function(move |_lua, entity: Table| {
                let rotation = get_global_rotation(&entity)?;
                Ok(rotation)
            })?;
            let get_world_position_3d = self.lua.create_function(move |_lua, entity: Table| {
                let transform = get_global_transform_3d(&entity)?;
                Ok((
                    transform.position.x,
                    transform.position.y,
                    transform.position.z,
                ))
            })?;
            let get_world_rotation_3d = self.lua.create_function(move |_lua, entity: Table| {
                let transform = get_global_transform_3d(&entity)?;
                Ok((transform.euler.x, transform.euler.y, transform.euler.z))
            })?;
            let look_at = self.lua.create_function(
                move |_lua, (from_x, from_y, to_x, to_y): (f32, f32, f32, f32)| {
                    Ok(look_at_rotation(from_x, from_y, to_x, to_y))
                },
            )?;

            let do_they_overlap = self.lua.create_function(move |_lua, entities: Table| {
                // Collect the Lua entity tables once before comparing them. Re-entering
                // `pairs()` on the same table while the outer iterator is still alive has
                // been fragile in the web runtime once gameplay starts spawning enemies.
                // Each world box is resolved once here as well, so an entity deep in a
                // rotated hierarchy is only walked a single time.
                let mut boxes = Vec::new();
                for pair in entities.pairs::<Value, Table>() {
                    let (_, entity) = pair?;
                    boxes.push(entity_overlap_box(&entity)?);
                }

                for (index, first) in boxes.iter().enumerate() {
                    for second in boxes.iter().skip(index + 1) {
                        if boxes_overlap(first, second) {
                            return Ok(true);
                        }
                    }
                }

                Ok(false)
            })?;

            let entities_in_front_registry_lua = self.lua.clone();
            let entities_in_front_state = self.entities.clone();
            let get_entities_in_front = self.lua.create_function(
                move |lua, (world_x, world_y, minimum_z): (f32, f32, Option<f64>)| {
                    let minimum_z = minimum_z.unwrap_or(f64::NEG_INFINITY);
                    let mut matches = Vec::<(Table, f64, usize)>::new();

                    for (id, entity_data) in entities_in_front_state.borrow().iter() {
                        if *id == 0 {
                            continue;
                        }

                        let entity = match entities_in_front_registry_lua
                            .registry_value::<Table>(&entity_data.luau_key)
                        {
                            Ok(entity) => entity,
                            Err(_) => continue,
                        };
                        let z = entity.get::<f64>("z").unwrap_or(0.0);
                        if z < minimum_z {
                            continue;
                        }
                        if point_hits_entity(&entity, world_x, world_y).unwrap_or(false) {
                            matches.push((entity, z, *id));
                        }
                    }

                    matches.sort_by(|a, b| compare_entity_order(a.1, a.2, b.1, b.2).reverse());
                    let result = lua.create_table_with_capacity(matches.len(), 0)?;
                    for (index, (entity, _, _)) in matches.into_iter().enumerate() {
                        result.raw_set(index + 1, entity)?;
                    }
                    Ok(result)
                },
            )?;

            let raycast_entities = self.entities.clone();
            let raycast = self.lua.create_function(
                move |lua,
                      (origin_x, origin_y, dir_x, dir_y, max_distance, options): (
                    f32,
                    f32,
                    f32,
                    f32,
                    Option<f32>,
                    Option<Table>,
                )| {
                    let direction_len_sq = dir_x * dir_x + dir_y * dir_y;
                    if direction_len_sq <= f32::EPSILON || !direction_len_sq.is_finite() {
                        return Ok(None::<Table>);
                    }

                    let direction_len = direction_len_sq.sqrt();
                    let ray_x = dir_x / direction_len;
                    let ray_y = dir_y / direction_len;
                    let max_distance = max_distance
                        .unwrap_or(f32::INFINITY)
                        .max(0.0)
                        .min(1_000_000.0);

                    let mut ignored_ids: HashSet<usize> = HashSet::new();
                    if let Some(options) = options {
                        if let Ok(ignore_value) = options.get::<Value>("ignore") {
                            collect_ignored_ids(ignore_value, &mut ignored_ids)?;
                        }
                        if let Ok(ignore_value) = options.get::<Value>("ignoreEntity") {
                            collect_ignored_ids(ignore_value, &mut ignored_ids)?;
                        }
                    }

                    let mut best_hit: Option<(Table, f32, f32, f32, f32, f32)> = None;
                    let entities = raycast_entities.borrow();
                    for (id, entity_data) in entities.iter() {
                        if *id == 0 || ignored_ids.contains(id) {
                            continue;
                        }

                        let entity = match raycast_registry_lua
                            .registry_value::<Table>(&entity_data.luau_key)
                        {
                            Ok(entity) => entity,
                            Err(_) => continue,
                        };
                        let raycastable = entity.get::<Option<bool>>("raycastable").unwrap_or(None);
                        if matches!(raycastable, Some(false)) {
                            continue;
                        }

                        let (width, height) = get_global_size(&entity).unwrap_or((0.0, 0.0));
                        if width <= 0.0 || height <= 0.0 {
                            continue;
                        }

                        let (entity_x, entity_y) = match get_global_position(&entity) {
                            Ok(pos) => pos,
                            Err(_) => continue,
                        };
                        let min_x = entity_x;
                        let min_y = entity_y;
                        let max_x = entity_x + width;
                        let max_y = entity_y + height;

                        let hit = raycast_aabb(
                            origin_x,
                            origin_y,
                            ray_x,
                            ray_y,
                            min_x,
                            min_y,
                            max_x,
                            max_y,
                            max_distance,
                        );

                        if let Some((distance, hit_x, hit_y, normal_x, normal_y)) = hit {
                            if best_hit
                                .as_ref()
                                .map(|(_, best_distance, _, _, _, _)| distance < *best_distance)
                                .unwrap_or(true)
                            {
                                best_hit =
                                    Some((entity, distance, hit_x, hit_y, normal_x, normal_y));
                            }
                        }
                    }

                    if let Some((entity, distance, hit_x, hit_y, normal_x, normal_y)) = best_hit {
                        let hit_table = lua.create_table()?;
                        hit_table.set("entity", entity.clone())?;
                        hit_table.set("id", entity.get::<usize>("id").unwrap_or(0))?;
                        hit_table.set("distance", distance)?;
                        hit_table.set("x", hit_x)?;
                        hit_table.set("y", hit_y)?;
                        hit_table.set("normalX", normal_x)?;
                        hit_table.set("normalY", normal_y)?;
                        hit_table.set("normal_x", normal_x)?;
                        hit_table.set("normal_y", normal_y)?;
                        return Ok(Some(hit_table));
                    }

                    Ok(None::<Table>)
                },
            )?;

            transforms.set("getWorldPosition", get_world_position)?;
            transforms.set("getWorldRotation", get_world_rotation)?;
            transforms.set("getWorldPosition3D", get_world_position_3d.clone())?;
            transforms.set("get_world_position_3d", get_world_position_3d)?;
            transforms.set("getWorldRotation3D", get_world_rotation_3d.clone())?;
            transforms.set("get_world_rotation_3d", get_world_rotation_3d)?;
            transforms.set("lookAt", look_at.clone())?;
            transforms.set("look_at", look_at)?;

            transforms.set("doTheyOverlap", do_they_overlap)?;
            transforms.set("GetEntitiesInFront", get_entities_in_front.clone())?;
            transforms.set("getEntitiesInFront", get_entities_in_front)?;
            transforms.set("raycast", raycast)?;
        }

        // Systems
        {
            let systems = self.systems.clone();
            let systems_registry_lua = self.lua.clone();
            let add_system = self.lua.create_function(move |_lua, system: Table| {
                if let Ok(Value::Function(awake)) = system.get::<Value>("awake") {
                    protect_lua_call("running system awake callback", || {
                        awake.call::<()>(system.clone())
                    })?;
                }
                let key = systems_registry_lua.create_registry_value(system)?;
                systems.try_borrow_mut().map_err(|_| {
                    mlua::Error::external(
                        "cannot add a system while the system registry is already being changed",
                    )
                })?.push(key);
                Ok(())
            })?;

            ecs.set("addSystem", add_system)?;
        }

        // Entities
        {
            let entities = self.entities.clone();
            let entities_delete = self.entities.clone();
            let entities_by_tag_3d = self.entities.clone();
            let entities_by_layer_3d = self.entities.clone();
            let entity_listeners = self.entity_listeners.clone();
            let listener_cleanup_lua = self.lua.clone();
            let entity_max = Rc::new(RefCell::new(self.entity_max));
            let entity_max_clone = entity_max.clone();
            let entities_registry_lua = self.lua.clone();
            let table_remove: Function = self.lua.globals().get::<Table>("table")?.get("remove")?;

            let new =
                self.lua.create_function(
                    move |lua,
                          (name, _parent, x, y): (
                        String,
                        Option<Table>,
                        Option<f64>,
                        Option<f64>,
                    )| {
                        let luau = create_entity_table(
                            lua,
                            &name,
                            x.unwrap_or(0.0),
                            y.unwrap_or(0.0),
                            _parent,
                        )?;

                        let id = {
                            let mut max = entity_max_clone.try_borrow_mut().map_err(|_| {
                                mlua::Error::external(
                                    "cannot create an entity while another entity is being created",
                                )
                            })?;
                            *max = max.saturating_add(1);
                            *max
                        };

                        luau.set("id", id)?;

                        let entity = hierarchy::Entity::new(&entities_registry_lua, id, &luau)?;

                        entities.try_borrow_mut().map_err(|_| {
                            mlua::Error::external(
                                "cannot create an entity while the entity registry is being read or changed",
                            )
                        })?.insert(id, entity);

                        Ok(luau)
                    },
                )?;

            ecs.set("newEntity", new)?;

            let table_remove_delete = table_remove.clone();
            let delete = self.lua.create_function(move |_lua, entity: Table| {
                // A destroy hook that deletes its own entity (or an ancestor)
                // must not run the hooks a second time.
                if entity.raw_get::<bool>("__neolove_deleting").unwrap_or(false) {
                    return Ok(());
                }

                // Recursive deletion
                let mut ids_to_remove = Vec::new();
                let mut tree = Vec::new();
                let mut stack = vec![entity.clone()];

                while let Some(current) = stack.pop() {
                    if let Ok(id) = current.get::<usize>("id") {
                        ids_to_remove.push(id);
                    }

                    if let Ok(children) = current.get::<Table>("children") {
                        for pair in children.pairs::<Value, Table>() {
                            if let Ok((_, child)) = pair {
                                stack.push(child);
                            }
                        }
                    }
                    tree.push(current);
                }

                let first_error = run_entity_tree_destroy_hooks(&tree)?;

                let mut entities = entities_delete.try_borrow_mut().map_err(|_| {
                    mlua::Error::external(
                        "cannot delete an entity while the entity registry is being read or changed",
                    )
                })?;
                for id in &ids_to_remove {
                    entities.remove(id);
                }
                drop(entities);

                disconnect_entity_listeners_for_entities(
                    &listener_cleanup_lua,
                    &entity_listeners,
                    &ids_to_remove,
                )?;

                if let Ok(Some(parent)) = entity.get::<Option<Table>>("parent") {
                    let children: Table = parent.get("children")?;

                    let len = children.len()?;
                    for i in 1..=len {
                        if children.get::<Table>(i)? == entity {
                            table_remove_delete.call::<()>((children, i))?;
                            break;
                        }
                    }
                }
                match first_error {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            })?;

            ecs.set("deleteEntity", delete)?;

            let duplicate =
                self.lua
                    .create_function(move |lua, (target_entity, parent): (Table, Table)| {
                        crate::prefabs::instantiate_entity_tree_from_source(
                            lua,
                            &target_entity,
                            Some(parent),
                        )
                    })?;

            ecs.set("duplicateEntity", duplicate)?;

            let find_first_child =
                self.lua
                    .create_function(move |_lua, (parent, name): (Table, String)| {
                        if let Ok(children) = parent.get::<Table>("children") {
                            for pair in children.pairs::<Value, Table>() {
                                if let Ok((_, child)) = pair {
                                    if let Ok(child_name) = child.get::<String>("name") {
                                        if child_name == name {
                                            return Ok(Some(child));
                                        }
                                    }
                                }
                            }
                        }
                        Ok(None)
                    })?;

            ecs.set("findFirstChild", find_first_child)?;

            let find_by_tag = self.lua.create_function(move |lua, tag: String| {
                let output = lua.create_table()?;
                let entities = entities_by_tag_3d.try_borrow().map_err(|_| {
                    mlua::Error::external(
                        "cannot query Tag while the entity registry is being changed",
                    )
                })?;
                let mut ids = entities.keys().copied().collect::<Vec<_>>();
                ids.sort_unstable();
                for id in ids {
                    let Some(data) = entities.get(&id) else {
                        continue;
                    };
                    let entity = lua.registry_value::<Table>(&data.luau_key)?;
                    if entity_has_tag(&entity, &tag)? {
                        output.push(entity)?;
                    }
                }
                Ok(output)
            })?;
            ecs.set("findByTag", find_by_tag.clone())?;
            ecs.set("FindByTag", find_by_tag.clone())?;
            ecs.set("findByTag3D", find_by_tag.clone())?;
            ecs.set("FindByTag3D", find_by_tag)?;

            let find_by_layer = self.lua.create_function(move |lua, layer: i64| {
                let output = lua.create_table()?;
                let entities = entities_by_layer_3d.try_borrow().map_err(|_| {
                    mlua::Error::external(
                        "cannot query Layer while the entity registry is being changed",
                    )
                })?;
                let mut ids = entities.keys().copied().collect::<Vec<_>>();
                ids.sort_unstable();
                for id in ids {
                    let Some(data) = entities.get(&id) else {
                        continue;
                    };
                    let entity = lua.registry_value::<Table>(&data.luau_key)?;
                    if entity_is_in_layer(&entity, layer)? {
                        output.push(entity)?;
                    }
                }
                Ok(output)
            })?;
            ecs.set("findByLayer", find_by_layer.clone())?;
            ecs.set("FindByLayer", find_by_layer.clone())?;
            ecs.set("findByLayer3D", find_by_layer.clone())?;
            ecs.set("FindByLayer3D", find_by_layer)?;

            // create root entity
            let root_table = create_entity_table(&self.lua, "root", 0.0, 0.0, None)?;
            root_table.set("id", 0)?;
            let window = lock_platform_state(&self.platform).window();
            root_table.raw_set("size_x", window.width)?;
            root_table.raw_set("size_y", window.height)?;

            let root_entity = hierarchy::Entity::new(&self.lua, 0, &root_table)?;
            self.entities.borrow_mut().insert(0, root_entity);
            self.root_table = Some(root_table.clone());
            ecs.set("root", root_table)?;
        }

        // Components
        {
            crate::core::add_core_components(
                &self.lua,
                self.platform.clone(),
                self.render_state.clone(),
                self.environment.clone(),
            )?; // a lot of heavy lifting
            let core: Table = self.lua.globals().get("core")?;
            self.drawable_updates = Some(crate::core::drawables::DrawableUpdates::new(&core)?);
            self.idle_updates = ["Rigidbody2D", "Collider2D"]
                .iter()
                .map(|name| core.get::<Table>(*name)?.get("update"))
                .collect::<mlua::Result<_>>()?;
            self.physics_access = Some(PhysicsAccess::new(&self.lua)?);
            #[cfg(not(neolove_2d))]
            {
                let mesh_renderer: Table = core.get("MeshRenderer3D")?;
                self.mesh_renderer_update = Some(mesh_renderer.get("update")?);
            }
            self.install_viewport_component()?;

            let table_remove: Function = self.lua.globals().get::<Table>("table")?.get("remove")?;

            let pending_component_awakes = self.pending_component_awakes.clone();
            let physics_ever_registered = self.physics_ever_registered.clone();
            self.lua
                .set_app_data(PhysicsEverRegistered(physics_ever_registered.clone()));
            let add_component =
                self.lua
                    .create_function(move |lua, (entity, component): (Table, Value)| {
                        let template = match component {
                            Value::Table(component) => component,
                            Value::Nil => {
                                return Err(mlua::Error::external(
                                    "component prototype is nil; the requested component may have been removed",
                                ));
                            }
                            other => {
                                return Err(mlua::Error::external(format!(
                                    "component prototype must be a table, got {}",
                                    other.type_name()
                                )));
                            }
                        };

                        let components: Table = entity.get("components")?;
                        let comp = deep_copy_table(lua, &template)?;
                        comp.set("entity", &entity)?;
                        component_queries::remember_template(&comp, &template)?;
                        attach_component_methods(lua, &comp)?;
                        let component_name = describe_component_name(&comp, Some(&entity));
                        let is_core_component =
                            comp.raw_get::<bool>("__neolove_core_component").unwrap_or(false);
                        if is_core_component
                            && let Ok(Value::Function(awake)) = comp.get::<Value>("awake")
                        {
                            protect_lua_call(
                                &format!("running component awake callback ({component_name})"),
                                || awake.call::<()>((&entity, &comp)),
                            )?;
                        }
                        // Every component can be switched off.
                        if comp.raw_get::<Value>("enabled")?.is_nil() {
                            comp.raw_set("enabled", true)?;
                        }
                        if let Ok(component_kind) = comp.get::<String>("__neolove_component") {
                            if is_physics_component_name(&component_kind) {
                                physics_ever_registered.set(true);
                                let current = entity
                                    .raw_get::<i64>("__neolove_physics_component_count")
                                    .unwrap_or(0)
                                    .max(0);
                                let next = current.saturating_add(1);
                                entity.raw_set("__neolove_physics_component_count", next)?;
                                entity.raw_set("__neolove_has_physics_components", next > 0)?;
                            }
                        }
                        components.push(&comp)?;
                        if !is_core_component && comp.get::<Function>("awake").is_ok() {
                            pending_component_awakes.borrow_mut().push(PendingComponentAwake {
                                entity: entity.clone(),
                                component: comp.clone(),
                            });
                        }
                        Ok(comp)
                    })?;

            ecs.set("addComponent", add_component)?;

            let table_remove_component = table_remove.clone();
            let remove_component =
                self.lua
                    .create_function(move |_lua, (entity, target): (Table, Value)| {
                        let components: Table = entity.get("components")?;
                        let mut remove_index: Option<usize> = None;

                        match target {
                            Value::Integer(i) if i > 0 => {
                                remove_index = Some(i as usize);
                            }
                            Value::Number(n) if n.is_finite() && n >= 1.0 && n.fract() == 0.0 => {
                                remove_index = Some(n as usize);
                            }
                            Value::Table(target_table) => {
                                let len = components.len()? as usize;
                                for i in 1..=len {
                                    if let Ok(component) = components.get::<Table>(i) {
                                        if component == target_table {
                                            remove_index = Some(i);
                                            break;
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }

                        let Some(index) = remove_index else {
                            return Ok(false);
                        };

                        let len = components.len()? as usize;
                        if index == 0 || index > len {
                            return Ok(false);
                        }

                        let component: Table = components.get(index)?;
                        let removed_physics_component = component
                            .get::<String>("__neolove_component")
                            .map(|name| is_physics_component_name(&name))
                            .unwrap_or(false);
                        if let Ok(destroy) = component.get::<Function>("destroy") {
                            let component_name = describe_component_name(&component, Some(&entity));
                            protect_lua_call(
                                &format!("running component destroy callback ({component_name})"),
                                || destroy.call::<()>((&entity, &component)),
                            )?;
                        } else if let Ok(on_destroy) = component.get::<Function>("onDestroy") {
                            let component_name = describe_component_name(&component, Some(&entity));
                            protect_lua_call(
                                &format!("running component onDestroy callback ({component_name})"),
                                || on_destroy.call::<()>((&entity, &component)),
                            )?;
                        }
                        component.set("entity", Value::Nil)?;

                        // The hook may have removed components before this one.
                        let Some(index) = components
                            .sequence_values::<Table>()
                            .position(|other| other.is_ok_and(|other| other == component))
                        else {
                            return Ok(true);
                        };
                        table_remove_component.call::<()>((&components, index + 1))?;
                        if removed_physics_component {
                            let current = entity
                                .raw_get::<i64>("__neolove_physics_component_count")
                                .unwrap_or(0)
                                .max(0);
                            let next = current.saturating_sub(1);
                            entity.raw_set("__neolove_physics_component_count", next)?;
                            entity.raw_set("__neolove_has_physics_components", next > 0)?;
                        }
                        Ok(true)
                    })?;

            ecs.set("removeComponent", remove_component)?;
        }

        // Load a `.neoscene` file authored in the visual editor, instantiating
        // its entities and components into the running world. This reuses the
        // editor's exact Luau code generation, so what you build in the editor
        // and what `loadScene` produces are guaranteed to match.
        {
            let load_scene_root = env_root.clone();
            let load_scene_chunk_name = format!("@{}", env_root.join("main").display());
            let load_scene_entities = self.entities.clone();
            let load_scene_entity_listeners = self.entity_listeners.clone();
            let load_scene_pending_awakes = self.pending_component_awakes.clone();
            let load_scene_hovered_entities = self.hovered_entity_ids.clone();
            let load_scene_hover_initialized = self.entity_hover_initialized.clone();
            #[cfg(target_os = "emscripten")]
            let web_scene_cache = RefCell::new(WebSceneCache::default());
            let load_scene = self.lua.create_function(move |lua, path: String| {
                let scene_path = resolve_project_path(&load_scene_root, &path);
                let bytes = std::fs::read(&scene_path).map_err(|e| {
                    mlua::Error::RuntimeError(format!(
                        "loadScene: failed to read '{}' (resolved to '{}'): {e}",
                        path,
                        scene_path.display()
                    ))
                })?;
                #[cfg(target_os = "emscripten")]
                let bytecode = web_scene_cache.borrow_mut().load(scene_path, bytes)?;
                #[cfg(not(target_os = "emscripten"))]
                let scene = crate::scene::Scene::from_bytes(&bytes)
                    .map_err(|e| mlua::Error::RuntimeError(format!("loadScene: {e}")))?;
                let ecs: Table = lua.globals().get("ecs")?;
                let root_table: Table = ecs.get("root")?;
                let destroy_error = clear_scene_entities(
                    lua,
                    &load_scene_entities,
                    &load_scene_entity_listeners,
                    &load_scene_pending_awakes,
                    &load_scene_hovered_entities,
                    &load_scene_hover_initialized,
                    &root_table,
                )?;
                #[cfg(target_os = "emscripten")]
                let chunk = lua
                    .load(bytecode.as_ref())
                    .set_mode(mlua::ChunkMode::Binary);
                #[cfg(not(target_os = "emscripten"))]
                let chunk = lua.load(scene.to_luau_runtime());
                chunk.set_name(load_scene_chunk_name.clone()).exec()?;
                // The new scene is loaded even when an old component's destroy
                // hook failed; report that failure afterwards.
                match destroy_error {
                    Some(error) => Err(error),
                    None => Ok(()),
                }
            })?;
            ecs.set("loadScene", load_scene)?;
        }

        self.lua.globals().set("ecs", ecs)?;
        physics2d::install(&self.lua, &self.physics_world)?;
        self.lua.globals().set("transform", transforms.clone())?;
        self.lua.globals().set("transforms", transforms)?;
        crate::prefabs::add_prefab_module(&self.lua, &env_root)?;
        // Before the other languages start, which look up the names of all globals once.
        use crate::plugins::{Family, Plugins};
        Plugins::install(&self.lua, &env_root, Family::Package)?;
        let plugins = Plugins::install(&self.lua, &env_root, Family::Plugin)?;

        #[cfg(all(
            any(feature = "scripting", target_arch = "wasm32"),
            not(target_os = "android")
        ))]
        {
            self.native_modules = Some(crate::native_module::NativeModules::install(
                &self.lua, &env_root,
            )?);
        }
        if language != crate::project_language::ProjectLanguage::Luau && !language.is_native() {
            #[cfg(all(
                feature = "scripting",
                not(target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            {
                self.script_runtime = Some(crate::script_runtime::ProjectRuntime::start(
                    &self.lua, &env_root, language,
                )?);
            }
            #[cfg(any(
                not(feature = "scripting"),
                target_arch = "wasm32",
                target_os = "android"
            ))]
            return Err(mlua::Error::external(
                "Non-Luau projects currently require the desktop runtime",
            ));
        }
        #[cfg(all(
            feature = "scripting",
            not(target_arch = "wasm32"),
            not(target_os = "android")
        ))]
        crate::script_runtime::ProjectRuntime::install_loaders(
            &self.lua,
            &env_root,
            language,
            &self.other_runtimes,
        )?;
        if editor_source.is_none() {
            plugins.start(&self.lua)?;
        }
        if let Some(source) = editor_source {
            let core: Table = self.lua.globals().get("core")?;
            let paused = self.lua.create_table()?;
            paused.set("__neolove_component", "EditorPausedBehaviour")?;
            paused.set(
                "update",
                self.lua.create_function(|_, _: MultiValue| Ok(()))?,
            )?;
            core.set("__EditorPausedBehaviour", paused)?;
            self.lua
                .load(source)
                .set_name("@editor-scene-preview")
                .exec()?;
        } else if let Some(scene) = &self.viewport_scene {
            let ecs: Table = self.lua.globals().get("ecs")?;
            ecs.get::<Function>("loadScene")?
                .call::<()>(scene.clone())?;
        } else if entry_file.extension().is_some_and(|extension| {
            matches!(extension.to_str(), Some("rs" | "c" | "cc" | "cpp" | "cxx"))
        }) {
            #[cfg(all(
                any(feature = "scripting", target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            self.native_modules
                .as_ref()
                .ok_or_else(|| mlua::Error::external("Native code runtime was not started"))?
                .run_entry(&entry_file)?;
            #[cfg(not(all(
                any(feature = "scripting", target_arch = "wasm32"),
                not(target_os = "android")
            )))]
            return Err(mlua::Error::external(
                "Rust, C and C++ projects do not run in this export",
            ));
        } else if entry_file.extension().is_some_and(|extension| {
            extension == "py" || extension == "cs" || extension == "js" || extension == "ts"
        }) {
            #[cfg(all(
                feature = "scripting",
                not(target_arch = "wasm32"),
                not(target_os = "android")
            ))]
            self.script_runtime
                .as_ref()
                .ok_or_else(|| {
                    mlua::Error::external(
                        "External entry requires a matching project.language setting",
                    )
                })?
                .run(&self.lua, &entry_file)?;
        } else {
            self.lua
                .load(entry_file.as_path())
                .set_name(format!("@{}", entry_module.display()))
                .exec()?;
        }

        if let Ok(clear) = self.resolve_app_clear_color() {
            let mut platform = lock_platform_state(&self.platform);
            platform.set_clear_color(clear);
        }

        Ok(())
    }

    fn poll_http_callbacks(&self) {
        let globals = self.lua.globals();
        let http = match globals.get::<Table>("http") {
            Ok(table) => table,
            Err(_) => return,
        };
        let poll = match http.get::<Function>("_poll") {
            Ok(function) => function,
            Err(_) => return,
        };
        if let Err(e) = protect_lua_call("polling HTTP callbacks", || poll.call::<()>(())) {
            eprintln!(
                "\x1b[31mLua Error:\x1b[0m Failed to poll HTTP callbacks\n{}",
                describe_lua_error(&e)
            );
        }
        for module in ["websocket", "updater"] {
            if let Ok(poll) = globals
                .get::<Table>(module)
                .and_then(|table| table.get::<Function>("_poll"))
                && let Err(e) =
                    protect_lua_call("polling network callbacks", || poll.call::<()>(()))
            {
                eprintln!(
                    "\x1b[31mLua Error:\x1b[0m Failed to poll {module} callbacks\n{}",
                    describe_lua_error(&e)
                );
            }
        }
    }

    fn poll_media_callbacks(&self) {
        let globals = self.lua.globals();
        let media = match globals.get::<Table>("media") {
            Ok(table) => table,
            Err(_) => return,
        };
        let poll = match media.get::<Function>("_poll") {
            Ok(function) => function,
            Err(_) => return,
        };
        if let Err(error) = protect_lua_call("polling media callbacks", || poll.call::<()>(())) {
            eprintln!(
                "\x1b[31mLua Error:\x1b[0m Failed to poll media callbacks\n{}",
                describe_lua_error(&error)
            );
        }
    }

    fn poll_server_callbacks(&self) {
        #[cfg(not(target_os = "emscripten"))]
        {
            let globals = self.lua.globals();
            let servers = match globals.get::<Table>("servers") {
                Ok(table) => table,
                Err(_) => return,
            };
            let poll = match servers.get::<Function>("_poll") {
                Ok(function) => function,
                Err(_) => return,
            };
            if let Err(e) = protect_lua_call("polling server callbacks", || poll.call::<()>(())) {
                eprintln!(
                    "\x1b[31mLua Error:\x1b[0m Failed to poll server callbacks\n{}",
                    describe_lua_error(&e)
                );
            }
            if let Ok(poll) = globals
                .get::<Table>("discord")
                .and_then(|discord| discord.get::<Function>("_poll"))
                && let Err(e) =
                    protect_lua_call("polling Discord callbacks", || poll.call::<()>(()))
            {
                eprintln!(
                    "\x1b[31mLua Error:\x1b[0m Failed to poll Discord callbacks\n{}",
                    describe_lua_error(&e)
                );
            }
        }
    }

    fn dispatch_entity_listeners(&self) {
        let (mouse, input) = {
            let platform = lock_platform_state(&self.platform);
            (platform.mouse(), platform.input().clone())
        };
        let camera = self
            .render_state
            .lock()
            .map(|state| state.camera_offset())
            .unwrap_or_default();
        let world_mouse_x = mouse.x - camera.x;
        let world_mouse_y = mouse.y - camera.y;

        let mut pointer_events = Vec::<EntityListenEvent>::new();
        if input.mouse_pressed.contains("left") {
            pointer_events.push(EntityListenEvent::LeftClick);
        }
        if input.mouse_pressed.contains("right") {
            pointer_events.push(EntityListenEvent::RightClick);
        }
        if input.mouse_pressed.contains("middle") {
            pointer_events.push(EntityListenEvent::MiddleClick);
        }
        if input.wheel_y > 0.0 {
            pointer_events.push(EntityListenEvent::ScrollUp);
        }
        if input.wheel_y < 0.0 {
            pointer_events.push(EntityListenEvent::ScrollDown);
        }

        let has_hover_edge_listeners = {
            let listeners = self.entity_listeners.borrow();
            listeners
                .values()
                .any(|listener| listener.connected.get() && listener.event.is_hover_edge())
        };
        if !has_hover_edge_listeners {
            self.hovered_entity_ids.borrow_mut().clear();
            self.entity_hover_initialized.set(false);
        }
        if pointer_events.is_empty() && !has_hover_edge_listeners {
            return;
        }

        let mut hovered_entities = Vec::<(Table, f64, usize)>::new();
        let mut pointer_transforms = HashMap::new();
        {
            let entities = self.entities.borrow();
            let keys = PlacementKeys::of(&self.lua).ok();
            let mut placed = PlacedParents::default();
            for entity_data in entities.values() {
                // Most entities are nowhere near the pointer.
                if let Some(placement) = keys
                    .as_ref()
                    .and_then(|keys| placed.place(entity_data.table(), keys))
                    && placement.is_away_from(world_mouse_x, world_mouse_y)
                {
                    continue;
                }
                let entity = match self.lua.registry_value::<Table>(&entity_data.luau_key) {
                    Ok(entity) => entity,
                    Err(_) => continue,
                };
                let (x, y) = if entity_screen_space(&entity) {
                    (mouse.x, mouse.y)
                } else {
                    (world_mouse_x, world_mouse_y)
                };
                match pointer_hits_entity(&entity, x, y, &mut pointer_transforms) {
                    Ok(true) => {
                        let z = entity.get::<f64>("z").unwrap_or(0.0);
                        let entity_id = entity.get::<usize>("id").unwrap_or(0);
                        hovered_entities.push((entity, z, entity_id));
                    }
                    Ok(false) => {}
                    Err(error) => {
                        eprintln!(
                            "\x1b[31mLua Error:\x1b[0m Failed to hit-test entity listener target: {}",
                            error
                        );
                    }
                }
            }
        }

        hovered_entities.sort_by(|a, b| compare_entity_order(a.1, a.2, b.1, b.2).reverse());

        let hovered_ids: HashSet<usize> = hovered_entities
            .iter()
            .map(|(_, _, entity_id)| *entity_id)
            .collect();
        let mut entered_ids = HashSet::<usize>::new();
        let mut exited_ids = HashSet::<usize>::new();
        if has_hover_edge_listeners {
            let mut previous_hovered = self.hovered_entity_ids.borrow_mut();
            if self.entity_hover_initialized.get() {
                entered_ids.extend(hovered_ids.difference(&previous_hovered).copied());
                exited_ids.extend(previous_hovered.difference(&hovered_ids).copied());
            } else {
                self.entity_hover_initialized.set(true);
            }
            *previous_hovered = hovered_ids;
        }

        let mut event_targets = Vec::<(Table, usize, Vec<EntityListenEvent>)>::new();
        if !exited_ids.is_empty() {
            let entities = self.entities.borrow();
            let mut exited_ids: Vec<usize> = exited_ids.into_iter().collect();
            exited_ids.sort_unstable();
            for entity_id in exited_ids {
                let Some(entity_data) = entities.get(&entity_id) else {
                    continue;
                };
                let Ok(entity) = self.lua.registry_value::<Table>(&entity_data.luau_key) else {
                    continue;
                };
                event_targets.push((entity, entity_id, vec![EntityListenEvent::MouseExited]));
            }
        }
        for (entity, _, entity_id) in hovered_entities {
            let mut events = Vec::new();
            if entered_ids.contains(&entity_id) {
                events.push(EntityListenEvent::MouseEntered);
            }
            events.extend(pointer_events.iter().copied());
            if !events.is_empty() {
                event_targets.push((entity, entity_id, events));
            }
        }

        let mut queue = Vec::<(Table, Function, Table)>::new();
        {
            let listeners = self.entity_listeners.borrow();
            for (entity, entity_id, events) in event_targets {
                for event in events {
                    for listener in listeners.values() {
                        if !listener.connected.get()
                            || listener.entity_id != entity_id
                            || listener.event != event
                        {
                            continue;
                        }

                        let callback = match self.lua.registry_value::<Function>(&listener.callback)
                        {
                            Ok(callback) => callback,
                            Err(error) => {
                                eprintln!(
                                    "\x1b[31mLua Error:\x1b[0m Failed to resolve entity listener callback: {}",
                                    error
                                );
                                continue;
                            }
                        };
                        let (x, y) = if entity_screen_space(&entity) {
                            (mouse.x, mouse.y)
                        } else {
                            (world_mouse_x, world_mouse_y)
                        };
                        let (local_x, local_y) = match entity_local_point(&entity, x, y) {
                            Ok(point) => point,
                            Err(error) => {
                                eprintln!(
                                    "\x1b[31mLua Error:\x1b[0m Failed to transform entity listener pointer: {}",
                                    error
                                );
                                continue;
                            }
                        };
                        let payload = match create_entity_listener_event(
                            &self.lua,
                            event,
                            mouse.x,
                            mouse.y,
                            local_x,
                            local_y,
                            input.wheel_x,
                            input.wheel_y,
                        ) {
                            Ok(payload) => payload,
                            Err(error) => {
                                eprintln!(
                                    "\x1b[31mLua Error:\x1b[0m Failed to build entity listener event: {}",
                                    error
                                );
                                continue;
                            }
                        };
                        queue.push((entity.clone(), callback, payload));
                    }
                }
            }
        }

        for (entity, callback, payload) in queue {
            if let Err(error) = protect_lua_call("running entity listener callback", || {
                callback.call::<()>((entity.clone(), payload.clone()))
            }) {
                eprintln!(
                    "\x1b[31mLua Error in entity listener callback:\x1b[0m\n{}",
                    describe_lua_error(&error)
                );
            }
        }
    }

    fn simulate_rapier_physics(&mut self, dt: f32, web_trace: Option<usize>) -> mlua::Result<()> {
        let access = match self.physics_access.take() {
            Some(access) => access,
            None => PhysicsAccess::new(&self.lua)?,
        };
        let mut infos = std::mem::take(&mut self.physics_infos);
        let result = self.step_rapier_physics(&access, &mut infos, dt, web_trace);
        self.physics_access = Some(access);
        self.physics_infos = infos;
        result
    }

    /// Read the entities with physics components, sorted by id, reusing the
    /// references of the last step in `infos`.
    fn read_physics_entities(
        &self,
        access: &PhysicsAccess,
        infos: &mut Vec<EntityPhysicsInfo>,
    ) -> mlua::Result<()> {
        let entities = self.entities.borrow();
        let mut marked = Vec::with_capacity(infos.len());
        marked.extend(
            entities
                .values()
                .filter(|entity| access.is_marked(entity.table())),
        );
        marked.sort_unstable_by_key(|entity| entity.id);
        let mut previous = std::mem::take(infos).into_iter().peekable();
        infos.reserve(marked.len());
        for (position, entity) in marked.iter().enumerate() {
            if position % LOOKAHEAD == 0 {
                let next = marked[position..].iter().take(LOOKAHEAD);
                access.prefetch(next.map(|entity| entity.table()));
            }
            while previous
                .next_if(|info| info.entity_id < entity.id)
                .is_some()
            {}
            let address = entity.table().address();
            let known = previous.next_if(|info| info.entity.to_pointer() as usize == address);
            // The tables were alive all the time, so one with the same address
            // is the same.
            let (known, mut fields) = match known {
                Some(mut info) => {
                    let fields = std::mem::take(&mut info.fields);
                    (Some(info), fields)
                }
                None => (None, EntityFields::default()),
            };
            let found = access.read(entity.table(), &mut fields);
            let (known_entity, known_rigidbody, known_collider) = match known {
                Some(info) => (Some(info.entity), info.rigidbody, info.collider),
                None => (None, None, None),
            };
            let table = match known_entity {
                Some(table) => table,
                None => self.lua.registry_value(&entity.luau_key)?,
            };
            if let Some((rigidbody, collider)) = found {
                let component = |known: Option<Table>, found: Option<Found>| {
                    let Some(found) = found else {
                        return Ok(None);
                    };
                    match known.filter(|known| known.to_pointer() as usize == found.address) {
                        Some(known) => Ok(Some(known)),
                        None => table
                            .get::<Table>("components")?
                            .get::<Table>(found.index)
                            .map(Some),
                    }
                };
                infos.push(EntityPhysicsInfo {
                    entity_id: fields.id,
                    rigidbody: component(known_rigidbody, rigidbody)?,
                    collider: component(known_collider, collider)?,
                    ropes: Vec::new(),
                    bolts: Vec::new(),
                    legacy_bolts: Vec::new(),
                    fields,
                    entity: table,
                });
                continue;
            }
            let (rigidbody, collider, ropes, bolts, legacy_bolts) =
                if let Ok(components) = table.get::<Table>("components") {
                    extract_physics_components(&components)?
                } else {
                    (None, None, Vec::new(), Vec::new(), Vec::new())
                };
            let entity_id = table.get::<usize>("id").unwrap_or(0);
            infos.push(EntityPhysicsInfo {
                entity_id,
                fields: access.read_components(entity_id, rigidbody.as_ref(), collider.as_ref()),
                entity: table,
                rigidbody,
                collider,
                ropes,
                bolts,
                legacy_bolts,
            });
        }
        infos.sort_by_key(|info| info.entity_id);
        Ok(())
    }

    fn step_rapier_physics(
        &mut self,
        access: &PhysicsAccess,
        physics_infos: &mut Vec<EntityPhysicsInfo>,
        dt: f32,
        web_trace: Option<usize>,
    ) -> mlua::Result<()> {
        let step_dt = dt.clamp(0.0, 0.25);
        if step_dt <= f32::EPSILON {
            if let Some(trace) = web_trace {
                web_debug_log(&format!(
                    "runtime.update {trace}: skipping rapier step because dt={step_dt:.6}"
                ));
            }
            return Ok(());
        }

        if !self.physics_ever_registered.get() {
            *self.physics_world.borrow_mut() = None;
            self.physics_signature = 0;
            return Ok(());
        }

        self.read_physics_entities(access, physics_infos)?;
        let physics_infos = &*physics_infos;
        let mut rigidbody_count = 0usize;
        let mut collider_count = 0usize;
        let mut rope_count = 0usize;
        let mut bolt_count = 0usize;
        for info in physics_infos {
            rigidbody_count += usize::from(info.rigidbody.is_some());
            collider_count += usize::from(info.collider.is_some());
            rope_count += info.ropes.len();
            bolt_count += info.bolts.len() + info.legacy_bolts.len();
        }
        let has_physics_work = rigidbody_count + collider_count + rope_count + bolt_count > 0;

        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: rapier scan results infos={} rigidbodies={} colliders={} ropes={} bolts={} has_work={has_physics_work}",
                physics_infos.len(),
                rigidbody_count,
                collider_count,
                rope_count,
                bolt_count,
            ));
        }

        if !has_physics_work {
            *self.physics_world.borrow_mut() = None;
            self.physics_signature = 0;
            if let Some(trace) = web_trace {
                web_debug_log(&format!(
                    "runtime.update {trace}: skipping rapier because scanned physics work is empty"
                ));
            }
            return Ok(());
        }

        let signature = physics_topology_signature(physics_infos);
        let shared_world = Rc::clone(&self.physics_world);
        let mut world_guard = shared_world.borrow_mut();
        let rebuild = world_guard.is_none() || signature != self.physics_signature;
        let world = world_guard.get_or_insert_with(PhysicsWorld::new);
        if rebuild {
            if let Some(trace) = web_trace {
                web_debug_log(&format!(
                    "runtime.update {trace}: updating rapier world signature={} previous_signature={}",
                    signature, self.physics_signature
                ));
            }
            // Another one follows if this fails.
            self.physics_signature = 0;
            world.reconcile(physics_infos)?;
            self.physics_signature = signature;
        }
        *world.queries.get_mut() = None;
        world.sync_colliders(access, physics_infos)?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: rapier world ready bodies={} colliders={} body_sync={} collider_sync={}",
                world.bodies.len(),
                world.colliders.len(),
                world.body_sync.len(),
                world.collider_sync.len(),
            ));
        }

        let mut rope_sync: Vec<RapierRopeSync> = Vec::new();
        let mut bolt_sync: Vec<RapierBoltSync> = Vec::new();
        let mut current_collision_ids: IdMap<IdSet> = IdMap::default();
        let mut current_trigger_ids: IdMap<IdSet> = IdMap::default();

        for attachment in &world.attached_colliders {
            let (w, h) = get_global_size(&attachment.entity)?;
            let (x, y, angle, _, _) = physics_body_pose_from_entity(&attachment.entity, w, h)?;
            let (ow, oh) = get_global_size(&attachment.owner)?;
            let (ox, oy, oa, _, _) = physics_body_pose_from_entity(&attachment.owner, ow, oh)?;
            let relative = nalgebra::Isometry2::new(vector![ox, oy], oa).inverse()
                * nalgebra::Isometry2::new(vector![x, y], angle)
                * world.collider_sync[attachment.collider].place;
            let collider = &mut world.colliders[world.collider_sync[attachment.collider].handle];
            let changed = collider.position_wrt_parent().is_none_or(|previous| {
                (previous.translation.vector - relative.translation.vector).norm_squared() > 1e-8
                    || (previous.rotation / relative.rotation).angle().abs() > 1e-5
            });
            if changed {
                collider.set_position_wrt_parent(relative);
                if let Some(sync) = world
                    .body_sync_index
                    .get(&attachment.owner_id)
                    .map(|index| &world.body_sync[*index])
                {
                    sync.last_mass.set((f32::NAN, f32::NAN));
                }
            }
        }
        for sync in &world.body_sync {
            // Collider-only entities are synchronized after Rigidbody inputs,
            // so they can inherit this frame's ancestor motion as surface velocity.
            if sync.rigidbody.is_none() {
                continue;
            }
            let Some(body) = world.bodies.get_mut(sync.body_handle) else {
                continue;
            };
            let info = &physics_infos[sync.info];
            let fields = &info.fields.rigidbody;
            let shape = physics2d::EntityShape::of(info);
            sync.shape.set(shape);
            let (size_x, size_y) = shape.size;
            if let Some(rb) = sync.rigidbody.as_ref() {
                let mass = fields.mass.max(0.0001);
                let inertia = fields.inertia.max(0.0);
                if sync.last_mass.get() != (mass, inertia) {
                    let mut props = rapier2d::prelude::MassProperties::default();
                    for handle in body.colliders() {
                        let collider = &world.colliders[*handle];
                        if !collider.is_sensor() && collider.is_enabled() {
                            props += collider.shape().mass_properties(1.0).transform_by(
                                &collider.position_wrt_parent().copied().unwrap_or_default(),
                            );
                        }
                    }
                    if props.mass() > 0.0 {
                        props.set_mass(mass, true);
                    } else {
                        let (px, py) = shape.pivot;
                        props = rapier2d::prelude::MassProperties::new(
                            point![size_x * 0.5 - px, size_y * 0.5 - py],
                            mass,
                            mass * (size_x.powi(2) + size_y.powi(2)).max(1.0) / 12.0,
                        );
                    }
                    if inertia > 0.0 {
                        props =
                            rapier2d::prelude::MassProperties::new(props.local_com, mass, inertia);
                    }
                    let inv_sqrt = props.inv_principal_inertia_sqrt;
                    rb.set(
                        "__physics_inertia",
                        if inv_sqrt > 0.0 {
                            1.0 / (inv_sqrt * inv_sqrt)
                        } else {
                            0.0
                        },
                    )?;
                    body.set_additional_mass_properties(props, true);
                    body.recompute_mass_properties_from_colliders(&world.colliders);
                    sync.last_mass.set((mass, inertia));
                }
                // Pixel-world thresholds: don't let a slowly moving body sleep
                // at Rapier's default 40 pixels/second threshold.
                let sleep_threshold = if fields.can_sleep {
                    fields.sleep_epsilon.max(0.0) / 100.0
                } else {
                    -1.0
                };
                // activation_mut marks sleeping as explicitly user-controlled.
                // Touch it only for an authored edit, or contact/joint wakeups
                // would be ignored by Rapier on every frame.
                if body.activation().normalized_linear_threshold != sleep_threshold {
                    body.activation_mut().normalized_linear_threshold = sleep_threshold;
                    body.wake_up(true);
                }
                if sleep_threshold < 0.0 {
                    body.wake_up(true);
                }
            }

            let (body_x, body_y, rotation) = info.body_pose(size_x, size_y)?;
            let authored = nalgebra::Isometry2::new(vector![body_x, body_y], rotation);
            let velocities = (
                fields.velocity_x,
                fields.velocity_y,
                fields.angular_velocity,
            );
            // Kinematic bodies follow their entity and the velocity a script gave
            // them. Rapier derives how they move, so contacts transfer motion
            // and friction.
            if fields.is_kinematic && !fields.is_static {
                if sync.last_velocity.get() != Some(velocities) {
                    sync.drive.set(velocities);
                }
                let (x, y, turn) = sync.drive.get();
                let mut velocity = vector![
                    if fields.freeze_x { 0.0 } else { x },
                    if fields.freeze_y { 0.0 } else { y }
                ];
                let mut turn = if fields.freeze_rotation { 0.0 } else { turn };
                if fields.max_speed > 0.0 {
                    velocity = velocity.cap_magnitude(fields.max_speed);
                }
                if fields.max_angular_speed > 0.0 {
                    turn = turn.clamp(-fields.max_angular_speed, fields.max_angular_speed);
                }
                body.set_body_type(
                    rapier2d::prelude::RigidBodyType::KinematicPositionBased,
                    true,
                );
                let distance = (authored.translation.vector - body.translation()).norm();
                if distance > physics2d::JUMP_SPEED * step_dt {
                    body.set_position(authored, true);
                }
                body.set_next_kinematic_position(nalgebra::Isometry2::new(
                    authored.translation.vector + velocity * step_dt,
                    rotation + turn * step_dt,
                ));
                continue;
            }
            sync.drive.set((0.0, 0.0, 0.0));

            if fields.is_static || sync.last_sync_pose.get().is_none() {
                if *body.position() != authored {
                    body.set_position(authored, true);
                }
            } else if let Some((last_x, last_y, last_rotation)) = sync.last_sync_pose.get() {
                let epsilon = 1e-4
                    + 8.0
                        * f32::EPSILON
                        * body_x
                            .abs()
                            .max(body_y.abs())
                            .max(last_x.abs())
                            .max(last_y.abs());
                let angle_delta = rotation - last_rotation;
                if (body_x - last_x).abs() > epsilon
                    || (body_y - last_y).abs() > epsilon
                    || angle_delta.sin().atan2(angle_delta.cos()).abs() > 1e-4
                {
                    body.set_translation(vector![body_x, body_y], true);
                    body.set_rotation(nalgebra::UnitComplex::new(rotation), true);
                }
            }

            {
                let (freeze_x, freeze_y) = (fields.freeze_x, fields.freeze_y);
                let freeze_rotation = fields.freeze_rotation;
                let (mut velocity_x, mut velocity_y) = (fields.velocity_x, fields.velocity_y);
                let mut angular_velocity = fields.angular_velocity;
                let max_speed = fields.max_speed.max(0.0);
                let max_angular_speed = fields.max_angular_speed.max(0.0);
                let is_static = fields.is_static;
                let body_mass = fields.mass.max(0.0001);

                // Only dynamic bodies take forces.
                body.set_body_type(
                    if is_static {
                        rapier2d::prelude::RigidBodyType::Fixed
                    } else {
                        rapier2d::prelude::RigidBodyType::Dynamic
                    },
                    true,
                );
                body.reset_forces(false);
                body.reset_torques(false);
                if !is_static {
                    let acceleration_x =
                        fields.acceleration_x + fields.gravity_x * fields.gravity_scale;
                    let acceleration_y =
                        fields.acceleration_y + fields.gravity_y * fields.gravity_scale;
                    let acceleration = (acceleration_x, acceleration_y);
                    if sync
                        .last_acceleration
                        .get()
                        .is_some_and(|last| last != acceleration)
                    {
                        body.wake_up(true);
                    }
                    sync.last_acceleration.set(Some(acceleration));
                    // Let the solver integrate forces on each bounded step.
                    // Constant gravity must not wake a resting body every frame.
                    body.add_force(
                        vector![acceleration_x * body_mass, acceleration_y * body_mass],
                        false,
                    );
                    body.add_force(vector![fields.force_x, fields.force_y], true);
                    if !freeze_rotation {
                        body.add_torque(fields.torque, true);
                    }
                }

                if freeze_x {
                    velocity_x = 0.0;
                }
                if freeze_y {
                    velocity_y = 0.0;
                }
                if freeze_rotation {
                    angular_velocity = 0.0;
                }

                if max_speed > 0.0 {
                    let speed_sq = velocity_x * velocity_x + velocity_y * velocity_y;
                    if speed_sq > max_speed * max_speed {
                        let speed = speed_sq.sqrt().max(0.0001);
                        let scale = max_speed / speed;
                        velocity_x *= scale;
                        velocity_y *= scale;
                    }
                }
                if max_angular_speed > 0.0 {
                    angular_velocity =
                        angular_velocity.clamp(-max_angular_speed, max_angular_speed);
                }

                body.set_linvel(vector![velocity_x, velocity_y], true);
                body.set_angvel(angular_velocity, true);
                body.set_linear_damping(fields.linear_damping.max(0.0));
                body.set_angular_damping(fields.angular_damping.max(0.0));
                body.set_enabled_translations(!freeze_x, !freeze_y, true);
                body.lock_rotations(freeze_rotation, true);
                body.enable_ccd(!is_static && fields.continuous_collision);
                body.set_additional_solver_iterations(if is_static { 0 } else { 4 });
            }
        }

        // A collider without its own Rigidbody is transform-driven. Moving it
        // as a fixed body teleports the shape with zero contact velocity, so a
        // box resting on a moving arm/platform never receives lateral friction.
        // Snapshot ancestor motion after velocity/force inputs have been applied.
        let ancestor_motion: IdMap<_> = world
            .body_sync
            .iter()
            .filter(|sync| sync.rigidbody.is_some())
            .filter_map(|sync| {
                let body = world.bodies.get(sync.body_handle)?;
                let target = if body.is_kinematic() {
                    *body.next_position()
                } else if body.is_dynamic() {
                    body.predict_position_using_velocity_and_forces(step_dt)
                } else {
                    *body.position()
                };
                Some((sync.entity_id, (*body.position(), target)))
            })
            .collect();
        for sync in &world.body_sync {
            if sync.rigidbody.is_some() {
                continue;
            }
            let shape = physics2d::EntityShape::of(&physics_infos[sync.info]);
            let (x, y, rotation) =
                physics_infos[sync.info].body_pose(shape.size.0, shape.size.1)?;
            let resized = sync.shape.replace(shape) != shape;
            let mut target = nalgebra::Isometry2::new(vector![x, y], rotation);
            let fields = &physics_infos[sync.info].fields;
            let follows_a_body = fields.levels.is_empty()
                || fields
                    .parent_ids
                    .iter()
                    .any(|id| ancestor_motion.contains_key(id));
            let mut parent = if follows_a_body {
                sync.entity.get::<Option<Table>>("parent")?
            } else {
                None
            };
            while let Some(entity) = parent {
                let id = entity.get::<usize>("id").unwrap_or(0);
                if let Some((start, end)) = ancestor_motion.get(&id) {
                    target = end * start.inverse() * target;
                    break;
                }
                parent = entity.get::<Option<Table>>("parent")?;
            }
            let Some(body) = world.bodies.get(sync.body_handle) else {
                continue;
            };
            let distance = (target.translation.vector - body.translation()).norm();
            let mut moved =
                distance > 1e-4 || (target.rotation / body.rotation()).angle().abs() > 1e-4;
            // Growing around a pivot isn't motion, and neither is a jump.
            if moved && (resized || distance > physics2d::JUMP_SPEED * step_dt) {
                world.bodies[sync.body_handle].set_position(target, true);
                moved = false;
            }
            let Some(body) = world.bodies.get(sync.body_handle) else {
                continue;
            };
            if !moved && body.is_fixed() {
                // Rapier would visit it for nothing.
                continue;
            }
            let body = &mut world.bodies[sync.body_handle];
            if moved {
                body.set_body_type(
                    rapier2d::prelude::RigidBodyType::KinematicPositionBased,
                    true,
                );
                body.set_next_kinematic_position(target);
            } else {
                body.set_body_type(rapier2d::prelude::RigidBodyType::Fixed, true);
                body.set_linvel(vector![0.0, 0.0], true);
                body.set_angvel(0.0, true);
            }
        }

        let mut active_joints = HashSet::new();
        for info in physics_infos {
            for rope in &info.ropes {
                rope.set("tension", 0.0)?;

                let enabled = rope.get::<bool>("enabled").unwrap_or(true);
                if !enabled {
                    continue;
                }
                rope.set("snapped", false)?;
                let entity_a = match rope.get::<Option<Table>>("entity_a") {
                    Ok(Some(value)) => value,
                    _ => continue,
                };
                let entity_b = match rope.get::<Option<Table>>("entity_b") {
                    Ok(Some(value)) => value,
                    _ => continue,
                };
                let Some(body_a) = world.body_for_entity(&entity_a)? else {
                    continue;
                };
                let Some(body_b) = world.body_for_entity(&entity_b)? else {
                    continue;
                };

                if body_a == body_b {
                    continue;
                }
                let anchor_a = world.joint_anchor(&entity_a, body_a, 0.0, 0.0)?;
                let anchor_b = world.joint_anchor(&entity_b, body_b, 0.0, 0.0)?;
                let key = rope.to_pointer() as usize;
                active_joints.insert(key);
                let distance = (world.bodies[body_b].position() * anchor_b
                    - world.bodies[body_a].position() * anchor_a)
                    .norm();
                let joint = physics2d::rope_joint(rope, distance, [anchor_a, anchor_b]);
                let joint_handle = world.sync_joint(key, body_a, body_b, joint);
                rope_sync.push(RapierRopeSync {
                    rope: rope.clone(),
                    body_a,
                    body_b,
                    anchor_a,
                    anchor_b,
                    joint_handle,
                });
            }
        }

        for info in physics_infos {
            for (bolt, legacy_mode) in info
                .bolts
                .iter()
                .map(|bolt| (bolt, false))
                .chain(info.legacy_bolts.iter().map(|bolt| (bolt, true)))
            {
                bolt.set("current_force", 0.0)?;
                bolt.set("force", 0.0)?;

                if !bolt.get::<bool>("enabled").unwrap_or(true) {
                    continue;
                }

                let strength = bolt.get::<f32>("strength").unwrap_or(1.0).clamp(0.0, 1.0);
                if strength <= 0.0 {
                    continue;
                }

                let Some(target_entity) = bolt
                    .get::<Option<Table>>("target_entity")
                    .ok()
                    .flatten()
                    .or_else(|| bolt.get::<Option<Table>>("target").ok().flatten())
                else {
                    continue;
                };

                let Some(owner_body) = world.body_for_entity(&info.entity)? else {
                    continue;
                };
                let Some(target_body) = world.body_for_entity(&target_entity)? else {
                    continue;
                };
                if owner_body == target_body {
                    continue;
                }

                // Bodies are positioned at their rotation pivot, not their
                // rectangle center. The pivot is therefore body-local (0, 0).
                let x = bolt.get::<f32>("x").unwrap_or(0.0);
                let y = bolt.get::<f32>("y").unwrap_or(0.0);
                let offset_x_alias = bolt.get::<f32>("offset_x").unwrap_or(0.0);
                let offset_y_alias = bolt.get::<f32>("offset_y").unwrap_or(0.0);
                let offset_x = if x != 0.0 || offset_x_alias == 0.0 {
                    x
                } else {
                    offset_x_alias
                };
                let offset_y = if y != 0.0 || offset_y_alias == 0.0 {
                    y
                } else {
                    offset_y_alias
                };
                let contacts_enabled = bolt.get::<bool>("contacts_enabled").unwrap_or(true);
                let target_frame =
                    world.joint_frame(&target_entity, target_body, offset_x, offset_y)?;
                let owner_frame = world.joint_frame(&info.entity, owner_body, 0.0, 0.0)?;

                let builder = if legacy_mode {
                    if strength >= 0.999 {
                        GenericJointBuilder::new(JointAxesMask::LIN_AXES)
                            .local_frame1(target_frame)
                            .local_frame2(owner_frame)
                            .contacts_enabled(contacts_enabled)
                    } else {
                        let stiffness = 80.0 + strength * strength * 5000.0;
                        let damping = 2.0 * stiffness.sqrt();
                        let max_force = 20000.0 * strength;
                        GenericJointBuilder::new(JointAxesMask::empty())
                            .local_frame1(target_frame)
                            .local_frame2(owner_frame)
                            .contacts_enabled(contacts_enabled)
                            .motor_position(JointAxis::LinX, 0.0, stiffness, damping)
                            .motor_position(JointAxis::LinY, 0.0, stiffness, damping)
                            .motor_max_force(JointAxis::LinX, max_force)
                            .motor_max_force(JointAxis::LinY, max_force)
                    }
                } else if strength >= 0.999 {
                    GenericJointBuilder::new(JointAxesMask::LIN_AXES | JointAxesMask::ANG_AXES)
                        .local_frame1(target_frame)
                        .local_frame2(owner_frame)
                        .contacts_enabled(contacts_enabled)
                } else {
                    let angular_stiffness = strength * strength * 2400.0;
                    let angular_damping = 2.0 * angular_stiffness.sqrt();
                    let max_torque = 9000.0 * strength;
                    GenericJointBuilder::new(JointAxesMask::LIN_AXES)
                        .local_frame1(target_frame)
                        .local_frame2(owner_frame)
                        .contacts_enabled(contacts_enabled)
                        .motor_position(JointAxis::AngX, 0.0, angular_stiffness, angular_damping)
                        .motor_max_force(JointAxis::AngX, max_torque)
                };

                let key = bolt.to_pointer() as usize;
                active_joints.insert(key);
                let joint_handle = world.sync_joint(key, target_body, owner_body, builder.build());
                bolt_sync.push(RapierBoltSync {
                    bolt: bolt.clone(),
                    joint_handle,
                });
            }
        }

        world.joint_handles.retain(|key, (handle, _)| {
            if active_joints.contains(key) {
                true
            } else {
                world.impulse_joints.remove(*handle, true);
                false
            }
        });

        let mut integration_parameters = IntegrationParameters::default();
        integration_parameters.dt = step_dt;
        integration_parameters.length_unit = 100.0;
        integration_parameters.num_solver_iterations = NonZeroUsize::new(8).expect("8 is non-zero");
        integration_parameters.num_internal_pgs_iterations = 2;
        integration_parameters.num_internal_stabilization_iterations = 4;
        integration_parameters.num_additional_friction_iterations = 2;
        integration_parameters.max_ccd_substeps = 4;
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before rapier pipeline step dt={step_dt:.6} bodies={} colliders={} rope_joints={} bolt_joints={} total_joints={}",
                world.bodies.len(),
                world.colliders.len(),
                rope_sync.len(),
                bolt_sync.len(),
                world.impulse_joints.len(),
            ));
        }

        // Position-driven hitboxes can cross an entire small dynamic object
        // during a long frame. Interpolate their targets through bounded steps
        // so narrow-phase contacts and CCD see the intervening motion.
        let kinematic_motion: Vec<_> = world
            .bodies
            .iter()
            .filter(|(_, body)| body.is_kinematic())
            .map(|(handle, body)| (handle, *body.position(), *body.next_position()))
            .collect();
        // Every world uses the same bounded integration, whether or not it
        // happens to contain a kinematic body. Never feed a stalled render
        // frame directly into the constraint solver.
        let substeps = (step_dt * 120.0).ceil().max(1.0) as usize;
        integration_parameters.dt = step_dt / substeps as f32;
        let speed_limits: Vec<_> = world
            .body_sync
            .iter()
            .filter_map(|sync| {
                sync.rigidbody.as_ref()?;
                let fields = &physics_infos[sync.info].fields.rigidbody;
                let (linear, angular) =
                    (fields.max_speed.max(0.0), fields.max_angular_speed.max(0.0));
                let body = world.bodies.get(sync.body_handle)?;
                (body.is_dynamic() && (linear > 0.0 || angular > 0.0)).then_some((
                    sync.body_handle,
                    linear,
                    angular,
                    body.user_force(),
                    body.user_torque(),
                ))
            })
            .collect();
        for step in 1..=substeps {
            // Limit the force-driven velocity before integration, not just the
            // reported velocity after the body has already crossed the scene.
            // Keep each frame's original force so the cap is consistent across
            // substeps and respect frozen axes via the effective inverse mass.
            for (handle, max_linear, max_angular, force, torque) in &speed_limits {
                let body = &mut world.bodies[*handle];
                let dt = integration_parameters.dt;
                if *max_linear > 0.0 {
                    let velocity = body.linvel().cap_magnitude(*max_linear);
                    body.set_linvel(velocity, false);
                    let acceleration =
                        force.component_mul(&body.mass_properties().effective_inv_mass);
                    let next = (velocity + acceleration * dt).cap_magnitude(*max_linear);
                    let limited_force = (next - velocity) * (body.mass() / dt);
                    body.reset_forces(false);
                    body.add_force(limited_force, false);
                }
                if *max_angular > 0.0 {
                    let inv_inertia = body
                        .mass_properties()
                        .effective_world_inv_inertia_sqrt
                        .powi(2);
                    if inv_inertia > 0.0 {
                        let velocity = body.angvel().clamp(-*max_angular, *max_angular);
                        body.set_angvel(velocity, false);
                        let next = (velocity + torque * inv_inertia * dt)
                            .clamp(-*max_angular, *max_angular);
                        body.reset_torques(false);
                        body.add_torque((next - velocity) / (inv_inertia * dt), false);
                    }
                }
            }
            let fraction = step as f32 / substeps as f32;
            for (handle, start, target) in &kinematic_motion {
                if let Some(body) = world.bodies.get_mut(*handle) {
                    let translation = start.translation.vector
                        + (target.translation.vector - start.translation.vector) * fraction;
                    let rotation = start.rotation.slerp(&target.rotation, fraction);
                    body.set_next_kinematic_position(nalgebra::Isometry2::from_parts(
                        nalgebra::Translation2::from(translation),
                        rotation,
                    ));
                }
            }
            world.pipeline.step(
                &vector![0.0, 0.0],
                &integration_parameters,
                &mut world.islands,
                &mut world.broad_phase,
                &mut world.narrow_phase,
                &mut world.bodies,
                &mut world.colliders,
                &mut world.impulse_joints,
                &mut world.multibody_joints,
                &mut world.ccd_solver,
                None,
                &physics2d::OneWayPlatforms,
                &(),
            );
            // Retain contacts crossed between render frames, especially narrow
            // trigger volumes. Callbacks run once after stepping, not while
            // Rapier holds mutable simulation state.
            for pair in world
                .narrow_phase
                .contact_pairs()
                .filter(|pair| pair.has_any_active_contact)
            {
                let (Some(&ai), Some(&bi)) = (
                    world.collider_map.get(&pair.collider1),
                    world.collider_map.get(&pair.collider2),
                ) else {
                    continue;
                };
                let (a, b) = (&world.collider_sync[ai], &world.collider_sync[bi]);
                // Passing through a one-way collider isn't a collision.
                if (a.one_way || b.one_way)
                    && pair
                        .manifolds
                        .iter()
                        .all(|manifold| manifold.data.solver_contacts.is_empty())
                {
                    continue;
                }
                current_collision_ids
                    .entry(a.entity_id)
                    .or_default()
                    .insert(b.entity_id);
                current_collision_ids
                    .entry(b.entity_id)
                    .or_default()
                    .insert(a.entity_id);
            }
            for (a, b, intersects) in world.narrow_phase.intersection_pairs() {
                if !intersects {
                    continue;
                }
                let (Some(&ai), Some(&bi)) =
                    (world.collider_map.get(&a), world.collider_map.get(&b))
                else {
                    continue;
                };
                let (a, b) = (&world.collider_sync[ai], &world.collider_sync[bi]);
                if a.is_trigger || b.is_trigger {
                    current_trigger_ids
                        .entry(a.entity_id)
                        .or_default()
                        .insert(b.entity_id);
                    current_trigger_ids
                        .entry(b.entity_id)
                        .or_default()
                        .insert(a.entity_id);
                } else {
                    current_collision_ids
                        .entry(a.entity_id)
                        .or_default()
                        .insert(b.entity_id);
                    current_collision_ids
                        .entry(b.entity_id)
                        .or_default()
                        .insert(a.entity_id);
                }
            }
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after rapier pipeline step contacts={} intersections={}",
                world.narrow_phase.contact_pairs().count(),
                world.narrow_phase.intersection_pairs().count(),
            ));
        }

        // The last step added what touches now.
        let mut grounded_entities = IdSet::default();
        for pair in world.narrow_phase.contact_pairs() {
            if !pair.has_any_active_contact {
                continue;
            }
            let Some(&a_index) = world.collider_map.get(&pair.collider1) else {
                continue;
            };
            let Some(&b_index) = world.collider_map.get(&pair.collider2) else {
                continue;
            };
            let a = &world.collider_sync[a_index];
            let b = &world.collider_sync[b_index];

            for manifold in pair
                .manifolds
                .iter()
                .filter(|manifold| !manifold.data.solver_contacts.is_empty())
            {
                let normal = manifold.data.normal;
                if normal.y > 0.35 {
                    grounded_entities.insert(a.owner_id);
                }
                if normal.y < -0.35 {
                    grounded_entities.insert(b.owner_id);
                }
            }
        }

        for sync in &world.collider_sync {
            let hit = current_collision_ids
                .get(&sync.entity_id)
                .into_iter()
                .flatten()
                .chain(
                    current_trigger_ids
                        .get(&sync.entity_id)
                        .into_iter()
                        .flatten(),
                )
                .min()
                .copied();
            let fields = &physics_infos[sync.info].fields.collider;
            // Rebuilding the world reset what the components report.
            if rebuild
                || fields.touching != hit.is_some()
                || fields.last_hit_id != hit.unwrap_or(0) as f32
            {
                access.write_contact(&sync.collider, hit)?;
            }
        }
        let window: Table = self.lua.globals().get("window")?;
        let window_w = window.get::<f32>("x").unwrap_or(0.0);
        let window_h = window.get::<f32>("y").unwrap_or(0.0);

        for sync in &world.body_sync {
            let Some(body) = world.bodies.get(sync.body_handle) else {
                continue;
            };

            // Static and position-kinematic transforms are authored by scripts
            // and hierarchy. Writing their old world pose back after a parent
            // moves would cancel that movement in the child's local coordinates.
            let fields = &physics_infos[sync.info].fields.rigidbody;
            let is_static = sync.rigidbody.is_none() || fields.is_static;
            let driven = body.is_kinematic() && sync.drive.get() != (0.0, 0.0, 0.0);
            if is_static || body.is_kinematic() && !driven {
                sync.last_sync_pose.set(None);
                if let Some(rb) = sync.rigidbody.as_ref() {
                    let grounded = grounded_entities.contains(&sync.entity_id);
                    let velocity = (body.linvel().x, body.linvel().y);
                    sync.last_velocity
                        .set(Some((velocity.0, velocity.1, body.angvel())));
                    access.write_rigidbody(
                        rb,
                        velocity,
                        body.angvel(),
                        grounded,
                        body.is_sleeping(),
                    )?;
                }
                continue;
            }

            let body_tx = body.translation().x;
            let body_ty = body.translation().y;
            let fields = &physics_infos[sync.info].fields;
            let parent_moved = || {
                fields
                    .parent_ids
                    .iter()
                    .any(|id| world.body_sync_index.contains_key(id))
            };
            let placed = if fields.levels.is_empty() {
                None
            } else if !parent_moved() {
                Some((fields.levels[0], PlacedBody::new(&fields.levels)))
            } else {
                crate::entity_placement::with_levels(&sync.entity, |levels| {
                    (levels[0], PlacedBody::new(levels))
                })
            };
            // Rapier tracks rotation in world space (parent rotations summed in via
            // get_global_transform), but the entity's `rotation` field is local to its
            // parent. Subtract the parent's global rotation so a collider on a child of a
            // rotated object doesn't inherit the parent's rotation every frame.
            let ((mut x, mut y), parent_rotation, previous_rotation) =
                if let Some((level, placed)) = &placed {
                    (
                        placed.entity_position(level, body_tx, body_ty),
                        placed.parent_rotation(),
                        level.rotation(),
                    )
                } else {
                    (
                        physics_entity_position_from_body(&sync.entity, body_tx, body_ty)?,
                        match sync.entity.get::<Option<Table>>("parent")? {
                            Some(parent) => get_global_rotation(&parent)?,
                            None => 0.0,
                        },
                        sync.entity.get::<f32>("rotation").unwrap_or(0.0),
                    )
                };
            let delta = body.rotation().angle() - parent_rotation - previous_rotation;
            // Rapier stores a normalized angle. Keep authored local angles
            // continuous instead of jumping by a full turn at +/- pi.
            let rotation = previous_rotation + delta.sin().atan2(delta.cos());
            let (mut velocity_x, mut velocity_y, mut angular_velocity) = if driven {
                sync.drive.get()
            } else {
                (body.linvel().x, body.linvel().y, body.angvel())
            };
            let mut grounded = grounded_entities.contains(&sync.entity_id);
            let mut position_clamped = false;

            let (size_x, size_y) = sync.shape.get().size;

            if let Some(rigidbody) = sync.rigidbody.as_ref() {
                let fields = &fields.rigidbody;
                let restitution = fields.restitution.clamp(0.0, 1.0);

                if access.bounded_by_window(fields) {
                    if x < 0.0 {
                        x = 0.0;
                        position_clamped = true;
                        if velocity_x < 0.0 {
                            velocity_x = -velocity_x * restitution;
                        }
                    } else if x + size_x > window_w {
                        x = (window_w - size_x).max(0.0);
                        position_clamped = true;
                        if velocity_x > 0.0 {
                            velocity_x = -velocity_x * restitution;
                        }
                    }

                    if y < 0.0 {
                        y = 0.0;
                        position_clamped = true;
                        if velocity_y < 0.0 {
                            velocity_y = -velocity_y * restitution;
                        }
                    } else if y + size_y > window_h {
                        y = (window_h - size_y).max(0.0);
                        position_clamped = true;
                        if velocity_y > 0.0 {
                            velocity_y = -velocity_y * restitution;
                        }
                        grounded = true;
                    }
                }

                let max_speed = fields.max_speed.max(0.0);
                if max_speed > 0.0 {
                    let speed_sq = velocity_x * velocity_x + velocity_y * velocity_y;
                    if speed_sq > max_speed * max_speed {
                        let speed = speed_sq.sqrt().max(0.0001);
                        let scale = max_speed / speed;
                        velocity_x *= scale;
                        velocity_y *= scale;
                    }
                }
                let max_angular_speed = fields.max_angular_speed.max(0.0);
                if max_angular_speed > 0.0 {
                    angular_velocity =
                        angular_velocity.clamp(-max_angular_speed, max_angular_speed);
                }
                let sleep_epsilon = fields.sleep_epsilon.max(0.0);
                if grounded && velocity_y.abs() <= sleep_epsilon {
                    velocity_y = 0.0;
                }

                let velocities = (velocity_x, velocity_y, angular_velocity);
                sync.last_velocity.set(Some(velocities));
                if driven {
                    sync.drive.set(velocities);
                }
                access.write_rigidbody(
                    rigidbody,
                    (velocity_x, velocity_y),
                    angular_velocity,
                    grounded,
                    body.is_sleeping(),
                )?;
            }

            if let Some(body) = world.bodies.get_mut(sync.body_handle) {
                body.set_linvel(vector![velocity_x, velocity_y], false);
                body.set_angvel(angular_velocity, false);
                if position_clamped {
                    let (clamped_body_x, clamped_body_y) =
                        physics_body_position_from_entity_position(&sync.entity, x, y)?;
                    body.set_translation(vector![clamped_body_x, clamped_body_y], true);
                }
            }

            access.write_pose(&sync.entity, x, y, rotation)?;
            let (world_x, world_y, world_rotation) = if let Some((level, placed)) = &placed {
                placed.pose(&level.moved(x, y, rotation), size_x, size_y)
            } else {
                let (x, y, rotation, _, _) =
                    physics_body_pose_from_entity(&sync.entity, size_x, size_y)?;
                (x, y, rotation)
            };
            sync.last_sync_pose
                .set(Some((world_x, world_y, world_rotation)));
        }

        // Callbacks may ask `physics2d`.
        drop(world_guard);
        let world_guard = shared_world.borrow();
        let Some(world) = world_guard.as_ref() else {
            return Ok(());
        };
        for sync in &world.collider_sync {
            // Most colliders touch nothing, and didn't in the last frame.
            if !physics_infos[sync.info].fields.had_contacts
                && !current_collision_ids.contains_key(&sync.entity_id)
                && !current_trigger_ids.contains_key(&sync.entity_id)
            {
                continue;
            }
            let Some(self_entity) = world.entity_by_id.get(&sync.entity_id).cloned() else {
                continue;
            };

            let previous_collision_ids =
                if let Ok(table) = sync.collider.get::<Table>("__prev_collision_ids") {
                    read_id_set_from_table(&table)
                } else {
                    IdSet::default()
                };
            let previous_trigger_ids =
                if let Ok(table) = sync.collider.get::<Table>("__prev_trigger_ids") {
                    read_id_set_from_table(&table)
                } else {
                    IdSet::default()
                };

            let events = access.events();
            let nothing = IdSet::default();
            let active_collision_ids = current_collision_ids
                .get(&sync.entity_id)
                .unwrap_or(&nothing);
            let active_trigger_ids = current_trigger_ids.get(&sync.entity_id).unwrap_or(&nothing);

            let fire_event = |event: &Key,
                              event_alt: &Key,
                              other_id: usize,
                              collider: &Table,
                              self_entity: &Table|
             -> mlua::Result<()> {
                let raw = RawTable::new(collider);
                if raw.is_plain() && raw.get_either(event, event_alt).is_nil() {
                    return Ok(());
                }
                for event in [event, event_alt] {
                    let Ok(callback) = collider.get::<Function>(&event.name) else {
                        continue;
                    };
                    let name = event.name.to_string_lossy();
                    return protect_lua_call(
                        &format!("running collider event callback '{name}'"),
                        || {
                            callback.call::<()>((
                                self_entity.clone(),
                                collider.clone(),
                                world.entity_by_id.get(&other_id).cloned(),
                                world
                                    .collider_by_entity_id
                                    .get(&other_id)
                                    .map(|index| world.collider_sync[*index].collider.clone()),
                                other_id,
                            ))
                        },
                    );
                }
                Ok(())
            };

            for other_id in active_collision_ids {
                if previous_collision_ids.contains(other_id) {
                    fire_event(
                        &events.onCollisionStay,
                        &events.on_collision_stay,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                } else {
                    fire_event(
                        &events.onCollisionEnter,
                        &events.on_collision_enter,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                }
            }
            for other_id in &previous_collision_ids {
                if !active_collision_ids.contains(other_id) {
                    fire_event(
                        &events.onCollisionExit,
                        &events.on_collision_exit,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                }
            }

            for other_id in active_trigger_ids {
                if previous_trigger_ids.contains(other_id) {
                    fire_event(
                        &events.onTriggerStay,
                        &events.on_trigger_stay,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                } else {
                    fire_event(
                        &events.onTriggerEnter,
                        &events.on_trigger_enter,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                }
            }
            for other_id in &previous_trigger_ids {
                if !active_trigger_ids.contains(other_id) {
                    fire_event(
                        &events.onTriggerExit,
                        &events.on_trigger_exit,
                        *other_id,
                        &sync.collider,
                        &self_entity,
                    )?;
                }
            }

            for (key, previous, active) in [
                (
                    "__prev_collision_ids",
                    &previous_collision_ids,
                    active_collision_ids,
                ),
                (
                    "__prev_trigger_ids",
                    &previous_trigger_ids,
                    active_trigger_ids,
                ),
            ] {
                if previous != active {
                    sync.collider
                        .set(key, write_id_set_to_table(&self.lua, active)?)?;
                }
            }
        }

        for rope in rope_sync {
            let Some(body_a) = world.bodies.get(rope.body_a) else {
                continue;
            };
            let Some(body_b) = world.bodies.get(rope.body_b) else {
                continue;
            };
            let point_a = body_a.position() * rope.anchor_a;
            let point_b = body_b.position() * rope.anchor_b;
            let distance = (point_b - point_a).norm();
            let mut tension = 0.0f32;
            if let Some(joint) = world.impulse_joints.get(rope.joint_handle) {
                tension = joint.impulses.norm() / integration_parameters.dt.max(0.0001);
            }

            rope.rope.set("current_length", distance)?;
            rope.rope.set("tension", tension)?;

            let break_force = rope.rope.get::<f32>("break_force").unwrap_or(0.0).max(0.0);
            if break_force > 0.0 && tension >= break_force {
                rope.rope.set("enabled", false)?;
                rope.rope.set("snapped", true)?;
            }
        }

        for bolt in bolt_sync {
            let mut force = 0.0f32;
            if let Some(joint) = world.impulse_joints.get(bolt.joint_handle) {
                force = joint.impulses.norm() / integration_parameters.dt.max(0.0001);
            }
            bolt.bolt.set("current_force", force)?;
            bolt.bolt.set("force", force)?;
        }

        Ok(())
    }
    pub fn update(&mut self, dt: f32) -> Result<(), String> {
        if !dt.is_finite() || dt < 0.0 {
            return Err("runtime dt must be finite and non-negative".into());
        }
        let update_index = next_web_update_index();
        let web_trace = web_update_trace(update_index);
        let panic_stage = Cell::new("initializing runtime.update");

        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.update_inner(dt, web_trace, &panic_stage)
        }))
        .map_err(|payload| {
            format!(
                "runtime.update {update_index} panicked during {}: {}",
                panic_stage.get(),
                crate::lua_error::describe_panic(payload.as_ref())
            )
        })?
    }

    fn set_draw_clip(
        &self,
        interaction_surface: usize,
        clip: Option<crate::renderer::Rect>,
    ) -> Result<(), String> {
        crate::widget_interaction::set_clip(
            interaction_surface,
            clip.map(|clip| [clip.x, clip.y, clip.w, clip.h]),
        );
        self.render_state
            .lock()
            .map_err(|_| "render state lock poisoned while clipping")?
            .queue(crate::renderer::DrawCommand::Clip(clip));
        Ok(())
    }

    fn update_inner(
        &mut self,
        dt: f32,
        web_trace: Option<usize>,
        panic_stage: &Cell<&'static str>,
    ) -> Result<(), String> {
        panic_stage.set("runtime.update startup");
        self.shader_time += f64::from(dt);
        crate::shader::set_time(self.shader_time);
        #[cfg(all(
            feature = "scripting",
            not(target_arch = "wasm32"),
            not(target_os = "android")
        ))]
        {
            // A script can start another runtime meanwhile.
            let others = self.other_runtimes.borrow().clone();
            let others = others.iter().map(Rc::as_ref);
            for runtime in self.script_runtime.iter().chain(others) {
                runtime
                    .tick()
                    .map_err(|error| format!("script event loop failed: {error}"))?;
            }
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: begin dt={dt:.6}"));
            web_debug_log(&format!(
                "runtime.update {trace}: exit_requested at begin = {}",
                *self.exit_requested.borrow()
            ));
        }

        if let Ok(mut state) = self.render_state.lock() {
            state.edit_post_process(|stack| stack.advance(dt));
        }

        panic_stage.set("begin_ui_frame");
        crate::core::begin_ui_frame(&self.render_state);
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after begin_ui_frame"));
        }

        panic_stage.set("set_mouse_table");
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: before set_mouse_table"));
        }
        self.set_mouse_table()
            .map_err(|error| format!("failed to sync mouse state into Lua: {error}"))?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after set_mouse_table"));
        }

        panic_stage.set("set_window_table");
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: before set_window_table"));
        }
        self.set_window_table()
            .map_err(|error| format!("failed to sync window state into Lua: {error}"))?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after set_window_table"));
        }

        panic_stage.set("poll_http_callbacks");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before poll_http_callbacks"
            ));
        }
        self.poll_http_callbacks();
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after poll_http_callbacks"
            ));
        }

        panic_stage.set("poll_media_callbacks");
        self.poll_media_callbacks();

        panic_stage.set("poll_server_callbacks");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before poll_server_callbacks"
            ));
        }
        self.poll_server_callbacks();
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after poll_server_callbacks"
            ));
        }

        panic_stage.set("poll_async_tasks");
        self.poll_async_tasks();

        panic_stage.set("component awake callbacks");
        self.drain_pending_component_awakes()
            .map_err(|error| format!("component awake failed:\n{}", describe_lua_error(&error)))?;

        panic_stage.set("update_tweening");
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: before update_tweening"));
        }
        if let Ok(tweening) = self.lua.globals().get::<Table>("tweening")
            && let Ok(update) = tweening.get::<Function>("_update")
        {
            update.call::<()>(dt as f64).map_err(|error| {
                format!("failed to update tweening:\n{}", describe_lua_error(&error))
            })?;
        }
        if let Ok(animation) = self.lua.globals().get::<Table>("animation")
            && let Ok(update) = animation.get::<Function>("_update")
        {
            update.call::<()>(dt as f64).map_err(|error| {
                format!(
                    "failed to update animation:\n{}",
                    describe_lua_error(&error)
                )
            })?;
        }
        crate::timers::update(&self.lua, dt as f64)
            .map_err(|error| format!("failed to run a timer:\n{}", describe_lua_error(&error)))?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after update_tweening"));
        }

        panic_stage.set("dispatch_entity_listeners");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before dispatch_entity_listeners"
            ));
        }
        self.dispatch_entity_listeners();
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after dispatch_entity_listeners"
            ));
        }

        panic_stage.set("resolve_app_clear_color");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before resolve clear color"
            ));
        }
        let clear = self.resolve_app_clear_color().map_err(|error| {
            format!(
                "failed to resolve app background color:\n{}",
                describe_lua_error(&error)
            )
        })?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: resolved clear color rgba({}, {}, {}, {})",
                clear.r, clear.g, clear.b, clear.a
            ));
        }
        let antialiasing = self.resolve_app_antialiasing().map_err(|error| {
            format!(
                "failed to resolve app anti-aliasing mode:\n{}",
                describe_lua_error(&error)
            )
        })?;
        let nearest_neighbor_scaling =
            self.resolve_app_nearest_neighbor_scaling()
                .map_err(|error| {
                    format!(
                        "failed to resolve app output scaling mode:\n{}",
                        describe_lua_error(&error)
                    )
                })?;
        {
            let mut platform = lock_platform_state(&self.platform);
            platform.set_clear_color(clear);
            platform.set_antialiasing(antialiasing);
            platform.set_nearest_neighbor_scaling(nearest_neighbor_scaling);
        }
        panic_stage.set("systems loop");
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after set_clear_color"));
        }

        {
            // Resolve a snapshot first. A system is allowed to register another
            // system from update(); holding the RefCell borrow across the Lua
            // callback made that legal operation panic inside mlua's native
            // callback trampoline, which cannot unwind safely.
            let systems = {
                let keys = self.systems.try_borrow().map_err(|_| {
                    "cannot update systems while the system registry is being changed".to_string()
                })?;
                keys.iter()
                    .map(|key| self.lua.registry_value::<Table>(key))
                    .collect::<Vec<_>>()
            };
            if let Some(trace) = web_trace {
                web_debug_log(&format!(
                    "runtime.update {trace}: before systems loop count={}",
                    systems.len()
                ));
            }
            for (system_index, system) in systems.into_iter().enumerate() {
                let system: Table = match system {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("\x1b[31mLua Error:\x1b[0m Failed to get system: {}", e);
                        continue;
                    }
                };
                if let Some(trace) = web_trace {
                    web_debug_log(&format!(
                        "runtime.update {trace}: system {} loaded",
                        system_index + 1
                    ));
                }
                if let Ok(Value::Function(update)) = system.get::<Value>("update") {
                    panic_stage.set("system update callback");
                    if let Some(trace) = web_trace {
                        web_debug_log(&format!(
                            "runtime.update {trace}: before system {} update",
                            system_index + 1
                        ));
                    }
                    protect_lua_call("running system update callback", || {
                        update.call::<()>((system.clone(), dt))
                    })
                    .map_err(|error| {
                        format!("system update failed:\n{}", describe_lua_error(&error))
                    })?;
                    if let Some(trace) = web_trace {
                        web_debug_log(&format!(
                            "runtime.update {trace}: after system {} update",
                            system_index + 1
                        ));
                    }
                } else if let Some(trace) = web_trace {
                    web_debug_log(&format!(
                        "runtime.update {trace}: system {} has no update function",
                        system_index + 1
                    ));
                }
            }
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after systems loop"));
            web_debug_log(&format!(
                "runtime.update {trace}: exit_requested after systems = {}",
                *self.exit_requested.borrow()
            ));
        }

        panic_stage.set("component awake callbacks");
        self.drain_pending_component_awakes()
            .map_err(|error| format!("component awake failed:\n{}", describe_lua_error(&error)))?;

        let mut ordered_entities: Vec<(usize, f64)> = Vec::new();
        let scan_keys = ScanKeys::of(&self.lua).map_err(|error| describe_lua_error(&error))?;

        {
            panic_stage.set("ordered entity collection");
            let entities = self.entities.borrow();
            if let Some(trace) = web_trace {
                web_debug_log(&format!(
                    "runtime.update {trace}: collecting ordered entities count={}",
                    entities.len()
                ));
            }
            ordered_entities
                .try_reserve(entities.len())
                .map_err(|error| {
                    format!(
                        "failed to reserve ordered entity vector for {} entities: {error}",
                        entities.len()
                    )
                })?;
            // Starting from the last frame's order leaves little to sort.
            let order = &mut self.entity_order;
            if order.len() != entities.len() || !order.iter().all(|id| entities.contains_key(id)) {
                order.clear();
                order.extend(entities.keys());
            }
            for ids in order.chunks(LOOKAHEAD) {
                let found = || ids.iter().map(|id| &entities[id]);
                found().for_each(|entity| entity.table().prefetch());
                found().for_each(|entity| entity.table().prefetch_field(&scan_keys.z));
                for entity in found() {
                    if let Some(z) = entity_z(&self.lua, &scan_keys, entity) {
                        ordered_entities.push((entity.id, z));
                    }
                }
            }
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: collected ordered entities count={}",
                ordered_entities.len()
            ));
        }

        panic_stage.set("ordered entity sort");
        ordered_entities.sort_by(|a, b| compare_entity_order(a.1, a.0, b.1, b.0));
        self.entity_order.clear();
        self.entity_order
            .extend(ordered_entities.iter().map(|(id, _)| *id));
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after entity sort"));
        }

        let mut rendering_component_count = 0usize;
        let mut editor_scalers = Vec::new();
        let mut rendering_components: Vec<RenderingComponent> = Vec::new();
        let mut cached_records = Vec::new();
        #[cfg(not(neolove_2d))]
        let mesh_update = self
            .mesh_renderer_update
            .as_ref()
            .map(|update| update.to_pointer() as usize);
        let idle_updates: Vec<usize> = self
            .idle_updates
            .iter()
            .map(|update| update.to_pointer() as usize)
            .collect();
        let kind_of_update = |updates: &Option<crate::core::drawables::DrawableUpdates>,
                              idle: &[usize],
                              update: usize| {
            #[cfg(not(neolove_2d))]
            if mesh_update == Some(update) {
                return Some(UpdateKind::Draw(CachedKind::Mesh));
            }
            if updates
                .as_ref()
                .is_some_and(|updates| updates.kind(update).is_some())
            {
                return Some(UpdateKind::Draw(CachedKind::Drawable));
            }
            idle.contains(&update).then_some(UpdateKind::Idle)
        };
        panic_stage.set("rendering component reservation");
        rendering_components
            .try_reserve(ordered_entities.len())
            .map_err(|error| {
                format!(
                    "failed to reserve rendering component vector for {} ordered entities: {error}",
                    ordered_entities.len()
                )
            })?;
        panic_stage.set("component scan");
        for (position, (entity_id, _)) in ordered_entities.iter().enumerate() {
            let ent = {
                let entities = self.entities.borrow();
                if position % LOOKAHEAD == 0 {
                    component_scan::prefetch(
                        ordered_entities[position..]
                            .iter()
                            .take(LOOKAHEAD)
                            .filter_map(|(id, _)| Some(entities.get(id)?.table())),
                        &scan_keys,
                    );
                }
                let Some(entity_data) = entities.get(entity_id) else {
                    continue;
                };
                // Entities that only draw what the caches can need nothing
                // else here.
                if component_scan::scan(
                    entity_data.table(),
                    &scan_keys,
                    *entity_id,
                    |update| kind_of_update(&self.drawable_updates, &idle_updates, update),
                    &mut cached_records,
                ) {
                    rendering_component_count += cached_records.len();
                    rendering_components
                        .extend(cached_records.drain(..).map(RenderingComponent::Cached));
                    continue;
                }
                match self.lua.registry_value::<Table>(&entity_data.luau_key) {
                    Ok(table) => table,
                    Err(e) => {
                        eprintln!(
                            "\x1b[31mLua Error:\x1b[0m Failed to get entity table: {}",
                            e
                        );
                        continue;
                    }
                }
            };
            if !self.clipping_used {
                self.clipping_used = clips_children(&ent);
            }
            let components: Table = match ent.get(&scan_keys.components.name) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!(
                        "\x1b[31mLua Error:\x1b[0m Entity missing components table: {}",
                        e
                    );
                    continue;
                }
            };

            let mut component_index = 0usize;
            for component in components.sequence_values::<Table>() {
                if self.has_pending_component_awakes() {
                    panic_stage.set("component awake callbacks");
                    self.drain_pending_component_awakes().map_err(|error| {
                        format!("component awake failed:\n{}", describe_lua_error(&error))
                    })?;
                }
                component_index += 1;
                let component: Table = match component {
                    Ok(v) => v,
                    Err(e) => {
                        eprintln!(
                            "\x1b[31mLua Error:\x1b[0m Failed to iterate components: {}",
                            e
                        );
                        continue;
                    }
                };
                let plain = Some(RawTable::new(&component)).filter(|table| table.is_plain());
                let is_disabled =
                    plain.is_none_or(|table| table.get(&scan_keys.enabled).is_false());
                if is_disabled && component_is_off(&component) {
                    continue;
                }
                let is_rendering = plain.map_or_else(
                    || component.get::<bool>("NEOLOVE_RENDERING").unwrap_or(false),
                    |table| table.get(&scan_keys.NEOLOVE_RENDERING).truthy(),
                );
                let update: Function = match component.get::<Value>(&scan_keys.update.name) {
                    Ok(Value::Function(update)) => update,
                    Ok(other) => {
                        let component_name = describe_component_name(&component, Some(&ent));
                        let location = describe_component_source(&component)
                            .map(|loc| format!(" (defined in {loc})"))
                            .unwrap_or_default();
                        if other.is_nil() {
                            eprintln!(
                                "\x1b[31mLua Error:\x1b[0m {component_name} is missing an 'update' function{location}"
                            );
                        } else {
                            eprintln!(
                                "\x1b[31mLua Error:\x1b[0m {component_name} has an 'update' field that is a {}, not a function{location}",
                                other.type_name()
                            );
                        }
                        continue;
                    }
                    Err(e) => {
                        let component_name = describe_component_name(&component, Some(&ent));
                        let location = describe_component_source(&component)
                            .map(|loc| format!(" (defined in {loc})"))
                            .unwrap_or_default();
                        eprintln!(
                            "\x1b[31mLua Error:\x1b[0m Failed to read 'update' on {component_name}{location}: {}",
                            e
                        );
                        continue;
                    }
                };

                if self.editor_preview
                    && !is_rendering
                    && component
                        .get::<bool>("__neolove_core_component")
                        .unwrap_or(false)
                    && component
                        .get::<String>("__neolove_component")
                        .is_ok_and(|name| matches!(name.as_str(), "EntityScaler" | "ScreenSpace"))
                {
                    // Responsive layout must run in Edit as well as Play. Its
                    // parent can change size, so resolve shallower roots first.
                    let mut depth = 0usize;
                    let mut current = ent.get::<Option<Table>>("parent").ok().flatten();
                    while let Some(parent) = current {
                        depth += 1;
                        if depth > ordered_entities.len() {
                            break;
                        }
                        current = parent.get::<Option<Table>>("parent").ok().flatten();
                    }
                    editor_scalers.push((depth, ent.clone(), component, update));
                } else if !is_rendering && !self.editor_preview {
                    panic_stage.set("component update callback");
                    protect_lua_call_with(
                        || {
                            format!(
                                "running component update callback ({})",
                                describe_component_name(&component, Some(&ent)),
                            )
                        },
                        || update.call::<()>((&ent, &component, dt)),
                    )
                    .map_err(|error| {
                        format!("component update failed:\n{}", describe_lua_error(&error))
                    })?;
                } else if is_rendering {
                    rendering_component_count += 1;
                    if let Some(UpdateKind::Draw(kind)) =
                        kind_of_update(&self.drawable_updates, &[], update.to_pointer() as usize)
                        && !ent.has_metatable()
                        && !component.has_metatable()
                        && !component.get::<bool>("NEOLOVE_CAMERA").unwrap_or(false)
                    {
                        rendering_components.push(RenderingComponent::Cached(ComponentRecord {
                            kind,
                            entity: *entity_id,
                            index: component_index,
                            address: component.to_pointer() as usize,
                        }));
                        continue;
                    }
                    rendering_components.push(RenderingComponent::Other(
                        *entity_id,
                        component_index,
                        ent.clone(),
                        component,
                        update,
                    ));
                }
            }
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after component scan rendering_count={rendering_component_count}"
            ));
        }

        if self.has_pending_component_awakes() {
            panic_stage.set("component awake callbacks");
            self.drain_pending_component_awakes().map_err(|error| {
                format!("component awake failed:\n{}", describe_lua_error(&error))
            })?;
        }

        #[cfg(not(neolove_2d))]
        if !self.editor_preview {
            panic_stage.set("simulate 3D physics");
            protect_lua_call("simulating 3D physics", || {
                crate::core::physics3d_step::step_physics_3d(&self.lua, dt)
            })
            .map_err(|error| {
                format!("3D physics update failed:\n{}", describe_lua_error(&error))
            })?;
        }

        panic_stage.set("simulate_rapier_physics");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: before simulate_rapier_physics"
            ));
        }
        self.simulate_rapier_physics(if self.editor_preview { 0.0 } else { dt }, web_trace)
            .map_err(|error| {
                format!(
                    "Rapier2D physics update failed:\n{}",
                    describe_lua_error(&error)
                )
            })?;
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: after simulate_rapier_physics"
            ));
        }

        editor_scalers.sort_by_key(|(depth, _, _, _)| *depth);
        for (_, entity, component, update) in editor_scalers {
            update
                .call::<()>((entity, component, 0.0f32))
                .map_err(|error| {
                    format!(
                        "editor layout update failed:\n{}",
                        describe_lua_error(&error)
                    )
                })?;
        }

        // Resolve cameras after physics has written final entity transforms but
        // before any drawable component performs culling, input hit-testing, or
        // queues commands. Commands themselves remain in world space until the
        // renderer drains the frame, so one camera offset applies atomically.
        let is_camera = |component: &RenderingComponent| match component {
            RenderingComponent::Cached(_) => false,
            RenderingComponent::Other(_, _, _, component, _) => {
                component.get::<bool>("NEOLOVE_CAMERA").unwrap_or(false)
            }
        };
        let camera_components: Vec<_> = rendering_components
            .extract_if(.., |component| is_camera(component))
            .collect();
        {
            let mut state = self
                .render_state
                .lock()
                .map_err(|_| "render state lock poisoned while beginning camera frame")?;
            state.begin_camera_frame();
        }
        panic_stage.set("camera pre-pass");
        for camera in camera_components {
            let RenderingComponent::Other(_, _, ent, component, update) = camera else {
                continue;
            };
            let component_name = describe_component_name(&component, Some(&ent));
            protect_lua_call(
                &format!("running camera component update callback ({component_name})"),
                || update.call::<()>((ent.clone(), component, dt)),
            )
            .map_err(|error| {
                format!(
                    "camera component update failed:\n{}",
                    describe_lua_error(&error)
                )
            })?;
        }
        self.render_state
            .lock()
            .map_err(|_| "render state lock poisoned while finishing camera frame")?
            .finish_camera_frame();

        if self.editor_preview {
            let mut state = self
                .render_state
                .lock()
                .map_err(|_| "editor camera state lock poisoned")?;
            state.override_editor_camera(self.editor_camera_3d, self.editor_camera_2d);
        }

        #[cfg(not(neolove_2d))]
        let fast_mesh_aspect = {
            let window = lock_platform_state(&self.platform).window();
            window.width.max(1.0) / window.height.max(1.0)
        };
        let mut cached_commands = std::mem::take(&mut self.cached_commands);
        cached_commands.clear();
        #[cfg(not(neolove_2d))]
        self.static_mesh_cache.begin_frame();
        self.drawables.begin_frame();

        panic_stage.set("rendering pass");
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: before rendering pass"));
        }
        let interaction_surface = crate::renderer::interaction_surface_id(&self.render_state);
        let mut clip_cache = HashMap::new();
        let mut current_clip = None;
        let camera_offset = self
            .render_state
            .lock()
            .map_err(|_| "render state lock poisoned while reading draw space")?
            .camera_offset();
        let camera_offset = [camera_offset.x, camera_offset.y];
        crate::widget_interaction::set_draw_space(interaction_surface, camera_offset, false);
        let mut screen_space = false;
        let mut screen_space_cache = HashMap::new();
        let mut run: Vec<ComponentRecord> = Vec::new();
        let mut run_position = 0;
        let mut texture_filter = None;
        let mut rendering_components = rendering_components.into_iter().peekable();
        loop {
            // Collect components that the same cache draws.
            if run_position == run.len() {
                run_position = 0;
                run.clear();
                while let Some(RenderingComponent::Cached(record)) =
                    rendering_components.next_if(|next| {
                        matches!(next, RenderingComponent::Cached(record)
                        if run.first().is_none_or(|first| first.kind == record.kind))
                    })
                {
                    run.push(record);
                }
            }
            let next = if run_position < run.len() {
                let rest = &run[run_position..];
                run_position += match rest[0].kind {
                    // Neither clipping nor screen space applies to 3D meshes.
                    #[cfg(not(neolove_2d))]
                    CachedKind::Mesh if !self.editor_hud_layout => {
                        let render_state = &self.render_state;
                        self.static_mesh_cache
                            .queue_unchanged(
                                &self.lua,
                                &self.entities.borrow(),
                                rest,
                                || {
                                    render_state.lock().map(|state| state.camera_3d()).map_err(
                                        |_| {
                                            "render state lock poisoned while reading 3D camera"
                                                .to_string()
                                        },
                                    )
                                },
                                fast_mesh_aspect,
                                &mut cached_commands,
                            )
                            .map_err(|error| {
                                format!(
                                    "static MeshRenderer3D fast path failed:\n{}",
                                    describe_lua_error(&error)
                                )
                            })?
                    }
                    CachedKind::Drawable
                        if !self.editor_hud_layout && !self.clipping_used && !screen_space =>
                    {
                        let filter = *texture_filter
                            .get_or_insert_with(|| crate::core::app_texture_filter(&self.lua));
                        let updates = self
                            .drawable_updates
                            .as_ref()
                            .expect("a drawable was recognised by its update");
                        let settings = crate::core::drawables::DrawSettings {
                            updates,
                            entities: &self.entities.borrow(),
                            filter,
                            dt,
                        };
                        self.drawables
                            .queue(&self.lua, rest, &settings, &mut cached_commands)
                            .map_err(|error| {
                                format!(
                                    "drawing 2D components failed:\n{}",
                                    describe_lua_error(&error)
                                )
                            })?
                    }
                    _ => 0,
                };
                let Some(record) = run.get(run_position) else {
                    continue;
                };
                run_position += 1;
                match self
                    .resolve_component_record(record)
                    .map_err(|error| describe_lua_error(&error))?
                {
                    Some(component) => component,
                    // Removed by a script since the scan.
                    None => continue,
                }
            } else {
                match rendering_components.next() {
                    Some(component) => component,
                    None => break,
                }
            };
            let RenderingComponent::Other(entity_id, component_index, ent, component, update) =
                next
            else {
                unreachable!("cached components were resolved above");
            };
            let is_hud = *screen_space_cache
                .entry(entity_id)
                .or_insert_with(|| entity_screen_space(&ent));
            if self.editor_hud_layout {
                let name = component
                    .get::<String>("__neolove_component")
                    .unwrap_or_default();
                if !is_hud
                    || name.ends_with("3D")
                    || matches!(name.as_str(), "Light2D" | "LightOccluder2D")
                {
                    continue;
                }
            }
            let next_screen_space = is_hud && !self.editor_hud_layout;
            if next_screen_space != screen_space {
                if current_clip.take().is_some() {
                    self.set_draw_clip(interaction_surface, None)?;
                }
                screen_space = next_screen_space;
                self.render_state
                    .lock()
                    .map_err(|_| "render state lock poisoned while changing draw space")?
                    .set_screen_space(screen_space);
                crate::widget_interaction::set_draw_space(
                    interaction_surface,
                    camera_offset,
                    screen_space,
                );
            }
            // Projects that never set `clip_children` skip walking their parents.
            if self.clipping_used {
                let clip = inherited_clip(&ent, &mut clip_cache).map_err(|error| {
                    format!(
                        "clipping failed [entity_id={entity_id}]:\n{}",
                        describe_lua_error(&error)
                    )
                })?;
                if clip != current_clip {
                    current_clip = clip;
                    self.set_draw_clip(interaction_surface, clip)?;
                }
            }
            #[cfg(not(neolove_2d))]
            if self.mesh_renderer_update.as_ref() == Some(&update)
                && !ent.has_metatable()
                && !component.has_metatable()
            {
                let render_state = &self.render_state;
                match self.static_mesh_cache.prepare(
                    &self.lua,
                    &component,
                    &ent,
                    entity_id,
                    || {
                        render_state
                            .lock()
                            .map(|state| state.camera_3d())
                            .map_err(|_| "render state lock poisoned while reading 3D camera".to_string())
                    },
                    fast_mesh_aspect,
                )
                .map_err(|error| {
                    format!(
                        "static MeshRenderer3D fast path failed [entity_id={entity_id} component_index={component_index} component=MeshRenderer3D]:\n{}",
                        describe_lua_error(&error)
                    )
                })? {
                    crate::core::StaticMeshRenderer3DUpdate::Handled(command) => {
                        cached_commands.extend(command);
                        continue;
                    }
                    crate::core::StaticMeshRenderer3DUpdate::Fallback => {}
                }
            }

            // A script may have switched it off since the scan.
            if component_is_off(&component) {
                continue;
            }
            if !cached_commands.is_empty() {
                self.render_state
                    .lock()
                    .map_err(|_| "render state lock poisoned while queueing cached components")?
                    .queue_all(cached_commands.drain(..));
            }
            // The callback may be a script's, which can change anything.
            #[cfg(not(neolove_2d))]
            self.static_mesh_cache.scripts_ran();
            self.drawables.scripts_ran();
            texture_filter = None;

            panic_stage.set("rendering component update callback");
            if let Some(trace) = web_trace {
                let component_name = describe_component_name(&component, Some(&ent));
                web_debug_log(&format!(
                    "runtime.update {trace}: before rendering component entity={} index={} name={component_name}",
                    entity_id, component_index
                ));
            }
            protect_lua_call_with(
                || format!(
                    "running rendering component update callback ({})",
                    describe_component_name(&component, Some(&ent)),
                ),
                || update.call::<()>((&ent, &component, dt)),
            )
            .map_err(|error| {
                let component_name = describe_component_name(&component, Some(&ent));
                format!(
                    "rendering component update failed [entity_id={entity_id} component_index={component_index} {component_name}]:\n{}",
                    describe_lua_error(&error)
                )
            })?;
            if let Some(trace) = web_trace {
                let component_name = describe_component_name(&component, Some(&ent));
                web_debug_log(&format!(
                    "runtime.update {trace}: after rendering component entity={} index={} name={component_name}",
                    entity_id, component_index
                ));
            }
        }
        #[cfg(not(neolove_2d))]
        self.static_mesh_cache
            .end_frame()
            .map_err(|error| describe_lua_error(&error))?;
        self.drawables.end_frame();
        if !cached_commands.is_empty() {
            self.render_state
                .lock()
                .map_err(|_| "render state lock poisoned while queueing cached components")?
                .queue_all(cached_commands.drain(..));
        }
        self.cached_commands = cached_commands;
        #[cfg(not(neolove_2d))]
        if let Ok(mut state) = self.render_state.lock() {
            state.draw_sky();
        }
        if current_clip.is_some() {
            self.set_draw_clip(interaction_surface, None)?;
        }
        if screen_space {
            self.render_state
                .lock()
                .map_err(|_| "render state lock poisoned while resetting draw space")?
                .set_screen_space(false);
            crate::widget_interaction::set_draw_space(interaction_surface, camera_offset, false);
        }
        if let Some(trace) = web_trace {
            web_debug_log(&format!("runtime.update {trace}: after rendering pass"));
        }
        panic_stage.set("runtime.update completed");
        if let Some(trace) = web_trace {
            web_debug_log(&format!(
                "runtime.update {trace}: end exit_requested={}",
                *self.exit_requested.borrow()
            ));
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn reading_a_placement_at_once_matches_reading_field_by_field() -> mlua::Result<()> {
        let lua = Lua::new();
        let mut rng = crate::rng::Rng::from_seed(7);
        let mut below = move |limit: u64| rng.next_u64() % limit;
        let mut fast = 0;
        for round in 0..4000 {
            let mut entity: Option<Table> = None;
            for _ in 0..1 + below(5) {
                let table = lua.create_table()?;
                for name in ["x", "y", "size_x", "size_y"] {
                    table.set(name, below(4000) as f64 / 10.0 - 150.0)?;
                }
                for name in [
                    "rotation",
                    "scale",
                    "anchor_x",
                    "anchorX",
                    "anchor_y",
                    "anchorY",
                    "pivot_x",
                    "pivotX",
                    "pivot_y",
                    "pivotY",
                    "position_pivot_x",
                    "positionPivotX",
                    "position_pivot_y",
                    "positionPivotY",
                    "rotation_pivot_x",
                    "rotationPivotX",
                    "rotation_pivot_y",
                    "rotationPivotY",
                ] {
                    match below(60) {
                        0..=9 => table.set(name, below(300) as f64 / 100.0 - 1.0)?,
                        10 if round % 4 == 0 => table.set(name, f64::INFINITY)?,
                        11 if round % 4 == 0 => table.set(name, "0.5")?,
                        12 if round % 4 == 0 => table.set(name, "text")?,
                        _ => {}
                    }
                }
                for name in [
                    "rotation_pivot",
                    "rotationPivot",
                    "position_pivot",
                    "positionPivot",
                ] {
                    let names = [
                        "middle",
                        "Center",
                        "top_right",
                        "TopRight",
                        "left",
                        "center",
                    ];
                    if below(8) == 0 {
                        table.set(name, names[below(names.len() as u64) as usize])?;
                    }
                }
                if below(6) == 0 {
                    table.set("rotation_pivot_middle", below(2) == 0)?;
                }
                table.set("parent", entity.take())?;
                entity = Some(table);
            }
            let entity = entity.expect("at least one level");
            let (transform, scale) = get_global_transform_2d::<true>(&entity)?;
            let scale = scale.expect("no metatables");
            let expected = Placement {
                scale: get_global_scale(&entity).expect("scale"),
                transform,
                size: (
                    entity.get::<f32>("size_x")? * scale,
                    entity.get::<f32>("size_y")? * scale,
                ),
                middle_pivot: uses_middle_rotation_pivot(&entity),
            };
            if let Some(placement) = entity_placement(&entity) {
                fast += 1;
                // As text, because NaN is not equal to itself.
                assert_eq!(
                    format!("{placement:?}"),
                    format!("{expected:?}"),
                    "round {round}"
                );
            }
        }
        assert!(fast > 3000, "only {fast} entities used the reader");

        let meta: Table = lua
            .load("setmetatable({ x = 1, y = 2, size_x = 3, size_y = 4 }, {})")
            .eval()?;
        assert_eq!(entity_placement(&meta), None);
        let broken: Table = lua
            .load("{ x = {}, y = 2, size_x = 3, size_y = 4 }")
            .eval()?;
        assert_eq!(entity_placement(&broken), None);
        assert!(get_placement(&broken).is_err());
        Ok(())
    }

    #[test]
    fn cached_pointer_hits_match_uncached_hits_with_shared_parents_and_clipping() -> mlua::Result<()>
    {
        let lua = Lua::new();
        let (first, second): (Table, Table) = lua
            .load(
                r#"
            local parent = { x = 40, y = 50, size_x = 80, size_y = 90,
                rotation = 0.32, scale = 1.25, clip_children = true }
            return { parent = parent, x = 40, y = 35, size_x = 60, size_y = 40,
                rotation = -0.12, anchor_x = 0.25, pivot_x = 0.5, pivot_y = 0.5 },
                { parent = parent, x = -12, y = 35, size_x = 35, size_y = 20 }
            "#,
            )
            .eval()?;
        let keys = PlacementKeys::of(&lua)?;
        let mut placed = PlacedParents::default();
        let mut skipped = 0;
        let mut cache = HashMap::new();
        for y in 2..25 {
            for x in 2..35 {
                let (x, y) = ((x * 5) as f32, (y * 5) as f32);
                for entity in [&first, &second] {
                    let hit = pointer_hits_entity(entity, x, y, &mut cache)?;
                    assert_eq!(hit, point_hits_entity(entity, x, y)?);
                    let placement = placed
                        .place(RawTable::new(entity), &keys)
                        .expect("plain entities");
                    let away = placement.is_away_from(x, y);
                    assert!(!(away && hit), "({x}, {y}) is inside");
                    skipped += usize::from(away);
                }
            }
        }
        assert_eq!(cache.len(), 3);
        assert!(skipped > 900, "only {skipped} hit tests were skipped");
        Ok(())
    }

    #[test]
    fn v8_dodge_samples_run_until_game_over() -> mlua::Result<()> {
        for (language, extension) in [("javascript", "js"), ("typescript", "ts")] {
            let root = temp_project_root(language);
            std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
            std::fs::write(
                root.join("neolove.toml"),
                format!("[project]\nlanguage = \"{language}\"\n"),
            )
            .map_err(mlua::Error::external)?;
            // Test the published source without requiring a sibling samples checkout.
            let docs = include_str!("../docs/javascript-typescript-samples.md");
            let fence = format!("```{language}\n");
            let source = docs
                .split_once(&fence)
                .expect("sample code block")
                .1
                .split_once("```")
                .expect("closed sample code block")
                .0;
            // Place falling blocks over the player to exercise the game-over path.
            std::fs::write(
                root.join(format!("main.{extension}")),
                format!("Math.random = () => 0.5;\n{source}"),
            )
            .map_err(mlua::Error::external)?;
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            runtime
                .lua
                .load("window.x = 640; window.y = 480; mouse.x = 320")
                .exec()?;
            for _ in 0..240 {
                runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
            }
            runtime
                .lua
                .load(
                    r#"
                local label = ecs.findFirstChild(ecs.root, "Score")
                local renderer
                for _, component in pairs(label.components) do
                    if component.text then renderer = component end
                end
                assert(renderer, "score text component missing")
                assert(string.find(renderer.text, "Game over!", 1, true), renderer.text)
                local player = ecs.findFirstChild(ecs.root, "Player")
                assert(player.x >= 0 and player.y >= 0)
            "#,
                )
                .exec()?;
            drop(runtime);
            std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        }
        Ok(())
    }

    #[test]
    fn v8_languages_run_components_and_scene_loading() -> mlua::Result<()> {
        for (language, extension) in [("javascript", "js"), ("typescript", "ts")] {
            let root = temp_project_root(language);
            std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
            std::fs::write(
                root.join("neolove.toml"),
                format!("[project]\nlanguage = \"{language}\"\n"),
            )
            .map_err(mlua::Error::external)?;
            let typed = extension == "ts";
            let component = if typed {
                "const Behaviour = {speed: Inspector(10), awake(entity: Entity, self: ComponentInstance) { entity.y = 11; }, update(entity: Entity, self: ComponentInstance, dt: number) { entity.x += self.speed * dt; }}; IComponentPicker(Behaviour); export default Behaviour;"
            } else {
                "const Behaviour = {speed: Inspector(10), awake(entity, self) { entity.y = 11; }, update(entity, self, dt) { entity.x += self.speed * dt; }}; IComponentPicker(Behaviour); module.exports = Behaviour;"
            };
            std::fs::write(root.join(format!("behaviour.{extension}")), component)
                .map_err(mlua::Error::external)?;
            let entry = format!(
                "const entity = ecs.newEntity('V8 Entity', ecs.root, 5, 7); entity.AddComponent(requireJavaScript('./behaviour.{extension}')); const slider = entity.AddComponent(core.Slider); slider.SetValue(0.7);"
            );
            std::fs::write(root.join(format!("main.{extension}")), entry)
                .map_err(mlua::Error::external)?;
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            runtime.update(0.5).map_err(mlua::Error::external)?;
            let ecs: Table = runtime.lua.globals().get("ecs")?;
            let entity: Table = ecs
                .get::<Function>("findFirstChild")?
                .call((ecs.get::<Table>("root")?, "V8 Entity"))?;
            assert_eq!(entity.get::<f64>("x")?, 10.0);
            assert_eq!(entity.get::<f64>("y")?, 11.0);
            let mut scene = crate::scene::Scene::default();
            scene.entities[0].name = "V8 Scene Entity".into();
            scene.entities[0]
                .components
                .push(crate::scene::Component::Script {
                    path: format!("behaviour.{extension}"),
                    enabled: true,
                    variables: vec![],
                });
            runtime.lua.load(scene.to_luau_runtime()).exec()?;
            runtime.update(0.25).map_err(mlua::Error::external)?;
            drop(runtime);
            std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        }
        Ok(())
    }

    #[test]
    fn errors_name_the_script_copy_whose_reference_is_empty() -> mlua::Result<()> {
        use crate::scene::{
            Component, ComponentReference, Scene, SceneKind, ScriptVar, VarControl, VarValue,
        };
        let root = temp_project_root("empty_reference");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("walk.luau"),
            "return { controller = Inspector(IComponent), update = function(entity, self) self.controller.velocity_x = 1 end }",
        )
        .map_err(mlua::Error::external)?;
        let mut scene = Scene::new_for_kind(SceneKind::ThreeD);
        scene.entities.clear();
        let id = scene.add_entity("Player", 0.0, 0.0).id;
        let script = |reference: Option<ComponentReference>| Component::Script {
            path: "walk.luau".into(),
            enabled: true,
            variables: vec![ScriptVar {
                name: "controller".into(),
                value: VarValue::Component(reference),
                control: VarControl::Field,
            }],
        };
        let assigned = Some(ComponentReference {
            entity: id,
            component: 0,
        });
        let components = vec![
            Component::core("CharacterController3D"),
            script(assigned.clone()),
        ];
        scene.entity_mut(id).unwrap().components = components;
        let start = |scene: &Scene| -> mlua::Result<Runtime> {
            scene
                .save(&root.join("scene.neoscene"))
                .map_err(mlua::Error::external)?;
            std::fs::write(root.join("main.luau"), r#"ecs.loadScene("scene.neoscene")"#)
                .map_err(mlua::Error::external)?;
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            Ok(runtime)
        };
        start(&scene)?.update(0.1).map_err(mlua::Error::external)?;

        scene.entity_mut(id).unwrap().components.push(script(None));
        let error = start(&scene)?.update(0.1).unwrap_err();
        let expected = "script 'walk.luau' on entity 'Player', component 3 of 3; \
                        nothing is assigned to its 'controller' in the Inspector";
        assert!(error.contains(expected), "{error}");
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    #[cfg(feature = "embedded-python")]
    #[ignore = "manual full update/command generation benchmark; choose NEOLOVE_PYTHON_BACKEND"]
    fn benchmark_python_project_component_frames() -> mlua::Result<()> {
        benchmark_script_project_frames(
            "python",
            r#"
from neolove import ecs, core
def update(entity, self, dt):
    entity.x += dt
    self.frames += 1
behaviour = {'frames': 0, 'update': update}
for _ in range(1000):
    entity = ecs.newEntity('bench', ecs.root, 0, 0)
    entity.AddComponent(behaviour)
    entity.AddComponent(core.Rect2D)
"#,
        )
    }
    #[test]
    #[cfg(feature = "embedded-csharp")]
    #[ignore = "manual full update/command generation benchmark; choose NEOLOVE_CSHARP_BACKEND"]
    fn benchmark_csharp_project_component_frames() -> mlua::Result<()> {
        benchmark_script_project_frames(
            "csharp",
            r#"
using NeoLOVE;
public class Motion : Component {
 public long frames = 0;
 public Motion(GameContext game) : base(game) { }
 public override void Update(Entity entity, ComponentState self, double dt) {
  entity.X += dt;
  self.Set("frames", self.Get<long>("frames") + 1);
 }
}
public class Game : IGame {
 public void Start(GameContext game) {
  for(int i=0;i<1000;i++) {
   Entity entity=game.Ecs.NewEntity("bench",game.Ecs.Root,0,0);
   entity.AddComponent(new Motion(game));
   entity.AddComponent(game.core.Rect2D);
  }
 }
}
"#,
        )
    }
    #[test]
    #[cfg(feature = "embedded-node")]
    #[ignore = "manual full update/command generation benchmark; choose NEOLOVE_NODE_BACKEND"]
    fn benchmark_node_project_component_frames() -> mlua::Result<()> {
        for language in ["javascript", "typescript"] {
            benchmark_script_project_frames(
                language,
                r#"
const behaviour = {frames: 0, update(entity, self, dt) {
    entity.x += dt;
    self.frames += 1;
}};
for (let i = 0; i < 1000; i++) {
    const entity = ecs.newEntity('bench', ecs.root, 0, 0);
    entity.AddComponent(behaviour);
    entity.AddComponent(core.Rect2D);
}
"#,
            )?;
        }
        Ok(())
    }
    #[cfg(any(
        feature = "embedded-python",
        feature = "embedded-csharp",
        feature = "embedded-node"
    ))]
    fn benchmark_script_project_frames(other_language: &str, other_code: &str) -> mlua::Result<()> {
        for language in ["luau", other_language] {
            let root = temp_project_root("language_frames");
            std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
            std::fs::write(
                root.join("neolove.toml"),
                format!("[project]\nlanguage = \"{language}\"\n"),
            )
            .map_err(mlua::Error::external)?;
            let code = if language == "luau" {
                r#"
local behaviour = { frames = 0, update = function(entity, self, dt)
    entity.x += dt
    self.frames += 1
end }
for i = 1, 1000 do
    local entity = ecs.newEntity("bench", ecs.root, 0, 0)
    entity:AddComponent(behaviour)
    entity:AddComponent(core.Rect2D)
end
"#
            } else {
                other_code
            };
            std::fs::write(
                root.join(match language {
                    "luau" => "main.luau",
                    "python" => "main.py",
                    "javascript" => "main.js",
                    "typescript" => "main.ts",
                    _ => "main.cs",
                }),
                code,
            )
            .map_err(mlua::Error::external)?;
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            runtime.set_platform_window_state(640.0, 480.0);
            for trial in 0..6 {
                let start = std::time::Instant::now();
                for _ in 0..10 {
                    runtime.update(0.125).map_err(mlua::Error::external)?;
                    let commands = crate::renderer::drain_commands(&runtime.render_state())
                        .map_err(mlua::Error::external)?;
                    assert_eq!(
                        commands
                            .iter()
                            .filter(|command| matches!(
                                command,
                                crate::renderer::DrawCommand::Rect { .. }
                            ))
                            .count(),
                        1000
                    );
                }
                let elapsed = start.elapsed().as_secs_f64() * 1000.0 / 10.0;
                if trial > 0 {
                    println!(
                        "{language} project frame trial {trial}: {elapsed:.3} ms/frame; 1000 components + 1000 rectangles"
                    );
                }
                // Every entity and component must reflect every completed frame.
                let frame_count = (trial + 1) * 10;
                let entities = runtime
                    .lua
                    .globals()
                    .get::<Table>("ecs")?
                    .get::<Table>("root")?
                    .get::<Table>("children")?;
                assert_eq!(entities.len()?, 1000);
                for entity in entities.sequence_values::<Table>() {
                    let entity = entity?;
                    assert_eq!(entity.get::<f64>("x")?, frame_count as f64 * 0.125);
                    assert_eq!(
                        entity
                            .get::<Table>("components")?
                            .get::<Table>(1)?
                            .get::<i64>("frames")?,
                        frame_count
                    );
                }
            }
            drop(runtime);
            std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        }
        Ok(())
    }

    #[test]
    fn language_templates_bind_live_component_state() -> mlua::Result<()> {
        for (language, filename, source, entry, field) in [
            (
                "python",
                "script.py",
                include_str!("project_template/script.py").replace("# self.entity", "self.entity"),
                "",
                "speed",
            ),
            (
                "javascript",
                "script.js",
                include_str!("project_template/script.js").replace("// this.entity", "this.entity"),
                "",
                "speed",
            ),
            (
                "typescript",
                "script.ts",
                include_str!("project_template/script.ts").replace("// this.entity", "this.entity"),
                "",
                "speed",
            ),
            (
                "csharp",
                "Script.cs",
                include_str!("project_template/Script.cs").replace("// Entity.X", "Entity.X"),
                "using NeoLOVE; public class Game : IGame { public void Start(GameContext game) {} }",
                "Speed",
            ),
        ] {
            let root = temp_project_root(language);
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(
                root.join("neolove.toml"),
                format!("[project]\nlanguage = \"{language}\"\n"),
            )
            .unwrap();
            let ext = filename.split_once('.').unwrap().1;
            std::fs::write(root.join(format!("main.{ext}")), entry).unwrap();
            std::fs::write(root.join(filename), source).unwrap();
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            let mut scene = crate::scene::Scene::default();
            scene.entities[0].name = "Runner".into();
            scene.entities[0].x = 1.0;
            scene.entities[0].components.clear();
            scene.entities[0]
                .components
                .push(crate::scene::Component::Script {
                    path: filename.into(),
                    enabled: true,
                    variables: vec![],
                });
            let mut other = scene.entities[0].clone();
            other.id = 999;
            other.name = "Other".into();
            scene.entities.push(other);
            runtime.lua.load(scene.to_luau_runtime()).exec()?;
            runtime
                .lua
                .load(format!(
                    "runner = ecs.root:FindFirstChild('Runner'); runner.components[1].{field} = 12"
                ))
                .exec()?;
            if language == "python" {
                runtime
                    .lua
                    .load("assert(runner.components[1].tint ~= nil)")
                    .exec()?;
            }
            runtime.update(0.5).map_err(mlua::Error::external)?;
            assert_eq!(
                runtime.lua.load("return runner.x").eval::<f64>()?,
                7.0,
                "{language}"
            );
            let other = runtime
                .lua
                .load("return ecs.root:FindFirstChild('Other').x")
                .eval::<f64>()?;
            assert_eq!(other, 51.0, "{language}");
            drop(runtime);
            std::fs::remove_dir_all(root).unwrap();
        }
        Ok(())
    }

    #[test]
    fn script_runtime_runs_the_shared_ecs_lifecycle() -> mlua::Result<()> {
        let root = temp_project_root("python_lifecycle");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("neolove.toml"),
            "[project]\nlanguage = \"python\"\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.py"),
            r#"
from neolove import ecs, core, Color4, app, requirePython, Rng
import behaviour
behaviour.import_marker = 99
app.bg = Color4(10, 20, 30)
entity = ecs.newEntity("Python Entity", ecs.root, 5, 7)
entity.AddComponent(requirePython("./behaviour.py"))
assert entity.GetWorldPosition() == (5, 7)
assert ecs.root.FindFirstChild("Python Entity") == entity
slider = entity.AddComponent(core.Slider)
slider.SetValue(0.7)
assert abs(slider.value - 0.7) < 0.001
connection = entity.listen("leftClick", lambda entity, event: None)
assert connection.IsConnected()
assert connection.Disconnect()
assert not connection.IsConnected()
assert Rng(123).integer(1, 1) == 1
"#,
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("behaviour.py"),
            r#"
from neolove import Inspector
import_marker = 0

def awake(entity, self):
    assert import_marker == 99, "scene adapter must share normal imports"
    entity.y = 11

def update(entity, self, dt):
    entity.x += self.speed * dt

Behaviour = {"speed": Inspector(10), "awake": awake, "update": update}
"#,
        )
        .map_err(mlua::Error::external)?;
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let entity: Table = ecs
            .get::<Function>("findFirstChild")?
            .call((ecs.get::<Table>("root")?, "Python Entity"))?;
        assert_eq!(entity.get::<f64>("x")?, 10.0);
        assert_eq!(entity.get::<f64>("y")?, 11.0);
        let mut scene = crate::scene::Scene::default();
        scene.entities[0].name = "Python Scene Entity".into();
        scene.entities[0].x = 3.0;
        scene.entities[0]
            .components
            .push(crate::scene::Component::Script {
                path: "behaviour.py".into(),
                enabled: true,
                variables: vec![],
            });
        scene
            .save(&root.join("scene.neoscene"))
            .map_err(mlua::Error::external)?;
        ecs.get::<Function>("loadScene")?
            .call::<()>("scene.neoscene")?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        let entity: Table = ecs
            .get::<Function>("findFirstChild")?
            .call((ecs.get::<Table>("root")?, "Python Scene Entity"))?;
        assert_eq!(entity.get::<f64>("x")?, 8.0);
        assert_eq!(entity.get::<f64>("y")?, 11.0);
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn csharp_typed_components_use_live_state_and_engine_lifecycle() -> mlua::Result<()> {
        let root = temp_project_root("csharp_typed_lifecycle");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("neolove.toml"),
            "[project]\nlanguage = \"csharp\"\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(root.join("main.cs"), r#"
using NeoLOVE;
public class Game : IGame {
 public void Start(GameContext game) {
  var parent = game.Ecs.NewEntity("Parent", game.Ecs.Root, 1, 2);
  var entity = game.Ecs.NewEntity("Typed", parent, 3, 4);
  var state = entity.AddComponent(() => new Motion(game));
  if (entity.GetWorldPosition() != (4.0, 6.0)) throw new System.Exception("world position");
  if (parent.FindFirstChild("Typed").Name != "Typed" || parent.Children.Length != 1) throw new System.Exception("hierarchy");
  if (entity.Get<int>("missing", 17) != 17 || entity.Get<int?>("missing") != null) throw new System.Exception("missing values");
  state.Set("speed", 22); // A live engine edit, just like a scene Inspector override.
  var rows = Engine.ReadFields(new[] { entity }, new[] { "x", "y" });
  if (System.Convert.ToDouble(rows[0][0]) != 3 || System.Convert.ToDouble(rows[0][1]) != 4) throw new System.Exception("typed field batch");
  Engine.WriteFields(new[] { entity }, new[] { "x", "y" }, rows);
  entity.Set("motion", state);
  entity.Set("passive", entity.AddComponent(new Passive(game)));
  game.Ecs.AddSystem(new Monitor(game, entity));
 }
}
public sealed class Passive : Component { public Passive(GameContext game) : base(game) { } }
public sealed class Monitor : GameSystem {
 private readonly Entity entity;
 public Monitor(GameContext game, Entity entity) : base(game) { this.entity = entity; }
 public override void Awake(SystemState self) { self.Set("ticks", 0); entity.Set("systemAwake", true); }
 public override void Update(SystemState self, double dt) { self.Set("ticks", self.Get<int>("ticks") + 1); entity.Set("systemTicks", self.Get<int>("ticks")); }
}
"#).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("Motion.cs"),
            r#"
using NeoLOVE;
public abstract class Moving : Component {
 private int ticks;
 protected Moving(GameContext game) : base(game) { }
 public override void Awake(Entity entity, ComponentState self) { entity.Y = 11; }
 public override void Update(Entity entity, ComponentState self, double dt) {
  entity.X += self.Get<double>("speed") * dt;
  self.Set("ticks", ++ticks);
  if (self.Entity.Name != entity.Name) throw new System.Exception("component owner");
 }
 public override void Destroy(Entity entity, ComponentState self) { entity.Set("destroyed", true); }
}
[ComponentPicker]
public sealed class Motion : Moving {
 public Motion(GameContext game) : base(game) { }
 [Inspector] public double speed = 10;
}
"#,
        )
        .map_err(mlua::Error::external)?;
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        runtime
            .lua
            .load(
                r#"
            local parent = ecs.root:FindFirstChild("Parent")
            typedEntity = parent:FindFirstChild("Typed")
            assert(typedEntity.systemAwake)
            assert(typedEntity.passive.awake == nil and typedEntity.passive.destroy == nil)
            assert(typedEntity.motion.Awake == nil and typedEntity.motion.Update == nil)
        "#,
            )
            .exec()?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
            assert(typedEntity.x == 14 and typedEntity.y == 11)
            assert(typedEntity.systemTicks == 1 and typedEntity.motion.ticks == 1)
            assert(typedEntity.motion:Remove())
            assert(typedEntity.destroyed)
        "#,
            )
            .exec()?;
        // Loading the typed component through the scene loader uses the same
        // lifecycle, and creates independent C# instances for each attachment.
        let mut scene = crate::scene::Scene::default();
        scene.entities[0].name = "Typed Scene".into();
        scene.entities[0].x = 3.0;
        scene.entities[0]
            .components
            .push(crate::scene::Component::Script {
                path: "Motion.cs".into(),
                enabled: true,
                variables: vec![],
            });
        runtime.lua.load(scene.to_luau_runtime()).exec()?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
            local entity = ecs.root:FindFirstChild("Typed Scene")
            assert(entity.x == 8 and entity.y == 11)
        "#,
            )
            .exec()?;
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn csharp_generated_typed_api_reaches_the_runtime() -> mlua::Result<()> {
        let root = temp_project_root("csharp_generated_api");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("neolove.toml"),
            "[project]\nlanguage = \"csharp\"\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.cs"),
            r#"
using NeoLOVE;
using System;
public class Game : IGame {
 static void Check(bool ok, string what) { if (!ok) throw new Exception("typed API: " + what); }
 public void Start(GameContext game) {
  EcsModule ecs = game.Ecs;
  Entity entity = ecs.NewEntity("Typed", ecs.Root, 3, 4);
  entity.PositionZ = 2;
  Light3D light = entity.AddComponent(game.Core.Light3D);
  light.Kind = Light3DKind.Spot;
  light.Intensity = 2.5;
  light.Color = new Color4Value(10, 20, 30, 255);
  Check(light.Intensity == 2.5 && light.Kind == "spot", "typed component fields");
  Check(light.Color.G == 20, "record property round trip");
  Rect2D rect = entity.AddComponent(game.Core.Rect2D);
  Check(entity.Components.Length == 2, "typed component array");
  var (x, y, z) = entity.GetWorldPosition3D();
  Check(x == 3 && y == 4 && z == 2, "tuple result");
  Check(entity.RemoveComponent(rect), "union overload");
  Check(entity.Components.Length == 1, "component removed");
  Color4Value tint = game.Color4(1, 2, 3);
  Check(tint.R == 1 && tint.B == 3, "typed global function");
  game.App.Bg = new Color4Value(9, 8, 7, 255);
  Check(game.App.Bg.R == 9, "module record property");
  Check(ecs.FindByTag("nothing").Length == 0, "typed entity list");
  Check(ecs.FindFirstChild(ecs.Root, "missing") == null, "optional result");
  entity["custom"] = 5;
  Check(Convert.ToInt64(entity["custom"]) == 5, "dynamic indexer");
  Check(game.Global<Entity>("missing") == null, "typed global lookup");
  entity.Name = "Typed done";
 }
}
"#,
        )
        .map_err(mlua::Error::external)?;
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let entity: Option<Table> = ecs
            .get::<Function>("findFirstChild")?
            .call((ecs.get::<Table>("root")?, "Typed done"))?;
        assert!(entity.is_some(), "the typed C# script did not finish");
        let _ = std::fs::remove_dir_all(root);
        Ok(())
    }

    #[test]
    fn csharp_runtime_runs_the_shared_ecs_lifecycle() -> mlua::Result<()> {
        let root = temp_project_root("csharp_lifecycle");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("neolove.toml"),
            "[project]\nlanguage = \"csharp\"\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.cs"),
            r#"
using NeoLOVE;
public class Game : IGame {
 public void Start(GameContext game) {
  dynamic entity = game.ecs.newEntity("C# Entity", game.ecs.root, 5, 7);
  entity.AddComponent(new Behaviour(game));
  dynamic slider = entity.AddComponent(game.core.Slider);
  slider.SetValue(0.7);
 }
}
"#,
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("Behaviour.cs"),
            r#"
using NeoLOVE;
public abstract class MovingComponent : Component {
 private int updates;
 protected MovingComponent(GameContext game) : base(game) { }
 public override void awake(dynamic entity, dynamic self) { entity.y = Game.Rng(123).integer(11, 11); }
 public override void update(dynamic entity, dynamic self, double dt) {
  entity.x += self.speed * dt;
  self.updateCount = ++updates;
 }
}
public class Behaviour : MovingComponent {
 public Behaviour(GameContext game) : base(game) { }
 [Inspector] public double speed = 10;
}
"#,
        )
        .map_err(mlua::Error::external)?;
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let entity: Table = ecs
            .get::<Function>("findFirstChild")?
            .call((ecs.get::<Table>("root")?, "C# Entity"))?;
        assert_eq!(entity.get::<f64>("x")?, 10.0);
        assert_eq!(entity.get::<f64>("y")?, 11.0);
        let mut scene = crate::scene::Scene::default();
        scene.entities[0].name = "C# Scene Entity".into();
        scene.entities[0].x = 3.0;
        scene.entities[0]
            .components
            .push(crate::scene::Component::Script {
                path: "Behaviour.cs".into(),
                enabled: true,
                variables: vec![],
            });
        let mut second = scene.add_entity("Second C# Entity", 20.0, 0.0);
        second.components.push(crate::scene::Component::Script {
            path: "Behaviour.cs".into(),
            enabled: true,
            variables: vec![],
        });
        scene.replace_entity(second.id, second);
        scene
            .save(&root.join("scene.neoscene"))
            .map_err(mlua::Error::external)?;
        ecs.get::<Function>("loadScene")?
            .call::<()>("scene.neoscene")?;
        runtime.update(0.5).map_err(mlua::Error::external)?;
        let entity: Table = ecs
            .get::<Function>("findFirstChild")?
            .call((ecs.get::<Table>("root")?, "C# Scene Entity"))?;
        assert_eq!(entity.get::<f64>("x")?, 8.0);
        assert_eq!(entity.get::<f64>("y")?, 11.0);
        runtime.lua.load(r#"
            local first = ecs.findFirstChild(ecs.root, "C# Scene Entity")
            local second = ecs.findFirstChild(ecs.root, "Second C# Entity")
            local function updates(entity)
                for _, component in entity.components do
                    if component.updateCount ~= nil then return component.updateCount end
                end
            end
            assert(updates(first) == 1 and updates(second) == 1, "scene components must have independent private fields")
        "#).exec()?;
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn dodge_language_ports_run_gameplay() -> mlua::Result<()> {
        fn copy(from: &std::path::Path, to: &std::path::Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                if entry.file_name().to_string_lossy().starts_with('.')
                    || entry.file_name() == "__pycache__"
                {
                    continue;
                }
                if entry.path().is_dir() {
                    copy(&entry.path(), &to.join(entry.file_name()));
                } else {
                    std::fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
                }
            }
        }
        for language in ["python", "csharp"] {
            let root = temp_project_root(language);
            copy(
                &PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("examples/dodge-{language}")),
                &root,
            );
            let mut runtime = Runtime::new(root.clone());
            runtime.start()?;
            runtime.set_platform_window_state(600.0, 800.0);
            runtime.update(0.1).map_err(mlua::Error::external)?;
            runtime
                .lua
                .load(
                    r#"
                local player = ecs.findFirstChild(ecs.root, "player")
                assert(player.y == 700)
                assert(ecs.findFirstChild(ecs.root, "label").textRenderer.text == "Incoming in 4")
            "#,
                )
                .exec()?;
            // A large interval forces the bounded spawn probability to one.
            runtime.update(6.0).map_err(mlua::Error::external)?;
            runtime
                .lua
                .load(
                    r#"
                local holder = ecs.findFirstChild(ecs.root, "enemyHolder")
                assert(ecs.findFirstChild(holder, "enemy") ~= nil)
                assert(ecs.findFirstChild(ecs.root, "label").textRenderer.text == "Score: 1")
            "#,
                )
                .exec()?;
            runtime
                .lua
                .load(
                    r#"
                local player = ecs.findFirstChild(ecs.root, "player")
                for _, component in player.components do
                    if component.health ~= nil then component.health = 0 end
                end
            "#,
                )
                .exec()?;
            runtime.update(0.1).map_err(mlua::Error::external)?;
            runtime
                .lua
                .load(
                    r#"
                assert(ecs.findFirstChild(ecs.root, "enemyHolder") == nil)
                assert(ecs.findFirstChild(ecs.root, "player").size_x < 30)
            "#,
                )
                .exec()?;
            runtime.update(4.0).map_err(mlua::Error::external)?;
            runtime
                .lua
                .load("assert(ecs.findFirstChild(ecs.root, 'player') == nil)")
                .exec()?;
            drop(runtime);
            std::fs::remove_dir_all(root).unwrap();
        }
        Ok(())
    }

    include!("physics2d_tests.rs");

    fn assert_close(actual: f32, expected: f32) {
        let diff = (actual - expected).abs();
        assert!(
            diff <= 0.001,
            "expected {expected}, got {actual}, diff {diff}"
        );
    }

    fn temp_project_root(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("neolove_window_{name}_{unique}"))
    }

    fn start_test_runtime(name: &str) -> mlua::Result<(Runtime, PathBuf)> {
        let root = temp_project_root(name);
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(root.join("main.luau"), "-- test runtime\n")
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.set_platform_window_state(640.0, 480.0);
        runtime.start()?;
        Ok((runtime, root))
    }

    fn drop_test_runtime(runtime: Runtime, root: PathBuf) -> mlua::Result<()> {
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    fn physics_runs_when_every_body_comes_from_a_prefab() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("prefab_physics")?;
        runtime
            .lua
            .load(
                r#"
                crate = prefabs.instantiate({
                    name = "crate", x = 10, y = 20, size_x = 32, size_y = 32,
                    children = {},
                    components = {
                        prefabs.component(core.Collider2D),
                        prefabs.component(core.Rigidbody2D),
                    },
                }, ecs.root)
                "#,
            )
            .exec()?;
        for _ in 0..10 {
            runtime.update(0.05).map_err(mlua::Error::external)?;
        }
        runtime.lua.load("assert(crate.y > 21, crate.y)").exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn loaded_prefabs_keep_what_the_editor_authored() -> mlua::Result<()> {
        use crate::scene::{Component, Entity, save_prefab};
        let (mut runtime, root) = start_test_runtime("prefab_file")?;
        std::fs::write(
            root.join("count.luau"),
            "return { update = function(entity) entity.updates = (entity.updates or 0) + 1 end }",
        )
        .map_err(mlua::Error::external)?;
        let script = |enabled| Component::Script {
            path: "count.luau".into(),
            enabled,
            variables: Vec::new(),
        };
        let mut tank = Entity::new(1, "Tank", 1.0, 2.0);
        tank.position_z = 3.0;
        (tank.rotation_x, tank.rotation_y, tank.rotation_z) = (10.0, 20.0, 30.0);
        (tank.scale_x, tank.scale_y, tank.scale_z) = (2.0, 3.0, 4.0);
        tank.components = vec![script(false)];
        let mut turret = Entity::new(2, "Turret", 0.0, 0.0);
        turret.parent = Some(1);
        turret.components = vec![script(true)];
        let mut hidden = Entity::new(3, "Hidden", 0.0, 0.0);
        hidden.parent = Some(1);
        hidden.enabled = false;
        let mut below = Entity::new(4, "Below", 0.0, 0.0);
        below.parent = Some(3);
        save_prefab(&root.join("tank.neoprefab"), &[tank, turret, hidden, below])
            .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load("tank = prefabs.instantiate(prefabs.load('tank.neoprefab'), ecs.root)")
            .exec()?;
        runtime.update(0.1).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                assert(tank.position_z == 3, "position_z")
                assert(tank.rotation_x == 10 and tank.rotation_y == 20 and tank.rotation_z == 30)
                assert(tank.scale_x == 2 and tank.scale_y == 3 and tank.scale_z == 4)
                "#,
            )
            .exec()?;
        runtime
            .lua
            .load("assert(tank.updates == nil, 'a script that is switched off ran')")
            .exec()?;
        runtime
            .lua
            .load(
                r#"
                assert(#tank.children == 1, "an inactive entity was created")
                assert(tank.children[1].name == "Turret" and tank.children[1].updates == 1)
                "#,
            )
            .exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn prefabs_register_and_instantiate_accept_a_path() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("prefab_path")?;
        crate::scene::save_prefab(
            &root.join("enemy.neoprefab"),
            &[crate::scene::Entity::new(1, "Enemy", 5.0, 6.0)],
        )
        .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                prefabs.register("enemy", "enemy.neoprefab")
                assert(prefabs.instantiate("enemy", ecs.root).x == 5)
                assert(prefabs.instantiate("enemy.neoprefab", ecs.root).y == 6)
                assert(not pcall(prefabs.instantiate, "nobody"))
                "#,
            )
            .exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn a_copy_made_while_dying_can_be_deleted() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("copy_while_dying")?;
        runtime
            .lua
            .load(
                r#"
                local copy
                local slime = ecs.newEntity("slime", ecs.root)
                slime:AddComponent({
                    update = function() end,
                    destroy = function(entity)
                        if not copy then copy = ecs.duplicateEntity(entity, ecs.root) end
                    end,
                })
                ecs.deleteEntity(slime)
                assert(copy and #ecs.root.children == 1)
                ecs.deleteEntity(copy)
                assert(#ecs.root.children == 0, "the copy is still there")
                "#,
            )
            .exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn a_destroy_hook_may_remove_another_component() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("remove_in_hook")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("entity", ecs.root)
                local function idle() end
                local helper = entity:AddComponent({ name = "helper", update = idle })
                local owner = entity:AddComponent({
                    name = "owner", update = idle,
                    destroy = function() helper:remove() end,
                })
                entity:AddComponent({ name = "bystander", update = idle })
                assert(owner:remove())
                assert(#entity.components == 1, #entity.components)
                assert(entity.components[1].name == "bystander", entity.components[1].name)
                "#,
            )
            .exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn entities_made_by_destroy_hooks_do_not_reach_the_next_scene() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("scene_ghosts")?;
        crate::scene::Scene::default()
            .save(&root.join("next.neoscene"))
            .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                smokeDestroyed = 0
                ecs.newEntity("enemy", ecs.root):AddComponent({
                    update = function() end,
                    destroy = function()
                        ecs.newEntity("smoke", ecs.root):AddComponent({
                            update = function() end,
                            destroy = function() smokeDestroyed += 1 end,
                        })
                    end,
                })
                ecs.loadScene("next.neoscene")
                assert(smokeDestroyed == 1, smokeDestroyed)
                "#,
            )
            .exec()?;
        let names: Vec<String> = runtime
            .snapshot_entities()
            .into_iter()
            .map(|entity| entity.name)
            .collect();
        assert!(!names.contains(&"smoke".to_string()), "{names:?}");
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn a_scene_loads_although_a_script_component_has_no_script() -> mlua::Result<()> {
        use crate::scene::{Component, Scene};
        let (mut runtime, root) = start_test_runtime("scene_without_script")?;
        let mut scene = Scene::default();
        scene.entities[0].name = "Player".into();
        scene.entities[0].components = vec![
            Component::Script {
                path: String::new(),
                enabled: true,
                variables: Vec::new(),
            },
            Component::core("Rect2D"),
        ];
        scene
            .save(&root.join("scene.neoscene"))
            .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                ecs.loadScene("scene.neoscene")
                assert(#ecs.findFirstChild(ecs.root, "Player").components == 1)
                "#,
            )
            .exec()?;
        runtime.update(0.1).map_err(mlua::Error::external)?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn async_functions_see_the_other_tasks_from_inside_a_task() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("async_inside")?;
        runtime
            .lua
            .load(
                r#"
                ran = false
                first = async(function()
                    count = async.count()
                    cancelled = async.cancelAll()
                    return "ignored"
                end)
                second = async(function() ran = true end)
                "#,
            )
            .exec()?;
        for _ in 0..2 {
            runtime.update(0.1).map_err(mlua::Error::external)?;
        }
        runtime
            .lua
            .load(
                r#"
                assert(count == 2, count)
                assert(cancelled == 2, cancelled)
                assert(not ran and second:getStatus() == "cancelled")
                assert(first:getStatus() == "cancelled" and first:getResult() == nil)
                assert(async.count() == 0)
                "#,
            )
            .exec()?;
        drop_test_runtime(runtime, root)
    }

    #[test]
    fn window_controls_validate_and_queue_requests() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("window_controls")?;
        runtime
            .lua
            .load("assert(window.setPosition(20, 30) == false)")
            .exec()?;
        lock_platform_state(&runtime.platform).allow_window_movement = true;
        runtime
            .lua
            .load(
                r#"
            assert(window.setPosition(-20, 30))
            window.setDecorations(false)
            assert(not pcall(window.setPosition, 0/0, 0))
        "#,
            )
            .exec()?;
        {
            let state = lock_platform_state(&runtime.platform);
            assert_eq!(state.requested_window_position, Some((-20.0, 30.0)));
            assert_eq!(state.requested_decorations, Some(false));
        }
        lock_platform_state(&runtime.platform).transparent_window = true;
        assert_eq!(runtime.resolve_app_clear_color()?.a, 0);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn viewport_scene_is_isolated_and_maps_and_releases_input() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("viewport_input")?;
        let mut scene = crate::scene::Scene::default();
        scene.entities[0].name = "InsideViewport".into();
        scene.entities[0].x = 0.0;
        scene.entities[0].y = 0.0;
        scene.entities[0].size_x = 10.0;
        scene.entities[0].size_y = 10.0;
        scene.entities[0]
            .components
            .push(crate::scene::Component::core("Rect2D"));
        scene
            .save(&root.join("inside.neoscene"))
            .map_err(mlua::Error::external)?;
        // The nested scene must never run the host entry point.
        std::fs::write(root.join("main.luau"), "error('host entry point rerun')")
            .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
            local entity = ecs.newEntity("Viewport", ecs.root, 100, 50)
            entity.size_x = 200
            entity.size_y = 100
            view = ecs.addComponent(entity, core.Viewport2D)
            view.scene = "inside.neoscene"
            view.resolution_x = 80
            view.resolution_y = 40
            view.input_enabled = true
        "#,
            )
            .exec()?;
        runtime.set_platform_mouse_state(150.0, 75.0);
        {
            let mut state = lock_platform_state(&runtime.platform);
            state.input_mut().mouse_pressed.insert("left".into());
            state.input_mut().mouse_down.insert("left".into());
            state.input_mut().keys_down.insert("a".into());
        }
        runtime.update(0.016).map_err(mlua::Error::external)?;
        let view: Table = runtime.lua.globals().get("view")?;
        assert!(view.get::<bool>("focused")?);
        let data: mlua::AnyUserData = view.raw_get("__viewport_state")?;
        {
            let child = data.borrow::<ViewportScene>()?;
            assert_eq!(child.renderer.dimensions(), (80, 40));
            let pixels = child.renderer.pixels();
            assert_ne!(
                &pixels[0..4],
                &pixels[(39 * 80 + 79) * 4..(39 * 80 + 80) * 4]
            );
            let state = lock_platform_state(&child.runtime.platform);
            assert_close(state.mouse().x, 20.0);
            assert_close(state.mouse().y, 10.0);
            assert!(state.input().mouse_down.contains("left"));
            assert!(state.input().keys_down.contains("a"));
            assert!(
                child
                    .runtime
                    .snapshot_entities()
                    .iter()
                    .any(|e| e.name == "InsideViewport")
            );
        }
        assert!(
            !runtime
                .snapshot_entities()
                .iter()
                .any(|e| e.name == "InsideViewport")
        );
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert!(commands.iter().any(|command| matches!(command, crate::renderer::DrawCommand::Image { dest, .. } if dest.w == 200.0 && dest.h == 100.0)));
        view.set("paused", true)?;
        view.set("input_enabled", false)?;
        runtime.update(0.016).map_err(mlua::Error::external)?;
        view.set("paused", false)?;
        view.set("input_enabled", false)?;
        runtime.update(0.016).map_err(mlua::Error::external)?;
        {
            let child = data.borrow::<ViewportScene>()?;
            let state = lock_platform_state(&child.runtime.platform);
            assert!(state.input().mouse_down.is_empty());
            assert!(state.input().keys_down.is_empty());
            assert!(state.input().mouse_released.contains("left"));
            assert!(state.input().keys_released.contains("a"));
        }
        // A rotated panel still maps screen input to the same scene coordinates.
        runtime
            .lua
            .load("view.entity.rotation = math.pi / 2; view.input_enabled = true")
            .exec()?;
        runtime.set_platform_mouse_state(75.0, 100.0);
        runtime.update(0.016).map_err(mlua::Error::external)?;
        {
            let child = data.borrow::<ViewportScene>()?;
            let state = lock_platform_state(&child.runtime.platform);
            assert_close(state.mouse().x, 20.0);
            assert_close(state.mouse().y, 10.0);
        }
        runtime
            .lua
            .load("copy = view.entity:Duplicate(); copyView = copy.components[1]")
            .exec()?;
        runtime.update(0.016).map_err(mlua::Error::external)?;
        let copy: Table = runtime.lua.globals().get("copyView")?;
        let copy_data: mlua::AnyUserData = copy.raw_get("__viewport_state")?;
        assert_ne!(copy_data.to_pointer(), data.to_pointer());
        view.set("scene", "")?;
        runtime.update(0.016).map_err(mlua::Error::external)?;
        assert!(view.raw_get::<Value>("__viewport_state")?.is_nil());
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn look_at_uses_world_space_radians() {
        assert_close(look_at_rotation(10.0, 20.0, 30.0, 20.0), 0.0);
        assert_close(
            look_at_rotation(10.0, 20.0, 10.0, 30.0),
            std::f32::consts::FRAC_PI_2,
        );
        assert_close(
            look_at_rotation(10.0, 20.0, 0.0, 20.0).abs(),
            std::f32::consts::PI,
        );
        assert_close(
            look_at_rotation(10.0, 20.0, 10.0, 10.0),
            -std::f32::consts::FRAC_PI_2,
        );
    }

    #[test]
    fn runtime_3d_metadata_queries_visibility_and_camera_masks_are_live() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("metadata_visibility_layers_3d")?;
        runtime
            .lua
            .load(
                r#"
                local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 0)
                cameraEntity.position_z = 5
                testCamera3D = cameraEntity:AddComponent(core.Camera3D)
                testCamera3D.render_mask = 2

                local function mesh(name, mask, parent)
                    local entity = ecs.newEntity(name, parent or ecs.root, 0, 0)
                    local renderer = entity:AddComponent(core.MeshRenderer3D)
                    renderer.primitive = "cube"
                    local renderLayer = entity:AddComponent(core.RenderLayer3D)
                    renderLayer.mask = mask
                    return entity
                end

                local blocked = mesh("Blocked", 1)
                local blockedTag = blocked:AddComponent(core.Tag)
                blockedTag.tag = "Enemy"
                local blockedLayer = blocked:AddComponent(core.Layer)
                blockedLayer.layer = 7
                blockedLayer.name = "Gameplay"

                mesh("Visible", 2)
                local hiddenParent = ecs.newEntity("Hidden Parent", ecs.root, 0, 0)
                local parentVisibility = hiddenParent:AddComponent(core.Visibility3D)
                parentVisibility.visible = false
                mesh("Inherited Hidden", 2, hiddenParent)
                local override = mesh("Visibility Boundary", 2, hiddenParent)
                local overrideVisibility = override:AddComponent(core.Visibility3D)
                overrideVisibility.inherit_parent = false

                local disabledTagEntity = ecs.newEntity("Disabled Tag", ecs.root, 0, 0)
                local disabledTag = disabledTagEntity:AddComponent(core.Tag)
                disabledTag.tag = "Enemy"
                disabledTag.enabled = false

                assert(blocked:HasTag("Enemy"))
                assert(blocked:IsInLayer(7))
                assert(blockedTag:Matches("Enemy"))
                assert(blockedLayer:Matches(7))
                assert(#ecs.FindByTag("Enemy") == 1)
                assert(ecs.FindByTag("Enemy")[1] == blocked)
                assert(#ecs.FindByLayer(7) == 1)
                -- The brief 3D-only API remains a source-compatible alias.
                assert(blocked:HasTag3D("Enemy"))
                assert(blocked:IsInLayer3D(7))
                assert(ecs.FindByTag3D("Enemy")[1] == blocked)
                assert(ecs.FindByLayer3D(7)[1] == blocked)
                assert(overrideVisibility:IsVisible())
                assert(not parentVisibility:IsVisible())
                "#,
            )
            .set_name("@metadata_visibility_layers_3d/main.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert_eq!(
            commands
                .iter()
                .filter(|command| { matches!(command, crate::renderer::DrawCommand::Mesh3D(_)) })
                .count(),
            2,
            "mask 2 should render the visible entity and inheritance boundary only"
        );

        runtime.lua.load("testCamera3D.render_mask = 1").exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert_eq!(
            commands
                .iter()
                .filter(|command| { matches!(command, crate::renderer::DrawCommand::Mesh3D(_)) })
                .count(),
            1,
            "changing Camera3D.render_mask must affect the next real runtime frame"
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn runtime_tag_and_layer_queries_are_dimension_independent() -> mlua::Result<()> {
        let (runtime, _root) = start_test_runtime("shared_metadata_2d")?;
        runtime
            .lua
            .load(
                r#"
                local actor = ecs.newEntity("2D Actor", ecs.root, 12, 34)
                local tag = actor:AddComponent(core.Tag)
                tag.tag = "Player"
                local layer = actor:AddComponent(core.Layer)
                layer.layer = 4
                layer.name = "Gameplay"

                assert(tag.__neolove_component == "Tag")
                assert(layer.__neolove_component == "Layer")
                assert(actor:HasTag("Player"))
                assert(actor:IsInLayer(4))
                assert(ecs.FindByTag("Player")[1] == actor)
                assert(ecs.FindByLayer(4)[1] == actor)

                local legacy = ecs.newEntity("Legacy metadata", ecs.root, 0, 0)
                local legacyTag = legacy:AddComponent(core.Tag3D)
                local legacyLayer = legacy:AddComponent(core.Layer3D)
                legacyTag.tag = "Legacy"
                legacyLayer.layer = 9
                assert(legacyTag.__neolove_component == "Tag")
                assert(legacyLayer.__neolove_component == "Layer")
                assert(legacy:HasTag("Legacy") and legacy:IsInLayer(9))
                "#,
            )
            .set_name("@shared_metadata_2d/main.luau")
            .exec()
    }

    #[test]
    fn character_controller_3d_lands_through_the_real_component_lifecycle() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("character_controller_3d_lifecycle")?;
        runtime
            .lua
            .load(
                r#"
                local ground = ecs.newEntity("Ground", ecs.root, 0, 0)
                local groundCollider = ground:AddComponent(core.Collider3D)
                groundCollider.size_x = 10
                groundCollider.size_y = 1
                groundCollider.size_z = 10

                controllerActor = ecs.newEntity("Controller", ecs.root, 0, 3)
                controller = controllerActor:AddComponent(core.CharacterController3D)
                groundedCallbacks = 0
                controller:setOnGrounded(function(groundHit)
                    groundedCallbacks += 1
                    assert(groundHit.entity_id == ground.id)
                    assert(groundHit.normal_y > 0.99)
                end)
                "#,
            )
            .set_name("@character_controller_3d_lifecycle/main.luau")
            .exec()?;

        // Run enough real runtime frames for the controller to fall from y=3
        // and settle with its capsule skin above the collider at y=0.
        for _ in 0..120 {
            runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        }

        let actor: Table = runtime.lua.globals().get("controllerActor")?;
        let controller: Table = runtime.lua.globals().get("controller")?;
        assert!(controller.get::<bool>("grounded")?);
        assert_close(actor.get::<f32>("y")?, 1.52);
        assert_eq!(controller.get::<f32>("velocity_y")?, 0.0);
        assert_eq!(runtime.lua.globals().get::<u32>("groundedCallbacks")?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn rigidbody_3d_ccd_runs_through_the_real_component_lifecycle() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rigidbody_3d_ccd_lifecycle")?;
        runtime
            .lua
            .load(
                r#"
                local wall = ecs.newEntity("Thin wall", ecs.root, 0, 0)
                runtimeCcdWallId = wall.id
                local wallCollider = wall:AddComponent(core.Collider3D)
                wallCollider.size_x, wallCollider.size_y, wallCollider.size_z = 0.02, 4, 4

                local sensor = ecs.newEntity("Swept sensor", ecs.root, -5, 0)
                local sensorCollider = sensor:AddComponent(core.Collider3D)
                sensorCollider.size_x, sensorCollider.size_y, sensorCollider.size_z = 0.1, 4, 4
                sensorCollider.is_trigger = true

                runtimeCcdActor = ecs.newEntity("Fast body", ecs.root, -10, 0)
                runtimeCcdBody = runtimeCcdActor:AddComponent(core.Rigidbody3D)
                runtimeCcdBody.gravity_scale = 0
                runtimeCcdBody.continuous_collision = true
                local actorCollider = runtimeCcdActor:AddComponent(core.Collider3D)
                actorCollider.shape, actorCollider.radius = "sphere", 0.5
                runtimeCcdTriggers, runtimeCcdContacts = 0, 0
                runtimeCcdBody:setOnTrigger(function(hit)
                    runtimeCcdTriggers += 1
                    assert(hit.other_id == sensor.id and hit.continuous)
                end)
                runtimeCcdBody:setOnContact(function(hit)
                    runtimeCcdContacts += 1
                    assert(hit.other_id == wall.id and hit.continuous and hit.can_resolve)
                end)
                "#,
            )
            .set_name("@rigidbody_3d_ccd_lifecycle/main.luau")
            .exec()?;

        // Publish ordinary Collider3D snapshots through the scheduler, then
        // cross both a trigger and a thin wall in one real runtime update.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let body: Table = runtime.lua.globals().get("runtimeCcdBody")?;
        body.set("velocity_x", 1200.0)?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let actor: Table = runtime.lua.globals().get("runtimeCcdActor")?;
        assert!(body.get::<bool>("ccd_hit")?);
        assert_eq!(
            body.get::<u64>("ccd_entity_id")?,
            runtime.lua.globals().get::<u64>("runtimeCcdWallId")?
        );
        assert_eq!(runtime.lua.globals().get::<u32>("runtimeCcdTriggers")?, 1);
        assert_eq!(runtime.lua.globals().get::<u32>("runtimeCcdContacts")?, 1);

        // What little it went in is pushed out again.
        body.set("onContact", Value::Nil)?;
        body.set("onTrigger", Value::Nil)?;
        for _ in 0..20 {
            runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        }
        let x = actor.get::<f32>("x")?;
        assert!(x > -0.52 && x < -0.50, "CCD lifecycle x={x}");
        assert_close(body.get::<f32>("velocity_x")?, 0.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn trigger_3d_events_run_through_the_real_component_lifecycle() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("trigger_3d_lifecycle")?;
        runtime
            .lua
            .load(
                r#"
                triggerVisitor = ecs.newEntity("Visitor", ecs.root, 0.5, 0)
                triggerVisitorCollider = triggerVisitor:AddComponent(core.Collider3D)
                triggerVisitorCollider.layer = 4
                triggerVisitorCollider.mask = 2

                triggerEntity = ecs.newEntity("Volume", ecs.root, 0, 0)
                triggerVolume = triggerEntity:AddComponent(core.Trigger3D)
                triggerVolume.layer = 2
                triggerVolume.mask = 4
                triggerEntered, triggerStayed, triggerExited = 0, 0, 0
                triggerVolume:setOnEnter(function(hit)
                    triggerEntered += 1
                    assert(hit.entity_id == triggerVisitor.id and hit.exact)
                end)
                triggerVolume:setOnStay(function(hit)
                    triggerStayed += 1
                    assert(hit.entity_id == triggerVisitor.id)
                end)
                triggerVolume:setOnExit(function(hit)
                    triggerExited += 1
                    assert(hit.entity_id == triggerVisitor.id)
                end)
                "#,
            )
            .set_name("@trigger_3d_lifecycle/main.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<u32>("triggerEntered")?, 1);
        assert_eq!(runtime.lua.globals().get::<u32>("triggerStayed")?, 1);
        let volume: Table = runtime.lua.globals().get("triggerVolume")?;
        assert_eq!(volume.get::<u32>("overlap_count")?, 1);
        assert!(volume.get::<bool>("is_trigger")?);
        assert!(volume.get::<bool>("non_physics")?);

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<u32>("triggerEntered")?, 1);
        assert_eq!(runtime.lua.globals().get::<u32>("triggerStayed")?, 2);

        runtime.lua.load("triggerVisitor.x = 10").exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<u32>("triggerExited")?, 1);
        assert_eq!(volume.get::<u32>("overlap_count")?, 0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn physics_material_3d_file_drives_real_runtime_component_response() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("physics_material_3d_lifecycle")?;
        let material_dir = root.join("assets/materials");
        std::fs::create_dir_all(&material_dir).map_err(mlua::Error::external)?;
        std::fs::write(
            material_dir.join("bounce.neophysicsmaterial"),
            br#"{
                "version": 1,
                "name": "Runtime bounce",
                "friction": 0.0,
                "restitution": 0.75
            }"#,
        )
        .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                runtimePhysicsMaterial = assets.loadPhysicsMaterial3D(
                    "assets/materials/bounce.neophysicsmaterial")
                assert(runtimePhysicsMaterial:identity()
                    == assets.loadPhysicsMaterial(
                        "assets/materials/bounce.neophysicsmaterial"):identity())

                local wall = ecs.newEntity("Wall", ecs.root, 1.5, 0)
                runtimeWallCollider = wall:AddComponent(core.Collider3D)
                runtimeWallCollider.shape = "sphere"
                runtimeWallCollider.radius = 1
                runtimeWallCollider.physics_material = runtimePhysicsMaterial

                runtimeMaterialActor = ecs.newEntity("Actor", ecs.root, 0, 0)
                runtimeMaterialBody = runtimeMaterialActor:AddComponent(core.Rigidbody3D)
                runtimeMaterialBody.gravity_scale = 0
                runtimeMaterialBody.auto_resolve = false
                local actorCollider = runtimeMaterialActor:AddComponent(core.Collider3D)
                actorCollider.shape = "sphere"
                actorCollider.radius = 1
                "#,
            )
            .set_name("@physics_material_3d_lifecycle/main.luau")
            .exec()?;

        // First frame runs the ordinary component update path and publishes
        // both colliders with the file-backed material factors.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                runtimeMaterialBody.velocity_x = 4
                physics3d.resolveBody(runtimeMaterialActor, runtimeMaterialBody)
                assert(math.abs(runtimeMaterialBody.velocity_x + 3) < 0.001)

                runtimePhysicsMaterial:setRestitution(0.25)
                runtimeMaterialActor.x = 0
                runtimeMaterialBody.__last_world_x = 0
                runtimeMaterialBody.velocity_x = 0
                "#,
            )
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                runtimeMaterialBody.velocity_x = 4
                physics3d.resolveBody(runtimeMaterialActor, runtimeMaterialBody)
                assert(math.abs(runtimeMaterialBody.velocity_x + 1) < 0.001,
                    "live file-backed material revision was not consumed")
                "#,
            )
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn editor_hud_layout_filters_world_and_resolves_responsive_parent_sizes() -> mlua::Result<()> {
        use crate::scene::{Component, Scene, SceneKind};
        let root = temp_project_root("editor_hud_layout");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let mut scene = Scene::new_for_kind(SceneKind::ThreeD);
        let mut world = scene.add_entity("World rectangle", 10.0, 10.0);
        world.components.push(Component::core("Rect2D"));
        scene.replace_entity(world.id, world);
        let mut hud = scene.add_entity("HUD", 0.0, 0.0);
        hud.components.push(Component::core("ScreenSpace"));
        let mut root_scaler = Component::core("EntityScaler");
        root_scaler.set_core_number("size_x_percent", 1.0);
        root_scaler.set_core_number("size_y_percent", 1.0);
        hud.components.push(root_scaler);
        let hud_id = hud.id;
        scene.replace_entity(hud_id, hud);
        let mut child = scene.add_entity("Anchored", 0.0, 0.0);
        child.parent = Some(hud_id);
        child.z = -1.0; // Draw order must not change layout dependency order.
        let mut scaler = Component::core("EntityScaler");
        scaler.set_core_number("x_percent", 0.5);
        scaler.set_core_number("y_percent", 0.5);
        scaler.set_core_number("size_x_percent", 0.25);
        scaler.set_core_number("size_y_percent", 0.25);
        child.components.push(scaler);
        child.components.push(Component::core("Rect2D"));
        scene.replace_entity(child.id, child);

        let mut runtime = Runtime::new(root.clone());
        runtime.start_editor_scene(&scene)?;
        runtime.set_platform_window_state(640.0, 360.0);
        runtime.set_editor_hud_layout(true);
        runtime.set_editor_camera(None, Some(crate::renderer::Vec2 { x: 12.0, y: 24.0 }));
        runtime.update(0.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        let rects: Vec<_> = commands
            .iter()
            .filter_map(|command| match command {
                crate::renderer::DrawCommand::Rect { x, y, w, h, .. } => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect();
        assert_eq!(rects, [(332.0, 204.0, 160.0, 90.0)]);
        assert!(
            !commands
                .iter()
                .any(|command| matches!(command, crate::renderer::DrawCommand::Mesh3D(_)))
        );
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn every_component_can_be_switched_off() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("component_enabled")?;
        runtime
            .lua
            .load(
                r#"
                -- Unlike the others, these keep running; see below.
                local controls = { Button = true, TextInput = true, Dropdown = true, Slider = true, ScrollList = true }
                for name, template in core do
                    if type(template) == "table" and template.update ~= nil then
                        local component = ecs.newEntity(name, ecs.root, 0, 0):AddComponent(template)
                        assert(component.enabled == true, name .. " has no enabled")
                    end
                end
                ecs.clear = nil
                for _, child in table.clone(ecs.root.children) do child:delete() end

                updates = 0
                counter = {
                    awake = function(_, component) component.woken = true end,
                    update = function() updates += 1 end,
                }
                scripted = ecs.newEntity("Scripted", ecs.root, 0, 0):AddComponent(counter)
                off = table.clone(counter)
                off.enabled = false
                startsOff = ecs.newEntity("Starts off", ecs.root, 0, 0):AddComponent(off)

                drawn = {}
                for _, name in { "Rect2D", "Shape2D", "TextBox", "Panel", "Light2D", "Light3D", "MeshRenderer3D" } do
                    local component = ecs.newEntity(name, ecs.root, 0, 0):AddComponent(core[name])
                    if name == "TextBox" then component.text = "Hello" end
                    if name == "Light2D" then lighting.enable() end
                    drawn[name] = component
                end
                hud = ecs.newEntity("HUD", ecs.root, 0, 0)
                hudSpace = hud:AddComponent(core.ScreenSpace)
                "#,
            )
            .exec()?;
        // What a frame draws, and whether it is lit.
        let drawn = |runtime: &mut Runtime| -> mlua::Result<(usize, usize)> {
            runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
            let state = runtime.render_state();
            let commands =
                crate::renderer::drain_commands(&state).map_err(mlua::Error::external)?;
            let lights = state.lock().expect("render state").take_lights_3d().len();
            Ok((commands.len(), lights))
        };
        let updates = |runtime: &Runtime| runtime.lua.globals().get::<u32>("updates");

        let (shapes, lights) = drawn(&mut runtime)?;
        assert!(shapes >= 5, "only {shapes} drawn");
        assert_eq!(lights, 1);
        assert_eq!(updates(&runtime)?, 1);
        // The caches must notice the change too, so draw once more first.
        assert_eq!(drawn(&mut runtime)?, (shapes, lights));

        let set = |runtime: &Runtime, enabled: bool| {
            runtime
                .lua
                .load(format!(
                    "for _, component in drawn do component.enabled = {enabled} end
                    scripted.enabled = {enabled}; hudSpace.enabled = {enabled}"
                ))
                .exec()
        };
        set(&runtime, false)?;
        for _ in 0..2 {
            assert_eq!(drawn(&mut runtime)?, (0, 0));
        }
        assert_eq!(updates(&runtime)?, 2);
        runtime
            .lua
            .load("assert(startsOff.woken); assert(hud.screen_space == false)")
            .exec()?;

        set(&runtime, true)?;
        assert_eq!(drawn(&mut runtime)?, (shapes, lights));
        assert_eq!(updates(&runtime)?, 3);
        runtime
            .lua
            .load("assert(hud.screen_space == true)")
            .exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    fn entities_find_their_components() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("component_queries")?;
        std::fs::write(
            root.join("Health.luau"),
            "return { points = 3, update = function() end }",
        )
        .map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                local Health = require("./Health")
                local Named = { name = "Shield", update = function() end }
                local player = ecs.newEntity("Player", ecs.root, 0, 0)
                local arm = ecs.newEntity("Arm", player, 0, 0)
                local hand = ecs.newEntity("Hand", arm, 0, 0)
                local leg = ecs.newEntity("Leg", player, 0, 0)
                local first = player:AddComponent(core.Rect2D)
                local second = player:AddComponent(core.Rect2D)
                local health = player:AddComponent(Health)
                local shield = hand:AddComponent(Named)
                local handRect = hand:AddComponent(core.Rect2D)
                local legRect = leg:AddComponent(core.Rect2D)

                assert(player:getComponent(core.Rect2D) == first)
                assert(player:GetComponent("Rect2D") == first)
                assert(player:getComponent(Health) == health)
                assert(player:getComponent("Health") == health)
                assert(player:getComponent(Named) == nil)
                assert(hand:getComponent("Shield") == shield)
                assert(hand:getComponent(Named) == shield)

                local rects = player:getComponents(core.Rect2D)
                assert(#rects == 2 and rects[1] == first and rects[2] == second)
                assert(#player:getComponents() == 3)
                assert(#player:getComponents("Sprite2D") == 0)
                -- A list of its own: changing it changes nothing.
                table.clear(player:getComponents())
                assert(#player.components == 3)

                assert(player:hasComponent(Health) and not arm:hasComponent(Health))
                assert(player:hasComponent(first) and not arm:hasComponent(first))
                assert(player:getComponentInChildren("Shield") == shield)
                assert(arm:getComponentInChildren(Health) == nil)
                local all = player:getComponentsInChildren(core.Rect2D)
                assert(#all == 4 and all[1] == first and all[3] == handRect and all[4] == legRect)

                -- Off is not gone, and copies count as the same component.
                health.enabled = false
                assert(player:getComponent(Health) == health)
                local copy = player:duplicate()
                assert(copy:getComponent(Health) ~= nil and copy:getComponent(Health) ~= health)
                player:removeComponent(health)
                assert(not player:hasComponent(Health))

                for _, wrong in { 5, "", true } do
                    assert(not pcall(player.getComponent, player, wrong))
                end
                assert(not pcall(player.getComponent, player, nil))
                "#,
            )
            .set_name(format!("@{}", root.join("main").display()))
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    fn screen_space_hud_descendants_ignore_camera_and_draw_last() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("screen_space_hud")?;
        runtime
            .lua
            .load(
                r#"
            local camera = ecs.newEntity("Camera", nil, 100, 50)
            camera:AddComponent(core.Camera)
            local hud = ecs.newEntity("HUD", nil, 5, 6)
            hud:AddComponent(core.ScreenSpace)
            local child = ecs.newEntity("Child", hud, 10, 20)
            child.z = -10
            child:AddComponent(core.Rect2D)
            local world = ecs.newEntity("World", nil, 100, 50)
            world:AddComponent(core.Rect2D)
        "#,
            )
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        let rects: Vec<_> = commands
            .iter()
            .filter_map(|cmd| match cmd {
                crate::renderer::DrawCommand::Rect { x, y, .. } => Some((*x, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(rects, [(320.0, 240.0), (15.0, 26.0)]);
        assert!(runtime.render_state().lock().unwrap().hud_start().is_some());
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn camera_component_centers_scene_switches_and_falls_back_to_origin() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("camera_component")?;
        runtime
            .lua
            .load(
                r#"
                cameraEntity = ecs.newEntity("Camera A", nil, 100, 50)
                cameraA = cameraEntity:AddComponent(core.Camera)

                target = ecs.newEntity("Target", nil, 100, 50)
                target.size_x = 20
                target.size_y = 10
                target:AddComponent(core.Rect2D)
                "#,
            )
            .exec()?;

        let rendered_rect_position = |runtime: &Runtime| -> mlua::Result<(f32, f32)> {
            let commands = crate::renderer::drain_commands(&runtime.render_state())
                .map_err(mlua::Error::external)?;
            commands
                .into_iter()
                .find_map(|command| match command {
                    crate::renderer::DrawCommand::Rect { x, y, .. } => Some((x, y)),
                    _ => None,
                })
                .ok_or_else(|| mlua::Error::external("camera test rect was not rendered"))
        };

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let (x, y) = rendered_rect_position(&runtime)?;
        assert_close(x, 320.0);
        assert_close(y, 240.0);

        runtime
            .lua
            .load(
                r#"
                cameraEntityB = ecs.newEntity("Camera B", nil, 0, 0)
                cameraB = cameraEntityB:AddComponent(core.Camera)
                assert(cameraB:SetActive() == true)
                assert(cameraB:IsActive() == true)
                "#,
            )
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let (x, y) = rendered_rect_position(&runtime)?;
        assert_close(x, 420.0);
        assert_close(y, 290.0);

        runtime
            .lua
            .load("cameraA.enabled = false; cameraB.enabled = false")
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let (x, y) = rendered_rect_position(&runtime)?;
        assert_close(x, 100.0);
        assert_close(y, 50.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn rect2d_middle_rotation_pivot_keeps_rect_centered_on_pivot() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rect2d_middle_pivot")?;
        runtime
            .lua
            .load(
                r#"
                entity = ecs.newEntity("Rect", nil, 100, 50)
                entity.size_x = 20
                entity.size_y = 10
                entity.rotation_pivot = "middle"
                entity:AddComponent(core.Rect2D)
                "#,
            )
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let command = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?
            .into_iter()
            .find_map(|command| match command {
                crate::renderer::DrawCommand::Rect {
                    x, y, w, h, offset, ..
                } => Some((x, y, w, h, offset)),
                _ => None,
            })
            .ok_or_else(|| mlua::Error::external("rect was not rendered"))?;

        let (x, y, w, h, offset) = command;
        // The unrotated top-left corner must stay at the entity origin so the
        // rect is not shifted by half its size, and the pivot fraction must land
        // exactly on the entity center.
        assert_close(x, 100.0);
        assert_close(y, 50.0);
        assert_close(x + w * offset.x, 110.0);
        assert_close(y + h * offset.y, 55.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn text_input_and_sprite_sheet_are_runtime_components() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("text_input_sprite_sheet")?;
        runtime
            .lua
            .load(
                r#"
                local inputEntity = ecs.newEntity("Input", nil, 0, 0)
                inputEntity.size_x = 180
                inputEntity.size_y = 40
                testInput = ecs.addComponent(inputEntity, core.TextInput)
                assert(testInput.placeholder == "Type here")
                assert(testInput.enabled == true and testInput.locked == false)
                testInput:setBold(0, 1)
                assert(#testInput.__rich_text_ranges == 1)
                testInput.locked = true
                testInput:focus()
                assert(testInput.focused == false)
                testInput.locked = false

                local spriteEntity = ecs.newEntity("Sheet", nil, 0, 0)
                testSheet = ecs.addComponent(spriteEntity, core.SpriteSheet2D)
                assert(testSheet.frame_width == 32 and testSheet.frame_height == 32)
                testSheet:setFrame(3)
                assert(testSheet.frame == 3)
                testSheet:stop()
                assert(testSheet.frame == 0 and testSheet.playing == false)
                "#,
            )
            .exec()?;
        runtime.set_platform_mouse_state(20.0, 20.0);
        runtime
            .platform
            .lock()
            .expect("platform mutex should not be poisoned during test")
            .input_mut()
            .mouse_pressed
            .insert("left".to_string());
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        {
            let mut platform = runtime
                .platform
                .lock()
                .expect("platform mutex should not be poisoned during test");
            platform.begin_frame();
            platform.input_mut().char_pressed = Some("A".to_string());
        }
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let input: Table = runtime.lua.globals().get("testInput")?;
        assert_eq!(input.get::<String>("text")?, "A");
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn ui_widgets_register_with_vscode_dark_defaults() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("ui_widgets")?;
        runtime
            .lua
            .load(
                r#"
                local function rgba(c)
                    return { c.r, c.g, c.b, c.a }
                end
                local function same(a, b)
                    return a[1] == b[1] and a[2] == b[2] and a[3] == b[3] and a[4] == b[4]
                end

                local panelEntity = ecs.newEntity("Panel", nil, 0, 0)
                local panel = ecs.addComponent(panelEntity, core.Panel)
                assert(panel.__neolove_component == "Panel")
                assert(same(rgba(panel.background_color), {37, 37, 38, 255}))
                -- Frame is a backwards-compatible alias of Panel.
                local frame = ecs.addComponent(ecs.newEntity("Frame", nil, 0, 0), core.Frame)
                assert(frame.__neolove_component == "Panel")

                local button = ecs.addComponent(ecs.newEntity("Button", nil, 0, 0), core.Button)
                assert(button.__neolove_component == "Button")
                assert(same(rgba(button.background_color), {14, 99, 156, 255}))
                assert(same(rgba(button.hover_background_color), {17, 119, 187, 255}))

                local dropdown = ecs.addComponent(ecs.newEntity("Dropdown", nil, 0, 0), core.Dropdown)
                assert(dropdown.__neolove_component == "Dropdown")
                assert(same(rgba(dropdown.item_selected_background_color), {9, 71, 113, 255}))

                testSlider = ecs.addComponent(ecs.newEntity("Slider", nil, 0, 0), core.Slider)
                assert(testSlider.__neolove_component == "Slider")
                assert(testSlider.min == 0 and testSlider.max == 100 and testSlider.value == 0)
                assert(same(rgba(testSlider.fill_color), {0, 122, 204, 255}))
                testSlider:setValue(25)
                assert(testSlider.value == 25 and math.abs(testSlider.fraction - 0.25) < 0.001)
                "#,
            )
            .exec()?;
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn slider_drag_updates_value_and_fires_callback() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("slider_drag")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("Slider", nil, 100, 100)
                entity.size_x = 200
                entity.size_y = 24
                testSlider = ecs.addComponent(entity, core.Slider)
                testSlider.min = 0
                testSlider.max = 100
                ChangedValue = nil
                function testSlider.onChanged(_entity, _self, value)
                    ChangedValue = value
                end
                "#,
            )
            .exec()?;
        // Press near the right end of the track and hold to drag the thumb there.
        runtime.set_platform_mouse_state(292.0, 112.0);
        {
            let mut platform = runtime
                .platform
                .lock()
                .expect("platform mutex should not be poisoned during test");
            platform
                .input_mut()
                .mouse_pressed
                .insert("left".to_string());
            platform.input_mut().mouse_down.insert("left".to_string());
        }
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let slider: Table = runtime.lua.globals().get("testSlider")?;
        let value = slider.get::<f32>("value")?;
        assert!(
            value > 80.0,
            "slider value should track the pointer, was {value}"
        );
        let changed: Option<f32> = runtime.lua.globals().get("ChangedValue")?;
        assert!(
            changed.is_some(),
            "onChanged should fire when the value moves"
        );
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn behaviour_awake_is_deferred_until_first_frame() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("deferred_awake")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("thing", ecs.root)
                local Behaviour = { value = 0 }

                function Behaviour.awake(_entity, self)
                    AwakeCount = (AwakeCount or 0) + 1
                    AwakeValue = self.value
                    self.awoken = true
                end

                function Behaviour.update(_entity, self, _dt)
                    UpdateCount = (UpdateCount or 0) + 1
                    if self.awoken then
                        UpdateSawAwake = (UpdateSawAwake or 0) + 1
                    end
                end

                local component = entity:AddComponent(Behaviour)
                component.value = 42
                AwakeImmediately = AwakeCount
                "#,
            )
            .exec()?;

        let globals = runtime.lua.globals();
        assert!(globals.get::<Option<i64>>("AwakeImmediately")?.is_none());
        assert!(globals.get::<Option<i64>>("AwakeCount")?.is_none());

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let globals = runtime.lua.globals();
        assert_eq!(globals.get::<i64>("AwakeCount")?, 1);
        assert_eq!(globals.get::<i64>("AwakeValue")?, 42);
        assert_eq!(globals.get::<i64>("UpdateCount")?, 1);
        assert_eq!(globals.get::<i64>("UpdateSawAwake")?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn behaviour_created_by_system_awakes_before_first_component_update() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("system_created_awake")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("thing", ecs.root)
                local Behaviour = { value = 0 }

                function Behaviour.awake(_entity, self)
                    AwakeFromSystem = (AwakeFromSystem or 0) + 1
                    AwakeFromSystemValue = self.value
                    self.awoken = true
                end

                function Behaviour.update(_entity, self, _dt)
                    BehaviourUpdateCount = (BehaviourUpdateCount or 0) + 1
                    if self.awoken then
                        BehaviourUpdateSawAwake = (BehaviourUpdateSawAwake or 0) + 1
                    end
                end

                local system = { added = false }
                function system.update(self, _dt)
                    if self.added then
                        return
                    end
                    self.added = true
                    local component = entity:AddComponent(Behaviour)
                    component.value = 7
                    AwakeDuringSystemAdd = AwakeFromSystem
                end

                ecs.addSystem(system)
                "#,
            )
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let globals = runtime.lua.globals();
        assert!(
            globals
                .get::<Option<i64>>("AwakeDuringSystemAdd")?
                .is_none()
        );
        assert_eq!(globals.get::<i64>("AwakeFromSystem")?, 1);
        assert_eq!(globals.get::<i64>("AwakeFromSystemValue")?, 7);
        assert_eq!(globals.get::<i64>("BehaviourUpdateCount")?, 1);
        assert_eq!(globals.get::<i64>("BehaviourUpdateSawAwake")?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn async_tasks_resume_once_per_update_and_return_results() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("async_resume")?;
        runtime
            .lua
            .load(
                r#"
                asyncSteps = 0
                asyncTask = async(function()
                    asyncSteps += 1
                    async.yield()
                    asyncSteps += 1
                    return 42, "complete"
                end)
                "#,
            )
            .exec()?;

        assert_eq!(runtime.lua.globals().get::<i64>("asyncSteps")?, 0);
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<i64>("asyncSteps")?, 1);
        runtime
            .lua
            .load("assert(not asyncTask:isDone()); assert(asyncTask:getStatus() == 'suspended')")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                assert(asyncSteps == 2)
                assert(asyncTask:isDone())
                assert(asyncTask:getStatus() == "completed")
                local numberResult, textResult = asyncTask:getResult()
                assert(numberResult == 42)
                assert(textResult == "complete")
                "#,
            )
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn async_tasks_can_be_cancelled_and_report_errors() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("async_cancel_error")?;
        runtime
            .lua
            .load(
                r#"
                cancelledTask = async(function()
                    error("cancelled task should never run")
                end)
                assert(cancelledTask:cancel())

                failedTask = async(function()
                    error("expected async failure")
                end)
                "#,
            )
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                assert(cancelledTask:isDone())
                assert(cancelledTask.cancelled)
                assert(cancelledTask:getStatus() == "cancelled")
                assert(failedTask:isDone())
                assert(failedTask:getStatus() == "error")
                assert(string.find(failedTask:getError(), "expected async failure", 1, true))
                "#,
            )
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn child_translation_inherits_parent_scale() -> mlua::Result<()> {
        let lua = Lua::new();
        let parent = create_entity_table(&lua, "parent", 0.0, 0.0, None)?;
        parent.set("scale", 0.5)?;

        let left = create_entity_table(&lua, "left", 0.0, 0.0, Some(parent.clone()))?;
        let right = create_entity_table(&lua, "right", 32.0, 0.0, Some(parent))?;

        let (left_x, _, _) = get_global_transform(&left)?;
        let (right_x, _, _) = get_global_transform(&right)?;
        let (left_w, _) = get_global_size(&left)?;

        assert_close(left_x, 0.0);
        assert_close(right_x, 16.0);
        assert_close(left_w, 16.0);
        assert_close(left_x + left_w, right_x);
        Ok(())
    }

    #[test]
    fn position_pivot_center_scales_with_parent() -> mlua::Result<()> {
        let lua = Lua::new();
        let parent = create_entity_table(&lua, "parent", 10.0, 4.0, None)?;
        parent.set("scale", 2.0)?;

        let child = create_entity_table(&lua, "child", 40.0, 30.0, Some(parent))?;
        child.set("size_x", 10.0)?;
        child.set("size_y", 20.0)?;
        child.set("position_pivot", "center")?;

        let (x, y, _) = get_global_transform(&child)?;
        assert_close(x, 80.0);
        assert_close(y, 44.0);
        Ok(())
    }

    #[test]
    fn parent_rotation_applies_after_scale() -> mlua::Result<()> {
        let lua = Lua::new();
        let parent = create_entity_table(&lua, "parent", 0.0, 0.0, None)?;
        parent.set("scale", 0.5)?;
        parent.set("rotation", std::f32::consts::FRAC_PI_2)?;

        let child = create_entity_table(&lua, "child", 10.0, 0.0, Some(parent))?;
        let (x, y, _) = get_global_transform(&child)?;

        assert_close(x, 0.0);
        assert_close(y, 5.0);
        Ok(())
    }

    #[test]
    fn anchor_offsets_use_parent_bounds() -> mlua::Result<()> {
        let lua = Lua::new();
        let parent = create_entity_table(&lua, "parent", 0.0, 0.0, None)?;
        parent.set("size_x", 100.0)?;
        parent.set("size_y", 50.0)?;
        parent.set("scale", 2.0)?;

        let child = create_entity_table(&lua, "child", -10.0, -5.0, Some(parent))?;
        child.set("anchor_x", 1.0)?;
        child.set("anchor_y", 0.5)?;

        let (x, y, _) = get_global_transform(&child)?;
        assert_close(x, 180.0);
        assert_close(y, 40.0);
        Ok(())
    }

    #[test]
    fn numeric_pivot_offsets_override_position_pivot() -> mlua::Result<()> {
        let lua = Lua::new();
        let entity = create_entity_table(&lua, "pivoted", 50.0, 30.0, None)?;
        entity.set("size_x", 20.0)?;
        entity.set("size_y", 10.0)?;
        entity.set("position_pivot", "center")?;
        entity.set("pivot_x", 0.5)?;
        entity.set("pivot_y", 1.0)?;

        let (x, y, _) = get_global_transform(&entity)?;
        assert_close(x, 40.0);
        assert_close(y, 20.0);
        Ok(())
    }

    #[test]
    fn middle_pivot_rotation_hit_test_uses_unrotated_bounds() -> mlua::Result<()> {
        let lua = Lua::new();
        let entity = create_entity_table(&lua, "rotated", 0.0, 0.0, None)?;
        entity.set("size_x", 100.0)?;
        entity.set("size_y", 50.0)?;
        entity.set("rotation_pivot", "middle")?;
        entity.set("rotation", std::f32::consts::FRAC_PI_2)?;

        assert!(point_hits_entity(&entity, 50.0, 25.0)?);
        // Inside the rendered 90-degree rectangle but outside its original
        // axis-aligned bounds.
        assert!(point_hits_entity(&entity, 50.0, 70.0)?);
        // Inside the original bounds but outside the rendered rectangle.
        assert!(!point_hits_entity(&entity, 10.0, 25.0)?);
        assert!(!point_hits_entity(&entity, 5.0, 5.0)?);

        let (local_x, local_y) = entity_local_point(&entity, 50.0, 70.0)?;
        assert_close(local_x, 95.0);
        assert_close(local_y, 25.0);
        Ok(())
    }

    #[test]
    fn entity_is_inside_method_uses_world_space_transformed_bounds() -> mlua::Result<()> {
        let lua = Lua::new();
        let parent = create_entity_table(&lua, "parent", 100.0, 50.0, None)?;
        parent.set("scale", 2.0)?;

        let entity = create_entity_table(&lua, "child", 10.0, 5.0, Some(parent))?;
        entity.set("size_x", 20.0)?;
        entity.set("size_y", 10.0)?;

        let is_inside: Function = entity.get("IsInside")?;
        let lower_alias: Function = entity.get("isInside")?;
        assert!(is_inside.call::<bool>((entity.clone(), 130.0f32, 70.0f32))?);
        assert!(lower_alias.call::<bool>((entity.clone(), 160.0f32, 80.0f32))?);
        assert!(!is_inside.call::<bool>((entity, 99.0f32, 70.0f32))?);
        Ok(())
    }

    #[test]
    fn rendering_order_is_stable_for_equal_z() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("render_order")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let add_component: Function = ecs.get("addComponent")?;
        let first: Table =
            new_entity.call(("first".to_string(), None::<Table>, Some(0.0), Some(0.0)))?;
        let second: Table =
            new_entity.call(("second".to_string(), None::<Table>, Some(0.0), Some(0.0)))?;

        let render_order = Rc::new(RefCell::new(Vec::<String>::new()));
        for entity in [&first, &second] {
            let order_writer = render_order.clone();
            let component = runtime.lua.create_table()?;
            component.set("__neolove_component", "TestRenderOrder")?;
            component.set("NEOLOVE_RENDERING", true)?;
            component.set(
                "awake",
                runtime
                    .lua
                    .create_function(|_lua, (_entity, _component): (Table, Table)| Ok(()))?,
            )?;
            component.set(
                "update",
                runtime.lua.create_function(
                    move |_lua, (entity, _component, _dt): (Table, Table, f32)| {
                        order_writer
                            .borrow_mut()
                            .push(entity.get::<String>("name")?);
                        Ok(())
                    },
                )?,
            )?;
            let _instance: Table = add_component.call((entity.clone(), Value::Table(component)))?;
        }

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let order = render_order.borrow();
        assert_eq!(order.len(), 2);
        assert_eq!(order[0], "first");
        assert_eq!(order[1], "second");

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn missing_app_background_defaults_to_white() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("missing_app_background")?;

        let app: Table = runtime.lua.globals().get("app")?;
        app.raw_set("bg", Value::Nil)?;

        assert_eq!(runtime.resolve_app_clear_color()?, PlatformColor::WHITE);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn legacy_global_bg_table_is_used_when_app_bg_is_missing() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("legacy_global_bg")?;

        let app: Table = runtime.lua.globals().get("app")?;
        app.raw_set("bg", Value::Nil)?;

        let legacy_bg = runtime.lua.create_table()?;
        legacy_bg.set("R", 12)?;
        legacy_bg.set("G", 34)?;
        legacy_bg.set("B", 56)?;
        runtime.lua.globals().set("bg", legacy_bg)?;

        assert_eq!(
            runtime.resolve_app_clear_color()?,
            PlatformColor::rgba(12, 34, 56, 255)
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn resolve_app_clear_color_uses_current_global_app_table() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("replace_global_app")?;

        let replacement_app = runtime.lua.create_table()?;
        replacement_app.set("nearestNeighborScaling", true)?;
        replacement_app.set("bg", color4_table(&runtime.lua, 12, 34, 56, 78)?)?;
        runtime.lua.globals().set("app", replacement_app)?;

        assert_eq!(
            runtime.resolve_app_clear_color()?,
            PlatformColor::rgba(12, 34, 56, 78)
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn app_runtime_settings_use_current_global_app_table() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("replace_global_app_runtime_settings")?;

        let replacement_app = runtime.lua.create_table()?;
        replacement_app.set("nearestNeighborScaling", true)?;
        replacement_app.set("bg", color4_table(&runtime.lua, 255, 255, 255, 255)?)?;
        replacement_app.set("maxFps", 72.0)?;
        replacement_app.set("showFps", false)?;
        runtime.lua.globals().set("app", replacement_app)?;

        assert_eq!(runtime.max_fps(), Some(72.0));
        assert!(!runtime.show_fps());

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn texture_filter_and_ultra_antialiasing_api() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("texture_filter_api")?;
        runtime
            .lua
            .load(
                r#"
            assert(app.getTextureFilter() == "nearest", "default filter")
            app.setTextureFilter("smooth")
            assert(app.getTextureFilter() == "smooth", "smooth filter")
            assert(app.getNearestNeighborScaling() == false, "smooth is not nearest")
            app.setNearestNeighborScaling(false)
            assert(app.getTextureFilter() == "linear", "legacy setter keeps filter in step")
            app.setTextureFilter("trilinear")
            assert(app.textureFilter == "smooth", "aliases normalize")
            assert(not pcall(app.setTextureFilter, "blurry"), "unknown filter errors")
            app.setAntiAliasing("ultra")
            assert(app.getAntiAliasing() == "ultra", "ultra antialiasing")
            app.setAntiAliasing("8x")
            assert(app.getAntiAliasing() == "ultra", "8x alias")
            "#,
            )
            .exec()?;
        assert!(!runtime.resolve_app_nearest_neighbor_scaling()?);
        assert_eq!(runtime.resolve_app_antialiasing()?, Antialiasing::Ultra);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn rendering_component_update_can_mutate_component_fields() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rendering_component_mutation")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let add_component: Function = ecs.get("addComponent")?;
        let entity: Table = new_entity.call((
            "renderable".to_string(),
            None::<Table>,
            Some(0.0),
            Some(0.0),
        ))?;
        entity.set("size_x", 10.0)?;
        entity.set("size_y", 10.0)?;

        let component = runtime.lua.create_table()?;
        component.set("__neolove_component", "MutableRender")?;
        component.set("NEOLOVE_RENDERING", true)?;
        component.set("counter", 0)?;
        component.set(
            "awake",
            runtime
                .lua
                .create_function(|_lua, (_entity, _component): (Table, Table)| Ok(()))?,
        )?;
        component.set(
            "update",
            runtime.lua.create_function(
                |_lua, (_entity, component, _dt): (Table, Table, f32)| {
                    let next = component.get::<i64>("counter").unwrap_or(0) + 1;
                    component.set("counter", next)?;
                    component.set("label", format!("step-{next}"))?;
                    Ok(())
                },
            )?,
        )?;

        let instance: Table = add_component.call((entity, Value::Table(component)))?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(instance.get::<i64>("counter")?, 1);
        assert_eq!(instance.get::<String>("label")?, "step-1");

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(instance.get::<i64>("counter")?, 2);
        assert_eq!(instance.get::<String>("label")?, "step-2");

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn textbox_letter_bounds_dot_call_refreshes_before_layout() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("textbox_letter_bounds_dot")?;

        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("text", ecs.root, 24, 32)
                local text = entity:AddComponent(core.TextBox)
                text.text = "abc"

                local probe = {
                    charPosition = 0,
                    awake = function(_entity, component)
                        component.__neolove_component = "LetterBoundsDotProbe"
                        component.ctb = text
                    end,
                    update = function(_entity, component, _dt)
                        local x, y, w, h = component.ctb.getLetterBounds(component.charPosition - 1)
                        letterBoundsDotResult = { x = x, y = y, w = w, h = h }
                        local firstX, firstY, firstW, firstH = component.ctb.getLetterBounds(0)
                        closestLetterStart = component.ctb.getClosestLetterIndex(firstX + firstW * 0.25, firstY + firstH * 0.5)
                        closestLetterEnd = component.ctb.getClosestCharacterIndex(firstX + firstW * 0.75, firstY + firstH * 0.5)
                    end,
                }

                entity:AddComponent(probe)
                "#,
            )
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let result: Table = runtime.lua.globals().get("letterBoundsDotResult")?;
        result.get::<f64>("x")?;
        result.get::<f64>("y")?;
        assert_eq!(result.get::<f64>("w")?, 0.0);
        assert!(result.get::<f64>("h")? > 0.0);
        assert_eq!(runtime.lua.globals().get::<i64>("closestLetterStart")?, 0);
        assert_eq!(runtime.lua.globals().get::<i64>("closestLetterEnd")?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn textbox_character_pixel_offset_updates_layout_bounds() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("textbox_character_offset")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("offset text", ecs.root, 20, 30)
                local text = entity:AddComponent(core.TextBox)
                text.text = "AB"
                text.scale = 24
                local beforeX, beforeY = text:getLetterPosition(1)
                text:setCharacterOffset(1, 7, -3)
                local afterX, afterY = text:getLetterPosition(1)
                characterOffsetDeltaX = afterX - beforeX
                characterOffsetDeltaY = afterY - beforeY
                "#,
            )
            .set_name("@textbox_character_offset.luau")
            .exec()?;

        assert_close(runtime.lua.globals().get("characterOffsetDeltaX")?, 7.0);
        assert_close(runtime.lua.globals().get("characterOffsetDeltaY")?, -3.0);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn overlap_check_compares_entities_without_reiterating_lua_table() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("overlap_check")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let transform: Table = runtime.lua.globals().get("transform")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let do_they_overlap: Function = transform.get("doTheyOverlap")?;

        let first: Table =
            new_entity.call(("first".to_string(), None::<Table>, Some(10.0), Some(20.0)))?;
        first.set("size_x", 40.0)?;
        first.set("size_y", 40.0)?;

        let second: Table =
            new_entity.call(("second".to_string(), None::<Table>, Some(30.0), Some(35.0)))?;
        second.set("size_x", 40.0)?;
        second.set("size_y", 40.0)?;

        let overlap_list = runtime.lua.create_table()?;
        overlap_list.set(1, first.clone())?;
        overlap_list.set(2, second.clone())?;
        let overlaps: bool = do_they_overlap.call(overlap_list)?;
        assert!(overlaps);

        second.set("x", 200.0)?;
        second.set("y", 200.0)?;
        let separated_list = runtime.lua.create_table()?;
        separated_list.set(1, first)?;
        separated_list.set(2, second)?;
        let overlaps: bool = do_they_overlap.call(separated_list)?;
        assert!(!overlaps);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn overlap_check_uses_rotated_rectangles_and_pivots() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("overlap_rotation_2d")?;
        runtime
            .lua
            .load(
                r#"
                local a = ecs.newEntity("a", ecs.root, 0, 0)
                a.size_x, a.size_y = 100, 100

                local b = ecs.newEntity("b", ecs.root, 120, 0)
                b.size_x, b.size_y = 100, 100
                assert(not transform.doTheyOverlap({a, b}), "squares 20px apart must not overlap")

                -- Rotating b around its centre swings a corner back across the gap.
                b.rotation_pivot = "center"
                b.rotation = math.rad(45)
                assert(transform.doTheyOverlap({a, b}), "rotated corner should reach a")

                -- Ten pixels further out the corner falls short, which an
                -- axis-aligned test of the rotated bounds would still call a hit.
                b.x = 130
                assert(not transform.doTheyOverlap({a, b}), "rotated corner should fall short")

                -- Pivots move the rectangle itself, not just its rotation.
                b.rotation = 0
                b.position_pivot = "center"
                b.x = 100
                assert(transform.doTheyOverlap({a, b}), "centre pivot pulls b back over a")

                -- A rotated parent carries its children's rectangles with it.
                local parent = ecs.newEntity("parent", ecs.root, 400, 20)
                parent.size_x, parent.size_y = 10, 10
                local child = ecs.newEntity("child", parent, 300, 0)
                child.size_x, child.size_y = 40, 40
                assert(not transform.doTheyOverlap({a, child}), "child starts clear of a")
                parent.rotation = math.rad(180)
                assert(transform.doTheyOverlap({a, child}), "rotated parent sweeps child onto a")
                "#,
            )
            .set_name("@overlap_rotation_2d/main.luau")
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn overlap_check_compares_3d_volumes_with_rotation_and_scale() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("overlap_3d")?;
        runtime
            .lua
            .load(
                r#"
                local ground = ecs.newEntity("ground", ecs.root, 0, 0)
                local groundCollider = ground:AddComponent(core.Collider3D)
                groundCollider.size_x, groundCollider.size_y, groundCollider.size_z = 10, 1, 10

                local crate = ecs.newEntity("crate", ecs.root, 0, 3)
                local crateCollider = crate:AddComponent(core.Collider3D)
                crateCollider.size_x, crateCollider.size_y, crateCollider.size_z = 1, 1, 1

                local volume = ecs.newEntity("trigger volume", ecs.root, 20, 0)
                local trigger = volume:AddComponent(core.Trigger3D)
                trigger.size_x, trigger.size_y, trigger.size_z = 4, 4, 4
                local probe = ecs.newEntity("trigger probe", ecs.root, 21, 0)
                probe:AddComponent(core.Collider3D)
                assert(transform.doTheyOverlap({volume, probe}),
                    "dedicated trigger geometry must participate in 3D overlap checks")
                probe.x = 24
                assert(not transform.doTheyOverlap({volume, probe}),
                    "separated trigger geometry must not overlap")

                assert(not transform.doTheyOverlap({ground, crate}), "crate hovers above ground")
                crate.y = 0.9
                assert(transform.doTheyOverlap({ground, crate}), "crate rests inside ground slab")

                -- Depth separates volumes, which a 2D footprint could never see.
                crate.y = 0
                crate.position_z = 6
                assert(not transform.doTheyOverlap({ground, crate}), "crate sits beyond the slab")
                crate.position_z = 4.9
                assert(transform.doTheyOverlap({ground, crate}), "crate returns over the slab")

                -- Yaw swings the slab's long axis out to meet a distant crate.
                crate.position_z = 0
                crate.y = 0
                crate.x = 7
                assert(not transform.doTheyOverlap({ground, crate}), "crate clears the slab edge")
                ground.rotation_y = 45
                assert(transform.doTheyOverlap({ground, crate}), "yawed corner reaches the crate")
                ground.rotation_y = 0

                -- Scale grows the volume the collider describes.
                assert(not transform.doTheyOverlap({ground, crate}))
                ground.scale_x = 2
                assert(transform.doTheyOverlap({ground, crate}), "scaled slab reaches the crate")
                ground.scale_x = 1

                -- MeshRenderer3D primitives describe their own volume.
                local left = ecs.newEntity("left", ecs.root, 0, 0)
                local leftMesh = left:AddComponent(core.MeshRenderer3D)
                leftMesh.primitive = "cube"
                leftMesh.primitive_size_x = 2
                leftMesh.primitive_size_y = 2
                leftMesh.primitive_size_z = 2

                local right = ecs.newEntity("right", ecs.root, 2.5, 0)
                local rightMesh = right:AddComponent(core.MeshRenderer3D)
                rightMesh.primitive = "cube"
                rightMesh.primitive_size_x = 2
                rightMesh.primitive_size_y = 2
                rightMesh.primitive_size_z = 2
                assert(not transform.doTheyOverlap({left, right}), "cubes are half a unit apart")
                right.x = 1.5
                assert(transform.doTheyOverlap({left, right}), "cubes share half a unit")
                "#,
            )
            .set_name("@overlap_3d/main.luau")
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn overlap_check_reads_generated_mesh_bounds_after_a_frame() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("overlap_mesh_bounds")?;
        runtime
            .lua
            .load(
                r#"
                left = ecs.newEntity("left", ecs.root, 0, 0)
                local leftMesh = left:AddComponent(core.MeshRenderer3D)
                leftMesh.primitive = "cube"
                leftMesh.primitive_size_x = 4
                leftMesh.primitive_size_y = 1
                leftMesh.primitive_size_z = 1

                right = ecs.newEntity("right", ecs.root, 2.6, 0)
                local rightMesh = right:AddComponent(core.MeshRenderer3D)
                rightMesh.primitive = "sphere"
                rightMesh.primitive_radius = 0.75
                "#,
            )
            .set_name("@overlap_mesh_bounds/main.luau")
            .exec()?;

        // One frame builds the primitive meshes, after which the overlap test
        // measures the real generated geometry rather than the authored fields.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        runtime
            .lua
            .load(
                r#"
                assert(transform.doTheyOverlap({left, right}), "bar reaches the sphere")
                right.x = 2.9
                assert(not transform.doTheyOverlap({left, right}), "sphere clears the bar")
                "#,
            )
            .set_name("@overlap_mesh_bounds/check.luau")
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn entity_scaler_positions_entity_by_parent_percent_and_offset() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("entity_scaler")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let core: Table = runtime.lua.globals().get("core")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let parent: Table =
            new_entity.call(("parent".to_string(), None::<Table>, Some(10.0), Some(20.0)))?;
        parent.set("size_x", 200.0)?;
        parent.set("size_y", 100.0)?;
        let child: Table =
            new_entity.call(("child".to_string(), Some(parent), Some(0.0), Some(0.0)))?;
        child.set("size_x", 20.0)?;
        child.set("size_y", 10.0)?;
        let add_component: Function = child.get("AddComponent")?;
        let scaler: Table =
            add_component.call((child.clone(), core.get::<Table>("EntityScaler")?))?;
        scaler.set("x_percent", 0.5)?;
        scaler.set("y_percent", 0.5)?;
        scaler.set("size_x_percent", 0.25)?;
        scaler.set("size_y_percent", 0.5)?;
        scaler.set("offset_x", 5.0)?;
        scaler.set("offset_y", -10.0)?;
        scaler.set("pivot_x", 0.5)?;
        scaler.set("pivot_y", 0.5)?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        assert_eq!(child.get::<f32>("anchor_x")?, 0.5);
        assert_eq!(child.get::<f32>("anchor_y")?, 0.5);
        assert_eq!(child.get::<f32>("x")?, 5.0);
        assert_eq!(child.get::<f32>("y")?, -10.0);
        assert_eq!(child.get::<f32>("pivot_x")?, 0.5);
        assert_eq!(child.get::<f32>("pivot_y")?, 0.5);
        assert_eq!(child.get::<f32>("size_x")?, 50.0);
        assert_eq!(child.get::<f32>("size_y")?, 50.0);
        let (world_x, world_y) = get_global_position(&child)?;
        assert_eq!(world_x, 90.0);
        assert_eq!(world_y, 35.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn inspector_declarations_evaluate_to_runtime_defaults() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("inspector_defaults")?;
        let inspector: Function = runtime.lua.globals().get("Inspector")?;
        assert_eq!(inspector.call::<f32>((3.0, 10.0, true))?, 3.0);
        assert_eq!(inspector.call::<String>("hello")?, "hello");
        let default_table = runtime.lua.create_table()?;
        default_table.set(1, "value")?;
        let returned: Table = inspector.call(default_table.clone())?;
        assert_eq!(returned.to_pointer(), default_table.to_pointer());

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn logger_snapshot_includes_live_hierarchy_components_and_public_properties() -> mlua::Result<()>
    {
        let (runtime, root) = start_test_runtime("logger_snapshot")?;
        runtime
            .lua
            .load(
                r#"
                local group = ecs.newEntity("Group", ecs.root, 4, 5)
                local child = ecs.newEntity("Inspectable", group, 10, 20)
                child.__neolove_editor_source_id = 81
                child.custom = { label = "ready", count = 3 }
                local Probe = {
                    __neolove_component = "RuntimeProbe",
                    __neolove_editor_component_index = 2,
                    __neolove_editor_component_key = "script:scripts/probe.luau",
                    enabled = true,
                    tint = Color4(10, 20, 30, 40),
                    settings = { speed = 12, mode = "fast" },
                }
                function Probe.update(_entity, _self, _dt) end
                child:AddComponent(Probe)
                "#,
            )
            .exec()?;

        let snapshots = runtime.snapshot_entities();
        let group = snapshots
            .iter()
            .find(|entity| entity.name == "Group")
            .expect("group snapshot");
        let child = snapshots
            .iter()
            .find(|entity| entity.name == "Inspectable")
            .expect("child snapshot");
        assert_eq!(child.source_id, Some(81));
        assert_eq!(child.parent, Some(group.id));
        assert!(child.fields.iter().any(|(name, _)| name == "size_x"));
        assert!(child.fields.iter().any(|(name, value)| {
            name == "custom" && value.contains("label = ready") && value.contains("count = 3")
        }));

        let component = child
            .components
            .first()
            .expect("runtime component snapshot");
        assert_eq!(component.name, "RuntimeProbe");
        assert_eq!(component.source_index, Some(2));
        assert_eq!(
            component.source_key.as_deref(),
            Some("script:scripts/probe.luau")
        );
        assert!(
            component
                .fields
                .iter()
                .any(|(name, value)| { name == "tint" && value == "Color4(10, 20, 30, 40)" })
        );
        assert!(component.fields.iter().any(|(name, value)| {
            name == "settings" && value.contains("mode = fast") && value.contains("speed = 12")
        }));
        assert!(!component.fields.iter().any(|(name, _)| name == "entity"));
        assert!(!component.fields.iter().any(|(name, _)| name == "update"));
        assert!(
            !child
                .fields
                .iter()
                .any(|(name, _)| name.starts_with("__neolove_editor"))
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn particle_system_emits_bounded_drawable_particles_and_controls_playback() -> mlua::Result<()>
    {
        let (mut runtime, root) = start_test_runtime("particle_system")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("emitter", ecs.root, 100, 120)
                entity.size_x = 80
                entity.size_y = 40
                testParticles = entity:AddComponent(core.ParticleSystem2D)
                testParticles.playing = false
                testParticles.gravity_y = 0
                testParticles.color_sequence = {
                    { time = 0, color = Color4(10, 20, 30) },
                    { time = 1, color = Color4(40, 50, 60) },
                }
                testParticles.transparency_sequence = {
                    { time = 0, value = 0.5 },
                    { time = 1, value = 0.5 },
                }
                testParticles:emit(4)
                "#,
            )
            .set_name("@particle_system_test.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let component: Table = runtime.lua.globals().get("testParticles")?;
        assert_eq!(component.get::<usize>("particle_count")?, 4);
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert_eq!(
            commands
                .iter()
                .filter(|command| matches!(command, crate::renderer::DrawCommand::Circle { .. }))
                .count(),
            4
        );
        assert!(commands.iter().all(|command| match command {
            crate::renderer::DrawCommand::Circle { color, .. } => {
                *color == crate::platform::Color::rgba(10, 20, 30, 128)
            }
            _ => true,
        }));

        let stop: Function = component.get("stop")?;
        stop.call::<()>(component.clone())?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(component.get::<usize>("particle_count")?, 0);

        component.set("emission_rate", 20.0)?;
        let play: Function = component.get("play")?;
        play.call::<()>(component.clone())?;
        runtime.update(0.25).map_err(mlua::Error::external)?;
        assert_eq!(component.get::<usize>("particle_count")?, 5);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn live_3d_project_batches_many_primitives_particles_and_environment() -> mlua::Result<()> {
        use std::time::Instant;

        const MESH_COUNT: usize = 192;
        let (mut runtime, root) = start_test_runtime("live_3d_project")?;
        runtime
            .lua
            .load(
                r#"
                local environmentEntity = ecs.newEntity("Environment", ecs.root, 0, 0)
                local environment = environmentEntity:AddComponent(core.Environment3D)
                environment.mode = "gradient"
                environment.top_color = Color4(30, 50, 90)
                environment.bottom_color = Color4(5, 8, 14)

                local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 0)
                cameraEntity.position_z = 18
                cameraEntity:AddComponent(core.Camera3D)

                local lightEntity = ecs.newEntity("Sun", ecs.root, 0, 4)
                lightEntity.position_z = 5
                local light = lightEntity:AddComponent(core.Light3D)
                light.kind = "directional"
                light.intensity = 1.25

                liveFirstRenderer = nil
                liveLastRenderer = nil
                for index = 1, 192 do
                    local entity = ecs.newEntity("Cube " .. index, ecs.root, 0, 0)
                    entity.x = ((index - 1) % 16) - 7.5
                    entity.y = math.floor((index - 1) / 16) - 5.5
                    entity.position_z = -((index - 1) % 4) * 0.2
                    local renderer = entity:AddComponent(core.MeshRenderer3D)
                    renderer.primitive = "cube"
                    renderer.primitive_size_x = 0.7
                    renderer.primitive_size_y = 0.7
                    renderer.primitive_size_z = 0.7
                    if index == 1 then liveFirstRenderer = renderer end
                    if index == 192 then liveLastRenderer = renderer end
                end

                local particleEntity = ecs.newEntity("Sparks", ecs.root, 0, 0)
                liveParticles = particleEntity:AddComponent(core.ParticleSystem3D)
                liveParticles.playing = false
                liveParticles.max_particles = 2048
                liveParticles.lifetime_min = 10
                liveParticles.lifetime_max = 10
                liveParticles:Emit(2048)
                "#,
            )
            .set_name("@live_3d_project/main.luau")
            .exec()?;

        let started = Instant::now();
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let elapsed = started.elapsed();
        runtime
            .lua
            .load(
                r#"
                assert(liveFirstRenderer.mesh ~= nil)
                assert(liveLastRenderer.mesh ~= nil)
                assert(liveFirstRenderer.mesh:identity() == liveLastRenderer.mesh:identity(),
                    "equivalent primitive meshes should share cached geometry")
                assert(liveParticles.particle_count == 2048)
                "#,
            )
            .exec()?;

        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert_eq!(
            commands
                .iter()
                .filter(|command| matches!(command, crate::renderer::DrawCommand::Mesh3D(_)))
                .count(),
            MESH_COUNT
        );
        assert_eq!(
            commands
                .iter()
                .filter(|command| matches!(command, crate::renderer::DrawCommand::Particles3D(_)))
                .count(),
            1,
            "one emitter should remain one renderer command even at capacity"
        );
        let environment = runtime
            .render_state()
            .lock()
            .map_err(|_| mlua::Error::external("render state lock poisoned"))?
            .environment_3d();
        assert!(environment.enabled);
        assert_eq!(
            environment.mode,
            crate::environment3d::EnvironmentMode3D::Gradient
        );
        eprintln!(
            "live 3D project update: {MESH_COUNT} primitive entities + 2048 particles in {elapsed:?}"
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn spatial_sound_component_exposes_safe_playback_controls() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("spatial_sound")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("speaker", ecs.root, 100, 120)
                testSpatialSound = entity:AddComponent(core.SpatialSound2D)
                testSpatialPlayResult = testSpatialSound:play()
                "#,
            )
            .set_name("@spatial_sound_test.luau")
            .exec()?;

        let component: Table = runtime.lua.globals().get("testSpatialSound")?;
        assert_eq!(
            component.get::<String>("__neolove_component")?,
            "SpatialSound2D"
        );
        assert!(!runtime.lua.globals().get::<bool>("testSpatialPlayResult")?);
        assert!(component.get::<Function>("play").is_ok());
        assert!(component.get::<Function>("stop").is_ok());
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn runtime_ecs_drives_authored_3d_audio_without_touching_the_2d_voice_path() -> mlua::Result<()>
    {
        let (mut runtime, root) = start_test_runtime("audio_source_3d")?;
        runtime
            .lua
            .load(
                r#"
                audio3DCalls = { plays = 0, updates = 0, listeners = 0, stops = 0 }
                local realAudio = audio
                audio = {
                    -- Guard the legacy surface: this test's 3D components must
                    -- never route through the 2D spatial functions.
                    playSpatial = function(...) error("used 2D spatial playback") end,
                    setPosition = function(...) error("used 2D emitter update") end,
                    setListenerPosition = function(...) error("used 2D listener update") end,
                    playSpatial3D = function(sound, x, y, z, options)
                        audio3DCalls.plays += 1
                        audio3DCalls.play = { x, y, z, options.voice_id }
                        return options.voice_id
                    end,
                    updateSpatial3D = function(voiceId, x, y, z, options)
                        audio3DCalls.updates += 1
                        audio3DCalls.update = { voiceId, x, y, z, options.max_distance }
                        return true
                    end,
                    stopSpatial3D = function(voiceId)
                        audio3DCalls.stops += 1
                        audio3DCalls.stopVoice = voiceId
                    end,
                    setListener3D = function(...)
                        audio3DCalls.listeners += 1
                        audio3DCalls.listener = { ... }
                    end,
                }

                local rig = ecs.newEntity("Audio rig", ecs.root, 10, 20)
                rig.position_z = 30
                local listenerEntity = ecs.newEntity("Listener", rig, 1, 2)
                listenerEntity.position_z = 3
                testAudioListener3D = listenerEntity:AddComponent(core.AudioListener3D)

                local emitter = ecs.newEntity("Emitter", rig, 4, 5)
                emitter.position_z = 6
                testAudioEmitterEntity = emitter
                testAudioSource3D = emitter:AddComponent(core.AudioSource3D)
                testAudioSource3D.sound = assets.newSound(48000, 1, 480, 0)
                testAudioSource3D.autoplay = true
                testAudioSource3D.looping = true
                testAudioSource3D.max_distance = 64
                "#,
            )
            .set_name("@audio_source_3d_runtime_test.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                assert(audio3DCalls.plays == 1)
                assert(audio3DCalls.updates == 1)
                assert(audio3DCalls.listeners == 1)
                assert(audio3DCalls.play[1] == 14 and audio3DCalls.play[2] == 25
                    and audio3DCalls.play[3] == 36)
                assert(audio3DCalls.listener[1] == 11 and audio3DCalls.listener[2] == 22
                    and audio3DCalls.listener[3] == 33)
                assert(testAudioListener3D:IsActive())
                testAudioEmitterEntity.x = 8
                "#,
            )
            .exec()?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime
            .lua
            .load(
                r#"
                assert(audio3DCalls.plays == 1, "autoplay must not restart")
                assert(audio3DCalls.updates == 2)
                assert(audio3DCalls.update[2] == 18)
                assert(audio3DCalls.update[5] == 64)
                testAudioSource3D:Stop()
                assert(audio3DCalls.stops == 1)
                "#,
            )
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn component_update_can_spawn_renderable_physics_entities() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("spawn_physics_from_update")?;
        runtime
            .lua
            .load(
                r#"
                local dispenser = ecs.newEntity("dispenser", ecs.root, 10, 20)
                dispenser.size_x = 40
                dispenser.size_y = 20

                local Behaviour = {
                    enabled = true,
                    colour = Color4(120, 221, 255),
                    spawned = false,
                }
                function Behaviour.awake(_entity, _self) end
                function Behaviour.update(entity, self, _dt)
                    if not self.enabled or self.spawned then
                        return
                    end
                    self.spawned = true
                    local particle = ecs.newEntity(
                        "particle",
                        ecs.root,
                        entity.x + entity.size_x / 2,
                        entity.y + entity.size_y / 2
                    )
                    particle.position_pivot = "center"
                    particle.size_x = 12
                    particle.size_y = 12
                    local renderer = particle:AddComponent(core.Shape2D)
                    renderer.shape = "circle"
                    renderer.color = self.colour
                    local collider = particle:AddComponent(core.Collider2D)
                    collider.shape = "circle"
                    particle:AddComponent(core.Rigidbody2D)
                end
                dispenser:AddComponent(Behaviour)
                "#,
            )
            .set_name("@spawn_physics_from_update.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_entity: Table = ecs.get("root")?;
        let children: Table = root_entity.get("children")?;
        assert_eq!(children.raw_len(), 2);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn script_set_position_and_rotation_move_dynamic_rigidbody() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rigidbody_script_teleport")?;
        runtime
            .lua
            .load(
                r#"
                body = ecs.newEntity("body", ecs.root, 100, 100)
                body.size_x = 20
                body.size_y = 20
                local rb = body:AddComponent(core.Rigidbody2D)
                rb.gravity_scale = 0
                "#,
            )
            .set_name("@rigidbody_script_teleport.luau")
            .exec()?;

        // First frame builds the physics world and records the body's pose.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        let body: Table = runtime.lua.globals().get("body")?;
        // With no gravity and no velocity the body stays put after one step.
        assert_close(body.get::<f32>("x")?, 100.0);
        assert_close(body.get::<f32>("y")?, 100.0);
        assert_close(body.get::<f32>("rotation")?, 0.0);

        // A script assigns a new position and rotation directly on the entity.
        runtime
            .lua
            .load(
                r#"
                body.x = 250
                body.y = 175
                body.rotation = 1.2
                "#,
            )
            .exec()?;

        // Next frame must teleport the dynamic body instead of overwriting the
        // script's values with the simulation's own (unchanged) pose.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        assert_close(body.get::<f32>("x")?, 250.0);
        assert_close(body.get::<f32>("y")?, 175.0);
        assert_close(body.get::<f32>("rotation")?, 1.2);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn script_set_velocity_still_integrates_dynamic_rigidbody() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rigidbody_script_velocity")?;
        runtime
            .lua
            .load(
                r#"
                body = ecs.newEntity("body", ecs.root, 100, 100)
                body.size_x = 20
                body.size_y = 20
                local rb = body:AddComponent(core.Rigidbody2D)
                rb.gravity_scale = 0
                rb.velocity_x = 600
                "#,
            )
            .set_name("@rigidbody_script_velocity.luau")
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        // Setting velocity still moves the body (the teleport detection must not
        // clobber velocity-driven motion): +600px/s over 1/60s ≈ +10px.
        let body: Table = runtime.lua.globals().get("body")?;
        let x = body.get::<f32>("x")?;
        assert!(
            x > 105.0,
            "expected velocity to advance x past 105, got {x}"
        );
        assert_close(body.get::<f32>("y")?, 100.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn rendering_component_errors_are_returned_with_entity_context() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rendering_component_error")?;
        runtime
            .lua
            .load(
                r#"
                local particle = ecs.newEntity("broken particle", ecs.root, 10, 20)
                local renderer = particle:AddComponent(core.Shape2D)
                renderer.color = nil
                "#,
            )
            .exec()?;

        let error = runtime
            .update(1.0 / 60.0)
            .expect_err("invalid rendering fields must fail the frame");
        assert!(
            error.contains("rendering component update failed"),
            "{error}"
        );
        assert!(error.contains("Shape2D"), "{error}");
        assert!(error.contains("broken particle"), "{error}");
        assert!(error.contains("nil to table"), "{error}");

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn cyclic_component_tables_are_copied_without_recursing_forever() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("cyclic_component")?;
        runtime
            .lua
            .load(
                r#"
                local entity = ecs.newEntity("cyclic", ecs.root, 0, 0)
                local Component = {}
                Component.self = Component
                function Component.awake(_entity, _self) end
                function Component.update(_entity, _self, _dt) end
                cyclicInstance = entity:AddComponent(Component)
                assert(cyclicInstance.self == cyclicInstance)
                "#,
            )
            .exec()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn system_can_register_another_system_during_update() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("system_register_during_update")?;
        runtime
            .lua
            .load(
                r#"
                firstSystemUpdates = 0
                secondSystemUpdates = 0
                local first = {}
                function first.update(_self, _dt)
                    firstSystemUpdates += 1
                    if firstSystemUpdates == 1 then
                        ecs.addSystem({
                            update = function(_self, _dt)
                                secondSystemUpdates += 1
                            end,
                        })
                    end
                end
                ecs.addSystem(first)
                "#,
            )
            .exec()?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<i64>("firstSystemUpdates")?, 1);
        assert_eq!(runtime.lua.globals().get::<i64>("secondSystemUpdates")?, 0);
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(runtime.lua.globals().get::<i64>("firstSystemUpdates")?, 2);
        assert_eq!(runtime.lua.globals().get::<i64>("secondSystemUpdates")?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn exported_script_component_require_path_starts_runtime() -> mlua::Result<()> {
        use crate::scene::{Component, Scene};

        let root = temp_project_root("script_component_require");
        std::fs::create_dir_all(root.join("scripts")).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("scripts/WaterDispenser.luau"),
            "local Component = { enabled = Inspector(true) }\nfunction Component.awake(entity, self) end\nfunction Component.update(entity, self, dt) end\nreturn Component\n",
        )
        .map_err(mlua::Error::external)?;
        let mut scene = Scene::default();
        scene.entities[0].components.push(Component::Script {
            path: "scripts/WaterDispenser.luau".into(),
            enabled: true,
            variables: Vec::new(),
        });
        std::fs::write(root.join("main.luau"), scene.to_luau()).map_err(mlua::Error::external)?;
        if let Some(images) = scene.to_images_luau() {
            std::fs::write(root.join("images.luau"), images).map_err(mlua::Error::external)?;
        }

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn editor_scene_preview_uses_runtime_components_without_running_game_code_or_physics()
    -> mlua::Result<()> {
        let root = temp_project_root("editor_scene_preview");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            "error('game entry must not run in Edit')",
        )
        .map_err(mlua::Error::external)?;
        let mut scene = crate::scene::Scene::default();
        let entity = scene.entities.first_mut().unwrap();
        entity
            .components
            .push(crate::scene::Component::core("Shape2D"));
        entity
            .components
            .push(crate::scene::Component::core("Rigidbody2D"));
        entity.components.push(crate::scene::Component::Script {
            path: "missing-behaviour.luau".into(),
            enabled: true,
            variables: Vec::new(),
        });
        let mut runtime = Runtime::new(root.clone());
        runtime.start_editor_scene(&scene)?;
        runtime.set_platform_window_state(1280.0, 720.0);
        runtime.set_editor_camera(None, Some(crate::renderer::Vec2 { x: 20.0, y: 30.0 }));
        let before = runtime
            .snapshot_entities()
            .into_iter()
            .find(|entity| entity.name == "Entity")
            .unwrap();
        runtime.update(1.0).map_err(mlua::Error::external)?;
        let after = runtime
            .snapshot_entities()
            .into_iter()
            .find(|entity| entity.name == "Entity")
            .unwrap();
        assert_eq!(
            (before.x, before.y),
            (after.x, after.y),
            "Edit must not step physics"
        );
        assert_eq!(
            after.components.len(),
            3,
            "pausing behaviour must preserve component reference indices"
        );
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        assert!(
            commands
                .iter()
                .any(|command| matches!(command, crate::renderer::DrawCommand::Triangle { .. })),
            "Shape2D must come from the normal runtime component"
        );
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_resolves_paths_from_project_root() -> mlua::Result<()> {
        use crate::scene::{Component, Scene};

        let root = temp_project_root("load_scene_project_root");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            r#"
                ecs.newEntity("StaleRootChild", ecs.root)
                ecs.newEntity("StaleOrphan", nil)
                ecs.loadScene("scene.neoscene")
            "#,
        )
        .map_err(mlua::Error::external)?;

        let mut scene = Scene::default();
        let entity_id = scene.entities[0].id;
        {
            let entity = scene.entity_mut(entity_id).expect("default entity");
            entity.name = "LoadedFromScene".into();
            entity.x = 24.0;
            entity.y = 36.0;
            entity.components.push(Component::core("Rect2D"));
        }
        scene
            .save(&root.join("scene.neoscene"))
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_entity: Table = ecs.get("root")?;
        let children: Table = root_entity.get("children")?;
        assert_eq!(children.raw_len(), 1);
        let loaded: Table = children.get(1)?;
        assert_eq!(loaded.get::<String>("name")?, "LoadedFromScene");
        assert_eq!(loaded.get::<f32>("x")?, 24.0);
        assert_eq!(loaded.get::<f32>("y")?, 36.0);
        assert_eq!(loaded.get::<Table>("components")?.raw_len(), 1);
        let names: Vec<String> = runtime
            .snapshot_entities()
            .into_iter()
            .map(|entity| entity.name)
            .collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"root".to_string()));
        assert!(names.contains(&"LoadedFromScene".to_string()));
        assert!(!names.contains(&"StaleRootChild".to_string()));
        assert!(!names.contains(&"StaleOrphan".to_string()));

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn delete_entity_runs_destroy_hooks_children_first_once() -> mlua::Result<()> {
        let root = temp_project_root("delete_entity_destroy_hooks");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            r#"
                order = {}
                local parent = ecs.newEntity("Parent", ecs.root)
                local child = ecs.newEntity("Child", parent)
                child:AddComponent({ destroy = function() table.insert(order, "child") end })
                parent:AddComponent({ onDestroy = function() table.insert(order, "parent-a") end })
                parent:AddComponent({ destroy = function(entity)
                    table.insert(order, "parent-b")
                    entity:delete() -- re-entrant delete must not run hooks again
                end })
                parent:delete()

                local outer = ecs.newEntity("Outer", ecs.root)
                local inner = ecs.newEntity("Inner", outer)
                inner:AddComponent({ destroy = function()
                    table.insert(order, "inner")
                    outer:delete() -- deleting an ancestor must not rerun this hook
                end })
                inner:delete()

                local failing = ecs.newEntity("Failing", ecs.root)
                failing:AddComponent({ destroy = function() error("hook failed") end })
                failing:AddComponent({ destroy = function() table.insert(order, "after-error") end })
                deleteOk, deleteError = pcall(function() failing:delete() end)
                deleteError = tostring(deleteError)
            "#,
        )
        .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        let order: Vec<String> = runtime
            .lua
            .globals()
            .get::<Table>("order")?
            .sequence_values()
            .collect::<mlua::Result<_>>()?;
        assert_eq!(
            order,
            ["child", "parent-b", "parent-a", "inner", "after-error"]
        );
        assert!(!runtime.lua.globals().get::<bool>("deleteOk")?);
        assert!(
            runtime
                .lua
                .globals()
                .get::<String>("deleteError")?
                .contains("hook failed")
        );
        let names: Vec<String> = runtime
            .snapshot_entities()
            .into_iter()
            .map(|entity| entity.name)
            .collect();
        assert_eq!(names, ["root"]);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_runs_destroy_hooks_of_replaced_entities() -> mlua::Result<()> {
        use crate::scene::Scene;

        let root = temp_project_root("load_scene_destroy_hooks");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            r#"
                destroyed = {}
                ecs.loadScene("first.neoscene")
                for _, entity in ecs.root.children do
                    entity:AddComponent({ destroy = function(e) table.insert(destroyed, e.name) end })
                end
                ecs.loadScene("second.neoscene")
            "#,
        )
        .map_err(mlua::Error::external)?;
        let mut first = Scene::default();
        let first_id = first.entities[0].id;
        first.entity_mut(first_id).expect("first").name = "FirstScene".into();
        first
            .save(&root.join("first.neoscene"))
            .map_err(mlua::Error::external)?;
        Scene::default()
            .save(&root.join("second.neoscene"))
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        let destroyed: Vec<String> = runtime
            .lua
            .globals()
            .get::<Table>("destroyed")?
            .sequence_values()
            .collect::<mlua::Result<_>>()?;
        assert_eq!(destroyed, ["FirstScene"]);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_replaces_existing_scene_entities() -> mlua::Result<()> {
        use crate::scene::Scene;

        let root = temp_project_root("load_scene_replaces_entities");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            r#"
                ecs.loadScene("first.neoscene")
                ecs.loadScene("second.neoscene")
            "#,
        )
        .map_err(mlua::Error::external)?;

        let mut first = Scene::default();
        let first_id = first.entities[0].id;
        first.entity_mut(first_id).expect("first").name = "FirstScene".into();
        let first_child = first.add_entity("FirstSceneChild", 1.0, 2.0).id;
        first.entity_mut(first_child).expect("child").parent = Some(first_id);
        first
            .save(&root.join("first.neoscene"))
            .map_err(mlua::Error::external)?;

        let mut second = Scene::default();
        let second_id = second.entities[0].id;
        second.entity_mut(second_id).expect("second").name = "SecondScene".into();
        second
            .save(&root.join("second.neoscene"))
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_entity: Table = ecs.get("root")?;
        let children: Table = root_entity.get("children")?;
        assert_eq!(children.raw_len(), 1);
        assert_eq!(
            children.get::<Table>(1)?.get::<String>("name")?,
            "SecondScene"
        );
        let names: Vec<String> = runtime
            .snapshot_entities()
            .into_iter()
            .map(|entity| entity.name)
            .collect();
        assert_eq!(names.len(), 2);
        assert!(names.contains(&"root".to_string()));
        assert!(names.contains(&"SecondScene".to_string()));
        assert!(!names.contains(&"FirstScene".to_string()));
        assert!(!names.contains(&"FirstSceneChild".to_string()));

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_loads_images_absent_from_exported_start_scene() -> mlua::Result<()> {
        use crate::scene::{Component, PropValue, Scene};

        // Regression: a scene loaded at runtime references images that the
        // exported start scene never wrote into `./images`. Here the project has
        // no `images.luau` at all, so the loaded scene must inline its own image
        // cache — otherwise `require("./images")` aborts the whole scene chunk
        // and none of its entities (images or sounds) appear.
        let root = temp_project_root("load_scene_images");
        std::fs::create_dir_all(root.join("assets")).map_err(mlua::Error::external)?;

        // A real 1x1 PNG so `assets.loadImage` succeeds.
        let png = {
            let mut image = image::RgbaImage::new(1, 1);
            image.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
            let mut bytes = Vec::new();
            image::DynamicImage::ImageRgba8(image)
                .write_to(
                    &mut std::io::Cursor::new(&mut bytes),
                    image::ImageOutputFormat::Png,
                )
                .map_err(mlua::Error::external)?;
            bytes
        };
        std::fs::write(root.join("assets/sprite.png"), png).map_err(mlua::Error::external)?;

        std::fs::write(root.join("main.luau"), r#"ecs.loadScene("level.neoscene")"#)
            .map_err(mlua::Error::external)?;

        let mut scene = Scene::default();
        let sprite_id = scene.entities[0].id;
        scene.entity_mut(sprite_id).expect("sprite").name = "ImageSprite".into();
        let mut sprite = Component::core("Sprite2D");
        if let Component::Core { props, .. } = &mut sprite {
            for prop in props.iter_mut() {
                if let PropValue::Image(path) = &mut prop.value {
                    *path = "assets/sprite.png".into();
                }
            }
        }
        scene
            .entity_mut(sprite_id)
            .expect("sprite")
            .components
            .push(sprite);
        scene
            .save(&root.join("level.neoscene"))
            .map_err(mlua::Error::external)?;

        // Before the fix this errored on `require("./images")`.
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let names: Vec<String> = runtime
            .snapshot_entities()
            .into_iter()
            .map(|entity| entity.name)
            .collect();
        assert!(names.contains(&"ImageSprite".to_string()));

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_still_reads_legacy_json_scene_files() -> mlua::Result<()> {
        use crate::scene::Scene;

        let root = temp_project_root("load_legacy_json_scene");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(root.join("main.luau"), "ecs.loadScene(\"scene.neoscene\")")
            .map_err(mlua::Error::external)?;

        let mut scene = Scene::default();
        scene.entities[0].name = "LegacyJsonScene".into();
        std::fs::write(
            root.join("scene.neoscene"),
            scene.to_json().map_err(mlua::Error::external)?,
        )
        .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_entity: Table = ecs.get("root")?;
        let loaded: Table = root_entity.get::<Table>("children")?.get(1)?;
        assert_eq!(loaded.get::<String>("name")?, "LegacyJsonScene");

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn load_scene_resolves_script_requires_from_project_root() -> mlua::Result<()> {
        use crate::scene::{Component, Scene};

        let root = temp_project_root("load_scene_script_require");
        std::fs::create_dir_all(root.join("levels")).map_err(mlua::Error::external)?;
        std::fs::create_dir_all(root.join("scripts")).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            "ecs.loadScene(\"levels/title.neoscene\")",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("scripts/SceneMarker.luau"),
            "return { __neolove_component = \"SceneMarker\", update = function() end }\n",
        )
        .map_err(mlua::Error::external)?;

        let mut scene = Scene::default();
        let entity_id = scene.entities[0].id;
        {
            let entity = scene.entity_mut(entity_id).expect("default entity");
            entity.name = "ScriptedSceneEntity".into();
            entity.components.push(Component::Script {
                path: "scripts/SceneMarker.luau".into(),
                enabled: true,
                variables: Vec::new(),
            });
        }
        scene
            .save(&root.join("levels/title.neoscene"))
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_entity: Table = ecs.get("root")?;
        let loaded: Table = root_entity.get::<Table>("children")?.get(1)?;
        let component: Table = loaded.get::<Table>("components")?.get(1)?;
        assert_eq!(loaded.get::<String>("name")?, "ScriptedSceneEntity");
        assert_eq!(
            component.get::<String>("__neolove_component")?,
            "SceneMarker"
        );

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn runtime_loads_and_instantiates_editor_neoprefab_files() -> mlua::Result<()> {
        use crate::scene::{
            AttachedValue, Component, ComponentReference, DictionaryEntry, Scene, VarKey, VarValue,
        };

        let (runtime, root) = start_test_runtime("load_neoprefab")?;
        let mut prefab_scene = Scene::default();
        let root_id = prefab_scene.entities[0].id;
        {
            let entity = prefab_scene.entity_mut(root_id).expect("prefab root");
            entity.name = "LoadedRoot".into();
            entity.x = 12.0;
            entity.y = 18.0;
            entity.size_x = 96.0;
            entity.size_y = 48.0;
            entity.position_pivot = "center".into();
            entity.pivot_x = Some(0.25);
            entity.pivot_y = Some(0.75);
            entity.rotation_pivot = "middle".into();
            entity.rotation_pivot_x = Some(0.6);
            entity.rotation_pivot_y = Some(0.4);
            entity.components.push(Component::core("Rect2D"));
        }
        let child_id = prefab_scene.add_entity("LoadedChild", 7.0, 9.0).id;
        prefab_scene
            .entity_mut(child_id)
            .expect("prefab child")
            .parent = Some(root_id);
        prefab_scene
            .entity_mut(root_id)
            .expect("prefab root")
            .values = vec![
            AttachedValue {
                name: "score".into(),
                value: VarValue::Number(42.0),
            },
            AttachedValue {
                name: "title".into(),
                value: VarValue::Text("Boss".into()),
            },
            AttachedValue {
                name: "childRef".into(),
                value: VarValue::Entity(Some(child_id)),
            },
            AttachedValue {
                name: "renderer".into(),
                value: VarValue::Component(Some(ComponentReference {
                    entity: root_id,
                    component: 0,
                })),
            },
            AttachedValue {
                name: "settings".into(),
                value: VarValue::Dictionary(vec![DictionaryEntry {
                    key: VarKey::Text("aggressive".into()),
                    value: VarValue::Bool(true),
                }]),
            },
        ];
        let json = serde_json::to_string_pretty(&prefab_scene.subtree(root_id))
            .map_err(mlua::Error::external)?;
        std::fs::write(root.join("enemy.neoprefab"), json).map_err(mlua::Error::external)?;

        let prefabs: Table = runtime.lua.globals().get("prefabs")?;
        let load: Function = prefabs.get("load")?;
        let template: Table = load.call("enemy.neoprefab")?;
        assert_eq!(template.get::<String>("name")?, "LoadedRoot");
        assert_eq!(template.get::<f64>("score")?, 42.0);
        assert_eq!(template.get::<String>("title")?, "Boss");
        assert_eq!(template.get::<String>("position_pivot")?, "center");
        assert_eq!(template.get::<f32>("pivot_x")?, 0.25);
        assert_eq!(template.get::<f32>("pivot_y")?, 0.75);
        assert_eq!(template.get::<String>("rotation_pivot")?, "middle");
        assert_eq!(template.get::<f32>("rotation_pivot_x")?, 0.6);
        assert_eq!(template.get::<f32>("rotation_pivot_y")?, 0.4);

        let instantiate: Function = prefabs.get("instantiate")?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let instance: Table = instantiate.call((template, ecs.get::<Table>("root")?))?;
        assert_eq!(instance.get::<String>("name")?, "LoadedRoot");
        assert_eq!(instance.get::<f32>("x")?, 12.0);
        assert_eq!(instance.get::<f32>("size_x")?, 96.0);
        assert_eq!(instance.get::<String>("position_pivot")?, "center");
        assert_eq!(instance.get::<f32>("pivot_x")?, 0.25);
        assert_eq!(instance.get::<f32>("pivot_y")?, 0.75);
        assert_eq!(instance.get::<String>("rotation_pivot")?, "middle");
        assert_eq!(instance.get::<f32>("rotation_pivot_x")?, 0.6);
        assert_eq!(instance.get::<f32>("rotation_pivot_y")?, 0.4);
        let children: Table = instance.get("children")?;
        let child: Table = children.get(1)?;
        assert_eq!(child.get::<String>("name")?, "LoadedChild");
        let components: Table = instance.get("components")?;
        assert_eq!(components.len()?, 1);
        let child_ref: Table = instance.get("childRef")?;
        assert_eq!(child_ref.to_pointer(), child.to_pointer());
        let renderer: Table = instance.get("renderer")?;
        assert_eq!(
            renderer.to_pointer(),
            components.get::<Table>(1)?.to_pointer()
        );
        let settings: Table = instance.get("settings")?;
        assert!(settings.get::<bool>("aggressive")?);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn neoprefab_with_font_list_and_sequence_assets_loads_and_runs() -> mlua::Result<()> {
        use crate::scene::{Component, PropValue, Scene};

        let (mut runtime, root) = start_test_runtime("load_neoprefab_assets")?;
        std::fs::create_dir_all(root.join("fonts")).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("fonts/label.ttf"),
            include_bytes!("editor/assets/OpenSans-Regular.ttf"),
        )
        .map_err(mlua::Error::external)?;

        let set_prop = |component: &mut Component, name: &str, value: PropValue| {
            let Component::Core { props, .. } = component else {
                panic!("core component");
            };
            props
                .iter_mut()
                .find(|prop| prop.name == name)
                .unwrap_or_else(|| panic!("missing prop {name}"))
                .value = value;
        };
        let mut label = Component::core("TextLabel");
        set_prop(
            &mut label,
            "font",
            PropValue::Font("fonts/label.ttf".into()),
        );
        set_prop(&mut label, "text", PropValue::Text("Hello".into()));
        let mut dropdown = Component::core("Dropdown");
        set_prop(
            &mut dropdown,
            "options",
            PropValue::StringList(vec!["Easy".into(), "Hard".into()]),
        );
        let particles = Component::core("ParticleSystem2D");

        let mut prefab_scene = Scene::default();
        let root_id = prefab_scene.entities[0].id;
        {
            let entity = prefab_scene.entity_mut(root_id).expect("prefab root");
            entity.size_x = 120.0;
            entity.size_y = 40.0;
            entity.components = vec![label, dropdown, particles];
        }
        let json =
            serde_json::to_string(&prefab_scene.subtree(root_id)).map_err(mlua::Error::external)?;
        std::fs::write(root.join("label.neoprefab"), json).map_err(mlua::Error::external)?;

        let prefabs: Table = runtime.lua.globals().get("prefabs")?;
        let template: Table = prefabs.get::<Function>("load")?.call("label.neoprefab")?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let instance: Table = prefabs
            .get::<Function>("instantiate")?
            .call((template, ecs.get::<Table>("root")?))?;
        let components: Table = instance.get("components")?;
        assert_eq!(components.len()?, 3);
        let label: Table = components.get(1)?;
        assert_eq!(label.get::<String>("font")?, "fonts/label.ttf");
        let dropdown: Table = components.get(2)?;
        let options: Table = dropdown.get("options")?;
        assert_eq!(options.get::<String>(2)?, "Hard");
        let particles: Table = components.get(3)?;
        let colors: Table = particles.get("color_sequence")?;
        assert!(colors.len()? >= 2);
        assert!(colors.get::<Table>(1)?.get::<Table>("color").is_ok());

        // A frame renders the label with the prefab's font without erroring.
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn runtime_loads_compressed_editor_neoprefab_files() -> mlua::Result<()> {
        use crate::scene::{self, Component, Scene};

        let (runtime, root) = start_test_runtime("load_binary_neoprefab")?;
        let mut prefab_scene = Scene::default();
        let root_id = prefab_scene.entities[0].id;
        {
            let entity = prefab_scene.entity_mut(root_id).expect("prefab root");
            entity.name = "CompressedRoot".into();
            entity.components.push(Component::core("Rect2D"));
        }
        let entities = prefab_scene.subtree(root_id);
        scene::save_prefab(&root.join("compressed.neoprefab"), &entities)
            .map_err(mlua::Error::external)?;

        let prefabs: Table = runtime.lua.globals().get("prefabs")?;
        let load: Function = prefabs.get("load")?;
        let template: Table = load.call("compressed.neoprefab")?;
        assert_eq!(template.get::<String>("name")?, "CompressedRoot");
        let components: Table = template.get("components")?;
        assert_eq!(components.len()?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn nested_script_loads_prefab_components_from_project_root() -> mlua::Result<()> {
        use crate::scene::{Component, PropValue, Scene, ScriptVar, VarControl, VarValue};

        let root = temp_project_root("nested_script_prefab_load");
        std::fs::create_dir_all(root.join("scripts")).map_err(mlua::Error::external)?;
        std::fs::create_dir_all(root.join("prefabs")).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            "LoadedTemplate = require(\"./scripts/BuildButtonSpawner\")\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("scripts/BuildButtonSpawner.luau"),
            "return prefab.load(\"prefabs/button.neoprefab\")\n",
        )
        .map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("scripts/HoverFX.luau"),
            r#"
                local Component = { icon = Inspector(IEntity), speed = Inspector(15) }
                function Component.awake(entity, self)
                    self.awakeCount = (self.awakeCount or 0) + 1
                    self.referenceReady = self.icon == nil or self.icon.parent == entity
                    self.speed = 999
                    AwakeOrder = AwakeOrder or {}
                    table.insert(AwakeOrder, entity.name)
                end
                function Component.update(_entity, _self, _dt) end
                return Component
            "#,
        )
        .map_err(mlua::Error::external)?;

        let mut scene = Scene::default();
        let button_id = scene.entities[0].id;
        scene.entity_mut(button_id).expect("button").name = "Button".into();
        let icon_id = scene.add_entity("Icon", 4.0, 5.0).id;
        scene.entity_mut(icon_id).expect("icon").parent = Some(button_id);
        scene
            .entity_mut(button_id)
            .expect("button")
            .components
            .push(Component::Script {
                path: "scripts/HoverFX.luau".into(),
                enabled: true,
                variables: vec![ScriptVar {
                    name: "icon".into(),
                    value: VarValue::Entity(Some(icon_id)),
                    control: VarControl::Field,
                }],
            });
        scene
            .entity_mut(icon_id)
            .expect("icon")
            .components
            .push(Component::Script {
                path: "scripts/HoverFX.luau".into(),
                enabled: true,
                variables: Vec::new(),
            });
        let mut scaler = Component::core("EntityScaler");
        let Component::Core { props, .. } = &mut scaler else {
            unreachable!();
        };
        props
            .iter_mut()
            .find(|prop| prop.name == "x_percent")
            .expect("x_percent")
            .value = PropValue::Number(0.75);
        scene
            .entity_mut(icon_id)
            .expect("icon")
            .components
            .push(scaler);
        let json = serde_json::to_string_pretty(&scene.subtree(button_id))
            .map_err(mlua::Error::external)?;
        std::fs::write(root.join("prefabs/button.neoprefab"), json)
            .map_err(mlua::Error::external)?;

        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;

        let template: Table = runtime.lua.globals().get("LoadedTemplate")?;
        let template_icon: Table = template.get::<Table>("children")?.get(1)?;
        let template_component: Table = template.get::<Table>("components")?.get(1)?;
        assert_eq!(template_component.get::<Table>("icon")?, template_icon);
        assert!(matches!(
            template_component.raw_get::<Value>("awakeCount")?,
            Value::Nil
        ));
        assert!(
            runtime
                .lua
                .globals()
                .get::<Option<Table>>("AwakeOrder")?
                .is_none()
        );

        let prefab: Table = runtime.lua.globals().get("prefab")?;
        let duplicate: Function = prefab.get("duplicate")?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let instance: Table = duplicate.call((template, ecs.get::<Table>("root")?))?;
        let instance_icon: Table = instance.get::<Table>("children")?.get(1)?;
        let instance_component: Table = instance.get::<Table>("components")?.get(1)?;
        assert_eq!(instance_component.get::<Table>("icon")?, instance_icon);
        assert_eq!(instance_component.get::<i64>("awakeCount")?, 1);
        assert!(instance_component.get::<bool>("referenceReady")?);
        assert_eq!(instance_component.get::<f32>("speed")?, 15.0);
        let icon_component: Table = instance_icon.get::<Table>("components")?.get(1)?;
        assert_eq!(icon_component.get::<i64>("awakeCount")?, 1);
        assert!(icon_component.get::<bool>("referenceReady")?);
        assert_eq!(icon_component.get::<f32>("speed")?, 15.0);
        let scaler: Table = instance_icon.get::<Table>("components")?.get(2)?;
        assert_eq!(scaler.get::<f32>("x_percent")?, 0.75);
        let awake_order: Table = runtime.lua.globals().get("AwakeOrder")?;
        assert_eq!(awake_order.get::<String>(1)?, "Button");
        assert_eq!(awake_order.get::<String>(2)?, "Icon");

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn get_entities_in_front_filters_point_and_z_and_sorts_frontmost_first() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("entities_in_front")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let transform: Table = runtime.lua.globals().get("transform")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let get_entities_in_front: Function = transform.get("GetEntitiesInFront")?;

        let back: Table =
            new_entity.call(("back".to_string(), None::<Table>, Some(10.0), Some(20.0)))?;
        back.set("size_x", 50.0)?;
        back.set("size_y", 40.0)?;
        back.set("z", 2.0)?;

        let front: Table =
            new_entity.call(("front".to_string(), None::<Table>, Some(20.0), Some(25.0)))?;
        front.set("size_x", 30.0)?;
        front.set("size_y", 30.0)?;
        front.set("z", 8.0)?;

        let outside: Table = new_entity.call((
            "outside".to_string(),
            None::<Table>,
            Some(200.0),
            Some(200.0),
        ))?;
        outside.set("size_x", 40.0)?;
        outside.set("size_y", 40.0)?;
        outside.set("z", 20.0)?;

        let matches: Table = get_entities_in_front.call((30.0f32, 30.0f32, None::<f64>))?;
        assert_eq!(matches.raw_len(), 2);
        assert_eq!(matches.raw_get::<Table>(1)?.get::<String>("name")?, "front");
        assert_eq!(matches.raw_get::<Table>(2)?.get::<String>("name")?, "back");

        let filtered: Table = get_entities_in_front.call((30.0f32, 30.0f32, Some(8.0f64)))?;
        assert_eq!(filtered.raw_len(), 1);
        assert_eq!(
            filtered.raw_get::<Table>(1)?.get::<String>("name")?,
            "front"
        );

        let empty: Table = get_entities_in_front.call((30.0f32, 30.0f32, Some(9.0f64)))?;
        assert_eq!(empty.raw_len(), 0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn spritebox_uses_opaque_sprite_pixels_for_hit_testing() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("spritebox_hit_testing")?;

        let mut sprite = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 0]));
        for y in 1..=2 {
            for x in 1..=2 {
                sprite.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let image = runtime
            .lua
            .create_userdata(crate::assets::ImageHandle::from_rgba_image(sprite))?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let core: Table = runtime.lua.globals().get("core")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let add_component: Function = ecs.get("addComponent")?;
        let sprite_proto: Table = core.get("Sprite2D")?;
        let spritebox_proto: Table = core.get("Spritebox2D")?;

        let first: Table =
            new_entity.call(("first".to_string(), None::<Table>, Some(10.0), Some(10.0)))?;
        first.set("size_x", 40.0)?;
        first.set("size_y", 40.0)?;
        let first_sprite: Table = add_component.call((first.clone(), sprite_proto.clone()))?;
        first_sprite.set("image", image.clone())?;
        let first_box: Table = add_component.call((first.clone(), spritebox_proto.clone()))?;
        let compute: Function = first_box.get("ComputeSpritebox")?;
        assert!(compute.call::<bool>(first_box.clone())?);
        assert_eq!(first_box.get::<usize>("rect_count")?, 1);

        let is_inside: Function = first_box.get("IsInside")?;
        assert!(is_inside.call::<bool>((first_box.clone(), 25.0f32, 25.0f32))?);
        assert!(!is_inside.call::<bool>((first_box.clone(), 12.0f32, 12.0f32))?);

        let second: Table =
            new_entity.call(("second".to_string(), None::<Table>, Some(25.0), Some(10.0)))?;
        second.set("size_x", 40.0)?;
        second.set("size_y", 40.0)?;
        let second_sprite: Table = add_component.call((second.clone(), sprite_proto))?;
        second_sprite.set("image", image)?;
        let second_box: Table = add_component.call((second.clone(), spritebox_proto))?;
        let compute_second: Function = second_box.get("ComputeSpritebox")?;
        assert!(compute_second.call::<bool>(second_box.clone())?);

        let intersects: Function = first_box.get("IsIntersecting")?;
        assert!(intersects.call::<bool>((first_box.clone(), second.clone()))?);
        assert!(intersects.call::<bool>((first_box.clone(), second_box.clone()))?);

        second.set("x", 60.0)?;
        assert!(!intersects.call::<bool>((first_box, second))?);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn nine_slice_sprite_queues_slice_images() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("nine_slice_sprite")?;

        let sprite = image::RgbaImage::from_pixel(3, 3, image::Rgba([255, 255, 255, 255]));
        let image = runtime
            .lua
            .create_userdata(crate::assets::ImageHandle::from_rgba_image(sprite))?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let core: Table = runtime.lua.globals().get("core")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let add_component: Function = ecs.get("addComponent")?;
        let entity: Table =
            new_entity.call(("panel".to_string(), None::<Table>, Some(0.0), Some(0.0)))?;
        entity.set("size_x", 30.0)?;
        entity.set("size_y", 30.0)?;
        let nine_slice_proto: Table = core.get("NineSliceSprite2D")?;
        let nine_slice: Table = add_component.call((entity, nine_slice_proto))?;
        nine_slice.set("image", image)?;
        nine_slice.set("slice_left", 1.0)?;
        nine_slice.set("slice_right", 1.0)?;
        nine_slice.set("slice_top", 1.0)?;
        nine_slice.set("slice_bottom", 1.0)?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        let image_commands = commands
            .iter()
            .filter(|command| matches!(command, crate::renderer::DrawCommand::Image { .. }))
            .count();
        assert_eq!(image_commands, 9);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn sprite_sheet_queues_the_selected_atlas_frame() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("sprite_sheet_frame")?;
        let pixels = image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 255, 255, 255]));
        let image = runtime
            .lua
            .create_userdata(crate::assets::ImageHandle::from_rgba_image(pixels))?;
        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let core: Table = runtime.lua.globals().get("core")?;
        let entity: Table = ecs.get::<Function>("newEntity")?.call((
            "sheet".to_string(),
            None::<Table>,
            Some(0.0),
            Some(0.0),
        ))?;
        entity.set("size_x", 16.0)?;
        entity.set("size_y", 16.0)?;
        let sheet: Table = ecs
            .get::<Function>("addComponent")?
            .call((entity, core.get::<Table>("SpriteSheet2D")?))?;
        sheet.set("image", image)?;
        sheet.set("frame_width", 2.0)?;
        sheet.set("frame_height", 2.0)?;
        sheet.set("frame", 5)?;
        sheet.set("playing", false)?;

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        let source = commands.iter().find_map(|command| match command {
            crate::renderer::DrawCommand::Image {
                source: Some(source),
                ..
            } => Some(*source),
            _ => None,
        });
        let source = source.expect("sprite sheet should queue a source rectangle");
        assert_close(source.x, 2.0);
        assert_close(source.y, 2.0);
        assert_close(source.w, 2.0);
        assert_close(source.h, 2.0);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn set_window_table_uses_cached_root_table_when_entity_root_key_is_invalid() -> mlua::Result<()>
    {
        let (mut runtime, root) = start_test_runtime("window_root_registry_recovery")?;

        let foreign_lua = Lua::new();
        let foreign_table = foreign_lua.create_table()?;
        let foreign_key = foreign_lua.create_registry_value(foreign_table)?;
        runtime
            .entities
            .borrow_mut()
            .get_mut(&0)
            .expect("root entity should exist")
            .luau_key = foreign_key;

        runtime.set_platform_window_state(320.0, 240.0);
        runtime.set_window_table()?;
        runtime.set_platform_window_state(640.0, 360.0);
        runtime.set_window_table()?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let root_table: Table = ecs.get("root")?;
        assert_eq!(root_table.get::<f32>("size_x")?, 640.0);
        assert_eq!(root_table.get::<f32>("size_y")?, 360.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn entity_listener_dispatches_and_disconnects() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("entity_listener")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let entity: Table =
            new_entity.call(("button".to_string(), None::<Table>, Some(20.0), Some(30.0)))?;
        entity.set("size_x", 120.0)?;
        entity.set("size_y", 80.0)?;

        let call_count = Rc::new(RefCell::new(0usize));
        let last_kind = Rc::new(RefCell::new(String::new()));
        let count_writer = call_count.clone();
        let kind_writer = last_kind.clone();
        let callback =
            runtime
                .lua
                .create_function(move |_lua, (_entity, event): (Table, Table)| {
                    *count_writer.borrow_mut() += 1;
                    *kind_writer.borrow_mut() = event.get::<String>("kind")?;
                    Ok(())
                })?;

        let listen: Function = entity.get("listen")?;
        let connection: Table = listen.call((entity.clone(), "leftClick".to_string(), callback))?;

        runtime.set_platform_mouse_state(40.0, 50.0);
        {
            let mut platform = runtime
                .platform
                .lock()
                .expect("platform mutex should not be poisoned during test");
            platform
                .input_mut()
                .mouse_pressed
                .insert("left".to_string());
        }

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(*call_count.borrow(), 1);
        assert_eq!(last_kind.borrow().as_str(), "leftClick");

        let disconnect: Function = connection.get("Disconnect")?;
        let disconnected: bool = disconnect.call(connection.clone())?;
        assert!(disconnected);

        {
            let mut platform = runtime
                .platform
                .lock()
                .expect("platform mutex should not be poisoned during test");
            platform.begin_frame();
            platform
                .input_mut()
                .mouse_pressed
                .insert("left".to_string());
        }

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(*call_count.borrow(), 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn clip_children_limits_drawing_and_pointer_hits() -> mlua::Result<()> {
        let root = temp_project_root("clip_children");
        std::fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        std::fs::write(
            root.join("main.luau"),
            r#"
            panel = ecs.newEntity("panel", ecs.root, 10, 10)
            panel.size_x, panel.size_y, panel.clip_children = 100, 50, true
            panel:AddComponent(core.Rect2D)
            child = ecs.newEntity("child", panel, 80, 0)
            child.size_x, child.size_y = 60, 20
            child:AddComponent(core.Rect2D)
            "#,
        )
        .map_err(mlua::Error::external)?;
        let mut runtime = Runtime::new(root.clone());
        runtime.start()?;
        runtime.update(0.0).map_err(mlua::Error::external)?;
        let commands = crate::renderer::drain_commands(&runtime.render_state())
            .map_err(mlua::Error::external)?;
        let clips = commands
            .iter()
            .map(|command| match command {
                crate::renderer::DrawCommand::Clip(clip) => clip.map(|c| [c.x, c.y, c.w, c.h]),
                _ => Some([-1.0; 4]),
            })
            .collect::<Vec<_>>();
        assert_eq!(
            clips,
            [
                Some([-1.0; 4]),
                Some([10.0, 10.0, 100.0, 50.0]),
                Some([-1.0; 4]),
                None
            ]
        );
        let child: Table = runtime.lua.globals().get("child")?;
        assert!(point_hits_entity(&child, 100.0, 15.0)?);
        assert!(!point_hits_entity(&child, 130.0, 15.0)?);
        drop(runtime);
        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn entity_listener_hit_test_and_local_pointer_follow_rotation() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("rotated_entity_listener")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let entity: Table = new_entity.call((
            "rotated button".to_string(),
            None::<Table>,
            Some(200.0),
            Some(100.0),
        ))?;
        entity.set("size_x", 120.0)?;
        entity.set("size_y", 80.0)?;
        entity.set("rotation", std::f32::consts::FRAC_PI_2)?;

        let received_local = Rc::new(RefCell::new(None::<(f32, f32)>));
        let received_local_writer = received_local.clone();
        let callback =
            runtime
                .lua
                .create_function(move |_lua, (_entity, event): (Table, Table)| {
                    *received_local_writer.borrow_mut() =
                        Some((event.get::<f32>("localX")?, event.get::<f32>("localY")?));
                    Ok(())
                })?;
        let listen: Function = entity.get("listen")?;
        let _connection: Table =
            listen.call((entity.clone(), "leftClick".to_string(), callback))?;

        // This is inside the visibly rotated entity (local 50, 40), but lies
        // left of the entity's original axis-aligned x range.
        runtime.set_platform_mouse_state(160.0, 150.0);
        runtime
            .platform
            .lock()
            .expect("platform mutex should not be poisoned during test")
            .input_mut()
            .mouse_pressed
            .insert("left".to_string());

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        let (local_x, local_y) = received_local
            .borrow()
            .expect("rotated listener should receive the click");
        assert_close(local_x, 50.0);
        assert_close(local_y, 40.0);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn entity_listener_dispatches_mouse_entered_and_exited_edges() -> mlua::Result<()> {
        let (mut runtime, root) = start_test_runtime("entity_listener_hover")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let entity: Table =
            new_entity.call(("button".to_string(), None::<Table>, Some(20.0), Some(30.0)))?;
        entity.set("size_x", 120.0)?;
        entity.set("size_y", 80.0)?;

        let seen = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen_writer = seen.clone();
        let callback =
            runtime
                .lua
                .create_function(move |_lua, (_entity, event): (Table, Table)| {
                    seen_writer.borrow_mut().push(event.get::<String>("kind")?);
                    Ok(())
                })?;

        let listen: Function = entity.get("listen")?;
        let _entered: Table =
            listen.call((entity.clone(), "MouseEntered".to_string(), callback.clone()))?;
        let _exited: Table = listen.call((entity.clone(), "MouseExited".to_string(), callback))?;

        runtime.set_platform_mouse_state(0.0, 0.0);
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert!(seen.borrow().is_empty());

        runtime.set_platform_mouse_state(40.0, 50.0);
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(seen.borrow().as_slice(), ["mouseEntered"]);

        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(seen.borrow().as_slice(), ["mouseEntered"]);

        runtime.set_platform_mouse_state(200.0, 200.0);
        runtime.update(1.0 / 60.0).map_err(mlua::Error::external)?;
        assert_eq!(seen.borrow().as_slice(), ["mouseEntered", "mouseExited"]);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn entity_and_component_tables_expose_instance_methods() -> mlua::Result<()> {
        let (runtime, root) = start_test_runtime("entity_methods")?;

        let ecs: Table = runtime.lua.globals().get("ecs")?;
        let new_entity: Function = ecs.get("newEntity")?;
        let parent: Table =
            new_entity.call(("parent".to_string(), None::<Table>, Some(0.0), Some(0.0)))?;
        let child: Table = new_entity.call((
            "child".to_string(),
            Some(parent.clone()),
            Some(12.0),
            Some(18.0),
        ))?;

        let find_first_child: Function = parent.get("FindFirstChild")?;
        let found: Option<Table> = find_first_child.call((parent.clone(), "child".to_string()))?;
        assert!(found.is_some());

        let component = runtime.lua.create_table()?;
        component.set("__neolove_component", "TestComponent")?;
        component.set(
            "awake",
            runtime
                .lua
                .create_function(|_lua, (_entity, _component): (Table, Table)| Ok(()))?,
        )?;
        component.set(
            "update",
            runtime
                .lua
                .create_function(|_lua, (_entity, _component, _dt): (Table, Table, f32)| Ok(()))?,
        )?;

        let add_component: Function = child.get("AddComponent")?;
        let instance: Table = add_component.call((child.clone(), Value::Table(component)))?;
        assert!(instance.get::<Function>("Remove").is_ok());

        let remove: Function = instance.get("Remove")?;
        let removed: bool = remove.call(instance.clone())?;
        assert!(removed);
        let components: Table = child.get("components")?;
        assert_eq!(components.len()?, 0);

        let duplicate: Function = child.get("Duplicate")?;
        let copy: Table = duplicate.call((child.clone(), None::<Table>))?;
        let copy_parent: Option<Table> = copy.get("parent")?;
        assert_eq!(
            copy_parent
                .ok_or_else(|| mlua::Error::external("duplicate has no parent"))?
                .to_pointer(),
            parent.to_pointer()
        );

        let delete: Function = child.get("Delete")?;
        delete.call::<()>(child.clone())?;
        let children: Table = parent.get("children")?;
        assert_eq!(children.len()?, 1);

        std::fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }
}
