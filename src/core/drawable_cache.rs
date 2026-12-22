//! Draws Rect2D, Sprite2D and Image2D without running their `update`.
//!
//! Like [`super::static_mesh_cache`], a small Luau function compares a block
//! of components with copies of their fields. It also reads the transforms of
//! their entities, sharing those of common parents, so that moving costs no
//! more than standing still. Only components whose look changed are read field
//! by field again.
use super::component_scan::ComponentRecord;
use crate::entity_placement::{LEVEL, WRITE_LEVEL, level};
use crate::hierarchy::IdHasher;
use crate::renderer::{DrawCommand, TextureFilter};
use crate::window::Placement;
use mlua::{Buffer, Function, Lua, Table};
use std::collections::{HashMap, VecDeque};
use std::hash::BuildHasherDefault;

/// Components compared per call.
const BLOCK: usize = 32;
/// Entities and parents placed per call. Deep hierarchies that share few
/// parents can need more; the components left over are read field by field.
const MAX_LEVELS: usize = BLOCK * 4;
/// A level and the one-based index of its parent's.
const STRIDE: usize = LEVEL + 4;

const CHECKER: &str = r#"
local STRIDE, LEVEL, MAX_LEVELS, order, report, levels = ...
local entities, components, saved = {}, {}, {}
-- Levels written by the current call, by entity.
local indices = {}
local count = 0

-- An image shows part of itself only if it has a source width.
local SOURCE = {
    "source_x", "sourceX", "source_y", "sourceY",
    "source_w", "sourceW", "source_width", "sourceWidth",
    "source_h", "sourceH", "source_height", "sourceHeight",
}

local function has_source(component)
    return component.source_w ~= nil or component.sourceW ~= nil
        or component.source_width ~= nil or component.sourceWidth ~= nil
end

local function same_source(component, source)
    if not source then
        return not has_source(component)
    end
    for index, name in SOURCE do
        if component[name] ~= source[index] then
            return false
        end
    end
    return true
end

-- Write an entity's level after its parents'. Returns its index, or 0.
local function place(entity, depth)
    local index = indices[entity]
    if index ~= nil then
        return index
    end
    -- Elements of the screen need the renderer to switch its draw space.
    if getmetatable(entity) ~= nil or entity.screen_space or depth == 32 then
        return 0
    end
    local parent_index, parent = 0, entity.parent
    if parent ~= nil then
        if type(parent) ~= "table" then
            return 0
        end
        parent_index = place(parent, depth + 1)
        if parent_index == 0 then
            return 0
        end
    end
    if count == MAX_LEVELS or not write_level(entity, levels, count * STRIDE) then
        return 0
    end
    buffer.writeu32(levels, count * STRIDE + LEVEL, parent_index)
    count += 1
    indices[entity] = count
    return count
end

-- Report the level of each component's entity, or 0 if the component changed.
local function check(components_to_check: number)
    count = 0
    table.clear(indices)
    for position = 0, components_to_check - 1 do
        local slot = buffer.readu32(order, position * 4)
        local entity, component, copy = entities[slot], components[slot], saved[slot]
        local index = 0
        if getmetatable(entity) == nil and getmetatable(component) == nil then
            local list, color = entity.components, component.color
            if list == copy[1] and getmetatable(list) == nil and list[copy[2]] == component
                and component.update == copy[3]
                and component.NEOLOVE_RENDERING == copy[4] and component.NEOLOVE_CAMERA == copy[5]
                and component.visible == copy[6] and component.shader == copy[7]
                and color == copy[8] and getmetatable(color) == nil
                and color.r == copy[9] and color.g == copy[10] and color.b == copy[11] and color.a == copy[12]
                and (copy[13] == nil or component.image == copy[13] and component.filter == copy[14]
                    and same_source(component, copy[15]))
                and component.enabled == copy[16]
            then
                index = place(entity, 0)
            end
        end
        buffer.writeu32(report, position * 4, index)
    end
    return count
end

-- Copy the fields `check` compares. False if they can't be compared.
local function capture(slot, entity, component, is_image)
    if getmetatable(entity) ~= nil or getmetatable(component) ~= nil then
        return false
    end
    local list, color = entity.components, component.color
    if type(list) ~= "table" or getmetatable(list) ~= nil or type(color) ~= "table" or getmetatable(color) ~= nil
        or (is_image and component.image == nil)
    then
        return false
    end
    local index = table.find(list, component)
    if index == nil then
        return false
    end
    local source = nil
    if is_image and has_source(component) then
        source = {}
        for index, name in SOURCE do
            source[index] = component[name]
        end
    end
    entities[slot], components[slot] = entity, component
    saved[slot] = {
        list, index, component.update, component.NEOLOVE_RENDERING, component.NEOLOVE_CAMERA,
        component.visible, component.shader, color, color.r, color.g, color.b, color.a,
        if is_image then component.image else nil, component.filter, source,
        component.enabled,
    }
    return true
end

local function release(slot)
    entities[slot], components[slot], saved[slot] = nil, nil, nil
end

return check, capture, release
"#;

struct Checker {
    check: Function,
    capture: Function,
    release: Function,
    order: Buffer,
    report: Buffer,
    levels: Buffer,
}

impl Checker {
    fn new(lua: &Lua) -> mlua::Result<Self> {
        let order = lua.create_buffer([0; BLOCK * 4])?;
        let report = lua.create_buffer([0; BLOCK * 4])?;
        let levels = lua.create_buffer([0; MAX_LEVELS * STRIDE])?;
        let source = format!("{WRITE_LEVEL}{CHECKER}");
        let (check, capture, release) =
            crate::entity_placement::load(lua, "=drawable_cache", &source)?
                .call((STRIDE, LEVEL, MAX_LEVELS, &order, &report, &levels))?;
        Ok(Self {
            check,
            capture,
            release,
            order,
            report,
            levels,
        })
    }
}

/// What a component draws and what else that depends on.
pub(crate) struct Drawable {
    /// `None` if nothing is drawn, for example while `visible` is false.
    pub command: Option<DrawCommand>,
    /// The component's own `filter`; without one the project's applies.
    pub filter: Option<TextureFilter>,
    pub is_image: bool,
}

struct Entry {
    /// Address of the component table, which the checker keeps alive.
    address: usize,
    entity: usize,
    drawable: Drawable,
    /// Size of the image, which `source` is limited to.
    image_size: (u32, u32),
    seen: u64,
}

#[derive(Default)]
pub(crate) struct DrawableCache {
    checker: Option<Checker>,
    entries: Vec<Option<Entry>>,
    free: Vec<u32>,
    /// Entries by component address.
    slots: HashMap<usize, u32, BuildHasherDefault<IdHasher>>,
    /// Components compared ahead of time, and where they are now. `None` if
    /// one changed.
    compared: VecDeque<(usize, Option<Placement>)>,
    placements: Vec<Placement>,
    frame: u64,
    seen: usize,
}

impl DrawableCache {
    pub(crate) fn begin_frame(&mut self) {
        self.frame = self.frame.wrapping_add(1);
        self.seen = 0;
        self.scripts_ran();
    }

    /// Forget what a script callback may have changed.
    pub(crate) fn scripts_ran(&mut self) {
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

    /// Queue the commands of as many leading `records` as look the same as in
    /// the last frame. Returns how many; the next one needs [`Self::remember`].
    pub(crate) fn queue_unchanged(
        &mut self,
        lua: &Lua,
        records: &[ComponentRecord],
        filter: TextureFilter,
        commands: &mut Vec<DrawCommand>,
    ) -> mlua::Result<usize> {
        for (handled, record) in records.iter().enumerate() {
            if self
                .compared
                .front()
                .is_none_or(|(address, _)| *address != record.address)
            {
                self.compare(lua, &records[handled..])?;
            }
            let Some((_, Some(placement))) = self.compared.pop_front() else {
                return Ok(handled);
            };
            let slot = self.slots[&record.address] as usize;
            let entry = self.entries[slot]
                .as_mut()
                .expect("a compared component has an entry");
            if let Some(command) = &entry.drawable.command {
                let mut command = command.clone();
                if !entry.place(&mut command, placement, filter) {
                    return Ok(handled);
                }
                commands.push(command);
            }
            if entry.seen != self.frame {
                entry.seen = self.frame;
                self.seen += 1;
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
        let mut order = [0u8; BLOCK * 4];
        let mut count = 0;
        for (record, bytes) in records.iter().zip(order.chunks_exact_mut(4)) {
            let Some(&slot) = self.slots.get(&record.address) else {
                break;
            };
            let entry = self.entries[slot as usize]
                .as_ref()
                .expect("a listed slot is filled");
            if entry.entity != record.entity {
                break;
            }
            bytes.copy_from_slice(&(slot + 1).to_le_bytes());
            count += 1;
        }
        let Some(first) = records.first() else {
            return Ok(());
        };
        if count == 0 {
            self.compared.push_back((first.address, None));
            return Ok(());
        }
        checker.order.write_bytes(0, &order);
        let levels = checker.check.call::<usize>(count)?;
        let bytes = checker.levels.read_bytes::<{ MAX_LEVELS * STRIDE }>(0);
        let read_index =
            |bytes: &[u8]| u32::from_le_bytes(bytes.try_into().expect("four bytes")) as usize;
        self.placements.clear();
        crate::window::place_levels(
            bytes
                .chunks_exact(STRIDE)
                .take(levels)
                .map(|bytes| (level(&bytes[..LEVEL]), read_index(&bytes[LEVEL..]))),
            &mut self.placements,
        );
        let report = checker.report.read_bytes::<{ BLOCK * 4 }>(0);
        for (record, index) in records.iter().zip(report.chunks_exact(4)).take(count) {
            let placement = read_index(index)
                .checked_sub(1)
                .map(|index| self.placements[index]);
            self.compared.push_back((record.address, placement));
        }
        Ok(())
    }

    /// Remember what a component that was read field by field draws.
    pub(crate) fn remember(
        &mut self,
        lua: &Lua,
        component: &Table,
        entity: &Table,
        id: usize,
        drawable: Drawable,
    ) -> mlua::Result<()> {
        if self.checker.is_none() {
            self.checker = Some(Checker::new(lua)?);
        }
        let address = component.to_pointer() as usize;
        let slot = match self.slots.get(&address) {
            Some(slot) => *slot,
            None => self.free.pop().unwrap_or_else(|| {
                self.entries.push(None);
                self.entries.len() as u32 - 1
            }),
        };
        let checker = self.checker.as_ref().expect("the checker was just created");
        if !checker
            .capture
            .call::<bool>((slot + 1, entity, component, drawable.is_image))?
        {
            if self.entries[slot as usize].is_some() {
                self.release(slot)?;
            } else {
                self.free.push(slot);
            }
            return Ok(());
        }
        let image_size = match &drawable.command {
            Some(DrawCommand::Image { image, .. }) => image.dimensions()?,
            _ => (0, 0),
        };
        self.slots.insert(address, slot);
        let entry = Entry {
            address,
            entity: id,
            drawable,
            image_size,
            seen: self.frame,
        };
        let old = self.entries[slot as usize].replace(entry);
        if old.is_none_or(|old| old.seen != self.frame) {
            self.seen += 1;
        }
        Ok(())
    }
}

impl Entry {
    /// Move a copy of the command to where the entity is. False if something
    /// else it depends on changed.
    fn place(
        &self,
        command: &mut DrawCommand,
        placement: Placement,
        default_filter: TextureFilter,
    ) -> bool {
        let draw = super::draw_context(placement);
        match command {
            DrawCommand::Rect {
                x,
                y,
                w,
                h,
                rotation,
                offset,
                ..
            } => {
                (*x, *y, *w, *h) = (draw.bounds.x, draw.bounds.y, draw.bounds.w, draw.bounds.h);
                *rotation = draw.rotation;
                *offset = super::rect_offset(draw.bounds, draw.pivot);
                true
            }
            DrawCommand::Image {
                image,
                dest,
                rotation,
                pivot,
                filter,
                ..
            } => {
                (*dest, *rotation, *pivot) = (draw.bounds, draw.rotation, draw.pivot);
                *filter = self.drawable.filter.unwrap_or(default_filter);
                // An unloaded image has no size; reading it reports the error.
                image.dimensions().is_ok_and(|size| size == self.image_size)
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::component_scan::CachedKind;

    fn world() -> (Lua, Table, Table, Table) {
        let lua = Lua::new();
        let (parent, entity, component): (Table, Table, Table) = lua
            .load(
                r#"
                local parent = { x = 10, y = 20, size_x = 100, size_y = 50, rotation = 0.3, scale = 2 }
                local component = {
                    color = { r = 10, g = 20, b = 30, a = 255 }, visible = true,
                    NEOLOVE_RENDERING = true, update = function() end,
                }
                local entity = {
                    x = 1, y = 2, size_x = 8, size_y = 6, parent = parent,
                    components = { component },
                }
                return parent, entity, component
                "#,
            )
            .eval()
            .expect("entities");
        (lua, parent, entity, component)
    }

    #[test]
    fn cached_commands_match_reading_the_component_after_every_edit() {
        for is_image in [false, true] {
            let (lua, parent, entity, component) = world();
            let image = |width| {
                crate::assets::ImageHandle::from_rgba_image(image::RgbaImage::new(width, 4))
            };
            if is_image {
                component.set("image", image(8)).expect("image");
            }
            lua.globals().set("other_image", image(5)).expect("image");
            let mut cache = DrawableCache::default();
            let mut filter = TextureFilter::Nearest;
            // Whether the cache drew it, after checking that it drew it right.
            let mut check = |filter: TextureFilter, edit: &str| {
                let expected =
                    super::super::prepare_drawable(&component, &entity, is_image, filter)
                        .expect("component")
                        .command;
                let record = ComponentRecord {
                    kind: CachedKind::Drawable,
                    entity: 3,
                    index: 1,
                    address: component.to_pointer() as usize,
                };
                cache.begin_frame();
                let mut commands = Vec::new();
                let handled = cache
                    .queue_unchanged(&lua, &[record], filter, &mut commands)
                    .expect("compare");
                if handled == 0 {
                    let drawable =
                        super::super::prepare_drawable(&component, &entity, is_image, filter)
                            .expect("component");
                    commands.extend(drawable.command.clone());
                    cache
                        .remember(&lua, &component, &entity, 3, drawable)
                        .expect("remember");
                }
                cache.end_frame().expect("evict");
                let text = |command: Option<&DrawCommand>| match command {
                    Some(DrawCommand::Image {
                        image,
                        dest,
                        source,
                        rotation,
                        pivot,
                        tint,
                        filter,
                        ..
                    }) => {
                        format!(
                            "{:?} {dest:?} {source:?} {rotation} {pivot:?} {tint:?} {filter:?}",
                            image.dimensions()
                        )
                    }
                    Some(DrawCommand::Rect {
                        x,
                        y,
                        w,
                        h,
                        rotation,
                        offset,
                        color,
                        ..
                    }) => {
                        format!("{x} {y} {w} {h} {rotation} {offset:?} {color:?}")
                    }
                    _ => "nothing".to_string(),
                };
                assert_eq!(
                    text(commands.first()),
                    text(expected.as_ref()),
                    "after `{edit}`"
                );
                handled == 1
            };
            assert!(!check(filter, "start"));
            assert!(check(filter, "nothing"));
            lua.globals().set("parent", &parent).expect("global");
            lua.globals().set("entity", &entity).expect("global");
            lua.globals().set("component", &component).expect("global");
            // Whether the cache handles the edit by itself.
            for (edit, moves) in [
                ("entity.x = 7", true),
                ("entity.rotation = 1.5", true),
                ("entity.rotation_pivot = 'middle'", true),
                ("entity.pivot_x = 0.25", true),
                ("entity.size_x = 20", true),
                ("parent.x = -4", true),
                ("parent.scale = 0.5", true),
                ("parent.scale = nil", true),
                ("entity.anchor_x = 1", true),
                ("entity.parent = nil", true),
                ("entity.parent = parent", true),
                ("component.color.r = 99", false),
                ("component.color = { r = 1, g = 2, b = 3, a = 4 }", false),
                ("component.visible = false", false),
                ("component.visible = true", false),
                ("component.enabled = false", false),
                ("component.enabled = true", false),
                ("component.unrelated = 5", true),
            ] {
                lua.load(edit).exec().expect(edit);
                assert_eq!(check(filter, edit), moves, "after `{edit}`");
                assert!(check(filter, edit), "the frame after `{edit}`");
            }
            if is_image {
                for edit in [
                    "component.source_w = 4 component.source_h = 3",
                    "component.sourceX = 2",
                    "component.source_w = nil",
                    "component.filter = 'smooth'",
                    "component.filter = nil",
                    "component.image = other_image",
                    "component.image = nil",
                ] {
                    lua.load(edit).exec().expect(edit);
                    assert!(!check(filter, edit), "after `{edit}`");
                }
                lua.load("component.image = other_image")
                    .exec()
                    .expect("image");
                check(filter, "image");
                filter = TextureFilter::Smooth;
                assert!(check(filter, "the project's filter"));
            }
            // Things only the general path can draw.
            for (edit, undo) in [
                ("entity.screen_space = true", "entity.screen_space = nil"),
                ("entity.x = '7'", "entity.x = 7"),
                ("setmetatable(entity, {})", "setmetatable(entity, nil)"),
                (
                    "setmetatable(component, {})",
                    "setmetatable(component, nil)",
                ),
            ] {
                lua.load(edit).exec().expect(edit);
                assert!(!check(filter, edit), "after `{edit}`");
                assert!(!check(filter, edit), "the frame after `{edit}`");
                lua.load(undo).exec().expect(undo);
                check(filter, undo);
                assert!(check(filter, undo), "after `{undo}`");
            }
            cache.begin_frame();
            cache.end_frame().expect("evict");
            assert!(cache.slots.is_empty());
        }
    }

    #[test]
    fn siblings_share_their_parents_and_deep_hierarchies_fall_back() {
        let lua = Lua::new();
        let entities: Vec<Table> = lua
            .load(
                r#"
                local result = {}
                local shared = { x = 5, y = 5, size_x = 10, size_y = 10 }
                for index = 1, 100 do
                    local parent = shared
                    for depth = 1, if index > 50 then 20 else 1 do
                        parent = { x = index, y = depth, size_x = 10, size_y = 10, parent = parent }
                    end
                    parent.components = {{
                        color = { r = 1, g = 2, b = 3, a = 4 }, NEOLOVE_RENDERING = true, visible = true,
                        update = function() end,
                    }}
                    result[index] = parent
                end
                return result
                "#,
            )
            .eval()
            .expect("entities");
        let mut cache = DrawableCache::default();
        let records: Vec<ComponentRecord> = entities
            .iter()
            .enumerate()
            .map(|(id, entity)| {
                let component: Table = entity.get::<Table>("components").unwrap().get(1).unwrap();
                ComponentRecord {
                    kind: CachedKind::Drawable,
                    entity: id,
                    index: 1,
                    address: component.to_pointer() as usize,
                }
            })
            .collect();
        for frame in 0..3 {
            cache.begin_frame();
            let (mut commands, mut at, mut misses) = (Vec::new(), 0, 0);
            while at < records.len() {
                at += cache
                    .queue_unchanged(&lua, &records[at..], TextureFilter::Nearest, &mut commands)
                    .expect("compare");
                let Some(record) = records.get(at) else { break };
                let entity = &entities[record.entity];
                let component: Table = entity.get::<Table>("components").unwrap().get(1).unwrap();
                let drawable = super::super::prepare_drawable(
                    &component,
                    entity,
                    false,
                    TextureFilter::Nearest,
                )
                .unwrap();
                commands.extend(drawable.command.clone());
                cache
                    .remember(&lua, &component, entity, record.entity, drawable)
                    .unwrap();
                misses += 1;
                at += 1;
            }
            cache.end_frame().expect("evict");
            assert_eq!(commands.len(), 100);
            for (command, entity) in commands.iter().zip(&entities) {
                let DrawCommand::Rect { x, y, .. } = command else {
                    panic!("not a rectangle")
                };
                let (expected, _) = crate::window::get_global_transform_and_size(entity).unwrap();
                assert_eq!((*x, *y), (expected.0, expected.1));
            }
            assert_eq!(
                misses == 100,
                frame == 0,
                "{misses} misses in frame {frame}"
            );
        }
    }
}
