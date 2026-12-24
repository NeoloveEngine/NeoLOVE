//! The `gpu` module: the game's own programs for large calculations, written as
//! GLSL compute shaders and run on any graphics card with Vulkan.
//!
//! It has a Vulkan device of its own, so it also works in games that draw on the
//! CPU, on servers and in tests. Work is recorded and submitted as soon as the
//! device has finished what came before; only reading waits for it.
//!
//! Exported games without `gpu` in their code, and platforms without Vulkan, get
//! `unavailable`.

use mlua::Lua;
use std::path::PathBuf;

#[cfg(all(
    feature = "vulkan",
    feature = "shader-compiler",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
mod device;
#[cfg(all(
    feature = "vulkan",
    feature = "shader-compiler",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
mod program;
#[cfg(all(
    test,
    feature = "vulkan",
    feature = "shader-compiler",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
mod tests;

#[cfg(all(
    feature = "vulkan",
    feature = "shader-compiler",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
pub(crate) fn add_gpu_module(lua: &Lua, env_root: PathBuf) -> mlua::Result<()> {
    device::add_gpu_module(lua, env_root)
}

#[cfg(not(all(
    feature = "vulkan",
    feature = "shader-compiler",
    not(target_arch = "wasm32"),
    not(target_os = "android")
)))]
pub(crate) fn add_gpu_module(lua: &Lua, _env_root: PathBuf) -> mlua::Result<()> {
    let gpu = lua.create_table()?;
    gpu.set("isAvailable", lua.create_function(|_, ()| Ok(false))?)?;
    gpu.set(
        "deviceName",
        lua.create_function(|_, ()| Ok(None::<String>))?,
    )?;
    for name in ["load", "fromSource", "newBuffer"] {
        gpu.set(
            name,
            lua.create_function(|_, _: mlua::MultiValue| {
                Err::<(), _>(mlua::Error::external(
                    "gpu programs don't run on this platform; check gpu.isAvailable() first",
                ))
            })?,
        )?;
    }
    lua.globals().set("gpu", gpu)
}
