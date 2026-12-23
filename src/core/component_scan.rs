//! Finds the components that the renderer can draw without running their
//! `update` through Lua, without creating a Lua reference for each.
use crate::raw_table::{RawTable, keys};

/// Which cache draws a component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CachedKind {
    #[cfg(not(neolove_2d))]
    Mesh,
    Drawable,
}

/// What running a component's `update` amounts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdateKind {
    /// Drawing something that a cache can draw.
    Draw(CachedKind),
    /// Nothing, unless the component is static: 2D bodies and colliders.
    Idle,
}

/// A component that one of the caches can draw.
#[derive(Clone, Copy)]
pub(crate) struct ComponentRecord {
    pub kind: CachedKind,
    pub entity: usize,
    /// One-based position in the entity's components.
    pub index: usize,
    /// Address of the component table.
    pub address: usize,
}

keys! {
    /// What decides how an entity and its components are updated.
    ScanKeys {
        z, components, clip_children, update, enabled, is_static, NEOLOVE_RENDERING, NEOLOVE_CAMERA,
    }
}

/// List the entity's components that the caches can draw, if the others have
/// nothing to update. Otherwise returns false, having added nothing.
///
/// `kind_of_update` tells what an `update` function does, if known.
pub(crate) fn scan(
    entity: RawTable,
    keys: &ScanKeys,
    id: usize,
    kind_of_update: impl Fn(usize) -> Option<UpdateKind>,
    records: &mut Vec<ComponentRecord>,
) -> bool {
    if !entity.is_plain() || entity.get(&keys.clip_children).truthy() {
        return false;
    }
    let Some(components) = entity
        .get(&keys.components)
        .table()
        .filter(|components| components.is_plain())
        .and_then(RawTable::list)
    else {
        return false;
    };
    let found = records.len();
    for (index, component) in components.enumerate() {
        let kind = component
            .table()
            .filter(|component| component.is_plain())
            .and_then(|component| {
                let is_set = |key| component.get(key).truthy();
                let update = component.get(&keys.update);
                let kind = kind_of_update(update.identity())?;
                let renders = is_set(&keys.NEOLOVE_RENDERING);
                let expected = match kind {
                    UpdateKind::Draw(_) => renders && !is_set(&keys.NEOLOVE_CAMERA),
                    UpdateKind::Idle => !renders && !is_set(&keys.is_static),
                };
                expected.then_some(kind)
            });
        match kind {
            Some(UpdateKind::Draw(kind)) => records.push(ComponentRecord {
                kind,
                entity: id,
                index: index + 1,
                address: component.identity(),
            }),
            Some(UpdateKind::Idle) => {}
            None => {
                records.truncate(found);
                return false;
            }
        }
    }
    true
}

/// Ask the processor to load what [`scan`] needs of some entities, one step
/// for all of them at a time. In large scenes most of it is not in its cache.
pub(crate) fn prefetch<'a>(entities: impl Iterator<Item = RawTable<'a>> + Clone, keys: &ScanKeys) {
    let components = || {
        entities
            .clone()
            .filter_map(|entity| entity.get(&keys.components).table())
    };
    for entity in entities.clone() {
        entity.prefetch_field(&keys.components);
        entity.prefetch_field(&keys.clip_children);
    }
    components().for_each(RawTable::prefetch);
    components().for_each(RawTable::prefetch_contents);
    let each = || {
        components()
            .filter_map(RawTable::list)
            .flatten()
            .filter_map(|component| component.table())
    };
    each().for_each(RawTable::prefetch);
    for component in each() {
        component.prefetch_field(&keys.update);
        component.prefetch_field(&keys.NEOLOVE_RENDERING);
        component.prefetch_field(&keys.NEOLOVE_CAMERA);
    }
}
