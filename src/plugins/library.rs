//! The packages that a person keeps on their computer, to use in any project:
//! `<name>/<version>.neopackage` files next to the editor's settings.
use std::path::{Path, PathBuf};

use super::{
    Family, Manifest, find_all,
    packages::{at, pack, peek, read_file, title_of},
    parse_version,
    resolve::Fetched,
    valid_name,
};

/// What a [`super::Record`] says of a package that came from here.
pub(crate) const SOURCE: &str = "library";
const FAMILY: Family = Family::Package;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_FOLDER: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn folder() -> PathBuf {
    #[cfg(test)]
    {
        // Never the packages of the person who runs the tests.
        TEST_FOLDER
            .with_borrow(Clone::clone)
            .unwrap_or_else(|| std::env::temp_dir().join("neolove-no-library"))
    }
    #[cfg(not(test))]
    {
        if let Some(folder) = std::env::var_os("NEOLOVE_PACKAGE_LIBRARY") {
            return PathBuf::from(folder);
        }
        crate::editor::global_config_path().with_file_name(FAMILY.folder())
    }
}

fn file(name: &str, version: &str) -> PathBuf {
    folder()
        .join(name)
        .join(format!("{version}.{}", FAMILY.extension()))
}

/// The versions of a package, oldest first.
pub(crate) fn versions(name: &str) -> Vec<String> {
    if !valid_name(name) {
        return Vec::new();
    }
    let mut versions: Vec<String> = std::fs::read_dir(folder().join(name))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file = entry.file_name().into_string().ok()?;
            let version = file.strip_suffix(&format!(".{}", FAMILY.extension()))?;
            parse_version(version).map(|_| version.to_owned())
        })
        .collect();
    versions.sort_by_key(|version| parse_version(version));
    versions
}

/// The version to give the next one that is made.
pub(crate) fn next_version(name: &str) -> String {
    versions(name)
        .last()
        .and_then(|version| parse_version(version))
        .map_or_else(
            || "1.0.0".into(),
            |[a, b, c]| format!("{a}.{b}.{}", c.saturating_add(1)),
        )
}

/// The newest version that `allow` accepts.
pub(super) fn newest(name: &str, allow: &dyn Fn(&str) -> bool) -> Result<Option<Fetched>, String> {
    let Some(version) = versions(name).into_iter().rfind(|version| allow(version)) else {
        return Ok(None);
    };
    let path = file(name, &version);
    let package = std::fs::read(&path).map_err(at(&path))?;
    let fetched = Fetched::new(FAMILY, package, SOURCE.into())?;
    if fetched.manifest.name != name || fetched.manifest.version != version {
        return Err(format!(
            "{} holds {} {}; add it to the library again",
            path.display(),
            fetched.manifest.name,
            fetched.manifest.version
        ));
    }
    Ok(Some(fetched))
}

/// A package in the library.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    /// Of the newest version.
    pub(crate) manifest: Manifest,
    /// Oldest first.
    pub(crate) versions: Vec<String>,
}

/// All packages in the library, by name, and what is wrong with the others.
pub(crate) fn list() -> (Vec<Kept>, Vec<String>) {
    let mut names: Vec<String> = std::fs::read_dir(folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    let (mut kept, mut errors) = (Vec::new(), Vec::new());
    for name in names {
        match newest(&name, &|_| true) {
            Ok(Some(newest)) => kept.push(Kept {
                manifest: newest.manifest,
                versions: versions(&name),
            }),
            Ok(None) => {}
            Err(error) => errors.push(format!("{name}: {error}")),
        }
    }
    (kept, errors)
}

/// The picture of the newest version of a package.
pub(crate) fn icon(name: &str) -> Option<Vec<u8>> {
    let version = versions(name).pop()?;
    let package = std::fs::read(file(name, &version)).ok()?;
    let manifest = peek(&package, FAMILY).ok()?;
    (!manifest.icon.is_empty())
        .then(|| read_file(&package, &manifest.icon).ok().flatten())
        .flatten()
}

/// Adds a package. `force` replaces the same version.
pub(crate) fn keep(package: &[u8], force: bool) -> Result<Manifest, String> {
    let manifest = peek(package, FAMILY)?;
    let path = file(&manifest.name, &manifest.version);
    if !force && std::fs::read(&path).is_ok_and(|kept| kept != package) {
        return Err(format!(
            "{} {} is in your library already, with other files; give this one a newer version",
            manifest.name, manifest.version
        ));
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(at(parent))?;
    let temporary = parent.join(format!(".{}", uuid::Uuid::new_v4()));
    std::fs::write(&temporary, package).map_err(at(&temporary))?;
    std::fs::rename(&temporary, &path).map_err(at(&path))?;
    Ok(manifest)
}

/// Removes every version of a package. Projects that have it keep it.
pub(crate) fn forget(name: &str) -> Result<(), String> {
    let path = folder().join(name);
    if !valid_name(name) || !path.is_dir() {
        return Err(format!("there is no {name} in your library"));
    }
    std::fs::remove_dir_all(&path).map_err(at(&path))
}

/// `neolove package library`.
pub(super) fn command(root: &Path, words: &[&str], force: bool) -> Result<(), String> {
    match words {
        [] => {
            let (kept, errors) = list();
            for kept in &kept {
                println!(
                    "{:<24} {:<20} {}",
                    kept.manifest.name,
                    kept.versions.join(", "),
                    kept.manifest.description
                );
            }
            if kept.is_empty() {
                println!(
                    "Your library is empty. Add a package of this project, or a file, with: neolove package library add <name>"
                );
            }
            errors.iter().for_each(|error| eprintln!("{error}"));
        }
        ["add", what] => {
            let path = Path::new(what);
            let (found, _) = find_all(root, FAMILY);
            let package = match found.iter().find(|found| found.manifest.name == *what) {
                Some(found) => pack(&found.folder, FAMILY)?,
                None if path.is_dir() => pack(path, FAMILY)?,
                None => std::fs::read(path).map_err(at(path))?,
            };
            let manifest = keep(&package, force)?;
            println!(
                "Added {} {} to your library",
                title_of(&manifest.name),
                manifest.version
            );
        }
        ["remove", name] => {
            forget(name)?;
            println!("Removed {name} from your library; projects that have it keep it");
        }
        _ => {
            return Err(
                "usage: neolove package library [add <name, file or folder>|remove <name>]".into(),
            );
        }
    }
    Ok(())
}
