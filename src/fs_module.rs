use mlua::{Lua, Table};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            Component::Normal(part) => normalized.push(part),
            Component::RootDir | Component::Prefix(_) => {
                normalized.push(component.as_os_str());
            }
        }
    }
    normalized
}

/// Whether the existing `path` is in the folder `root`, wherever links lead and
/// however either is spelled: Windows also has short (`RUNNER~1`) and `\\?\` names.
pub(crate) fn is_inside(root: &Path, path: &Path) -> bool {
    match (fs::canonicalize(root), fs::canonicalize(path)) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

/// Writes a file so that it has its old or its new content, whenever the
/// computer stops or the disk is full.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    // A link stays a link.
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut name = std::ffi::OsString::from(".");
    name.push(target.file_name().unwrap_or_default());
    name.push(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let temporary = target.with_file_name(name);
    let mut file = match fs::File::create_new(&temporary) {
        Ok(file) => file,
        // The file may be writable although its folder is not.
        Err(_) => return fs::write(&target, bytes),
    };
    let result = file.write_all(bytes).and_then(|()| {
        if let Ok(old) = fs::metadata(&target) {
            if old.permissions().readonly() {
                return Err(std::io::ErrorKind::PermissionDenied.into());
            }
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, &target)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn resolve_path(root: &Path, input: &str) -> mlua::Result<PathBuf> {
    let path = PathBuf::from(input);
    let candidate = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    Ok(normalize_path(&candidate))
}

fn resolve_read_path(resource_root: &Path, data_root: &Path, input: &str) -> mlua::Result<PathBuf> {
    let data_path = resolve_path(data_root, input)?;
    if !matches!(fs::symlink_metadata(&data_path), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        || Path::new(input).is_absolute()
        || data_root == resource_root
    {
        return Ok(data_path);
    }
    resolve_path(resource_root, input)
}

fn ensure_parent_dir(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

fn io_error(action: &str, path: &Path, error: &std::io::Error) -> mlua::Error {
    mlua::Error::external(format!("failed to {action} '{}': {error}", path.display()))
}

fn io_pair_error(action: &str, from: &Path, to: &Path, error: &std::io::Error) -> mlua::Error {
    mlua::Error::external(format!(
        "failed to {action} '{}' -> '{}': {error}",
        from.display(),
        to.display()
    ))
}

fn contextual_io_error(action: &str, path: &Path, error: std::io::Error) -> std::io::Error {
    std::io::Error::new(
        error.kind(),
        format!("failed to {action} '{}': {error}", path.display()),
    )
}

fn contextual_io_pair_error(
    action: &str,
    from: &Path,
    to: &Path,
    error: std::io::Error,
) -> std::io::Error {
    std::io::Error::new(
        error.kind(),
        format!(
            "failed to {action} '{}' -> '{}': {error}",
            from.display(),
            to.display()
        ),
    )
}

fn path_to_project_string(root: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(root).unwrap_or(path);
    let value = relative.to_string_lossy().replace('\\', "/");
    if value.is_empty() {
        ".".to_string()
    } else {
        value
    }
}

#[cfg(all(
    feature = "dialogs",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
fn picked_path_to_string(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

fn is_webasm_target() -> bool {
    cfg!(target_arch = "wasm32")
}

fn is_mobile_target() -> bool {
    crate::mobile_module::is_mobile()
}

fn is_android_target() -> bool {
    cfg!(target_os = "android")
}

#[cfg(all(
    feature = "dialogs",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
fn pick_file() -> Option<String> {
    rfd::FileDialog::new()
        .pick_file()
        .map(picked_path_to_string)
}

#[cfg(any(
    not(feature = "dialogs"),
    target_arch = "wasm32",
    target_os = "android"
))]
fn pick_file() -> Option<String> {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    eprintln!(
        "fs.pickFile: {}",
        crate::platform::left_out("file dialogs", "dialogs")
    );
    None
}

#[cfg(all(
    feature = "dialogs",
    not(target_arch = "wasm32"),
    not(target_os = "android")
))]
fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(picked_path_to_string)
}

#[cfg(any(
    not(feature = "dialogs"),
    target_arch = "wasm32",
    target_os = "android"
))]
fn pick_folder() -> Option<String> {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    eprintln!(
        "fs.pickFolder: {}",
        crate::platform::left_out("file dialogs", "dialogs")
    );
    None
}

fn create_walk_entry(lua: &Lua, root: &Path, path: &Path) -> mlua::Result<Table> {
    let metadata = fs::symlink_metadata(path).map_err(|error| io_error("stat", path, &error))?;
    let entry = lua.create_table()?;
    let is_file = metadata.is_file();
    let is_dir = metadata.is_dir();
    let kind = if metadata.is_symlink() {
        "symlink"
    } else if is_dir {
        "directory"
    } else {
        "file"
    };
    entry.set("isSymlink", metadata.is_symlink())?;
    entry.set("size", metadata.len())?;
    entry.set("readonly", metadata.permissions().readonly())?;
    entry.set(
        "modified",
        metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|time| time.as_secs_f64()),
    )?;
    entry.set("path", path_to_project_string(root, path))?;
    entry.set(
        "name",
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| ".".to_string()),
    )?;
    entry.set("kind", kind)?;
    entry.set("isFile", is_file)?;
    entry.set("isDir", is_dir)?;
    entry.set("is_file", is_file)?;
    entry.set("is_dir", is_dir)?;
    Ok(entry)
}

fn collect_walk_entries(
    path: &Path,
    recursive: bool,
    entries: &mut Vec<PathBuf>,
) -> std::io::Result<()> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(contextual_io_error("inspect walk path", path, error)),
    };
    if metadata.is_symlink() || metadata.is_file() {
        entries.push(path.to_path_buf());
        return Ok(());
    }

    let mut children = Vec::new();
    for entry in
        fs::read_dir(path).map_err(|error| contextual_io_error("read directory", path, error))?
    {
        let entry =
            entry.map_err(|error| contextual_io_error("read directory entry", path, error))?;
        children.push(entry.path());
    }
    children.sort();

    for child in children {
        entries.push(child.clone());
        if recursive && fs::symlink_metadata(&child)?.is_dir() {
            collect_walk_entries(&child, true, entries)?;
        }
    }

    Ok(())
}

fn canonical_destination(path: &Path) -> std::io::Result<PathBuf> {
    if path.exists() {
        return fs::canonicalize(path);
    }
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("destination has no existing ancestor"))?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("destination has no file name"))?;
    Ok(canonical_destination(parent)?.join(name))
}

fn copy_path(source: &Path, destination: &Path) -> std::io::Result<()> {
    if source == destination {
        return Err(std::io::Error::other("source and destination are the same"));
    }
    if destination.exists() && fs::canonicalize(source)? == fs::canonicalize(destination)? {
        return Err(std::io::Error::other(
            "source and destination resolve to the same path",
        ));
    }
    #[cfg(unix)]
    if let Ok(target_metadata) = fs::metadata(destination) {
        use std::os::unix::fs::MetadataExt;
        let source_metadata = fs::metadata(source)?;
        if source_metadata.dev() == target_metadata.dev()
            && source_metadata.ino() == target_metadata.ino()
        {
            return Err(std::io::Error::other(
                "source and destination refer to the same file",
            ));
        }
    }
    if fs::symlink_metadata(source)?.is_symlink() {
        return Err(std::io::Error::other(
            "copying symlinks is unsupported; copy their explicit target instead",
        ));
    }
    if source.is_dir() {
        if canonical_destination(destination)?.starts_with(fs::canonicalize(source)?) {
            return Err(std::io::Error::other("cannot copy a directory into itself"));
        }
        fs::create_dir_all(destination).map_err(|error| {
            contextual_io_pair_error("create directory", source, destination, error)
        })?;
        let mut children = Vec::new();
        for entry in fs::read_dir(source).map_err(|error| {
            contextual_io_pair_error("read directory", source, destination, error)
        })? {
            let entry = entry.map_err(|error| {
                contextual_io_pair_error("read directory entry", source, destination, error)
            })?;
            children.push(entry.path());
        }
        children.sort();
        for child in children {
            let child_destination = destination.join(
                child
                    .file_name()
                    .ok_or_else(|| std::io::Error::other("missing child file name"))?,
            );
            copy_path(&child, &child_destination)?;
        }
        return Ok(());
    }

    ensure_parent_dir(destination)?;
    fs::copy(source, destination)
        .map_err(|error| contextual_io_pair_error("copy file", source, destination, error))?;
    Ok(())
}

pub(crate) fn add_fs_module(lua: &Lua, env_root: PathBuf) -> mlua::Result<()> {
    add_fs_module_with_data_root(lua, env_root.clone(), env_root)
}

pub(crate) fn add_fs_module_with_data_root(
    lua: &Lua,
    resource_root: PathBuf,
    data_root: PathBuf,
) -> mlua::Result<()> {
    let module = lua.create_table()?;

    module.set(
        "isWebasm",
        lua.create_function(|_lua, ()| Ok(is_webasm_target()))?,
    )?;
    module.set(
        "isWebAssembly",
        lua.create_function(|_lua, ()| Ok(is_webasm_target()))?,
    )?;
    module.set(
        "isMobile",
        lua.create_function(|_lua, ()| Ok(is_mobile_target()))?,
    )?;
    module.set(
        "isAndroid",
        lua.create_function(|_lua, ()| Ok(is_android_target()))?,
    )?;
    module.set(
        "openFilePicker",
        lua.create_function(|_lua, ()| Ok(pick_file()))?,
    )?;
    module.set(
        "openFolderPicker",
        lua.create_function(|_lua, ()| Ok(pick_folder()))?,
    )?;

    module.set(
        "getDataDirectory",
        lua.create_function({
            let data_root = data_root.clone();
            move |_lua, ()| Ok(data_root.to_string_lossy().into_owned())
        })?,
    )?;
    module.set(
        "dataPath",
        lua.create_function({
            let data_root = data_root.clone();
            move |_lua, path: String| {
                Ok(resolve_path(&data_root, &path)?
                    .to_string_lossy()
                    .into_owned())
            }
        })?,
    )?;

    let stat_resources = resource_root.clone();
    let stat_data = data_root.clone();
    module.set(
        "stat",
        lua.create_function(move |lua, input: String| {
            let path = resolve_read_path(&stat_resources, &stat_data, &input)?;
            match fs::symlink_metadata(&path) {
                Ok(_) => create_walk_entry(lua, &stat_data, &path).map(Some),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(io_error("stat", &path, &error)),
            }
        })?,
    )?;

    let read_resource_root = resource_root.clone();
    let read_data_root = data_root.clone();
    module.set(
        "readFile",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_read_path(&read_resource_root, &read_data_root, &path)?;
            fs::read_to_string(&path).map_err(|error| io_error("read file", &path, &error))
        })?,
    )?;

    let read_bytes_resource_root = resource_root.clone();
    let read_bytes_data_root = data_root.clone();
    module.set(
        "readBytes",
        lua.create_function(move |lua, path: String| {
            let path = resolve_read_path(&read_bytes_resource_root, &read_bytes_data_root, &path)?;
            let bytes = fs::read(&path).map_err(|error| io_error("read file", &path, &error))?;
            lua.create_string(&bytes)
        })?,
    )?;

    let write_root = data_root.clone();
    module.set(
        "writeFile",
        lua.create_function(move |_lua, (path, content): (String, mlua::String)| {
            let path = resolve_path(&write_root, &path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| io_error("create directory", parent, &error))?;
            }
            fs::write(&path, content.as_bytes())
                .map_err(|error| io_error("write file", &path, &error))
        })?,
    )?;

    let append_root = data_root.clone();
    module.set(
        "appendFile",
        lua.create_function(move |_lua, (path, content): (String, mlua::String)| {
            let path = resolve_path(&append_root, &path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)
                    .map_err(|error| io_error("create directory", parent, &error))?;
            }
            let mut file = OpenOptions::new()
                .append(true)
                .create(true)
                .open(&path)
                .map_err(|error| io_error("open file for append", &path, &error))?;
            file.write_all(&content.as_bytes())
                .map_err(|error| io_error("append file", &path, &error))
        })?,
    )?;

    let exists_resource_root = resource_root.clone();
    let exists_data_root = data_root.clone();
    module.set(
        "exists",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_read_path(&exists_resource_root, &exists_data_root, &path)?;
            Ok(path.exists())
        })?,
    )?;

    let is_file_resource_root = resource_root.clone();
    let is_file_data_root = data_root.clone();
    module.set(
        "isFile",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_read_path(&is_file_resource_root, &is_file_data_root, &path)?;
            Ok(path.is_file())
        })?,
    )?;

    let is_dir_resource_root = resource_root.clone();
    let is_dir_data_root = data_root.clone();
    module.set(
        "isDir",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_read_path(&is_dir_resource_root, &is_dir_data_root, &path)?;
            Ok(path.is_dir())
        })?,
    )?;

    let mkdir_root = data_root.clone();
    module.set(
        "createDir",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_path(&mkdir_root, &path)?;
            fs::create_dir_all(&path).map_err(|error| io_error("create directory", &path, &error))
        })?,
    )?;

    let walk_resource_root = resource_root.clone();
    let walk_data_root = data_root.clone();
    module.set(
        "walk",
        lua.create_function(
            move |lua, (path, recursive): (Option<String>, Option<bool>)| {
                let start = match path {
                    Some(path) => resolve_read_path(&walk_resource_root, &walk_data_root, &path)?,
                    None => walk_data_root.clone(),
                };
                let mut entries = Vec::new();
                collect_walk_entries(&start, recursive.unwrap_or(true), &mut entries)
                    .map_err(|error| io_error("walk path", &start, &error))?;
                let result = lua.create_table()?;
                let display_root = if start.starts_with(&walk_data_root) {
                    &walk_data_root
                } else if start.starts_with(&walk_resource_root) {
                    &walk_resource_root
                } else {
                    &start
                };
                for path in entries {
                    result.push(create_walk_entry(lua, display_root, &path)?)?;
                }
                Ok(result)
            },
        )?,
    )?;

    let rename_data_root = data_root.clone();
    module.set(
        "rename",
        lua.create_function(move |_lua, (from, to): (String, String)| {
            let from = resolve_path(&rename_data_root, &from)?;
            let to = resolve_path(&rename_data_root, &to)?;
            ensure_parent_dir(&to)
                .map_err(|error| io_error("create parent directory", &to, &error))?;
            fs::rename(&from, &to).map_err(|error| io_pair_error("rename", &from, &to, &error))
        })?,
    )?;

    let copy_resource_root = resource_root;
    let copy_data_root = data_root.clone();
    module.set(
        "copy",
        lua.create_function(move |_lua, (from, to): (String, String)| {
            let from = resolve_read_path(&copy_resource_root, &copy_data_root, &from)?;
            let to = resolve_path(&copy_data_root, &to)?;
            copy_path(&from, &to).map_err(|error| io_pair_error("copy", &from, &to, &error))
        })?,
    )?;

    let rm_root = data_root;
    module.set(
        "removeFile",
        lua.create_function(move |_lua, path: String| {
            let path = resolve_path(&rm_root, &path)?;
            match fs::remove_file(&path) {
                Ok(()) => Ok(true),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(err) => Err(io_error("remove file", &path, &err)),
            }
        })?,
    )?;

    lua.globals().set("fs", module)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("neolove_{name}_{unique}"))
    }

    #[cfg(unix)]
    #[test]
    fn copy_rejects_file_aliases_and_stat_preserves_broken_links() -> mlua::Result<()> {
        let root = temp_root("file_alias");
        fs::create_dir_all(root.join("resources")).map_err(mlua::Error::external)?;
        fs::write(root.join("original"), "keep me").map_err(mlua::Error::external)?;
        fs::hard_link(root.join("original"), root.join("alias")).map_err(mlua::Error::external)?;
        assert!(copy_path(&root.join("original"), &root.join("alias")).is_err());
        assert_eq!(
            fs::read_to_string(root.join("original")).map_err(mlua::Error::external)?,
            "keep me"
        );
        std::os::unix::fs::symlink(root.join("missing"), root.join("broken"))
            .map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_fs_module_with_data_root(&lua, root.join("resources"), root.clone())?;
        lua.load("assert(fs.stat('broken').isSymlink)").exec()?;
        fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[cfg(unix)]
    #[test]
    fn symlink_cycles_are_listed_without_recursing_and_copy_aliases_rejected() -> std::io::Result<()>
    {
        use std::os::unix::fs::symlink;
        let root = temp_root("symlink_cycle");
        fs::create_dir_all(root.join("source"))?;
        symlink(root.join("source"), root.join("source/loop"))?;
        symlink(root.join("source"), root.join("alias"))?;
        let mut entries = Vec::new();
        collect_walk_entries(&root.join("source"), true, &mut entries)?;
        assert_eq!(entries.len(), 1);
        assert!(copy_path(&root.join("source"), &root.join("alias/copy")).is_err());
        assert!(!root.join("source/copy").exists());
        fs::remove_dir_all(root)
    }

    #[test]
    fn stat_reports_binary_file_size_and_missing_paths() -> mlua::Result<()> {
        let root = temp_root("stat");
        fs::create_dir_all(&root).map_err(mlua::Error::external)?;
        let lua = Lua::new();
        add_fs_module(&lua, root.clone())?;
        lua.load(
            r#"
            fs.writeFile("binary.bin", "a\0b\255")
            local info = fs.stat("binary.bin")
            assert(info.size == 4 and info.isFile and not info.isSymlink)
            assert(fs.stat("missing") == nil)
            assert(fs.readBytes("binary.bin") == "a\0b\255")
        "#,
        )
        .exec()?;
        fs::remove_dir_all(root).map_err(mlua::Error::external)
    }

    #[test]
    fn replaced_files_are_whole_and_leave_nothing_behind() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("neolove-replace-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root)?;
        let path = root.join("a.neoscene");
        replace_file(&path, b"one")?;
        replace_file(&path, b"two")?;
        assert_eq!(fs::read(&path)?, b"two");
        #[cfg(unix)]
        {
            let link = root.join("link.neoscene");
            std::os::unix::fs::symlink(&path, &link)?;
            replace_file(&link, b"three")?;
            assert!(fs::symlink_metadata(&link)?.is_symlink());
            assert_eq!(fs::read(&path)?, b"three");
            fs::remove_file(link)?;
        }
        let mut permissions = fs::metadata(&path)?.permissions();
        let writable = permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions)?;
        assert!(replace_file(&path, b"four").is_err());
        fs::set_permissions(&path, writable)?;
        assert_ne!(fs::read(&path)?, b"four");
        assert!(replace_file(&root.join("missing/a"), b"x").is_err());
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        fs::remove_dir_all(root)
    }

    #[test]
    fn resolve_path_allows_paths_outside_project_root() -> mlua::Result<()> {
        let root = PathBuf::from("/tmp/neolove_project");
        let result = resolve_path(&root, "../escape.txt")?;
        assert_eq!(result, PathBuf::from("/tmp/escape.txt"));
        Ok(())
    }

    #[test]
    fn copy_path_recurses_directories() -> std::io::Result<()> {
        let root = temp_root("fs_copy");
        let source = root.join("source");
        let destination = root.join("destination");
        fs::create_dir_all(source.join("nested"))?;
        fs::write(source.join("nested").join("file.txt"), "hello")?;

        copy_path(&source, &destination)?;

        assert_eq!(
            fs::read_to_string(destination.join("nested").join("file.txt"))?,
            "hello"
        );

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn collect_walk_entries_returns_sorted_descendants() -> std::io::Result<()> {
        let root = temp_root("fs_walk");
        fs::create_dir_all(root.join("b"))?;
        fs::write(root.join("a.txt"), "a")?;
        fs::write(root.join("b").join("c.txt"), "c")?;

        let mut entries = Vec::new();
        collect_walk_entries(&root, true, &mut entries)?;
        let rendered: Vec<String> = entries
            .iter()
            .map(|path| path_to_project_string(&root, path))
            .collect();
        assert_eq!(rendered, vec!["a.txt", "b", "b/c.txt"]);

        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn separate_data_root_writes_externally_and_reads_packaged_fallbacks() -> mlua::Result<()> {
        let root = temp_root("fs_roots");
        let resource_root = root.join("project");
        let data_root = root.join("game_data");
        let absolute_file = root.join("absolute.txt");
        fs::create_dir_all(&resource_root).map_err(mlua::Error::external)?;
        fs::create_dir_all(&data_root).map_err(mlua::Error::external)?;
        fs::write(resource_root.join("bundled.txt"), "bundled").map_err(mlua::Error::external)?;

        let lua = Lua::new();
        add_fs_module_with_data_root(&lua, resource_root.clone(), data_root.clone())?;
        lua.globals()
            .set("absoluteFile", absolute_file.to_string_lossy().into_owned())?;
        lua.globals().set("expectedWebasm", is_webasm_target())?;
        lua.load(
            r#"
            assert(fs.isWebasm() == expectedWebasm)
            assert(fs.isWebAssembly() == expectedWebasm)
            assert(fs.getDataDirectory() ~= "")
            assert(fs.readFile("bundled.txt") == "bundled")
            assert(fs.readBytes("bundled.txt") == "bundled")
            fs.writeFile("save/state.txt", "saved")
            assert(fs.readFile("save/state.txt") == "saved")
            fs.copy("bundled.txt", "copied.txt")
            fs.writeFile(absoluteFile, "absolute")
            assert(fs.dataPath("save/state.txt") ~= "")
            "#,
        )
        .exec()?;

        assert_eq!(
            fs::read_to_string(data_root.join("save/state.txt")).map_err(mlua::Error::external)?,
            "saved"
        );
        assert_eq!(
            fs::read_to_string(data_root.join("copied.txt")).map_err(mlua::Error::external)?,
            "bundled"
        );
        assert_eq!(
            fs::read_to_string(&absolute_file).map_err(mlua::Error::external)?,
            "absolute"
        );

        fs::remove_dir_all(root).map_err(mlua::Error::external)?;
        Ok(())
    }

    #[test]
    fn copy_path_rejects_copying_directory_into_itself() -> std::io::Result<()> {
        let root = temp_root("fs_copy_loop");
        let source = root.join("source");
        fs::create_dir_all(source.join("nested"))?;

        let error = copy_path(&source, &source.join("nested").join("copy"));
        assert!(error.is_err());

        fs::remove_dir_all(root)?;
        Ok(())
    }
}
