//! Draws the most common 2D components without running their `update`.
//!
//! What a component draws is read from its fields in every frame, straight from
//! the tables, so there is nothing that could go stale. Whatever is out of the
//! ordinary, such as metatables, numbers in strings or an unloaded image, is
//! left to the component's own `update`, which also reports errors.
use super::component_scan::ComponentRecord;
use super::{clamp_rect_to_bounds, draw_context, rect_offset, rotate_local};
use crate::assets::ImageHandle;
use crate::entity_placement::PlacementKeys;
use crate::hierarchy::{EntityMap, IdHasher};
use crate::platform::Color;
use crate::raw_table::{Key, KeySet, RawTable, RawValue, keys};
use crate::renderer::{DrawCommand, Rect, TextureFilter, Vec2};
use crate::shader::ShaderHandle;
use crate::window::{PlacedParents, Placement};
use mlua::{AnyUserData, Function, Lua, Table};
use std::collections::HashMap;
use std::hash::BuildHasherDefault;
use std::rc::Rc;

/// Which core component an `update` function belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawableKind {
    Rect,
    /// Sprite2D and Image2D.
    Image,
    SpriteSheet,
    Shape,
}

/// The `update` functions of the components drawn here.
pub(crate) struct DrawableUpdates {
    kinds: [(usize, DrawableKind); 4],
    /// Keeps their addresses from being used by others.
    _functions: Vec<Function>,
}

impl DrawableUpdates {
    pub(crate) fn new(core: &Table) -> mlua::Result<Self> {
        let mut functions = Vec::new();
        let mut update = |name: &str, kind| {
            let function: Function = core.get::<Table>(name)?.get("update")?;
            let address = function.to_pointer() as usize;
            functions.push(function);
            mlua::Result::Ok((address, kind))
        };
        Ok(Self {
            kinds: [
                update("Rect2D", DrawableKind::Rect)?,
                update("Sprite2D", DrawableKind::Image)?,
                update("SpriteSheet2D", DrawableKind::SpriteSheet)?,
                update("Shape2D", DrawableKind::Shape)?,
            ],
            _functions: functions,
        })
    }

    /// What the function at this address draws, if it is one of them.
    #[inline]
    pub(crate) fn kind(&self, update: usize) -> Option<DrawableKind> {
        self.kinds
            .iter()
            .find(|(known, _)| *known == update)
            .map(|(_, kind)| *kind)
    }
}

keys! {
    DrawableKeys {
        components, update, NEOLOVE_RENDERING, NEOLOVE_CAMERA,
        visible, enabled, color, r, g, b, a, shader, image, filter,
        source_x, sourceX, source_y, sourceY,
        source_w, sourceW, source_width, sourceWidth,
        source_h, sourceH, source_height, sourceHeight,
        frame_width, frame_height, columns, frame_count, spacing, margin,
        frame, fps, playing, looping, __frame_time,
        shape, triangle_corner, offset_x, offset_y, size_x, size_y,
    }
}

/// Why a component could not be drawn here.
enum Miss {
    /// Only its `update` can handle it.
    Unusual,
    /// The image or shader in this field has not been seen before.
    Unknown(Resource),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Resource {
    Image,
    Shader,
}

/// Images or shaders by their identity in Lua. The reference to the object
/// keeps it alive, so that no other can get the same identity.
struct Resources<T> {
    known: HashMap<usize, Known<T>, BuildHasherDefault<IdHasher>>,
    used: usize,
}

struct Known<T> {
    value: T,
    _object: AnyUserData,
    frame: u64,
}

impl<T> Default for Resources<T> {
    fn default() -> Self {
        Self {
            known: HashMap::default(),
            used: 0,
        }
    }
}

impl<T: Clone + 'static> Resources<T> {
    fn get(&mut self, identity: usize, frame: u64) -> Option<T> {
        let known = self.known.get_mut(&identity)?;
        if known.frame != frame {
            known.frame = frame;
            self.used += 1;
        }
        Some(known.value.clone())
    }

    fn add(&mut self, identity: usize, object: AnyUserData) -> bool {
        let Ok(value) = object.borrow::<T>().map(|value| T::clone(&value)) else {
            return false;
        };
        let known = Known {
            value,
            _object: object,
            frame: 0,
        };
        self.known.insert(identity, known);
        true
    }

    /// Let go of what was not used in this frame.
    fn end_frame(&mut self, frame: u64) {
        if self.known.len() > self.used {
            self.known.retain(|_, known| known.frame == frame);
        }
        self.used = 0;
    }
}

/// An image that several components in a row may show.
struct CurrentImage {
    identity: usize,
    handle: ImageHandle,
    size: (u32, u32),
}

#[derive(Default)]
pub(crate) struct Drawables {
    keys: Option<(Rc<DrawableKeys>, Rc<PlacementKeys>)>,
    parents: PlacedParents,
    images: Resources<ImageHandle>,
    shaders: Resources<ShaderHandle>,
    current_image: Option<CurrentImage>,
    frame: u64,
}

/// What drawing depends on besides the components.
pub(crate) struct DrawSettings<'a> {
    pub updates: &'a DrawableUpdates,
    pub entities: &'a EntityMap,
    /// The project's texture filter.
    pub filter: TextureFilter,
    pub dt: f32,
}

impl Drawables {
    pub(crate) fn begin_frame(&mut self) {
        // 0 means that a resource was never used.
        self.frame += 1;
        self.scripts_ran();
    }

    /// Forget what a script callback may have changed.
    pub(crate) fn scripts_ran(&mut self) {
        self.parents.clear();
        self.current_image = None;
    }

    pub(crate) fn end_frame(&mut self) {
        self.scripts_ran();
        self.images.end_frame(self.frame);
        self.shaders.end_frame(self.frame);
    }

    /// Draw as many leading `records` as possible. Returns how many; the next
    /// one needs its `update`.
    pub(crate) fn queue(
        &mut self,
        lua: &Lua,
        records: &[ComponentRecord],
        settings: &DrawSettings,
        commands: &mut Vec<DrawCommand>,
    ) -> mlua::Result<usize> {
        if self.keys.is_none() {
            self.keys = Some((DrawableKeys::of(lua)?, PlacementKeys::of(lua)?));
        }
        let (keys, placement_keys) = self.keys.clone().expect("the keys were just made");
        for (block, records) in records.chunks(BLOCK).enumerate() {
            let tables = find_components(settings.entities, &keys, records);
            for (index, (record, tables)) in records.iter().zip(tables).enumerate() {
                let handled = block * BLOCK + index;
                let Some((entity, component)) = tables else {
                    return Ok(handled);
                };
                while let Err(miss) = self.draw(
                    &keys,
                    &placement_keys,
                    entity,
                    component,
                    settings,
                    commands,
                ) {
                    let learned = match miss {
                        Miss::Unusual => false,
                        Miss::Unknown(resource) => {
                            self.learn(lua, &keys, record, settings.entities, resource)
                        }
                    };
                    if !learned {
                        return Ok(handled);
                    }
                }
            }
        }
        Ok(records.len())
    }

    fn draw(
        &mut self,
        keys: &DrawableKeys,
        placement_keys: &PlacementKeys,
        entity: RawTable,
        component: RawTable,
        settings: &DrawSettings,
        commands: &mut Vec<DrawCommand>,
    ) -> Result<(), Miss> {
        let is_set = |key| component.get(key).truthy();
        let kind = settings
            .updates
            .kind(component.get(&keys.update).identity())
            .filter(|_| is_set(&keys.NEOLOVE_RENDERING) && !is_set(&keys.NEOLOVE_CAMERA))
            .ok_or(Miss::Unusual)?;
        if !is_set(&keys.visible) || component.get(&keys.enabled).is_false() {
            return Ok(());
        }
        let placement = self
            .parents
            .place(entity, placement_keys)
            .ok_or(Miss::Unusual)?;
        let color = read_color(component.get(&keys.color), keys).ok_or(Miss::Unusual)?;
        let shader = match component.get(&keys.shader) {
            shader if shader.is_nil() => None,
            shader if shader.is_userdata() => Some(
                self.shaders
                    .get(shader.identity(), self.frame)
                    .ok_or(Miss::Unknown(Resource::Shader))?,
            ),
            _ => return Err(Miss::Unusual),
        };
        let draw = draw_context(placement);
        match kind {
            DrawableKind::Rect => commands.push(DrawCommand::Rect {
                x: draw.bounds.x,
                y: draw.bounds.y,
                w: draw.bounds.w,
                h: draw.bounds.h,
                rotation: draw.rotation,
                offset: rect_offset(draw.bounds, draw.pivot),
                color,
                shader,
            }),
            DrawableKind::Shape => {
                let shape = read_shape(component, keys).ok_or(Miss::Unusual)?;
                shape.draw(placement, color, shader, |command| commands.push(command));
            }
            DrawableKind::Image | DrawableKind::SpriteSheet => {
                let Some(image) = self.image(component.get(&keys.image))? else {
                    return Ok(());
                };
                let filter = component
                    .get(&keys.filter)
                    .text()
                    .and_then(|name| TextureFilter::parse(std::str::from_utf8(name).ok()?))
                    .unwrap_or(settings.filter);
                let source = if kind == DrawableKind::Image {
                    let source = read_source(component, keys).ok_or(Miss::Unusual)?;
                    source
                        .map(|source| clamp_rect_to_bounds(source, image_bounds(image.size)))
                        .filter(|source| source.w > 0.0 && source.h > 0.0)
                } else {
                    let step = read_sheet(component, keys)
                        .ok_or(Miss::Unusual)?
                        .advance(image.size, settings.dt);
                    // `read_sheet` made sure that these can be replaced.
                    if step.stopped {
                        component.replace(&keys.playing, false);
                    }
                    if let Some(frame) = step.frame {
                        component.replace(&keys.frame, frame as f64);
                    }
                    if let Some(time) = step.frame_time {
                        component.replace(&keys.__frame_time, f64::from(time));
                    }
                    Some(step.source)
                };
                commands.push(DrawCommand::Image {
                    image: image.handle.clone(),
                    dest: draw.bounds,
                    source,
                    rotation: draw.rotation,
                    pivot: draw.pivot,
                    tint: color,
                    filter,
                    shader,
                });
            }
        }
        Ok(())
    }

    /// The image in a field, or `None` if there is none.
    fn image(&mut self, value: RawValue) -> Result<Option<&CurrentImage>, Miss> {
        if value.is_nil() {
            return Ok(None);
        }
        let identity = value.identity();
        if self
            .current_image
            .as_ref()
            .is_none_or(|image| image.identity != identity)
        {
            if !value.is_userdata() {
                return Err(Miss::Unusual);
            }
            let handle = self
                .images
                .get(identity, self.frame)
                .ok_or(Miss::Unknown(Resource::Image))?;
            // An unloaded image has no size.
            let size = handle.dimensions().map_err(|_| Miss::Unusual)?;
            self.current_image = Some(CurrentImage {
                identity,
                handle,
                size,
            });
        }
        Ok(self.current_image.as_ref())
    }

    /// Remember the image or shader of a component. False if it has none.
    fn learn(
        &mut self,
        lua: &Lua,
        keys: &DrawableKeys,
        record: &ComponentRecord,
        entities: &EntityMap,
        resource: Resource,
    ) -> bool {
        let key = match resource {
            Resource::Image => &keys.image,
            Resource::Shader => &keys.shader,
        };
        let object = || {
            let entity = entities.get(&record.entity)?;
            let component = find_component(entity.table(), keys, record)?;
            let identity = component.get(key).identity();
            let entity: Table = lua.registry_value(&entity.luau_key).ok()?;
            let components: Table = entity.raw_get(&keys.components.name).ok()?;
            let component: Table = components.raw_get(record.index).ok()?;
            let object: AnyUserData = component.raw_get(&key.name).ok()?;
            Some((identity, object))
        };
        let Some((identity, object)) = object() else {
            return false;
        };
        match resource {
            Resource::Image => self.images.add(identity, object),
            Resource::Shader => self.shaders.add(identity, object),
        }
    }
}

/// Components looked up at once.
const BLOCK: usize = 16;

/// The tables of up to [`BLOCK`] entities and their components.
///
/// Large scenes don't fit in the processor's cache, and following one table to
/// the next means waiting for memory at each. So this does one step for all of
/// them, asking for what the next step needs.
fn find_components<'a>(
    entities: &'a EntityMap,
    keys: &DrawableKeys,
    records: &[ComponentRecord],
) -> [Option<(RawTable<'a>, RawTable<'a>)>; BLOCK] {
    let mut tables = [None; BLOCK];
    let mut found = [None; BLOCK];
    for (record, entity) in records.iter().zip(&mut tables) {
        *entity = entities.get(&record.entity).map(|entity| entity.table());
        if let Some(entity) = entity {
            entity.prefetch();
        }
    }
    for entity in tables.iter().flatten() {
        entity.prefetch_contents();
    }
    for entity in tables.iter().flatten() {
        if let Some(components) = entity.get(&keys.components).table() {
            components.prefetch();
        }
    }
    for ((record, entity), found) in records.iter().zip(tables).zip(&mut found) {
        let Some(entity) = entity else { continue };
        *found = find_component(entity, keys, record).map(|component| (entity, component));
        if let Some((_, component)) = found {
            component.prefetch_contents();
        }
    }
    for (_, component) in found.iter().flatten() {
        if let Some(color) = component.get(&keys.color).table() {
            color.prefetch();
        }
    }
    for (_, component) in found.iter().flatten() {
        if let Some(color) = component.get(&keys.color).table() {
            color.prefetch_contents();
        }
    }
    found
}

/// The table of a component that is still where the scan found it.
fn find_component<'a>(
    entity: RawTable<'a>,
    keys: &DrawableKeys,
    record: &ComponentRecord,
) -> Option<RawTable<'a>> {
    let components = entity.get(&keys.components).table()?;
    if !entity.is_plain() || !components.is_plain() {
        return None;
    }
    let component = components.list()?.nth(record.index - 1)?.table()?;
    (component.address() == record.address && component.is_plain()).then_some(component)
}

fn read_color(value: RawValue, keys: &DrawableKeys) -> Option<Color> {
    let color = value.table().filter(|color| color.is_plain())?;
    let part = |key: &Key| Some((color.get(key).number()? as f32).clamp(0.0, 255.0) as u8);
    Some(Color::rgba(
        part(&keys.r)?,
        part(&keys.g)?,
        part(&keys.b)?,
        part(&keys.a)?,
    ))
}

/// A number or its default. `None` if the field holds anything else.
fn number_or(component: RawTable, key: &Key, default: f32) -> Option<f32> {
    match component.get(key) {
        value if value.is_nil() => Some(default),
        value => value.number().map(|number| number as f32),
    }
}

/// Like `get_source_rect`. The outer `None` is for unusual values.
fn read_source(component: RawTable, keys: &DrawableKeys) -> Option<Option<Rect>> {
    // The first of the spellings that is set.
    let first = |spellings: &[&Key]| {
        for key in spellings {
            let value = component.get(key);
            if !value.is_nil() {
                let number = value.number()? as f32;
                return number.is_finite().then_some(Some(number));
            }
        }
        Some(None)
    };
    let width = first(&[
        &keys.source_w,
        &keys.sourceW,
        &keys.source_width,
        &keys.sourceWidth,
    ])?;
    let height = first(&[
        &keys.source_h,
        &keys.sourceH,
        &keys.source_height,
        &keys.sourceHeight,
    ])?;
    let (Some(w), Some(h)) = (width, height) else {
        return Some(None);
    };
    let x = first(&[&keys.source_x, &keys.sourceX])?.unwrap_or(0.0);
    let y = first(&[&keys.source_y, &keys.sourceY])?.unwrap_or(0.0);
    Some((w > 0.0 && h > 0.0).then_some(Rect { x, y, w, h }))
}

fn image_bounds((width, height): (u32, u32)) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        w: width as f32,
        h: height as f32,
    }
}

fn read_sheet(component: RawTable, keys: &DrawableKeys) -> Option<SheetFields> {
    if component.is_readonly() {
        return None;
    }
    let whole = |value: RawValue| {
        let number = value.number()?;
        (number.fract() == 0.0 && number.abs() < 1e9).then_some(number as i64)
    };
    let whole_or_zero = |key: &Key| match component.get(key) {
        value if value.is_nil() => Some(0),
        value => whole(value),
    };
    let playing = component.get(&keys.playing);
    if !playing.is_nil() && !playing.is_boolean() {
        return None;
    }
    Some(SheetFields {
        frame_width: number_or(component, &keys.frame_width, 32.0)?,
        frame_height: number_or(component, &keys.frame_height, 32.0)?,
        spacing: number_or(component, &keys.spacing, 0.0)?,
        margin: number_or(component, &keys.margin, 0.0)?,
        columns: whole_or_zero(&keys.columns)?,
        frame_count: whole_or_zero(&keys.frame_count)?,
        fps: number_or(component, &keys.fps, 12.0)?,
        playing: playing.truthy(),
        looping: component.get(&keys.looping).truthy(),
        frame: whole(component.get(&keys.frame))?,
        frame_time: component.get(&keys.__frame_time).number()? as f32,
    })
}

fn read_shape(component: RawTable, keys: &DrawableKeys) -> Option<ShapeFields> {
    let name = |key: &Key| match component.get(key) {
        value if value.is_nil() => Some(&[][..]),
        value => value.text(),
    };
    Some(ShapeFields {
        kind: ShapeKind::parse(name(&keys.shape)?),
        corner: ShapeCorner::parse(name(&keys.triangle_corner)?),
        offset: (
            number_or(component, &keys.offset_x, 0.0)?,
            number_or(component, &keys.offset_y, 0.0)?,
        ),
        size: (
            number_or(component, &keys.size_x, 0.0)?,
            number_or(component, &keys.size_y, 0.0)?,
        ),
    })
}

/// The fields of a SpriteSheet2D that choose a part of its image.
pub(super) struct SheetFields {
    frame_width: f32,
    frame_height: f32,
    spacing: f32,
    margin: f32,
    columns: i64,
    frame_count: i64,
    fps: f32,
    playing: bool,
    looping: bool,
    frame: i64,
    frame_time: f32,
}

/// What a SpriteSheet2D shows next, and what to change in it.
pub(super) struct SheetStep {
    pub source: Rect,
    pub frame: Option<i64>,
    pub frame_time: Option<f32>,
    /// The animation reached its end.
    pub stopped: bool,
}

impl SheetFields {
    /// Read the fields with every conversion Lua allows.
    pub(super) fn read(component: &Table) -> Self {
        let number = |name: &str, default: f32| component.get::<f32>(name).unwrap_or(default);
        let whole = |name: &str| component.get::<i64>(name).unwrap_or(0);
        let flag = |name: &str| component.get::<bool>(name).unwrap_or(true);
        Self {
            frame_width: number("frame_width", 32.0),
            frame_height: number("frame_height", 32.0),
            spacing: number("spacing", 0.0),
            margin: number("margin", 0.0),
            columns: whole("columns"),
            frame_count: whole("frame_count"),
            fps: number("fps", 12.0),
            playing: flag("playing"),
            looping: flag("looping"),
            frame: whole("frame"),
            frame_time: number("__frame_time", 0.0),
        }
    }

    pub(super) fn advance(&self, (image_w, image_h): (u32, u32), dt: f32) -> SheetStep {
        let frame_w = self.frame_width.max(1.0).min(image_w as f32);
        let frame_h = self.frame_height.max(1.0).min(image_h as f32);
        let spacing = self.spacing.max(0.0);
        let margin = self
            .margin
            .max(0.0)
            .min(((image_w as f32 - frame_w) * 0.5).max(0.0))
            .min(((image_h as f32 - frame_h) * 0.5).max(0.0));
        let usable_w = (image_w as f32 - margin * 2.0).max(frame_w);
        let usable_h = (image_h as f32 - margin * 2.0).max(frame_h);
        let available_columns =
            (((usable_w + spacing) / (frame_w + spacing)).floor() as i64).max(1);
        let columns = if self.columns <= 0 {
            available_columns
        } else {
            self.columns.min(available_columns)
        };
        let available_rows = (((usable_h + spacing) / (frame_h + spacing)).floor() as i64).max(1);
        let available_frames = columns.saturating_mul(available_rows).max(1);
        let frame_count = if self.frame_count <= 0 {
            available_frames
        } else {
            self.frame_count.min(available_frames)
        };
        let mut frame = self.frame.max(0);
        let (mut new_frame, mut frame_time, mut stopped) = (None, None, false);
        if self.playing && self.fps.is_finite() && self.fps > 0.0 {
            let frame_duration = 1.0 / self.fps;
            let mut elapsed = self.frame_time + dt.max(0.0);
            let steps = (elapsed / frame_duration).floor() as i64;
            if steps > 0 {
                elapsed -= steps as f32 * frame_duration;
                frame = frame.saturating_add(steps);
                if self.looping {
                    frame %= frame_count;
                } else if frame >= frame_count {
                    frame = frame_count - 1;
                    stopped = true;
                }
                new_frame = Some(frame);
            }
            frame_time = Some(elapsed);
        }
        let frame = frame.min(frame_count - 1);
        SheetStep {
            source: Rect {
                x: margin + (frame % columns) as f32 * (frame_w + spacing),
                y: margin + (frame / columns) as f32 * (frame_h + spacing),
                w: frame_w,
                h: frame_h,
            },
            frame: new_frame,
            frame_time,
            stopped,
        }
    }
}

#[derive(Clone, Copy)]
enum ShapeKind {
    Box,
    Circle,
    Triangle,
}

/// The right angle of a triangle.
#[derive(Clone, Copy)]
enum ShapeCorner {
    BottomLeft,
    BottomRight,
    TopLeft,
    TopRight,
}

fn is_one_of(name: &[u8], known: &[&str]) -> bool {
    known
        .iter()
        .any(|known| name.eq_ignore_ascii_case(known.as_bytes()))
}

impl ShapeKind {
    fn parse(name: &[u8]) -> Self {
        if is_one_of(name, &["circle"]) {
            Self::Circle
        } else if is_one_of(
            name,
            &[
                "triangle",
                "right_triangle",
                "righttriangle",
                "rightangledtriangle",
            ],
        ) {
            Self::Triangle
        } else {
            Self::Box
        }
    }
}

impl ShapeCorner {
    fn parse(name: &[u8]) -> Self {
        if is_one_of(name, &["br", "bottomright", "rightbottom"]) {
            Self::BottomRight
        } else if is_one_of(name, &["tl", "topleft", "lefttop"]) {
            Self::TopLeft
        } else if is_one_of(name, &["tr", "topright", "righttop"]) {
            Self::TopRight
        } else {
            Self::BottomLeft
        }
    }
}

/// The fields of a Shape2D that outline it.
pub(super) struct ShapeFields {
    kind: ShapeKind,
    corner: ShapeCorner,
    offset: (f32, f32),
    size: (f32, f32),
}

impl ShapeFields {
    /// Read the fields with every conversion Lua allows.
    pub(super) fn read(component: &Table) -> Self {
        let number = |name: &str| component.get::<f32>(name).unwrap_or(0.0);
        let name = |name: &str| component.get::<String>(name).unwrap_or_default();
        Self {
            kind: ShapeKind::parse(name("shape").as_bytes()),
            corner: ShapeCorner::parse(name("triangle_corner").as_bytes()),
            offset: (number("offset_x"), number("offset_y")),
            size: (number("size_x"), number("size_y")),
        }
    }

    pub(super) fn draw(
        &self,
        placement: Placement,
        color: Color,
        shader: Option<ShaderHandle>,
        mut queue: impl FnMut(DrawCommand),
    ) {
        let (origin_x, origin_y, rotation) = placement.transform;
        // Without a size of its own it has that of the entity.
        let size = |own: f32, entity: f32| {
            if own > 0.0 {
                own * placement.scale
            } else {
                entity
            }
        };
        let w = size(self.size.0, placement.size.0);
        let h = size(self.size.1, placement.size.1);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let to_world = |x: f32, y: f32| {
            let (x, y) = rotate_local(x, y, rotation);
            Vec2 {
                x: origin_x + x,
                y: origin_y + y,
            }
        };
        let (x0, y0) = self.offset;
        if matches!(self.kind, ShapeKind::Circle) {
            queue(DrawCommand::Circle {
                center: to_world(x0 + w * 0.5, y0 + h * 0.5),
                radius: (w.min(h) * 0.5).max(0.0001),
                color,
                shader,
            });
            return;
        }
        let (x1, y1) = (x0 + w, y0 + h);
        let [top_left, top_right, bottom_right, bottom_left] =
            [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| to_world(x, y));
        let mut triangle = |a, b, c, shader| {
            queue(DrawCommand::Triangle {
                a,
                b,
                c,
                color,
                shader,
            });
        };
        if matches!(self.kind, ShapeKind::Box) {
            triangle(top_left, top_right, bottom_right, shader.clone());
            triangle(top_left, bottom_right, bottom_left, shader);
            return;
        }
        let (a, b, c) = match self.corner {
            ShapeCorner::BottomLeft => (bottom_left, top_left, bottom_right),
            ShapeCorner::BottomRight => (bottom_right, top_right, bottom_left),
            ShapeCorner::TopLeft => (top_left, top_right, bottom_left),
            ShapeCorner::TopRight => (top_right, top_left, bottom_right),
        };
        triangle(a, b, c, shader);
    }
}

#[cfg(test)]
mod tests {
    use super::super::component_scan::CachedKind;
    use super::*;
    use crate::hierarchy::Entity;

    /// Two equal entities with a component each. The first is drawn here, the
    /// second by its `update`.
    struct Pair {
        lua: Lua,
        updates: DrawableUpdates,
        render_state: crate::renderer::SharedRenderState,
        entities: EntityMap,
        drawables: Drawables,
        filter: TextureFilter,
    }

    const DT: f32 = 0.06;

    impl Pair {
        fn new(kind: &str) -> Self {
            let (lua, render_state) = super::super::tests::lua_with_core_components();
            let images = [(64, 32), (5, 4)].map(|(width, height)| {
                ImageHandle::from_rgba_image(image::RgbaImage::new(width, height))
            });
            lua.globals()
                .set("images", images.to_vec())
                .expect("images");
            lua.load(format!(
                r#"
                worlds = {{}}
                for index = 1, 2 do
                    local parent = {{ id = 1, x = 10, y = 20, size_x = 100, size_y = 50, rotation = 0.3, scale = 2 }}
                    local component = table.clone(core.{kind})
                    local entity = {{
                        id = 2, x = 1, y = 2, size_x = 8, size_y = 6, parent = parent,
                        components = {{ component }},
                    }}
                    component.awake(entity, component)
                    if "{kind}" ~= "Rect2D" and "{kind}" ~= "Shape2D" then
                        component.image = images[1]
                    end
                    worlds[index] = {{ parent, entity, component }}
                end
                function edit(source)
                    for _, world in worlds do
                        assert(loadstring("local parent, entity, component = ... " .. source))(unpack(world))
                    end
                end
                "#
            ))
            .exec()
            .expect("entities");
            let core = lua.globals().get::<Table>("core").expect("core");
            Self {
                updates: DrawableUpdates::new(&core).expect("updates"),
                entities: EntityMap::default(),
                drawables: Drawables::default(),
                filter: TextureFilter::Nearest,
                render_state,
                lua,
            }
        }

        fn world(&self, index: usize) -> (Table, Table) {
            let (_, entity, component) = self
                .lua
                .load(format!("return unpack(worlds[{index}])"))
                .eval::<(Table, Table, Table)>()
                .expect("world");
            (entity, component)
        }

        /// Run an edit, draw both, check that they look the same and return
        /// whether the first one could be drawn here.
        fn draws(&mut self, edit: &str) -> bool {
            let run: Function = self.lua.globals().get("edit").expect("edit");
            run.call::<()>(edit).expect(edit);
            let (entity, component) = self.world(1);
            self.entities =
                EntityMap::from_iter([(2, Entity::new(&self.lua, 2, &entity).expect("entity"))]);
            let record = ComponentRecord {
                kind: CachedKind::Drawable,
                entity: 2,
                index: 1,
                address: component.to_pointer() as usize,
            };
            let mut commands = Vec::new();
            self.drawables.begin_frame();
            let settings = DrawSettings {
                updates: &self.updates,
                entities: &self.entities,
                filter: self.filter,
                dt: DT,
            };
            let handled = self
                .drawables
                .queue(&self.lua, &[record], &settings, &mut commands)
                .expect("draw");
            self.drawables.end_frame();
            if handled == 0 {
                assert!(commands.is_empty(), "drawn in part after `{edit}`");
                commands = self.update(1);
            }
            let expected = self.update(2);
            assert_eq!(text(&commands), text(&expected), "after `{edit}`");
            let state = |index| {
                let (_, component) = self.world(index);
                ["frame", "__frame_time", "playing"]
                    .map(|name| format!("{:?}", component.raw_get::<mlua::Value>(name)))
            };
            assert_eq!(state(1), state(2), "after `{edit}`");
            handled == 1
        }

        fn update(&self, index: usize) -> Vec<DrawCommand> {
            let (entity, component) = self.world(index);
            let queued = self.render_state.lock().expect("state").queued();
            component
                .get::<Function>("update")
                .expect("update")
                .call::<()>((entity, component, DT))
                .expect("an update without errors");
            self.render_state
                .lock()
                .expect("state")
                .queued_since(queued)
                .to_vec()
        }
    }

    fn text(commands: &[DrawCommand]) -> Vec<String> {
        commands
            .iter()
            .map(|command| match command {
                DrawCommand::Rect {
                    x,
                    y,
                    w,
                    h,
                    rotation,
                    offset,
                    color,
                    shader,
                } => format!(
                    "{x} {y} {w} {h} {rotation} {offset:?} {color:?} {}",
                    shader.is_some()
                ),
                DrawCommand::Image {
                    image,
                    dest,
                    source,
                    rotation,
                    pivot,
                    tint,
                    filter,
                    shader,
                } => format!(
                    "{:?} {dest:?} {source:?} {rotation} {pivot:?} {tint:?} {filter:?} {}",
                    image.dimensions(),
                    shader.is_some()
                ),
                DrawCommand::Circle {
                    center,
                    radius,
                    color,
                    ..
                } => format!("{center:?} {radius} {color:?}"),
                DrawCommand::Triangle { a, b, c, color, .. } => {
                    format!("{a:?} {b:?} {c:?} {color:?}")
                }
                _ => panic!("unexpected command"),
            })
            .collect()
    }

    #[test]
    fn components_look_as_their_update_draws_them_after_every_edit() {
        // Edits, and whether the component is still an ordinary one after it.
        let common = [
            ("", true),
            ("entity.x = 7", true),
            ("entity.rotation = 1.5", true),
            ("entity.rotation_pivot = 'Middle'", true),
            ("entity.pivot_x = 0.25", true),
            ("entity.size_x = 20", true),
            ("parent.x = -4", true),
            ("parent.scale = 0.5", true),
            ("parent.scale = nil", true),
            ("entity.anchor_x = 1", true),
            ("entity.parent = nil", true),
            ("entity.parent = parent", true),
            ("component.color.r = 99", true),
            ("component.color = { r = 1, g = 2, b = 300, a = -4 }", true),
            ("component.color.g = '7'", false),
            ("component.color.g = 7", true),
            ("component.visible = nil", true),
            ("component.visible = 1", true),
            ("component.enabled = true", true),
            ("component.unrelated = 5", true),
            ("entity.x = '7'", false),
            ("entity.x = 7", true),
            ("setmetatable(entity, {})", false),
            ("setmetatable(entity, nil)", true),
            ("setmetatable(component, {})", false),
            ("setmetatable(component, nil)", true),
            ("setmetatable(component.color, {})", false),
            ("component.color = { r = 1, g = 2, b = 3, a = 4 }", true),
            ("component.NEOLOVE_CAMERA = true", false),
            ("component.NEOLOVE_CAMERA = nil", true),
        ];
        let image = [
            ("component.filter = 'smooth'", true),
            ("component.filter = 'inherit'", true),
            ("component.filter = 4", true),
            ("component.filter = nil", true),
            ("component.image = images[2]", true),
            ("component.image = nil", true),
            ("component.image = images[1]", true),
        ];
        let source = [
            ("component.source_w = 4", true),
            ("component.source_h = 3", true),
            ("component.sourceX = 2", true),
            ("component.source_x = 62", true),
            ("component.source_w = nil component.sourceWidth = 9", true),
            ("component.source_y = '1'", false),
            ("component.source_y = nil component.source_h = -1", true),
        ];
        let sheet = [
            ("component.fps = 40", true),
            ("component.frame_width = 16", true),
            ("component.frame_height = 9", true),
            ("component.spacing = 2 component.margin = 1", true),
            ("component.columns = 2", true),
            ("component.frame_count = 3", true),
            ("", true),
            ("component.looping = false component.frame = 0", true),
            ("", true),
            ("", true),
            ("component.playing = true component.looping = true", true),
            ("component.frame = 1.5", false),
            ("component.frame = 1", true),
            ("component.frame = nil", false),
            ("", true),
            ("component.playing = nil", true),
            ("component.fps = 0/0 component.playing = true", true),
        ];
        let shape = [
            ("component.shape = 'Circle'", true),
            ("component.size_x = 30", true),
            ("component.offset_y = 4", true),
            ("component.shape = 'triangle'", true),
            ("component.triangle_corner = 'BR'", true),
            ("component.triangle_corner = 'topleft'", true),
            ("component.triangle_corner = 'tr'", true),
            ("component.triangle_corner = nil", true),
            ("component.shape = 5", false),
            ("component.shape = nil", true),
            ("component.size_y = -3", true),
            ("entity.size_y = 0", true),
        ];
        for (kind, own) in [
            ("Rect2D", vec![]),
            ("Sprite2D", [&image[..], &source].concat()),
            ("Image2D", [&image[..], &source].concat()),
            ("SpriteSheet2D", [&image[..], &sheet].concat()),
            ("Shape2D", shape.to_vec()),
        ] {
            let mut pair = Pair::new(kind);
            for (edit, ordinary) in common.iter().chain(&own) {
                assert_eq!(pair.draws(edit), *ordinary, "{kind} after `{edit}`");
            }
            pair.filter = TextureFilter::Smooth;
            // Off or invisible, nothing is drawn or animated.
            for edit in ["component.visible = false", "component.enabled = false"] {
                let (entity, _) = pair.world(1);
                let before = pair.drawables.frame;
                pair.lua
                    .globals()
                    .get::<Function>("edit")
                    .unwrap()
                    .call::<()>(edit)
                    .unwrap();
                pair.entities =
                    EntityMap::from_iter([(2, Entity::new(&pair.lua, 2, &entity).unwrap())]);
                let record = ComponentRecord {
                    kind: CachedKind::Drawable,
                    entity: 2,
                    index: 1,
                    address: pair.world(1).1.to_pointer() as usize,
                };
                let settings = DrawSettings {
                    updates: &pair.updates,
                    entities: &pair.entities,
                    filter: pair.filter,
                    dt: DT,
                };
                pair.drawables.begin_frame();
                assert_eq!(pair.drawables.frame, before + 1);
                let mut commands = Vec::new();
                let handled = pair
                    .drawables
                    .queue(&pair.lua, &[record], &settings, &mut commands);
                assert_eq!((handled.unwrap(), commands.len()), (1, 0), "{kind}");
            }
        }
    }

    #[test]
    fn images_are_let_go_once_nothing_shows_them() {
        let mut pair = Pair::new("Sprite2D");
        assert!(pair.draws(""));
        assert_eq!(pair.drawables.images.known.len(), 1);
        assert!(pair.draws("component.image = images[2]"));
        assert_eq!(pair.drawables.images.known.len(), 1);
        assert!(pair.draws("component.image = nil"));
        assert!(pair.drawables.images.known.is_empty());
    }

    #[test]
    fn removed_and_replaced_components_are_not_drawn() {
        let mut pair = Pair::new("Rect2D");
        assert!(pair.draws(""));
        let (entity, component) = pair.world(1);
        pair.entities = EntityMap::from_iter([(2, Entity::new(&pair.lua, 2, &entity).unwrap())]);
        let record = ComponentRecord {
            kind: CachedKind::Drawable,
            entity: 2,
            index: 1,
            address: component.to_pointer() as usize,
        };
        pair.lua.globals().set("entity", &entity).unwrap();
        for (edit, handled) in [
            ("saved = entity.components[1]", 1),
            ("entity.components[1] = table.clone(saved)", 0),
            ("entity.components[1] = nil", 0),
            ("entity.components = nil", 0),
            ("entity.components = { saved }", 1),
            ("saved.update = function() end", 0),
        ] {
            pair.lua.load(edit).exec().expect(edit);
            let settings = DrawSettings {
                updates: &pair.updates,
                entities: &pair.entities,
                filter: pair.filter,
                dt: DT,
            };
            pair.drawables.begin_frame();
            let mut commands = Vec::new();
            let count = pair
                .drawables
                .queue(&pair.lua, &[record], &settings, &mut commands)
                .unwrap();
            assert_eq!(
                (count, commands.len()),
                (handled, handled),
                "after `{edit}`"
            );
        }
    }
}
