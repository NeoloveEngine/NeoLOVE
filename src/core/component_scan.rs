//! Finds the components that the renderer can draw without running their
//! `update` through Lua, without creating a Lua reference for each.
use mlua::{Lua, ffi};
use std::os::raw::c_int;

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

struct Keys {
    components: mlua::String,
    clip_children: mlua::String,
    update: mlua::String,
    rendering: mlua::String,
    camera: mlua::String,
    is_static: mlua::String,
}

#[derive(Default)]
pub(crate) struct ComponentScanner {
    keys: Option<Keys>,
}

impl ComponentScanner {
    /// List the entity's components that the caches can draw, if the others
    /// have nothing to update. Otherwise returns false, having added nothing.
    ///
    /// `known` tells which cache drew a component last frame. Those are listed
    /// without reading them. If one has changed since, its cache notices when
    /// it is drawn, and the caller then runs whatever `update` it has now.
    /// `kind_of_update` tells what an `update` function does, if known.
    pub(crate) fn scan(
        &mut self,
        lua: &Lua,
        id: usize,
        entity: &mlua::RegistryKey,
        known: impl Fn(usize) -> Option<CachedKind>,
        kind_of_update: impl Fn(usize) -> Option<UpdateKind>,
        records: &mut Vec<ComponentRecord>,
    ) -> mlua::Result<bool> {
        if self.keys.is_none() {
            self.keys = Some(Keys {
                components: lua.create_string("components")?,
                clip_children: lua.create_string("clip_children")?,
                update: lua.create_string("update")?,
                rendering: lua.create_string("NEOLOVE_RENDERING")?,
                camera: lua.create_string("NEOLOVE_CAMERA")?,
                is_static: lua.create_string("is_static")?,
            });
        }
        let keys = self.keys.as_ref().expect("keys were just created");
        let found = records.len();
        let complete = lua.exec_raw_lua(|raw| {
            let state = raw.state();
            // SAFETY: every push is matched by the final `settop`,
            // `checkstack` reserves room for them, and raw reads run no
            // metamethods, so no Lua error can unwind through this frame.
            unsafe {
                let top = ffi::lua_gettop(state);
                if ffi::lua_checkstack(state, 12) == 0 {
                    return false;
                }
                let push = |key: &mlua::String| mlua::IntoLua::push_into_stack(key, raw).is_ok();
                let complete = mlua::IntoLua::push_into_stack(entity, raw).is_ok()
                    && scan_raw(state, keys, &push, id, &known, &kind_of_update, records);
                ffi::lua_settop(state, top);
                complete
            }
        });
        if !complete {
            records.truncate(found);
        }
        Ok(complete)
    }
}

/// List the components of the entity on top of the stack; see
/// [`ComponentScanner::scan`].
///
/// SAFETY: `state` must be the current state of the Lua instance that owns the
/// keys, with at least 8 free stack slots. Leaves values pushed.
unsafe fn scan_raw(
    state: *mut ffi::lua_State,
    keys: &Keys,
    push: &impl Fn(&mlua::String) -> bool,
    id: usize,
    known: &impl Fn(usize) -> Option<CachedKind>,
    kind_of_update: &impl Fn(usize) -> Option<UpdateKind>,
    records: &mut Vec<ComponentRecord>,
) -> bool {
    unsafe {
        let entity = ffi::lua_gettop(state);
        let plain_table = |index: c_int| {
            ffi::lua_type(state, index) == ffi::LUA_TTABLE
                && ffi::lua_getmetatablepointer(state, index).is_null()
        };
        // Leaves the field on top of the stack.
        let get = |table: c_int, key: &mlua::String| {
            push(key) && {
                ffi::lua_rawget(state, table);
                true
            }
        };
        if !plain_table(entity)
            || !get(entity, &keys.clip_children)
            || ffi::lua_toboolean(state, -1) != 0
            || !get(entity, &keys.components)
            || !plain_table(-1)
        {
            return false;
        }
        let components = ffi::lua_gettop(state);
        for index in 1.. {
            if ffi::lua_rawgeti_(state, components, index) == ffi::LUA_TNIL {
                return true;
            }
            let component = components + 1;
            let address = ffi::lua_topointer(state, component) as usize;
            let kind = known(address).map(UpdateKind::Draw).or_else(|| {
                if !plain_table(component)
                    || !get(component, &keys.update)
                    || ffi::lua_type(state, -1) != ffi::LUA_TFUNCTION
                {
                    return None;
                }
                let kind = kind_of_update(ffi::lua_topointer(state, -1) as usize)?;
                let renders = get(component, &keys.rendering) && ffi::lua_toboolean(state, -1) != 0;
                let expected = match kind {
                    UpdateKind::Draw(_) => {
                        renders
                            && get(component, &keys.camera)
                            && ffi::lua_toboolean(state, -1) == 0
                    }
                    UpdateKind::Idle => {
                        !renders
                            && get(component, &keys.is_static)
                            && ffi::lua_toboolean(state, -1) == 0
                    }
                };
                expected.then_some(kind)
            });
            match kind {
                Some(UpdateKind::Draw(kind)) => {
                    records.push(ComponentRecord {
                        kind,
                        entity: id,
                        index: index as usize,
                        address,
                    });
                }
                Some(UpdateKind::Idle) => {}
                None => return false,
            }
            ffi::lua_settop(state, components);
        }
        unreachable!("the loop returns at the end of the components")
    }
}
