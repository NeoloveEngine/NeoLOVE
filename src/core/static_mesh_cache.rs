//! Reuses the draw command of a MeshRenderer3D whose fields did not change.
//!
//! Scripts write component and entity fields directly, so nothing announces a
//! change and every field must be compared every frame. Reading fields through
//! the Lua API costs a call each, so a small Luau function compares a block of
//! components with copies of their fields and reports what it found. Only
//! components that differ go through [`prepare_static_mesh_renderer_3d`].
use super::component_scan::ComponentRecord;
use super::{MANAGED_MESH_INPUTS, StaticMeshRenderer3DUpdate, prepare_static_mesh_renderer_3d};
use crate::hierarchy::{EntityMap, IdHasher};
use crate::render3d::{Camera3D, Mat4, Mesh3DCommand, Vec3};
use crate::renderer::DrawCommand;
use crate::window::{GlobalTransform3D, compose_transform_3d, get_global_transform_3d_cached};
use mlua::{Buffer, Function, Lua, Table, Value};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

/// Component fields that can change the command, besides [`MANAGED_MESH_INPUTS`],
/// `color` and `materials`, whose contents are compared too.
const COMPONENT_FIELDS: [&str; 25] = [
    // What makes it a mesh renderer; see `ComponentScanner::scan`.
    "update",
    "NEOLOVE_RENDERING",
    "NEOLOVE_CAMERA",
    "__mesh_source",
    "__managed_mesh_fingerprint",
    "__mesh_animation_clip",
    "__active_mesh_animation",
    "__mesh_animation_play_requested",
    "__mesh_identity",
    "animation_playing",
    "visible",
    "enabled",
    "animation",
    "mesh",
    "texture",
    "normal_texture",
    "shader",
    "surface_shader",
    "filter",
    "material",
    "metallic",
    "roughness",
    "double_sided",
    "casts_shadows",
    "receives_shadows",
];

/// Entity transform fields, in the order [`compose_transform_3d`] takes them.
const TRANSFORM_FIELDS: [&str; 9] = [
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

/// Components compared per call.
const BLOCK: usize = 32;
/// Bytes reported per component: a status, then the transform fields.
const REPORT: usize = 4 * (1 + TRANSFORM_FIELDS.len());

/// The comparison. `@NAME@` parts are filled in by [`checker_source`].
///
/// Metatables are checked before any other field: reading one of a table with
/// a metatable could run a script.
const CHECKER: &str = r#"
local entities, components, saved = {}, {}, {}

local function check(order: buffer, report: buffer, count: number)
    for position = 0, count - 1 do
        local slot = buffer.readu32(order, position * 4)
        local entity, component, copy = entities[slot], components[slot], saved[slot]
        local status = 2
        if getmetatable(entity) == nil and getmetatable(component) == nil then
            local list, color, materials = entity.components, component.color, component.materials
            if list == copy[1] and #list == copy[2] and list[copy[3]] == component
                and entity.parent == copy[4] and entity.screen_space == copy[5]
                and color == copy[6] and materials == copy[7]
                and (color == nil or getmetatable(color) == nil
                    and color.r == copy[8] and color.g == copy[9]
                    and color.b == copy[10] and color.a == copy[11])
                @SAME_FIELDS@
            then
                status = 0
                if copy[2] > 1 then
                    for _, sibling in list do
                        local name = sibling.__neolove_component
                        if name == "LODGroup3D" or name == "Visibility3D" or name == "RenderLayer3D" then
                            status = 2
                        end
                    end
                end
                if materials ~= nil then
                    local slots = copy[12]
                    if #materials ~= #slots then
                        status = 2
                    end
                    for index, material in materials do
                        if material ~= slots[index] then
                            status = 2
                        end
                    end
                end
                if status == 0 then
                    local @TRANSFORM_LOCALS@ = @TRANSFORM_READS@
                    if @MOVED@ then
                        if @TRANSFORM_IS_NUMERIC@ then
                            status = 1
                            @STORE_TRANSFORM@
                        else
                            status = 2
                        end
                    end
                end
            end
        end
        buffer.writef32(report, position * @REPORT@, status)
    end
end

-- Copy the fields `check` compares. False if they can't be compared.
local function capture(slot, entity, component, report: buffer)
    if getmetatable(entity) ~= nil or getmetatable(component) ~= nil then
        return false
    end
    local list, color, materials = entity.components, component.color, component.materials
    if type(list) ~= "table" or getmetatable(list) ~= nil or entity.screen_space
        or (color ~= nil and (type(color) ~= "table" or getmetatable(color) ~= nil))
        or (materials ~= nil and (type(materials) ~= "table" or getmetatable(materials) ~= nil))
    then
        return false
    end
    local index = table.find(list, component)
    if index == nil then
        return false
    end
    for _, sibling in list do
        local name = sibling.__neolove_component
        if name == "LODGroup3D" or name == "Visibility3D" or name == "RenderLayer3D" then
            return false
        end
    end
    local @TRANSFORM_LOCALS@ = @TRANSFORM_READS@
    if not (@TRANSFORM_IS_NUMERIC@) then
        return false
    end
    local r, g, b, a
    if color ~= nil then
        r, g, b, a = color.r, color.g, color.b, color.a
    end
    local copy = {
        list, #list, index, entity.parent, entity.screen_space, color, materials, r, g, b, a,
        if materials ~= nil then table.clone(materials) else false,
        @TRANSFORM_LOCALS@,
        @FIELD_READS@
    }
    local position = 0
    @STORE_TRANSFORM@
    entities[slot], components[slot], saved[slot] = entity, component, copy
    return true
end

local function release(slot)
    entities[slot], components[slot], saved[slot] = nil, nil, nil
end

return check, capture, release
"#;

/// Entries of a copy before the transform and component fields.
const COPY_HEADER: usize = 12;

fn checker_source() -> String {
    let join = |parts: Vec<String>, separator: &str| parts.join(separator);
    let transform = || TRANSFORM_FIELDS.iter().enumerate();
    let slot = |index: usize| COPY_HEADER + 1 + index;
    let fields: Vec<&str> = COMPONENT_FIELDS
        .iter()
        .chain(&MANAGED_MESH_INPUTS)
        .copied()
        .collect();
    let store = transform().map(|(index, _)| {
        // Missing fields use the defaults of `finite_entity_number`.
        let default = if index >= 6 { 1 } else { 0 };
        format!(
            "copy[{}] = t{index} buffer.writef32(report, position * {REPORT} + {}, t{index} or {default})",
            slot(index),
            4 * (index + 1),
        )
    });
    CHECKER
        .replace("@REPORT@", &REPORT.to_string())
        .replace(
            "@TRANSFORM_LOCALS@",
            &join(
                transform().map(|(index, _)| format!("t{index}")).collect(),
                ", ",
            ),
        )
        .replace(
            "@TRANSFORM_READS@",
            &join(
                transform()
                    .map(|(_, name)| format!("entity.{name}"))
                    .collect(),
                ", ",
            ),
        )
        .replace(
            "@MOVED@",
            &join(
                transform()
                    .map(|(index, _)| format!("t{index} ~= copy[{}]", slot(index)))
                    .collect(),
                " or ",
            ),
        )
        .replace(
            "@TRANSFORM_IS_NUMERIC@",
            &join(
                transform()
                    .map(|(index, _)| format!("(t{index} == nil or type(t{index}) == \"number\")"))
                    .collect(),
                " and ",
            ),
        )
        .replace("@STORE_TRANSFORM@", &join(store.collect(), "\n"))
        .replace(
            "@FIELD_READS@",
            &join(
                fields
                    .iter()
                    .map(|name| format!("component.{name}"))
                    .collect(),
                ", ",
            ),
        )
        .replace(
            "@SAME_FIELDS@",
            &join(
                fields
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        format!(
                            "and component.{name} == copy[{}]",
                            slot(TRANSFORM_FIELDS.len() + index)
                        )
                    })
                    .collect(),
                "\n",
            ),
        )
}

struct Checker {
    check: Function,
    capture: Function,
    release: Function,
    order: Buffer,
    report: Buffer,
}

impl Checker {
    fn new(lua: &Lua) -> mlua::Result<Self> {
        let (check, capture, release) =
            crate::entity_placement::load(lua, "=static_mesh_cache", &checker_source())?.call(())?;
        Ok(Self {
            check,
            capture,
            release,
            order: lua.create_buffer([0; BLOCK * 4])?,
            report: lua.create_buffer([0; BLOCK * REPORT])?,
        })
    }
}

/// Transform fields of one component in a report.
fn reported_transform(report: &[u8]) -> [f32; 9] {
    std::array::from_fn(|index| {
        let at = 4 * (index + 1);
        let value = f32::from_ne_bytes(report[at..at + 4].try_into().expect("four bytes"));
        match value.is_finite() {
            true => value,
            false if index >= 6 => 1.0,
            false => 0.0,
        }
    })
}

struct Entry {
    /// Address of the component table. The checker keeps it and the entity's
    /// table alive, so no other table can take either address meanwhile.
    address: usize,
    entity: usize,
    entity_address: usize,
    parent: usize,
    /// `None` if nothing is drawn, for example while `visible` is false.
    command: Option<Mesh3DCommand>,
    mesh_revision: u64,
    normal_texture: Option<crate::assets::ImageHandle>,
    /// Stretching a capsule rebuilds its round ends.
    capsule: bool,
    /// Transform inputs of `command.model`, and whether it is up to date.
    local: [f32; 9],
    placed: bool,
    inherited: Option<Ancestors>,
    seen: u64,
}

/// What an entity gets from its parents.
#[derive(Clone, Copy)]
struct Ancestors {
    transform: GlobalTransform3D,
    visible: bool,
}

type AddressMap<V> = HashMap<usize, V, BuildHasherDefault<IdHasher>>;

#[derive(Default)]
pub(crate) struct StaticMeshCache {
    checker: Option<Checker>,
    entries: Vec<Option<Entry>>,
    free: Vec<u32>,
    /// Entries by component address.
    slots: AddressMap<u32>,
    /// `None` marks ancestors that need the general path.
    ancestors: AddressMap<Option<Ancestors>>,
    transforms: HashMap<usize, GlobalTransform3D>,
    camera: Option<(Camera3D, Mat4)>,
    /// Whether components compared ahead of time can be drawn as they are.
    compared: std::collections::VecDeque<(usize, bool)>,
    frame: u64,
    seen: usize,
}

impl StaticMeshCache {
    pub(crate) fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.seen = 0;
        self.scripts_ran();
    }

    /// Forget what a script callback may have changed.
    pub(crate) fn scripts_ran(&mut self) {
        self.camera = None;
        self.ancestors.clear();
        self.transforms.clear();
        self.compared.clear();
    }

    /// Whether this component was drawn last frame.
    pub(crate) fn knows(&self, address: usize) -> bool {
        self.slots.contains_key(&address)
    }

    /// Drop components that no longer render.
    pub(crate) fn end_frame(&mut self) -> mlua::Result<()> {
        if self.slots.len() > self.seen {
            for slot in 0..self.entries.len() {
                if self.entries[slot]
                    .as_ref()
                    .is_some_and(|entry| entry.seen != self.frame)
                {
                    self.release(slot as u32)?;
                }
            }
        }
        Ok(())
    }

    fn release(&mut self, slot: u32) -> mlua::Result<()> {
        if let Some(entry) = self.entries[slot as usize].take() {
            self.slots.remove(&entry.address);
            self.free.push(slot);
            if let Some(checker) = &self.checker {
                checker.release.call::<()>(slot + 1)?;
            }
        }
        Ok(())
    }

    /// Queue the commands of as many leading `records` as are unchanged since
    /// the last frame. Returns how many; the next one needs [`Self::prepare`].
    pub(crate) fn queue_unchanged(
        &mut self,
        lua: &Lua,
        entities: &EntityMap,
        records: &[ComponentRecord],
        camera: impl FnOnce() -> Result<Camera3D, String>,
        aspect: f32,
        commands: &mut Vec<DrawCommand>,
    ) -> mlua::Result<usize> {
        let (camera, view_projection) = self.camera(camera, aspect)?;
        // Entities without RenderLayer3D are on layer 1.
        let layer_visible = camera.render_mask & 1 != 0;
        for (handled, record) in records.iter().enumerate() {
            if self
                .compared
                .front()
                .is_none_or(|(address, _)| *address != record.address)
            {
                self.compare(lua, &records[handled..])?;
            }
            let Some((_, true)) = self.compared.pop_front() else {
                return Ok(handled);
            };
            let slot = self.slots[&record.address] as usize;
            let entry = self.entries[slot]
                .as_ref()
                .expect("a compared component has an entry");
            let ancestors = match entry.parent {
                0 => None,
                parent => match self.ancestors.get(&parent) {
                    Some(ancestors) => Some(*ancestors),
                    None => {
                        let Some(entity) = entities.get(&record.entity) else {
                            return Ok(handled);
                        };
                        let entity: Table = lua.registry_value(&entity.luau_key)?;
                        Some(self.inherit(lua, parent, &entity)?)
                    }
                },
            };
            let ancestors = match ancestors {
                // An ancestor needs the general path.
                Some(None) => return Ok(handled),
                Some(ancestors) => ancestors,
                None => None,
            };
            let entry = self.entries[slot]
                .as_mut()
                .expect("a compared component has an entry");
            if !entry.refresh(ancestors) {
                return Ok(handled);
            }
            if entry.seen != self.frame {
                entry.seen = self.frame;
                self.seen += 1;
            }
            if layer_visible && let Some(command) = &mut entry.command {
                command.view_projection = view_projection;
                command.camera_position = camera.position;
                commands.push(DrawCommand::Mesh3D(command.clone()));
            }
        }
        Ok(records.len())
    }

    /// Compare the leading `records` with their saved fields.
    fn compare(&mut self, lua: &Lua, records: &[ComponentRecord]) -> mlua::Result<()> {
        if self.checker.is_none() {
            self.checker = Some(Checker::new(lua)?);
        }
        let checker = self.checker.as_ref().expect("the checker was just created");
        self.compared.clear();
        let mut block = [0u32; BLOCK];
        let mut count = 0;
        for record in records.iter().take(BLOCK) {
            let Some(&slot) = self.slots.get(&record.address) else {
                break;
            };
            let entry = self.entries[slot as usize]
                .as_ref()
                .expect("a listed slot is filled");
            if entry.entity != record.entity {
                break;
            }
            // SAFETY: the checker holds both tables while the entry exists.
            unsafe {
                prefetch_table(entry.address);
                prefetch_table(entry.entity_address);
            }
            block[count] = slot;
            count += 1;
        }
        let Some(first) = records.first() else {
            return Ok(());
        };
        if count == 0 {
            self.compared.push_back((first.address, false));
            return Ok(());
        }
        let mut order = [0u8; BLOCK * 4];
        for (bytes, slot) in order.chunks_exact_mut(4).zip(&block[..count]) {
            bytes.copy_from_slice(&(slot + 1).to_ne_bytes());
        }
        checker.order.write_bytes(0, &order);
        checker
            .check
            .call::<()>((&checker.order, &checker.report, count))?;
        let report = checker.report.read_bytes::<{ BLOCK * REPORT }>(0);
        for ((report, &slot), record) in report
            .chunks_exact(REPORT)
            .zip(&block[..count])
            .zip(records)
        {
            let status = f32::from_ne_bytes(report[..4].try_into().expect("four bytes"));
            let entry = self.entries[slot as usize]
                .as_mut()
                .expect("a listed slot is filled");
            if status == 1.0 {
                entry.local = reported_transform(report);
                entry.placed = false;
            }
            self.compared.push_back((record.address, status != 2.0));
        }
        Ok(())
    }

    fn camera(
        &mut self,
        camera: impl FnOnce() -> Result<Camera3D, String>,
        aspect: f32,
    ) -> mlua::Result<(Camera3D, Mat4)> {
        if let Some(camera) = self.camera {
            return Ok(camera);
        }
        let camera = camera().map_err(mlua::Error::external)?;
        Ok(*self.camera.insert((camera, camera.view_projection(aspect))))
    }

    /// What `entity` gets from the parent at this address, or `None` when only
    /// the general path can tell.
    fn inherit(
        &mut self,
        lua: &Lua,
        address: usize,
        entity: &Table,
    ) -> mlua::Result<Option<Ancestors>> {
        if let Some(ancestors) = self.ancestors.get(&address) {
            return Ok(*ancestors);
        }
        let parent = entity.get::<Option<Table>>("parent")?;
        let ancestors = match parent.filter(|parent| parent.to_pointer() as usize == address) {
            Some(parent) if !crate::window::entity_screen_space(&parent) => Some(Ancestors {
                visible: super::effective_visibility_3d(&parent)?,
                transform: get_global_transform_3d_cached(lua, &parent, &mut self.transforms)?,
            }),
            _ => None,
        };
        self.ancestors.insert(address, ancestors);
        Ok(ancestors)
    }

    /// Prepare a component on the general path and remember the result.
    pub(crate) fn prepare(
        &mut self,
        lua: &Lua,
        component: &Table,
        entity: &Table,
        id: usize,
        camera: impl FnOnce() -> Result<Camera3D, String>,
        aspect: f32,
    ) -> mlua::Result<StaticMeshRenderer3DUpdate> {
        let (camera, _) = self.camera(camera, aspect)?;
        let update = prepare_static_mesh_renderer_3d(
            lua,
            component,
            Some(entity),
            || get_global_transform_3d_cached(lua, entity, &mut self.transforms),
            camera,
            aspect,
        )?;
        let command = match &update {
            StaticMeshRenderer3DUpdate::Handled(None) => None,
            StaticMeshRenderer3DUpdate::Handled(Some(DrawCommand::Mesh3D(command))) => {
                Some(command)
            }
            _ => return Ok(update),
        };
        // Without layer 1 in view nothing is prepared, so there is nothing to
        // remember. The general path is quick to find that out.
        if camera.render_mask & 1 == 0 {
            return Ok(update);
        }
        if self.checker.is_none() {
            self.checker = Some(Checker::new(lua)?);
        }
        let address = component.to_pointer() as usize;
        let slot = match self.slots.get(&address) {
            Some(slot) => *slot,
            None => match self.free.pop() {
                Some(slot) => slot,
                None => {
                    self.entries.push(None);
                    self.entries.len() as u32 - 1
                }
            },
        };
        let checker = self.checker.as_ref().expect("the checker was just created");
        let captured =
            checker
                .capture
                .call::<bool>((slot + 1, entity, component, &checker.report))?;
        let parent = match entity.raw_get::<Value>("parent") {
            Ok(Value::Table(parent)) => Some(parent.to_pointer() as usize),
            Ok(Value::Nil) => Some(0),
            _ => None,
        };
        let (true, Some(parent)) = (captured, parent) else {
            if self.entries[slot as usize].is_some() {
                self.release(slot)?;
            } else {
                self.free.push(slot);
            }
            return Ok(update);
        };
        let local = reported_transform(&checker.report.read_bytes::<REPORT>(0));
        let inherited = if parent == 0 {
            None
        } else {
            self.inherit(lua, parent, entity)?
        };
        let normal_texture = match component.raw_get::<Value>("normal_texture")? {
            Value::UserData(image) => Some(image.borrow::<crate::assets::ImageHandle>()?.clone()),
            _ => None,
        };
        let entry = Entry {
            address,
            entity: id,
            entity_address: entity.to_pointer() as usize,
            parent,
            mesh_revision: match command {
                Some(command) => command.mesh.revision().map_err(mlua::Error::external)?,
                None => 0,
            },
            command: command.cloned(),
            normal_texture,
            capsule: matches!(
                component.raw_get::<Value>("primitive")?,
                Value::String(name) if name.as_bytes().trim_ascii().eq_ignore_ascii_case(b"capsule")
            ),
            local,
            placed: true,
            inherited,
            seen: self.frame,
        };
        self.slots.insert(address, slot);
        let old = self.entries[slot as usize].replace(entry);
        if old.is_none_or(|old| old.seen != self.frame) {
            self.seen += 1;
        }
        Ok(update)
    }
}

impl Entry {
    /// Bring the command up to date with its transform and `ancestors`. False
    /// if something else changed.
    fn refresh(&mut self, ancestors: Option<Ancestors>) -> bool {
        let same_parent = match (&self.inherited, &ancestors) {
            (Some(old), Some(new)) => {
                if old.visible != new.visible {
                    return false;
                }
                old.transform.model == new.transform.model
            }
            (None, None) => true,
            _ => return false,
        };
        let Some(command) = &mut self.command else {
            return true;
        };
        if command.mesh.revision().ok() != Some(self.mesh_revision)
            || self
                .normal_texture
                .as_ref()
                .is_some_and(|image| image.ensure_uploaded().is_err())
        {
            return false;
        }
        if !self.placed || !same_parent {
            let transform =
                compose_transform_3d(self.local, ancestors.map(|ancestors| ancestors.transform));
            let caps = |scale: Vec3| crate::mesh::capsule_cap_scale([scale.x, scale.y, scale.z]);
            if self.capsule && caps(axis_lengths(&command.model)) != caps(transform.scale) {
                return false;
            }
            command.model = transform.model;
            self.placed = true;
            self.inherited = ancestors;
        }
        true
    }
}

fn axis_lengths(model: &Mat4) -> Vec3 {
    let [x, y, z, _] = model.values;
    let length = |axis: usize| (x[axis] * x[axis] + y[axis] * y[axis] + z[axis] * z[axis]).sqrt();
    Vec3::new(length(0), length(1), length(2))
}

/// Bring a table's fields into the CPU cache. Reading a table that is not
/// cached waits for memory once per field; touching its memory in order first
/// is several times faster. Changes no behaviour. Actual reads, because the
/// CPU drops prefetch hints when this many are outstanding.
///
/// Relies on the layout of Luau's `LuaTable`, which the
/// `table_layout_is_the_one_prefetching_expects` test checks.
///
/// SAFETY: `table` must be the address of a live Luau table.
unsafe fn prefetch_table(table: usize) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let (nodes, size) = table_nodes(table);
        for offset in (0..size.min(4096)).step_by(64) {
            std::ptr::read_volatile(nodes.add(offset));
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = table;
}

/// A table's hash part and its size in bytes.
///
/// SAFETY: `table` must be the address of a live Luau table.
#[cfg(target_arch = "x86_64")]
unsafe fn table_nodes(table: usize) -> (*const u8, usize) {
    let table = table as *const u8;
    // The log2 of the node count, and the nodes of 32 bytes each.
    unsafe {
        (
            table.add(32).cast::<*const u8>().read(),
            32 << *table.add(6),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::component_scan::CachedKind;

    #[cfg(target_arch = "x86_64")]
    #[test]
    fn table_layout_is_the_one_prefetching_expects() {
        let lua = Lua::new();
        for count in [1usize, 3, 4, 20, 64, 100] {
            let table = lua.create_table().expect("table");
            for index in 0..count {
                table
                    .raw_set(format!("field{index}"), 1000.5 + index as f64)
                    .expect("field");
            }
            // SAFETY: the table is live, and this checks the layout.
            let nodes = unsafe {
                let (nodes, size) = table_nodes(table.to_pointer() as usize);
                assert_eq!(size, 32 * count.next_power_of_two(), "{count} fields");
                std::slice::from_raw_parts(nodes.cast::<f64>(), size / 8)
            };
            for index in 0..count {
                let value = 1000.5 + index as f64;
                assert!(
                    nodes.iter().step_by(4).any(|node| *node == value),
                    "{value} of {count}"
                );
            }
        }
    }

    #[test]
    fn checker_compares_every_field_it_copies() {
        let source = checker_source();
        assert!(!source.contains('@'), "{source}");
        for name in COMPONENT_FIELDS.iter().chain(&MANAGED_MESH_INPUTS) {
            assert_eq!(
                source.matches(&format!("component.{name} ==")).count(),
                1,
                "{name}"
            );
        }
    }

    /// Prepare through the cache and directly, and require the same command.
    fn check(
        lua: &Lua,
        cache: &mut StaticMeshCache,
        component: &Table,
        entity: &Table,
    ) -> (Option<Mesh3DCommand>, bool) {
        let camera = Camera3D {
            position: Vec3::new(1.0, 2.0, 3.0),
            render_mask: 1,
            ..Camera3D::default()
        };
        // Through the cache if it can, as the runtime does.
        let run = |cache: &mut StaticMeshCache| {
            cache.begin_frame();
            let record = ComponentRecord {
                kind: CachedKind::Mesh,
                entity: 7,
                index: 1,
                address: component.to_pointer() as usize,
            };
            let mut commands = Vec::new();
            let entities = {
                let key = lua.create_registry_value(entity).expect("registry key");
                let entity = crate::hierarchy::Entity {
                    components: Vec::new(),
                    children: Vec::new(),
                    parent: None,
                    id: 7,
                    luau_key: key,
                };
                EntityMap::from_iter([(7, entity)])
            };
            let handled = cache
                .queue_unchanged(lua, &entities, &[record], || Ok(camera), 1.5, &mut commands)
                .expect("compare");
            let result = match handled {
                1 => StaticMeshRenderer3DUpdate::Handled(commands.pop()),
                _ => cache
                    .prepare(lua, component, entity, 7, || Ok(camera), 1.5)
                    .expect("general path"),
            };
            cache.end_frame().expect("evict");
            (result, handled == 1)
        };
        let (cached, hit) = run(cache);
        let direct = prepare_static_mesh_renderer_3d(
            lua,
            component,
            Some(entity),
            || crate::window::get_global_transform_3d(entity),
            camera,
            1.5,
        )
        .expect("direct");
        match (cached, direct) {
            (
                StaticMeshRenderer3DUpdate::Handled(Some(DrawCommand::Mesh3D(cached))),
                StaticMeshRenderer3DUpdate::Handled(Some(DrawCommand::Mesh3D(direct))),
            ) => {
                assert_eq!(format!("{cached:?}"), format!("{direct:?}"));
                (Some(cached), hit)
            }
            (
                StaticMeshRenderer3DUpdate::Handled(None),
                StaticMeshRenderer3DUpdate::Handled(None),
            )
            | (StaticMeshRenderer3DUpdate::Fallback, StaticMeshRenderer3DUpdate::Fallback) => {
                (None, hit)
            }
            _ => panic!("the cache and the general path disagree"),
        }
    }

    #[test]
    fn cached_commands_match_the_general_path_after_every_edit() {
        let lua = Lua::new();
        let environment = lua.globals();
        environment
            .set(
                "mesh",
                crate::mesh::primitive_mesh("cube", Default::default()).unwrap(),
            )
            .unwrap();
        environment
            .set(
                "other",
                crate::mesh::primitive_mesh("sphere", Default::default()).unwrap(),
            )
            .unwrap();
        let material = |name: &str| {
            crate::mesh::MaterialHandle::new(crate::mesh::MeshMaterial::named(name)).unwrap()
        };
        environment.set("material", material("one")).unwrap();
        environment.set("material2", material("two")).unwrap();
        lua.load(
            r#"
            grandparent = { x = 3, components = {} }
            parent = { y = 2, rotation_y = 30, parent = grandparent, components = {} }
            component = { __neolove_component = "MeshRenderer3D", mesh = mesh, primitive = "none",
                visible = true, casts_shadows = true, receives_shadows = true,
                color = { r = 10, g = 20, b = 30, a = 255 } }
            entity = { x = 1, y = 2, position_z = 3, parent = parent, components = { component } }
            "#,
        )
        .exec()
        .unwrap();
        let component: Table = environment.get("component").unwrap();
        let entity: Table = environment.get("entity").unwrap();
        let mut cache = StaticMeshCache::default();
        assert!(check(&lua, &mut cache, &component, &entity).0.is_some());
        assert_eq!(cache.slots.len(), 1);
        for (edit, drawn) in [
            ("", true),
            ("entity.x = 5", true),
            ("entity.rotation_z, entity.scale_y = 45, 3", true),
            ("entity.x = 0/0", true),
            ("entity.x = nil", true),
            ("parent.x = 9", true),
            ("grandparent.scale_x = 2", true),
            ("component.color.g = 200", true),
            ("component.color = { r = 1, g = 2, b = 3, a = 4 }", true),
            ("component.color = nil", true),
            ("component.metallic = 0.5", true),
            ("component.roughness = 0.25", true),
            ("component.material = material", true),
            ("component.material = material2", true),
            ("component.materials = { material }", true),
            ("component.materials[1] = material2", true),
            ("component.materials = {}", true),
            ("component.mesh = other", true),
            ("component.double_sided = true", true),
            ("component.casts_shadows = false", true),
            ("component.receives_shadows = nil", true),
            ("component.filter = 'nearest'", true),
            ("component.surface_shader = 'unlit'", true),
            ("component.visible = false", false),
            ("component.visible = true", true),
            ("component.animation = 'walk'", false),
            ("component.animation = ''", true),
            ("component.primitive = 'cube'", false),
            ("component.primitive = 'off'", true),
            ("component.mesh_path = 'a.obj'", false),
            ("component.mesh_path = nil", true),
            ("component.mesh = nil", false),
            ("component.mesh = mesh", true),
            (
                "table.insert(parent.components, { __neolove_component = 'Visibility3D', enabled = true, visible = false })",
                false,
            ),
            ("parent.components[1].visible = true", true),
            ("parent.components = {}", true),
            (
                "table.insert(entity.components, { __neolove_component = 'RenderLayer3D', enabled = true, mask = 2 })",
                false,
            ),
            ("entity.components[2].mask = 1", true),
            ("entity.components[2] = nil", true),
            ("entity.parent = grandparent", true),
            ("entity.parent = nil", true),
        ] {
            lua.load(edit).exec().unwrap();
            lua.gc_collect().unwrap();
            for frame in 0..2 {
                let (command, hit) = check(&lua, &mut cache, &component, &entity);
                assert_eq!(command.is_some(), drawn, "frame {frame} after `{edit}`");
                // Moving never needs the general path; the rest settles.
                let moves = edit.contains(".x") || edit.contains("scale") || edit.is_empty();
                assert!(
                    hit || !drawn || (frame == 0 && !moves) || edit.contains("[2]"),
                    "frame {frame} after `{edit}`"
                );
            }
        }
        // A component that stops rendering does not stay cached.
        cache.begin_frame();
        cache.end_frame().expect("evict");
        assert!(cache.slots.is_empty());
    }
}
