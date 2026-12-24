//! `updater` Luau module: lets an exported desktop game replace its own files
//! with a newer release ZIP and start again.
//!
//! ```luau
//! if updater.available() then
//!     updater.install("https://example.com/linux.zip", function(ok, err) end)
//!     -- after ok: updater.restart()
//! end
//! ```
//! The ZIP holds one top-level folder (such as `linux/`) whose files are laid
//! over the folder that holds the game executable. On a Mac the folder is the
//! `.app` itself, so a ZIP of the new app will do. Files the ZIP does not name
//! are kept, so saves and mods survive. Replaced files are renamed `*.old`
//! first, which works on Windows while they are in use, and removed on the next
//! start.

use mlua::{Function, Lua, RegistryKey};
use std::cell::RefCell;
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};

const MAX_DOWNLOAD: usize = 512 * 1024 * 1024;

/// The packaged game's executable: the launcher the player started.
fn game_executable() -> Option<PathBuf> {
    let path = std::env::var_os("NEOLOVE_LAUNCHER_PATH")?;
    let path = PathBuf::from(path);
    path.is_file().then_some(path)
}

/// The folder that updates are laid over: the app itself for a Mac app.
fn game_folder() -> Option<PathBuf> {
    let executable = game_executable()?;
    crate::mac_app::containing(&executable).or(executable.parent()).map(Path::to_path_buf)
}

fn remove_leftovers(folder: &Path) {
    let mut pending = vec![folder.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                pending.push(path);
            } else if name.ends_with(".neolove-old") || name.ends_with(".neolove-new") {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Where a ZIP entry goes, without its top folder; `None` for folders and for
/// names that would leave the game folder.
fn destination(folder: &Path, name: &str) -> Option<PathBuf> {
    if name.ends_with('/') {
        return None;
    }
    let relative: PathBuf = Path::new(name).components().skip(1).collect();
    if relative.as_os_str().is_empty()
        || relative.components().any(|part| !matches!(part, Component::Normal(_)))
    {
        return None;
    }
    Some(folder.join(relative))
}

fn install(url: &str, folder: &Path) -> Result<usize, String> {
    if !url.starts_with("https://") {
        return Err("updates download over https only".into());
    }
    let (status, bytes) = crate::http::fetch_bytes(url)?;
    if status != 200 {
        return Err(format!("the update download returned HTTP {status}"));
    }
    if bytes.len() > MAX_DOWNLOAD {
        return Err("the update is too large".into());
    }
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| format!("the update is not a valid ZIP: {error}"))?;

    // Write every new file beside its target first, so a failed download or a
    // full disk leaves the installed game untouched.
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new();
    let result = (|| -> Result<(), String> {
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("could not read the update: {error}"))?;
            let Some(target) = destination(folder, entry.name()) else {
                continue;
            };
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
            }
            let mut contents = Vec::new();
            entry
                .read_to_end(&mut contents)
                .map_err(|error| format!("could not unpack {}: {error}", entry.name()))?;
            let temporary = sibling(&target, ".neolove-new");
            fs::write(&temporary, &contents)
                .map_err(|error| format!("could not write {}: {error}", temporary.display()))?;
            #[cfg(unix)]
            if let Some(mode) = entry.unix_mode() {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&temporary, fs::Permissions::from_mode(mode & 0o777));
            }
            staged.push((temporary, target));
        }
        Ok(())
    })();
    if let Err(error) = result {
        for (temporary, _) in staged {
            let _ = fs::remove_file(temporary);
        }
        return Err(error);
    }
    if staged.is_empty() {
        return Err("the update holds no files".into());
    }

    for (temporary, target) in &staged {
        if target.exists() {
            let old = sibling(target, ".neolove-old");
            let _ = fs::remove_file(&old);
            fs::rename(target, &old)
                .map_err(|error| format!("could not replace {}: {error}", target.display()))?;
        }
        fs::rename(temporary, target)
            .map_err(|error| format!("could not install {}: {error}", target.display()))?;
    }
    Ok(staged.len())
}

struct UpdaterState {
    sender: Sender<Result<usize, String>>,
    receiver: Receiver<Result<usize, String>>,
    callback: Option<RegistryKey>,
}

pub(crate) fn add_updater_module(lua: &Lua) -> mlua::Result<()> {
    if let Some(folder) = game_folder() {
        std::thread::spawn(move || remove_leftovers(&folder));
    }
    let (sender, receiver) = mpsc::channel();
    let state = Rc::new(RefCell::new(UpdaterState { sender, receiver, callback: None }));
    let module = lua.create_table()?;

    module.set("available", lua.create_function(|_, ()| Ok(game_folder().is_some()))?)?;
    module.set(
        "platform",
        lua.create_function(|_, ()| {
            Ok(if cfg!(windows) {
                "windows"
            } else if cfg!(target_os = "macos") {
                "macos"
            } else {
                "linux"
            })
        })?,
    )?;

    let install_state = state.clone();
    module.set(
        "install",
        lua.create_function(move |lua, (url, callback): (String, Function)| {
            let Some(folder) = game_folder() else {
                return Err(mlua::Error::external("this game was not started from an exported build"));
            };
            let mut state = install_state.borrow_mut();
            if state.callback.is_some() {
                return Err(mlua::Error::external("an update is already being installed"));
            }
            state.callback = Some(lua.create_registry_value(callback)?);
            let sender = state.sender.clone();
            std::thread::spawn(move || {
                let _ = sender.send(install(&url, &folder));
            });
            Ok(())
        })?,
    )?;

    module.set(
        "restart",
        lua.create_function(|_, ()| {
            let Some(executable) = game_executable() else {
                return Err(mlua::Error::external("this game was not started from an exported build"));
            };
            std::process::Command::new(&executable)
                .args(std::env::args_os().skip(1))
                .env_remove("NEOLOVE_LAUNCHER_PATH")
                .spawn()
                .map_err(|error| mlua::Error::external(format!("could not restart the game: {error}")))?;
            std::process::exit(0);
            #[allow(unreachable_code)]
            Ok(())
        })?,
    )?;

    let poll_state = state;
    module.set(
        "_poll",
        lua.create_function(move |lua, ()| {
            let (result, key) = {
                let mut state = poll_state.borrow_mut();
                let Ok(result) = state.receiver.try_recv() else {
                    return Ok(());
                };
                (result, state.callback.take())
            };
            let Some(key) = key else {
                return Ok(());
            };
            let callback: Function = lua.registry_value(&key)?;
            lua.remove_registry_value(key)?;
            let call = crate::lua_error::protect_lua_call("running updater callback", || match result {
                Ok(_) => callback.call::<()>((true, mlua::Value::Nil)),
                Err(error) => callback.call::<()>((false, error)),
            });
            if let Err(error) = call {
                eprintln!(
                    "\x1b[31mLua Error in updater callback:\x1b[0m\n{}",
                    crate::lua_error::describe_lua_error(&error)
                );
            }
            Ok(())
        })?,
    )?;

    lua.globals().set("updater", module)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_stay_inside_the_game_folder() {
        let folder = Path::new("/games/schach");
        assert_eq!(destination(folder, "linux/schach"), Some(folder.join("schach")));
        assert_eq!(
            destination(folder, "linux/schach_data/mods/README.md"),
            Some(folder.join("schach_data/mods/README.md"))
        );
        assert_eq!(destination(folder, "linux/"), None);
        assert_eq!(destination(folder, "linux/../evil"), None);
        assert_eq!(destination(folder, "schach"), None);
    }
}
