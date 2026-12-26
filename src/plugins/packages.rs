//! Packing, installing and publishing plugins and packages, and the marketplace.
//!
//! There is no NeoLOVE server. A plugin is published as a release of its
//! author's own GitHub repository, which has the topic `neolove-plugin`; the
//! marketplace is the list of those repositories. Its file (`.neoplugin`) is a
//! zip archive of the plugin's folder. Packages do the same with
//! `neolove-package` and `.neopackage`.
//!
//! Nobody reviews plugins, and they run with everything the person who installs
//! them can do. The code here can only make sure that what is installed is what
//! the author published, and that unpacking it writes nowhere else.
use std::{
    collections::BTreeMap,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    process::Command as Process,
};

use serde_json::Value as Json;

pub(crate) use super::requirement::valid_repository;
use super::{
    Family, Manifest, Plugin, Record, export, find_all, library, parse_version, records,
    resolve::{self, Fetched},
    valid_name,
};
use crate::project_language::ProjectLanguage;

impl Family {
    fn topic(self) -> &'static str {
        match self {
            Self::Plugin => "neolove-plugin",
            Self::Package => "neolove-package",
        }
    }
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Plugin => "neoplugin",
            Self::Package => "neopackage",
        }
    }
    /// What to know before installing one.
    pub(crate) fn warning(self) -> &'static str {
        match self {
            Self::Plugin => {
                "Plugins run code on your computer, and nobody checks them. Install only what you trust."
            }
            Self::Package => {
                "Packages can hold code, and nobody checks them. Install only what you trust."
            }
        }
    }
}

const MAX_FILES: usize = 20_000;
const MAX_UNPACKED: u64 = 1 << 30;

pub(crate) fn sha256(bytes: &[u8]) -> String {
    hex(ring::digest::digest(&ring::digest::SHA256, bytes).as_ref())
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
pub(super) fn at(path: &Path) -> impl Fn(std::io::Error) -> String {
    move |error| format!("{}: {error}", path.display())
}

// ---- Packages ---------------------------------------------------------------

/// Files that are made on each computer, or belong to other programs.
fn left_out(relative: &Path) -> bool {
    let name = relative.file_name().unwrap_or_default().to_string_lossy();
    name.starts_with('.')
        || matches!(
            &*name,
            "__pycache__" | "node_modules" | "neolove_components.rs"
        )
        || name.ends_with(".pyc")
        || [
            Path::new("native/sdk"),
            Path::new("native/target"),
            Path::new("native/build"),
        ]
        .contains(&relative)
}

/// The files of a plugin, by their path in its folder.
pub(crate) fn files(folder: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    fn walk(root: &Path, folder: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
        for entry in std::fs::read_dir(folder).map_err(at(folder))? {
            let entry = entry.map_err(at(folder))?;
            let path = entry.path();
            let relative = path.strip_prefix(root).unwrap_or(&path);
            let kind = entry.file_type().map_err(at(&path))?;
            // A link could lead to anything on the author's computer.
            if left_out(relative) || kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                walk(root, &path, out)?;
            } else {
                let name = relative
                    .to_str()
                    .ok_or_else(|| format!("{}: the name is not Unicode", path.display()))?
                    .replace('\\', "/");
                out.insert(name, path);
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk(folder, folder, &mut out)?;
    Ok(out)
}

/// Identifies the files, except compiled libraries: each computer adds its own.
pub(super) fn fingerprint(folder: &Path) -> Result<String, String> {
    let mut context = ring::digest::Context::new(&ring::digest::SHA256);
    for (name, path) in files(folder)? {
        if !name.starts_with("native/lib/") {
            let bytes = std::fs::read(&path).map_err(at(&path))?;
            context.update(format!("{name}\0{}\0", bytes.len()).as_bytes());
            context.update(&bytes);
        }
    }
    Ok(hex(context.finish().as_ref()))
}

/// Packs a plugin's or package's folder.
pub(crate) fn pack(folder: &Path, family: Family) -> Result<Vec<u8>, String> {
    Manifest::read(folder, family)?;
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    // No times, so that the same files make the same package.
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default())
        .unix_permissions(0o644);
    for (name, path) in files(folder)? {
        let bytes = std::fs::read(&path).map_err(at(&path))?;
        archive
            .start_file(name.as_str(), options)
            .map_err(|error| error.to_string())?;
        archive
            .write_all(&bytes)
            .map_err(|error| error.to_string())?;
    }
    Ok(archive
        .finish()
        .map_err(|error| error.to_string())?
        .into_inner())
}

/// Unpacks a package into `folder`, which is new.
pub(super) fn unpack(package: &[u8], folder: &Path, family: Family) -> Result<Manifest, String> {
    unzip(package, folder).map_err(|error| not_one(family, &error))?;
    Manifest::read(folder, family)
}

fn not_one(family: Family, error: &str) -> String {
    format!("this is not a NeoLOVE {}: {error}", family.noun())
}

/// Reads one file of an archive, if it has it. Nothing is written.
pub(super) fn read_file(archive: &[u8], name: &str) -> Result<Option<Vec<u8>>, String> {
    const MOST: u64 = 16 << 20;
    let mut archive =
        zip::ZipArchive::new(Cursor::new(archive)).map_err(|error| error.to_string())?;
    let entry = match archive.by_name(name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    entry
        .take(MOST + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    if bytes.len() as u64 > MOST {
        return Err(format!("{name} is too large"));
    }
    Ok(Some(bytes))
}

/// The manifest in a package that is not unpacked.
pub(super) fn peek(package: &[u8], family: Family) -> Result<Manifest, String> {
    let text = read_file(package, family.manifest())
        .and_then(|found| found.ok_or_else(|| format!("it has no {}", family.manifest())))
        .map_err(|error| not_one(family, &error))?;
    Manifest::parse(&String::from_utf8_lossy(&text), family)
}

/// Unpacks a zip archive into `folder`, and nowhere else. Returns the names of
/// the files.
pub(super) fn unzip(archive: &[u8], folder: &Path) -> Result<Vec<String>, String> {
    let text = |error: zip::result::ZipError| error.to_string();
    let mut archive = zip::ZipArchive::new(Cursor::new(archive)).map_err(text)?;
    if archive.len() > MAX_FILES {
        return Err("it has too many files".into());
    }
    let mut left = MAX_UNPACKED;
    let mut names = Vec::new();
    std::fs::create_dir_all(folder).map_err(at(folder))?;
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(text)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().to_owned();
        if !super::stays_inside(&name) || name.contains(':') {
            return Err(format!("{name:?} is not a path in the archive"));
        }
        let target = folder.join(&name);
        std::fs::create_dir_all(target.parent().unwrap_or(folder)).map_err(at(&target))?;
        // The size an entry claims is not to be trusted.
        let mut file = std::fs::File::create_new(&target).map_err(at(&target))?;
        let size = std::io::copy(&mut entry.take(left + 1), &mut file).map_err(at(&target))?;
        left = left.checked_sub(size).ok_or("its files are too large")?;
        names.push(name);
    }
    Ok(names)
}

// ---- Installing -------------------------------------------------------------

pub(super) fn write_records(
    root: &Path,
    family: Family,
    records: &BTreeMap<String, Record>,
) -> Result<(), String> {
    let path = root.join(family.folder()).join(family.records());
    let text = serde_json::to_string_pretty(records).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("json.new");
    std::fs::write(&temporary, text + "\n").map_err(at(&temporary))?;
    std::fs::rename(&temporary, &path).map_err(at(&path))
}

pub(crate) fn set_enabled(root: &Path, name: &str, enabled: bool) -> Result<(), String> {
    let mut records = records(root, Family::Plugin)?;
    let record = records.get_mut(name).ok_or_else(|| {
        format!("{name} was not installed here, so it can't be switched off; remove its folder")
    })?;
    record.disabled = !enabled;
    write_records(root, Family::Plugin, &records)
}

/// Whether the files are no longer the ones that were installed.
pub(crate) fn changed(plugin: &Plugin) -> bool {
    plugin
        .record
        .as_ref()
        .is_some_and(|record| fingerprint(&plugin.folder).is_ok_and(|now| now != record.files))
}

/// The plugins and packages of the project that say they need this one.
pub(crate) fn dependents(root: &Path, family: Family, name: &str) -> Vec<Plugin> {
    Family::ALL
        .into_iter()
        .flat_map(|family| find_all(root, family).0)
        .filter(|other| match family {
            Family::Plugin => other.manifest.requires.contains_key(name),
            Family::Package => other.manifest.dependencies.contains_key(name),
        })
        .collect()
}

/// Removes it, and what was installed only because it needed that. Returns the
/// names of all that is gone. `force` also deletes changes that were made to it.
pub(crate) fn remove(
    root: &Path,
    family: Family,
    name: &str,
    force: bool,
) -> Result<Vec<String>, String> {
    let users = dependents(root, family, name);
    if !force && !users.is_empty() {
        let users: Vec<_> = users.iter().map(|user| user.manifest.title()).collect();
        return Err(format!(
            "{} needs {name}; remove that first, or use --force",
            users.join(", ")
        ));
    }
    remove_one(root, family, name, force)?;
    let mut removed = vec![name.to_owned()];
    // What it needed can have needed others, too.
    while let Some(orphan) = Family::ALL
        .into_iter()
        .flat_map(|family| find_all(root, family).0)
        .find(|plugin| {
            let (family, name) = (plugin.family, plugin.manifest.name.as_str());
            plugin
                .record
                .as_ref()
                .is_some_and(|record| record.automatic)
                && dependents(root, family, name).is_empty()
                && !changed(plugin)
                && uses(root, family, name).is_empty()
        })
    {
        remove_one(root, orphan.family, &orphan.manifest.name, false)?;
        removed.push(orphan.manifest.name);
    }
    Ok(removed)
}

fn remove_one(root: &Path, family: Family, name: &str, force: bool) -> Result<(), String> {
    let place = format!("{}/{name}", family.folder());
    let mut records = records(root, family)?;
    let folder = root.join(&place);
    if !valid_name(name) || !records.contains_key(name) {
        return Err(if valid_name(name) && folder.is_dir() {
            format!(
                "{place} is written in this project; delete the folder yourself if you no longer want it"
            )
        } else {
            format!("no {} named {name} is installed", family.noun())
        });
    }
    let plugin = Plugin {
        family,
        manifest: Manifest {
            name: name.to_owned(),
            ..Default::default()
        },
        folder: folder.clone(),
        record: records.get(name).cloned(),
    };
    if !force && folder.exists() && changed(&plugin) {
        return Err(format!(
            "files in {place} were changed after it was installed; use --force to delete them"
        ));
    }
    if folder.exists() {
        std::fs::remove_dir_all(&folder).map_err(at(&folder))?;
    }
    records.remove(name);
    write_records(root, family, &records)
}

/// The files of the project that seem to use a plugin or package.
pub(crate) fn uses(root: &Path, family: Family, name: &str) -> Vec<String> {
    let place = format!("{}/{name}/", family.folder());
    let quoted = [format!("\"{name}\""), format!("'{name}'")];
    let own = format!("{}/{name}", family.folder());
    export::project_files(root)
        .into_iter()
        .filter(|path| !path.starts_with(&own))
        // Plugins and packages say themselves what they need.
        .filter(|path| super::split_path(path).is_none())
        .filter(|path| {
            export::text_of(&root.join(path)).is_some_and(|text| {
                text.contains(&place)
                    || (export::is_script(path)
                        && text.to_ascii_lowercase().contains(family.folder())
                        && quoted.iter().any(|quoted| text.contains(quoted)))
            })
        })
        .collect()
}

// ---- The marketplace --------------------------------------------------------

/// A plugin or package that someone published.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Listing {
    /// `owner/name` on GitHub.
    pub(crate) repository: String,
    pub(crate) description: String,
    pub(crate) stars: u64,
    /// The day it last changed, such as 2025-01-31.
    pub(crate) updated: String,
}

/// A version that can be downloaded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Release {
    pub(crate) version: String,
    url: String,
    sha256: Option<String>,
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_SERVER: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Another address, for a mirror inside a company or school.
fn server() -> String {
    #[cfg(test)]
    if let Some(server) = TEST_SERVER.with_borrow(Clone::clone) {
        return server;
    }
    std::env::var("NEOLOVE_PLUGIN_SERVER").unwrap_or_else(|_| "https://api.github.com".into())
}

fn ask(path: &str) -> Result<Json, String> {
    let (status, body) =
        crate::http::fetch_bytes_following_redirects(&format!("{}{path}", server()))
            .map_err(|error| format!("could not reach GitHub: {error}"))?;
    match status {
        200 => serde_json::from_slice(&body)
            .map_err(|error| format!("unexpected answer from GitHub: {error}")),
        404 => {
            Err("GitHub has nothing there; the repository may be private or have no release".into())
        }
        403 | 429 => Err(
            "GitHub allows only so many requests an hour without an account; try again later"
                .into(),
        ),
        _ => Err(format!("GitHub answered with HTTP {status}")),
    }
}

pub(super) fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                (byte as char).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// What was published, the most popular first.
pub(crate) fn search(family: Family, query: &str) -> Result<Vec<Listing>, String> {
    // Only words: GitHub gives `:` and others a meaning.
    let words: String = query
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let query = format!("{} topic:{}", words.trim(), family.topic());
    let found = ask(&format!(
        "/search/repositories?q={}&sort=stars&per_page=50",
        encode(query.trim())
    ))?;
    let text = |item: &Json, key: &str| item[key].as_str().unwrap_or_default().to_owned();
    Ok(found["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["archived"] != true)
        .map(|item| Listing {
            repository: text(item, "full_name"),
            description: text(item, "description"),
            stars: item["stargazers_count"].as_u64().unwrap_or(0),
            updated: text(item, "pushed_at").chars().take(10).collect(),
        })
        .filter(|listing| valid_repository(&listing.repository))
        .collect())
}

/// The newest release of a repository, or the one with `version`.
pub(crate) fn release(
    family: Family,
    repository: &str,
    version: Option<&str>,
) -> Result<Release, String> {
    if !valid_repository(repository) {
        return Err(format!(
            "{repository:?} is not a GitHub repository; write it as owner/name"
        ));
    }
    let which = version.map_or("latest".into(), |version| {
        format!("tags/v{}", encode(version))
    });
    let found = ask(&format!("/repos/{repository}/releases/{which}"))
        .map_err(|error| format!("{repository}: {error}"))?;
    parse_release(family, repository, &found)
}

fn parse_release(family: Family, repository: &str, found: &Json) -> Result<Release, String> {
    let extension = format!(".{}", family.extension());
    let asset = found["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|asset| {
            asset["name"]
                .as_str()
                .is_some_and(|name| name.ends_with(&extension))
        })
        .ok_or_else(|| format!("the release of {repository} has no {extension} file"))?;
    let tag = found["tag_name"].as_str().unwrap_or_default();
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if parse_version(version).is_none() {
        return Err(format!(
            "the release {tag:?} of {repository} is not named after a version"
        ));
    }
    Ok(Release {
        version: version.to_owned(),
        url: asset["browser_download_url"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        sha256: asset["digest"]
            .as_str()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .map(str::to_owned),
    })
}

/// The newest release with a version that `allow` accepts.
pub(super) fn newest_release(
    family: Family,
    repository: &str,
    allow: &dyn Fn(&str) -> bool,
) -> Result<Option<Release>, String> {
    let latest = release(family, repository, None)?;
    if allow(&latest.version) {
        return Ok(Some(latest));
    }
    let found = ask(&format!("/repos/{repository}/releases?per_page=100"))
        .map_err(|error| format!("{repository}: {error}"))?;
    Ok(found
        .as_array()
        .into_iter()
        .flatten()
        .filter(|release| release["draft"] != true && release["prerelease"] != true)
        .filter_map(|found| parse_release(family, repository, found).ok())
        .filter(|release| allow(&release.version))
        .max_by_key(|release| parse_version(&release.version)))
}

fn download(release: &Release) -> Result<Vec<u8>, String> {
    let (status, package) = crate::http::fetch_bytes_following_redirects(&release.url)?;
    if status != 200 {
        return Err(format!("the download failed (HTTP {status})"));
    }
    if release
        .sha256
        .as_ref()
        .is_some_and(|expected| *expected != sha256(&package))
    {
        return Err("the download does not match its checksum".into());
    }
    Ok(package)
}

pub(super) fn fetch_release(
    family: Family,
    repository: &str,
    release: &Release,
) -> Result<Fetched, String> {
    Fetched::new(family, download(release)?, repository.to_owned())
}

/// Installs a plugin or package and those it needs. `what` is a repository
/// (`owner/name`, or `owner/name@1.2.3`), a file, a folder, or the name of one
/// that was published. Packages are looked for in the library on this computer
/// first. Returns what was installed, the one that was asked for first.
pub(crate) fn add(
    root: &Path,
    family: Family,
    what: &str,
    force: bool,
) -> Result<Vec<Manifest>, String> {
    resolve::install(root, fetch(family, what)?, force)
}

fn fetch(family: Family, what: &str) -> Result<Fetched, String> {
    let noun = family.noun();
    let path = Path::new(what);
    // Whole paths would tell others about this computer.
    let source = || {
        let name = path.file_name().unwrap_or_default();
        format!("./{}", name.to_string_lossy())
    };
    if path.is_dir() {
        return Fetched::new(family, pack(path, family)?, source());
    }
    if path.is_file() {
        return Fetched::new(family, std::fs::read(path).map_err(at(path))?, source());
    }
    let (repository, version) = match what.split_once('@') {
        Some((repository, version)) => (repository, Some(version)),
        None => (what, None),
    };
    if family == Family::Package
        && valid_name(repository)
        && let Some(found) = library::newest(repository, &|found| {
            version.is_none_or(|version| version == found)
        })?
    {
        return Ok(found);
    }
    let repository = if valid_name(repository) {
        // A name says nothing about who made it, so it must leave no doubt.
        let found: Vec<_> = search(family, repository)?
            .into_iter()
            .map(|listing| listing.repository)
            .filter(|found| {
                found
                    .split_once('/')
                    .is_some_and(|(_, name)| name.eq_ignore_ascii_case(repository))
            })
            .collect();
        match &found[..] {
            [] => {
                return Err(format!(
                    "no published {noun} is named {repository}; try: neolove {noun} search"
                ));
            }
            [one] => one.clone(),
            several => {
                return Err(format!(
                    "several {noun}s are named {repository}; choose one: {}",
                    several.join(", ")
                ));
            }
        }
    } else {
        repository
            .trim_start_matches("https://github.com/")
            .trim_end_matches('/')
            .to_owned()
    };
    fetch_release(family, &repository, &release(family, &repository, version)?)
}

/// Where a newer version is.
pub(crate) enum Newer {
    Release(Release),
    Library(String),
}
impl Newer {
    pub(crate) fn version(&self) -> &str {
        match self {
            Self::Release(release) => &release.version,
            Self::Library(version) => version,
        }
    }
}

/// The newer version of an installed plugin or package, if there is one that
/// all those that need it can work with.
pub(crate) fn newer(root: &Path, plugin: &Plugin) -> Result<Option<Newer>, String> {
    let Some(record) = &plugin.record else {
        return Ok(None);
    };
    let (family, manifest) = (plugin.family, &plugin.manifest);
    let wants = resolve::wants(&dependents(root, family, &manifest.name), &manifest.name);
    let allow = |version: &str| {
        parse_version(version) > parse_version(&manifest.version)
            && (family == Family::Plugin
                || wants.iter().all(|(_, want)| want.versions.allow(version)))
    };
    if record.source == library::SOURCE {
        return Ok(library::versions(&manifest.name)
            .into_iter()
            .rfind(|version| allow(version))
            .map(Newer::Library));
    }
    if !valid_repository(&record.source) {
        return Ok(None);
    }
    if wants.is_empty() {
        let latest = release(family, &record.source, None)?;
        return Ok(allow(&latest.version).then_some(Newer::Release(latest)));
    }
    Ok(newest_release(family, &record.source, &allow)?.map(Newer::Release))
}

/// Brings an installed plugin or package up to date. `None` if it already was.
pub(crate) fn update(
    root: &Path,
    plugin: &Plugin,
    force: bool,
) -> Result<Option<Manifest>, String> {
    let (Some(newer), Some(record)) = (newer(root, plugin)?, &plugin.record) else {
        return Ok(None);
    };
    let family = plugin.family;
    let mut fetched = match newer {
        Newer::Release(release) => fetch_release(family, &record.source, &release)?,
        Newer::Library(version) => {
            library::newest(&plugin.manifest.name, &|found| found == version)?
                .ok_or("it is no longer in the library")?
        }
    };
    fetched.automatic = record.automatic;
    let installed = resolve::install(root, fetched, force)?;
    Ok(installed.into_iter().next())
}

// ---- Writing and publishing -------------------------------------------------

/// `screen-shake` as `Screen Shake`.
pub(crate) fn title_of(name: &str) -> String {
    let words: Vec<String> = name
        .split('-')
        .map(|word| word[..word.len().min(1)].to_ascii_uppercase() + word.get(1..).unwrap_or(""))
        .collect();
    words.join(" ")
}

/// A starter: a `greet` function for games, and for plugins an editor command.
pub(crate) fn create(
    root: &Path,
    family: Family,
    name: &str,
    language: ProjectLanguage,
) -> Result<PathBuf, String> {
    if !valid_name(name) {
        return Err(format!(
            "{name:?} can't be a {}'s name: use lowercase letters, digits and dashes",
            family.noun()
        ));
    }
    let folder = root.join(family.folder()).join(name);
    if folder.exists() {
        return Err(format!("{}/{name} already exists", family.folder()));
    }
    let title = title_of(name);
    // The name of its classes, which C# finds a script by.
    let class = title.replace(' ', "");
    let mut main = super::NATIVE.to_owned();
    let mut command = super::NATIVE.to_owned();
    let texts: Vec<(String, &str)> = match language {
        ProjectLanguage::Luau => {
            vec![
                ("main.luau".into(), LUAU_MAIN),
                ("command.luau".into(), LUAU_COMMAND),
            ]
        }
        ProjectLanguage::Python => {
            vec![
                ("main.py".into(), PYTHON_MAIN),
                ("command.py".into(), PYTHON_COMMAND),
            ]
        }
        ProjectLanguage::JavaScript => {
            vec![
                ("main.js".into(), JAVASCRIPT_MAIN),
                ("command.js".into(), JAVASCRIPT_COMMAND),
            ]
        }
        ProjectLanguage::TypeScript => {
            vec![
                ("main.ts".into(), JAVASCRIPT_MAIN),
                ("command.ts".into(), JAVASCRIPT_COMMAND),
            ]
        }
        ProjectLanguage::CSharp => vec![
            (format!("{class}.cs"), CSHARP_MAIN),
            (format!("{class}Command.cs"), CSHARP_COMMAND),
        ],
        ProjectLanguage::Rust => {
            vec![
                ("native/Cargo.toml".into(), RUST_MANIFEST),
                ("native/src/lib.rs".into(), RUST),
            ]
        }
        ProjectLanguage::C => vec![("native/src/main.c".into(), C)],
        ProjectLanguage::Cpp => vec![("native/src/main.cpp".into(), CPP)],
    };
    if !language.is_native() {
        main.clone_from(&texts[0].0);
        command.clone_from(&texts[1].0);
    }
    // Packages add nothing to the editor.
    let scripts = if family == Family::Package && !language.is_native() {
        1
    } else {
        texts.len()
    };
    for (file, text) in &texts[..scripts] {
        let path = folder.join(file);
        std::fs::create_dir_all(path.parent().unwrap_or(&folder)).map_err(at(&path))?;
        let mut text = text.replace("NAME", name).replace("CLASS", &class);
        if family == Family::Package {
            text = without_command(&text)
                .replace("plugins.require", "packages.require")
                .replace("game.Plugins", "game.Packages");
        }
        std::fs::write(&path, text).map_err(at(&path))?;
    }
    let commands = match family {
        Family::Package => Vec::new(),
        Family::Plugin => vec![super::Command {
            title: "Create an entity".into(),
            script: command,
            options: serde_json::Map::from_iter([("name".to_owned(), Json::from("New entity"))]),
            ..Default::default()
        }],
    };
    write_manifest(
        &folder,
        family,
        &Manifest {
            name: name.into(),
            version: "1.0.0".into(),
            title: title.clone(),
            description: "What it does, in one sentence.".into(),
            neolove: env!("CARGO_PKG_VERSION").into(),
            main,
            commands,
            ..Default::default()
        },
    )?;
    let readme = folder.join("README.md");
    std::fs::write(
        &readme,
        format!("# {title}\n\nWhat it does, and how to use it.\n"),
    )
    .map_err(at(&readme))?;
    if language.is_native() {
        crate::native_module::refresh(&folder)?;
    }
    Ok(folder)
}

/// Native code for a package, from that for a plugin.
fn without_command(text: &str) -> String {
    let Some((before, command)) = text
        .split_once("    // The editor's command.")
        .or_else(|| text.split_once("/* The editor's command. */"))
    else {
        return text.to_owned();
    };
    let end = if command.contains("NEO_REGISTER {") {
        "NEO_REGISTER {\n    neo_export(\"greet\", greet, NULL);\n}\n"
    } else if command.trim_end().ends_with("});") {
        "});\n"
    } else {
        "}\n"
    };
    format!("{before}{end}")
}

pub(super) fn write_manifest(
    folder: &Path,
    family: Family,
    manifest: &Manifest,
) -> Result<(), String> {
    let path = folder.join(family.manifest());
    let text = serde_json::to_string_pretty(manifest).map_err(|error| error.to_string())?;
    std::fs::write(&path, text + "\n").map_err(at(&path))
}

const LUAU_MAIN: &str = r#"local CLASS = {}

-- Games call this with plugins.require("NAME").greet()
function CLASS.greet()
	print("Hello from NAME")
end

return CLASS
"#;
const LUAU_COMMAND: &str = r#"local Command = {}

function Command.run()
	local entity = editor.create(editor.option("name"))
	editor.addComponent(entity, "Rect2D")
	editor.message("Created an entity")
end

return Command
"#;
const PYTHON_MAIN: &str = r#"# Games call this with plugins.require("NAME").greet()
def greet():
    print("Hello from NAME")


exports = {"greet": greet}
"#;
const PYTHON_COMMAND: &str = r#"from neolove import editor


def run():
    entity = editor.create(editor.option("name"))
    editor.addComponent(entity, "Rect2D")
    editor.message("Created an entity")
"#;
const JAVASCRIPT_MAIN: &str = r#"module.exports = {
    // Games call this with plugins.require("NAME").greet()
    greet() { console.log("Hello from NAME"); },
};
"#;
const JAVASCRIPT_COMMAND: &str = r#"module.exports = {
    run() {
        const entity = editor.create(editor.option("name"));
        editor.addComponent(entity, "Rect2D");
        editor.message("Created an entity");
    },
};
"#;
const CSHARP_MAIN: &str = r#"using System;
using NeoLOVE;

public class CLASS
{
    // Games call this with game.Plugins.Require("NAME").Greet()
    public void Greet() => Console.WriteLine("Hello from NAME");
}
"#;
const CSHARP_COMMAND: &str = r#"using NeoLOVE;

public class CLASSCommand
{
    readonly GameContext game;
    public CLASSCommand(GameContext game) { this.game = game; }

    public void Run()
    {
        var editor = game.Editor;
        double entity = editor.Create((string)editor.Option("name"));
        editor.AddComponent(entity, "Rect2D");
        editor.Message("Created an entity");
    }
}
"#;
const RUST_MANIFEST: &str = r#"[package]
name = "NAME"
version = "1.0.0"
edition = "2021"

[lib]
crate-type = ["cdylib"]

[dependencies]
neolove = { path = "sdk/rust" }

[workspace]
"#;
const RUST: &str = r#"mod neolove_components;

use neolove::Value;

neolove::entry!(|native| {
    neolove_components::register(native);
    // Games call this with plugins.require("NAME").greet()
    native.export("greet", |_arguments| {
        neolove::print("Hello from NAME");
        Ok(Value::Nil)
    });
    // The editor's command.
    native.export("run", |_arguments| {
        let editor = neolove::api::editor()?;
        let name = editor.option("name")?;
        let entity = editor.create(name.as_str().unwrap_or("Entity"), None, None)?;
        editor.add_component(entity, "Rect2D", None)?;
        editor.message("Created an entity")?;
        Ok(Value::Nil)
    });
});
"#;
const C: &str = r#"#include "neolove_api.h"

/* Games call this with plugins.require("NAME").greet() */
static NeoValue greet(const NeoValue *arguments, size_t count, void *user) {
    (void)arguments; (void)count; (void)user;
    neo_print("Hello from NAME");
    return neo_nil();
}

/* The editor's command. */
static NeoValue run(const NeoValue *arguments, size_t count, void *user) {
    NeoApiEditorModule editor = neo_api_editor();
    NeoApiOptionalNumber none = {0};
    const char *name = neo_to_string(neo_api_editor_module_option(editor, "name"));
    double entity = neo_api_editor_module_create(editor, name, neo_nil(), none);
    (void)arguments; (void)count; (void)user;
    neo_api_editor_module_add_component(editor, entity, "Rect2D", neo_nil());
    neo_api_editor_module_message(editor, "Created an entity");
    return neo_nil();
}

NEO_REGISTER {
    neo_export("greet", greet, NULL);
    neo_export("run", run, NULL);
}
"#;
const CPP: &str = r#"#include "neolove_api.hpp"

NEO_REGISTER {
    // Games call this with plugins.require("NAME").greet()
    neo::export_fn("greet", [](neo::Args) { neo::print("Hello from NAME"); });
    // The editor's command.
    neo::export_fn("run", [](neo::Args) {
        auto editor = neo::api::editor();
        double entity = editor.create(editor.option("name").string());
        editor.add_component(entity, "Rect2D");
        editor.message("Created an entity");
    });
}
"#;

/// Compiles the native code for this computer into `native/lib`, where the
/// computers of others find it.
pub(super) fn build(folder: &Path) -> Result<(), String> {
    if !crate::native_module::has_sources(folder) {
        return Ok(());
    }
    let library = crate::native_module::build(folder)?;
    let target = crate::native_module::packaged_library(folder);
    std::fs::create_dir_all(target.parent().unwrap_or(folder)).map_err(at(&target))?;
    std::fs::copy(&library, &target).map_err(at(&target))?;
    Ok(())
}

fn gh(arguments: &[&str]) -> Result<String, String> {
    let output = Process::new("gh").args(arguments).output().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "publishing uses GitHub's program gh; get it from https://cli.github.com and run: gh auth login".into()
        } else {
            format!("could not run gh: {error}")
        }
    })?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(format!(
            "gh {}: {}",
            arguments[..2].join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// Publishes a plugin or package as a release of its repository.
///
/// A version is published once. Publishing it again from another system adds
/// the native library for that system, and nothing else.
fn publish(root: &Path, plugin: &Plugin, create: bool) -> Result<(), String> {
    let manifest = &plugin.manifest;
    let family = plugin.family;
    let (extension, file) = (family.extension(), family.manifest());
    let repository = &manifest.repository;
    if !valid_repository(repository) {
        return Err(format!(
            "{}/{file} needs the GitHub repository to publish in, such as \"repository\": \"your-name/{}\"",
            plugin.place(),
            manifest.name
        ));
    }
    let empty: Vec<_> = [
        ("description", &manifest.description),
        ("author", &manifest.author),
        ("license", &manifest.license),
    ]
    .into_iter()
    .filter(|(_, value)| value.trim().is_empty())
    .map(|(name, _)| name)
    .collect();
    if !empty.is_empty() {
        return Err(format!("{file} still needs: {}", empty.join(", ")));
    }
    // Others do not have this computer's library.
    if let Some((name, _)) = manifest.dependencies.iter().find(|(_, text)| {
        super::requirement::Requirement::parse(text).is_ok_and(|want| want.repository.is_none())
    }) {
        return Err(format!(
            "{file} says that it needs {name}, but not where to get it; write its GitHub repository, such as \"{name}\": \"owner/{name}@^1.0.0\""
        ));
    }
    if let Err(error) = gh(&["repo", "view", repository, "--json", "name"]) {
        if !create {
            return Err(format!(
                "{error}\nIf {repository} does not exist yet, add --create to make it, for everyone to see"
            ));
        }
        gh(&[
            "repo",
            "create",
            repository,
            "--public",
            "--add-readme",
            "--description",
            &manifest.description,
        ])?;
        println!("Created https://github.com/{repository}");
    }
    build(&plugin.folder)?;
    let tag = format!("v{}", manifest.version);
    let title = format!("{} {}", manifest.title(), manifest.version);
    let staging = root
        .join(".neolove")
        .join(format!("publish-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&staging).map_err(at(&staging))?;
    let result = (|| {
        let package = staging.join(format!("{}.{extension}", manifest.name));
        let pattern = format!("*.{extension}");
        let published = gh(&[
            "release", "view", &tag, "--repo", repository, "--json", "tagName",
        ])
        .is_ok();
        if !published {
            std::fs::write(&package, pack(&plugin.folder, family)?).map_err(at(&package))?;
            gh(&[
                "release",
                "create",
                &tag,
                &package.to_string_lossy(),
                "--repo",
                repository,
                "--title",
                &title,
                "--notes",
                &manifest.description,
            ])?;
        } else {
            let download = staging.join("published");
            gh(&[
                "release",
                "download",
                &tag,
                "--repo",
                repository,
                "--pattern",
                &pattern,
                "--dir",
                &download.to_string_lossy(),
            ])?;
            let existing = std::fs::read_dir(&download)
                .map_err(at(&download))?
                .flatten()
                .next()
                .ok_or("the release has no package")?
                .path();
            let merged = staging.join("merged");
            unpack(
                &std::fs::read(&existing).map_err(at(&existing))?,
                &merged,
                family,
            )?;
            let library = Path::new("native/lib").join(crate::native_module::library_name());
            if fingerprint(&merged)? != fingerprint(&plugin.folder)? {
                return Err(format!(
                    "{} {} is published already, with other files; raise the version in {file}",
                    manifest.name, manifest.version
                ));
            }
            if !plugin.folder.join(&library).is_file() || merged.join(&library).is_file() {
                return Err(format!(
                    "{} {} is published already",
                    manifest.name, manifest.version
                ));
            }
            let target = merged.join(&library);
            std::fs::create_dir_all(target.parent().unwrap_or(&merged)).map_err(at(&target))?;
            std::fs::copy(plugin.folder.join(&library), &target).map_err(at(&target))?;
            let package = staging.join(existing.file_name().unwrap_or_default());
            std::fs::write(&package, pack(&merged, family)?).map_err(at(&package))?;
            gh(&[
                "release",
                "upload",
                &tag,
                &package.to_string_lossy(),
                "--repo",
                repository,
                "--clobber",
            ])?;
        }
        gh(&["repo", "edit", repository, "--add-topic", family.topic()])?;
        println!(
            "Published {} {}: https://github.com/{repository}/releases/tag/{tag}",
            manifest.name, manifest.version
        );
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&staging);
    result
}

// ---- `neolove plugin` ---------------------------------------------------------

fn usage(family: Family) -> String {
    let more = match family {
        Family::Plugin => {
            "  neolove plugin enable|disable <name>
  neolove plugin new <name> [--language <language>]
  neolove plugin run <name> [command] --scene <file> [option=value ...]
"
        }
        Family::Package => {
            "  neolove package new <name> [--language <language>]
  neolove package export <name> <files and folders> [--version <version>] [--main <script>]
                                                  makes a package from files of this project
  neolove package library [add <name>|remove <name>]
                                                  packages kept on this computer
"
        }
    };
    let (noun, extension) = (family.noun(), family.extension());
    format!(
        "Usage, in a project's folder or with --project <folder>:
  neolove {noun}                                 the {noun}s of this project
  neolove {noun} search [words]                  published {noun}s
  neolove {noun} add <{noun}> [--force]          a name, owner/name, owner/name@1.2.3, file or folder
  neolove {noun} update [name] [--force]
  neolove {noun} remove <name> [--force]
{more}  neolove {noun} pack <name>                     writes <name>.{extension}
  neolove {noun} publish <name> [--create]"
    )
}

/// Takes `flag` and the value after it out of `arguments`.
fn take_value(arguments: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(index) = arguments.iter().position(|argument| argument == flag) else {
        return Ok(None);
    };
    if index + 1 == arguments.len() {
        return Err(format!("{flag} needs a value"));
    }
    arguments.remove(index);
    Ok(Some(arguments.remove(index)))
}
fn take_flag(arguments: &mut Vec<String>, flag: &str) -> bool {
    let before = arguments.len();
    arguments.retain(|argument| argument != flag);
    arguments.len() != before
}

fn installed(root: &Path, family: Family, name: &str) -> Result<Plugin, String> {
    let (plugins, errors) = find_all(root, family);
    plugins
        .into_iter()
        .find(|plugin| plugin.manifest.name == name)
        .ok_or_else(|| {
            let prefix = format!("{}/{name}", family.folder());
            errors
                .into_iter()
                .find(|error| error.starts_with(&prefix))
                .unwrap_or_else(|| format!("the project has no {} named {name}", family.noun()))
        })
}

pub(crate) fn command(family: Family, arguments: &[String]) -> Result<(), String> {
    let noun = family.noun();
    let mut arguments = arguments.to_vec();
    let root = take_value(&mut arguments, "--project")?.unwrap_or_else(|| ".".into());
    let root = dunce::canonicalize(&root).map_err(at(Path::new(&root)))?;
    let force = take_flag(&mut arguments, "--force");
    let create_repository = take_flag(&mut arguments, "--create");
    let language = take_value(&mut arguments, "--language")?;
    let scene = take_value(&mut arguments, "--scene")?;
    let version = take_value(&mut arguments, "--version")?;
    let main = take_value(&mut arguments, "--main")?;
    let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
    if let ["search", query @ ..] = &words[..] {
        for listing in search(family, &query.join(" "))? {
            println!(
                "{:<40} {:>5} stars  {}",
                listing.repository, listing.stars, listing.description
            );
        }
        return Ok(());
    }
    if family == Family::Package
        && let ["library", rest @ ..] = &words[..]
    {
        return library::command(&root, rest, force);
    }
    if !root.join("neolove.toml").is_file() {
        return Err(format!(
            "{} is not a NeoLOVE project\n{}",
            root.display(),
            usage(family)
        ));
    }
    match &words[..] {
        [] => {
            let (plugins, errors) = find_all(&root, family);
            for plugin in &plugins {
                let from = plugin
                    .record
                    .as_ref()
                    .map_or("written in this project", |record| &record.source);
                let off = if plugin.enabled() {
                    ""
                } else {
                    ", switched off"
                };
                println!(
                    "{:<24} {:<8} {from}{off}",
                    plugin.manifest.name, plugin.manifest.version
                );
            }
            if plugins.is_empty() {
                println!("This project has no {noun}s.\n{}", usage(family));
            }
            errors.iter().for_each(|error| eprintln!("{error}"));
        }
        ["add", what] => {
            println!("{}", family.warning());
            for manifest in add(&root, family, what, force)? {
                println!("Installed {} {}", manifest.name, manifest.version);
            }
        }
        ["update"] | ["update", _] => {
            let plugins = match words.get(1) {
                Some(name) => vec![installed(&root, family, name)?],
                None => find_all(&root, family).0,
            };
            let mut failed = 0;
            for plugin in plugins {
                let name = &plugin.manifest.name;
                match update(&root, &plugin, force) {
                    Ok(Some(new)) => {
                        println!("{name}: {} -> {}", plugin.manifest.version, new.version)
                    }
                    Ok(None) => println!("{name}: {} is the newest", plugin.manifest.version),
                    Err(error) => {
                        failed += 1;
                        eprintln!("{name}: {error}");
                    }
                }
            }
            if failed > 0 {
                return Err(format!("{failed} {noun}s were not updated"));
            }
        }
        ["remove", name] => {
            let users = uses(&root, family, name);
            if !force && !users.is_empty() {
                return Err(format!(
                    "{name} is used by {}; use --force to remove it anyway",
                    users.join(", ")
                ));
            }
            println!("Removed {}", remove(&root, family, name, force)?.join(", "));
        }
        ["enable", name] if family == Family::Plugin => set_enabled(&root, name, true)?,
        ["disable", name] if family == Family::Plugin => set_enabled(&root, name, false)?,
        ["new", name] => {
            let language = match language {
                Some(language) => ProjectLanguage::parse(&language)?,
                None => ProjectLanguage::read(&root)?,
            };
            println!(
                "Created {}",
                create(&root, family, name, language)?.display()
            );
        }
        ["pack", name] => {
            let plugin = installed(&root, family, name)?;
            build(&plugin.folder)?;
            let path = PathBuf::from(format!("{name}.{}", family.extension()));
            std::fs::write(&path, pack(&plugin.folder, family)?).map_err(at(&path))?;
            println!("Wrote {}", path.display());
        }
        ["publish", name] => publish(&root, &installed(&root, family, name)?, create_repository)?,
        ["export", name, chosen @ ..] if family == Family::Package && !chosen.is_empty() => {
            let chosen: Vec<_> = chosen.iter().map(|path| (*path).to_owned()).collect();
            let found = export::collect(&root, &chosen)?;
            found
                .warnings
                .iter()
                .for_each(|warning| println!("Note: {warning}"));
            let manifest = Manifest {
                name: (*name).to_owned(),
                version: version.unwrap_or_else(|| library::next_version(name)),
                title: title_of(name),
                main: main.unwrap_or_default(),
                neolove: env!("CARGO_PKG_VERSION").into(),
                ..Default::default()
            };
            let package = export::make(&root, &found, &manifest)?;
            library::keep(&package, force)?;
            let path = PathBuf::from(format!("{name}.{}", family.extension()));
            std::fs::write(&path, &package).map_err(at(&path))?;
            println!(
                "Wrote {} with {}, and added {name} {} to your library",
                path.display(),
                match found.files.len() {
                    1 => "1 file".to_owned(),
                    count => format!("{count} files"),
                },
                manifest.version
            );
        }
        ["run", name, rest @ ..] if family == Family::Plugin => {
            let scene = scene.ok_or("run needs --scene <file>")?;
            run_command(
                &root,
                &installed(&root, family, name)?,
                rest,
                Path::new(&scene),
            )?;
        }
        _ => return Err(usage(family)),
    }
    Ok(())
}

/// Runs an editor command on a scene file.
fn run_command(root: &Path, plugin: &Plugin, words: &[&str], file: &Path) -> Result<(), String> {
    let commands = &plugin.manifest.commands;
    let (names, options): (Vec<&str>, Vec<&str>) =
        words.iter().partition(|word| !word.contains('='));
    let command = match &names[..] {
        [] if commands.len() == 1 => 0,
        [title] => commands
            .iter()
            .position(|command| command.title.eq_ignore_ascii_case(title))
            .ok_or_else(|| format!("{} has no command {title:?}", plugin.manifest.name))?,
        _ => {
            let titles: Vec<_> = commands
                .iter()
                .map(|command| format!("{:?}", command.title))
                .collect();
            return Err(format!("choose a command: {}", titles.join(", ")));
        }
    };
    let mut values = commands[command].options.clone();
    for (name, text) in options.iter().filter_map(|option| option.split_once('=')) {
        let value = values
            .get_mut(name)
            .ok_or_else(|| format!("the command has no option {name}"))?;
        *value = option_value(value, text)?;
    }
    let job = super::commands::Job {
        root: root.to_owned(),
        plugin: plugin.manifest.name.clone(),
        task: super::commands::Task::Command {
            command,
            options: values,
            selection: Vec::new(),
        },
    };
    let scene = crate::scene::Scene::load(file)?;
    let (outcome, changed) = super::commands::run(&job, &scene, &Default::default())?;
    print!("{}", outcome.output);
    if let Some(error) = outcome.error {
        return Err(error);
    }
    if let Some(scene) = changed {
        std::fs::write(file, scene.to_bytes()?).map_err(at(file))?;
    }
    if let Some(message) = outcome.message {
        println!("{message}");
    }
    Ok(())
}

/// The value that `text` stands for, of the same kind as the one before.
pub(crate) fn option_value(before: &Json, text: &str) -> Result<Json, String> {
    match before {
        Json::Number(_) => text
            .trim()
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Json::Number)
            .ok_or_else(|| format!("{text:?} is not a number")),
        Json::Bool(_) => match text.trim() {
            "true" | "yes" | "on" => Ok(true.into()),
            "false" | "no" | "off" => Ok(false.into()),
            _ => Err(format!("{text:?} is neither true nor false")),
        },
        _ => Ok(text.into()),
    }
}
