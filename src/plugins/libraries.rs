//! Libraries of assets that plugins add to the editor: what they offer, how an
//! asset gets into a project, and the credit that its author is due.
//!
//! The script of a library finds and downloads. Everything else happens here,
//! so that it is right for every library: an asset gets a folder of its own,
//! `assets/<type>/<library>/<id>`, which appears once it is complete, with a
//! `SOURCE.txt` that says where it is from. `assets/CREDITS.txt` lists them all.
use std::{
    collections::HashSet,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicBool},
};

use serde_json::{Map, Value as Json};

pub(crate) use super::AssetType;
use super::commands::{Job, Progress, Task, run_watched};
use crate::scene::Scene;

pub(crate) const SOURCE: &str = "SOURCE.txt";
pub(crate) const CREDITS: &str = "assets/CREDITS.txt";
const CREDITS_START: &str = "Assets by others in this project.";
/// Of an archive.
const MAX_FILES: usize = 20_000;
const MAX_UNPACKED: u64 = 1 << 30;

impl AssetType {
    pub(crate) const ALL: [Self; 8] = [
        Self::Sprite,
        Self::Material,
        Self::Texture,
        Self::Model,
        Self::Hdri,
        Self::Sound,
        Self::Music,
        Self::Font,
    ];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Material => "Materials",
            Self::Texture => "Textures",
            Self::Sprite => "2D art",
            Self::Model => "3D models",
            Self::Hdri => "Skies",
            Self::Sound => "Sounds",
            Self::Music => "Music",
            Self::Font => "Fonts",
        }
    }

    /// In `assets`.
    fn folder(self) -> &'static str {
        match self {
            Self::Material => "materials",
            Self::Texture => "textures",
            Self::Sprite => "sprites",
            Self::Model => "models",
            Self::Hdri => "hdris",
            Self::Sound => "sounds",
            Self::Music => "music",
            Self::Font => "fonts",
        }
    }

    /// The files that it is about, the best ones first.
    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Material => &["neomaterial"],
            Self::Texture | Self::Sprite => &[
                "png", "jpg", "jpeg", "webp", "gif", "bmp", "tga", "tif", "tiff",
            ],
            Self::Model => &["glb", "gltf", "fbx", "obj"],
            Self::Hdri => &["hdr"],
            Self::Sound | Self::Music => &["ogg", "wav", "mp3", "oga", "flac"],
            Self::Font => &["ttf", "otf"],
        }
    }
}

/// How much a license asks of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Terms {
    /// Nothing.
    Free,
    /// The author's name.
    Credit,
    /// The name, and the same license for what is made from it.
    ShareAlike,
    /// Not every game may use it.
    Restricted,
    Unknown,
}

impl Terms {
    /// Of a license such as `CC-BY 4.0`. Of several that are separated by
    /// commas, the person can choose, so the best one counts.
    pub(crate) fn of(license: &str) -> Self {
        license
            .split(',')
            .map(Self::of_one)
            .min()
            .unwrap_or(Self::Unknown)
    }

    fn of_one(license: &str) -> Self {
        let name = license.to_ascii_lowercase().replace(['_', ' '], "-");
        let has = |part: &str| {
            name.split(['-', '.', '/', '(', ')'])
                .any(|word| word == part)
        };
        if has("nc") || has("nd") || name.contains("noncommercial") || name.contains("sampling") {
            Self::Restricted
        } else if has("sa")
            || ["gpl", "lgpl", "agpl"].iter().any(|gpl| {
                name.trim_start_matches("gnu-")
                    .trim_start_matches('-')
                    .starts_with(gpl)
            })
        {
            Self::ShareAlike
        } else if has("cc0") || name.contains("public-domain") || has("pdm") {
            Self::Free
        } else if has("by") || has("ofl") || has("ufl") || has("mit") || has("apache") || has("bsd")
        {
            Self::Credit
        } else {
            Self::Unknown
        }
    }

    pub(crate) fn meaning(self) -> &'static str {
        match self {
            Self::Free => "Use it for anything, without credit.",
            Self::Credit => "Give credit in your game.",
            Self::ShareAlike => {
                "Give credit, and share what you make from it under the same license."
            }
            Self::Restricted => "Not for every game. Read the license first.",
            Self::Unknown => "The site does not say. Look at its page first.",
        }
    }
}

/// Which licenses a search is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LicenseFilter {
    #[default]
    Any,
    /// At most credit.
    Credit,
    /// Nothing at all.
    Free,
}

impl LicenseFilter {
    pub(crate) const ALL: [Self; 3] = [Self::Any, Self::Credit, Self::Free];

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Any => "Any license",
            Self::Credit => "Free, or with credit",
            Self::Free => "Free, no credit",
        }
    }

    /// Whether to show an asset. A license that is not known yet passes: the
    /// library was asked to look for the right ones.
    pub(crate) fn allows(self, license: &str) -> bool {
        license.trim().is_empty()
            || match self {
                Self::Any => true,
                Self::Credit => Terms::of(license) <= Terms::Credit,
                Self::Free => Terms::of(license) == Terms::Free,
            }
    }
}

/// One of several versions of an asset, such as its sizes.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Choice {
    pub(crate) id: String,
    pub(crate) name: String,
}

/// An asset of a library, as its script describes it.
#[derive(Clone, Debug, Default, serde::Deserialize)]
#[serde(default)]
pub(crate) struct Asset {
    pub(crate) id: String,
    pub(crate) name: String,
    /// A line such as `Bricks · 5 MB`.
    pub(crate) details: String,
    pub(crate) description: String,
    pub(crate) author: String,
    pub(crate) license: String,
    /// How the author wants to be credited, if that is special.
    pub(crate) credit: String,
    /// The address of its page.
    pub(crate) page: String,
    /// The address of a small picture.
    pub(crate) preview: String,
    /// The address of something to listen to.
    pub(crate) sound: String,
    pub(crate) choices: Vec<Choice>,
    /// The one to start with, if not the first.
    pub(crate) choice: String,
    /// The library's function `details` knows more.
    pub(crate) more: bool,
    /// All of it, also what only the script knows.
    #[serde(skip)]
    all: Json,
}

impl Asset {
    fn read(all: Json) -> Result<Self, String> {
        let mut asset: Self = serde_json::from_value(clean(all.clone()))
            .map_err(|error| format!("the library described an asset wrongly: {error}"))?;
        if asset.id.trim().is_empty() {
            return Err("the library described an asset without an id".into());
        }
        if asset.name.trim().is_empty() {
            asset.name.clone_from(&asset.id);
        }
        asset.all = all;
        Ok(asset)
    }

    pub(crate) fn terms(&self) -> Terms {
        Terms::of(&self.license)
    }
}

/// Without nulls, which stand for a field that is left out, and with an empty
/// Luau table as a list.
fn clean(mut value: Json) -> Json {
    if let Some(fields) = value.as_object_mut() {
        fields.retain(|_, value| !value.is_null());
        if fields
            .get("choices")
            .is_some_and(|choices| choices.as_object().is_some_and(Map::is_empty))
        {
            fields.remove("choices");
        }
    }
    value
}

/// A library, by its place in the plugin's list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Library {
    pub(crate) plugin: String,
    pub(crate) index: usize,
    pub(crate) title: String,
    pub(crate) website: String,
    pub(crate) types: Vec<AssetType>,
}

/// The libraries of all plugins that are switched on.
pub(crate) fn libraries(root: &Path) -> Vec<Library> {
    super::find(root)
        .0
        .iter()
        .filter(|plugin| plugin.enabled())
        .flat_map(|plugin| {
            let libraries = plugin.manifest.libraries.iter().enumerate();
            libraries.map(|(index, library)| Library {
                plugin: plugin.manifest.name.clone(),
                index,
                title: library.title.clone(),
                website: library.website.clone(),
                types: library.types.clone(),
            })
        })
        .collect()
}

/// A name for a folder on every system. Different ids stay different.
fn folder_name(text: &str) -> String {
    let safe: String = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    let safe = safe.trim_matches('-');
    if safe == text && safe.len() <= 80 {
        return safe.to_owned();
    }
    let safe: String = safe.chars().take(60).collect();
    let hash = super::packages::sha256(text.as_bytes());
    format!(
        "{}-{}",
        if safe.is_empty() { "asset" } else { &safe },
        &hash[..6]
    )
}

fn library_folder(title: &str) -> String {
    let mut name = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
    }
    let name = name.trim_end_matches('-');
    if name.is_empty() {
        "library".into()
    } else {
        name.into()
    }
}

/// Where an asset goes in a project.
pub(crate) fn asset_folder(kind: AssetType, library: &str, id: &str) -> String {
    format!(
        "assets/{}/{}/{}",
        kind.folder(),
        library_folder(library),
        folder_name(id)
    )
}

/// Whether the project has the asset of this folder.
pub(crate) fn installed(root: &Path, folder: &str) -> bool {
    root.join(folder).join(SOURCE).is_file()
}

/// The files of a folder and those in it, without what is not an asset.
pub(crate) fn files(root: &Path, folder: &str) -> Vec<String> {
    let mut files = Vec::new();
    walk(&root.join(folder), &mut |path| {
        if let Ok(path) = path.strip_prefix(root) {
            files.push(path.to_string_lossy().replace('\\', "/"));
        }
    });
    files.retain(|file| file.rsplit('/').next() != Some(SOURCE));
    files.sort_by_key(|file| (file.matches('/').count(), file.to_lowercase()));
    files
}

fn walk(folder: &Path, found: &mut dyn FnMut(&Path)) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => walk(&entry.path(), found),
            Ok(kind) if kind.is_file() => found(&entry.path()),
            _ => {}
        }
    }
}

fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default()
}

/// The file to use first.
pub(crate) fn main_file(kind: AssetType, files: &[String]) -> Option<&String> {
    let wanted = kind.extensions();
    files
        .iter()
        .filter_map(|file| {
            let place = wanted
                .iter()
                .position(|wanted| *wanted == extension(file))?;
            let name = file.rsplit('/').next().unwrap_or(file).to_lowercase();
            // Pictures that only show what is in a pack.
            let sample = ["preview", "sample", "screenshot", "license"]
                .iter()
                .any(|word| name.contains(word));
            Some(((sample, place), file))
        })
        // Of equal ones the first, which is the one nearest to the top.
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, file)| file)
}

// ---- Asking a library ------------------------------------------------------------

fn ask(
    root: &Path,
    library: &Library,
    task: Task,
    cancel: &Arc<AtomicBool>,
    watch: &dyn Fn(Progress),
) -> Result<Json, String> {
    let job = Job {
        root: root.to_owned(),
        plugin: library.plugin.clone(),
        task,
    };
    let (outcome, _) = run_watched(&job, &Scene::default(), cancel, watch)?;
    match outcome.error {
        Some(error) => Err(error),
        None => Ok(outcome.answer),
    }
}

/// The assets that match, after the first `offset` of them.
pub(crate) fn search(
    root: &Path,
    library: &Library,
    kind: AssetType,
    license: LicenseFilter,
    query: &str,
    offset: usize,
) -> Result<Vec<Asset>, String> {
    let task = Task::Search {
        library: library.index,
        kind,
        license,
        query: query.to_owned(),
        offset,
    };
    read_assets(ask(root, library, task, &Arc::default(), &|_| ())?)
}

pub(super) fn read_assets(answer: Json) -> Result<Vec<Asset>, String> {
    match answer {
        Json::Array(list) => list.into_iter().map(Asset::read).collect(),
        // An empty Luau table is not known to be a list.
        Json::Null => Ok(Vec::new()),
        Json::Object(table) if table.is_empty() => Ok(Vec::new()),
        _ => Err("search did not return a list".into()),
    }
}

/// What the library knows beyond what its search said.
pub(crate) fn details(root: &Path, library: &Library, asset: &Asset) -> Result<Asset, String> {
    let task = Task::Details {
        library: library.index,
        asset: asset.all.clone(),
    };
    with_details(asset, ask(root, library, task, &Arc::default(), &|_| ())?)
}

pub(super) fn with_details(asset: &Asset, answer: Json) -> Result<Asset, String> {
    let mut all = asset.all.clone();
    if let (Some(all), Json::Object(more)) = (all.as_object_mut(), answer) {
        all.insert("more".into(), false.into());
        all.extend(more.into_iter().filter(|(name, _)| name != "id"));
    }
    Asset::read(all)
}

/// Puts an asset in the project and returns its main file. One that is there
/// is replaced.
pub(crate) fn install(
    root: &Path,
    library: &Library,
    kind: AssetType,
    asset: &Asset,
    choice: &str,
    cancel: &Arc<AtomicBool>,
    watch: &dyn Fn(Progress),
) -> Result<String, String> {
    let task = install_task(library.index, kind, asset, choice);
    ask(root, library, task, cancel, watch)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "the library installed nothing".into())
}

pub(super) fn install_task(library: usize, kind: AssetType, asset: &Asset, choice: &str) -> Task {
    let mut asset = asset.all.clone();
    if let Some(fields) = asset.as_object_mut() {
        if !choice.is_empty() {
            fields.insert("choice".into(), choice.into());
        }
    }
    Task::Install {
        library,
        kind,
        asset,
    }
}

// ---- Installing, in the command's process -------------------------------------------

/// Takes over what a script put in `staging`. Returns the asset's main file, by
/// its path in the project.
pub(super) fn finish(
    root: &Path,
    staging: &Path,
    library: &str,
    kind: AssetType,
    asset: Json,
    answer: &Json,
) -> Result<String, String> {
    let mut asset = Asset::read(asset)?;
    // What the script found out while it installed.
    let answer = match answer {
        Json::Object(more) if !more.is_empty() => {
            asset = with_details(&asset, answer.clone())?;
            more.get("path").cloned().unwrap_or_default()
        }
        other => other.clone(),
    };
    let left_out = remove_other_files(staging)?;
    let names = files(staging, "");
    if names.is_empty() {
        return Err(match left_out {
            0 => format!("{} has no files", asset.name),
            _ => format!("{} has no files that a game can use", asset.name),
        });
    }
    // The script knows its files from the project's folder, or from their own.
    let chosen = answer.as_str().and_then(|path| {
        let path = path.strip_prefix("./").unwrap_or(path);
        names
            .iter()
            .filter(|name| path == **name || path.ends_with(&format!("/{name}")))
            .max_by_key(|name| name.len())
    });
    let main = chosen
        .or_else(|| main_file(kind, &names))
        .unwrap_or(&names[0])
        .clone();
    write(&staging.join(SOURCE), &source_text(&asset, library))?;

    let folder = asset_folder(kind, library, &asset.id);
    let target = root.join(&folder);
    let text = |error: std::io::Error| format!("{folder}: {error}");
    std::fs::create_dir_all(target.parent().unwrap_or(root)).map_err(text)?;
    let has_files = std::fs::read_dir(&target).is_ok_and(|mut entries| entries.next().is_some());
    if has_files && !installed(root, &folder) {
        return Err(format!(
            "{folder} has files that are not from {library}; move them away first"
        ));
    }
    let old = target.exists().then(|| staging.with_extension("old"));
    if let Some(old) = &old {
        std::fs::rename(&target, old).map_err(text)?;
    }
    if let Err(error) = std::fs::rename(staging, &target) {
        if let Some(old) = &old {
            let _ = std::fs::rename(old, &target);
        }
        return Err(text(error));
    }
    if let Some(old) = old {
        let _ = std::fs::remove_dir_all(old);
    }
    write_credits(root)?;
    Ok(format!("{folder}/{main}"))
}

/// Archives on the web can have scripts and programs in them. As part of the
/// project they would be compiled or run, so only assets stay. Returns how many
/// files did not.
fn remove_other_files(folder: &Path) -> Result<usize, String> {
    const ASSETS: &[&str] = &[
        // Pictures
        "png",
        "jpg",
        "jpeg",
        "bmp",
        "gif",
        "webp",
        "tga",
        "tif",
        "tiff",
        "pnm",
        "ppm",
        "pgm",
        "hdr",
        "exr",
        "dds",
        "svg",
        "psd",
        "xcf",
        "kra",
        "ora",
        "ase",
        "aseprite",
        "pyxel",
        // Models
        "obj",
        "mtl",
        "fbx",
        "gltf",
        "glb",
        "bin",
        "blend",
        "dae",
        "stl",
        "ply",
        "3ds",
        "neomaterial",
        // Sounds
        "wav",
        "mp3",
        "ogg",
        "oga",
        "flac",
        "mid",
        "midi",
        "mod",
        "xm",
        "it",
        "s3m",
        "aup",
        "mmp",
        // Fonts
        "ttf",
        "otf",
        "woff",
        "woff2",
        "fnt",
        "bdf",
        // What describes them. A .tsx is a tileset of the editor Tiled.
        "txt",
        "md",
        "rtf",
        "pdf",
        "xml",
        "json",
        "tmx",
        "tsx",
        "tmj",
        "tsj",
        "atlas",
        "csv",
        "plist",
        // What NeoLOVE can't unpack
        "zip",
        "7z",
        "rar",
        "gz",
        "xz",
        "bz2",
    ];
    let mut others = Vec::new();
    walk(folder, &mut |path| {
        let name = path.to_string_lossy();
        let name = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let known = ASSETS.contains(&extension(&name).as_str())
            // Texts that explain an archive often have no extension.
            || ["license", "licence", "copying", "readme", "credits", "authors", "ofl"]
                .contains(&name.as_str());
        // These would make the folder a project of its own.
        if !known
            || matches!(
                name.as_str(),
                "package.json" | "tsconfig.json" | "source.txt"
            )
        {
            others.push(path.to_owned());
        }
    });
    for file in &others {
        std::fs::remove_file(file).map_err(|error| format!("{}: {error}", file.display()))?;
    }
    Ok(others.len())
}

/// On one line, for a file whose lines mean something.
fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn source_text(asset: &Asset, library: &str) -> String {
    let or = |text: &str, otherwise: &str| {
        let text = line(text);
        if text.is_empty() {
            otherwise.to_owned()
        } else {
            text
        }
    };
    let terms = asset.terms();
    let credit = or(&asset.credit, &{
        // A site did not make what it has.
        let author = match line(&asset.author) {
            author if author.is_empty() => format!("from {library}"),
            author => format!("by {author}"),
        };
        let license = or(&asset.license, "unknown license");
        format!(
            "\"{}\" {author} ({license}), {}",
            line(&asset.name),
            or(&asset.page, library)
        )
    });
    format!(
        "Title: {}\nAuthor: {}\nPage: {}\nLicense: {}\nTerms: {}\nCredit: {}{credit}\nFrom: {library}\n",
        line(&asset.name),
        or(&asset.author, "unknown"),
        or(&asset.page, "unknown"),
        or(&asset.license, "unknown"),
        terms.meaning(),
        if terms == Terms::Free {
            "(not required) "
        } else {
            ""
        },
    )
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Writes `assets/CREDITS.txt` from every `SOURCE.txt`, so that assets which
/// were deleted are gone from it. A file that a person wrote stays.
pub(crate) fn write_credits(root: &Path) -> Result<(), String> {
    let path = root.join(CREDITS);
    match std::fs::read_to_string(&path) {
        Ok(text) if !text.starts_with(CREDITS_START) => return Ok(()),
        _ => {}
    }
    let mut sources = Vec::new();
    walk(&root.join("assets"), &mut |path| {
        if path.file_name().is_some_and(|name| name == SOURCE)
            && let Ok(text) = std::fs::read_to_string(path)
        {
            sources.push(credit_of(&text));
        }
    });
    sources.sort_by_key(|(terms, credit)| (std::cmp::Reverse(*terms), credit.to_lowercase()));
    sources.dedup();
    let mut text = format!(
        "{CREDITS_START}\nNeoLOVE writes this file from the {SOURCE} next to each of them.\n"
    );
    let mut heading = None;
    for (terms, credit) in &sources {
        if heading != Some(terms) {
            heading = Some(terms);
            text += &format!(
                "\n{}\n\n",
                match terms {
                    Terms::Unknown => "The license of these is not known",
                    Terms::Restricted => "These are not for every game; read their licenses",
                    Terms::ShareAlike =>
                        "Credit is required, and what is made from these keeps their license",
                    Terms::Credit => "Credit is required",
                    Terms::Free => "Credit is not required",
                }
            );
        }
        text += &format!("- {credit}\n");
    }
    write(&path, &text)
}

/// The terms and the credit in a `SOURCE.txt`, also in one that an older
/// NeoLOVE wrote: a title, an address and a license.
fn credit_of(text: &str) -> (Terms, String) {
    let field = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .map(str::trim)
    };
    let license = field("License").unwrap_or_default();
    let credit = match field("Credit") {
        Some(credit) => credit.trim_start_matches("(not required) ").to_owned(),
        None => {
            let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            let title = lines.next().unwrap_or("Unknown").to_owned();
            match lines.next().filter(|page| page.starts_with("http")) {
                Some(page) => format!("{title}, {page}"),
                None => title,
            }
        }
    };
    (Terms::of(license), credit)
}

// ---- Archives ------------------------------------------------------------------------

/// Unpacks an archive from the web into `folder`, and nowhere else. Names that
/// some system can't have are changed, and what archivers add is left out.
/// Returns the names of the files.
pub(super) fn unzip(archive: &[u8], folder: &Path) -> Result<Vec<String>, String> {
    let text = |error: zip::result::ZipError| match error {
        zip::result::ZipError::UnsupportedArchive(reason) => format!("can't unpack it: {reason}"),
        error => error.to_string(),
    };
    let mut archive = zip::ZipArchive::new(Cursor::new(archive)).map_err(text)?;
    if archive.len() > MAX_FILES {
        return Err("it has too many files".into());
    }
    let mut left = MAX_UNPACKED;
    let mut names = Vec::new();
    // Names that differ in case only are the same on some systems.
    let mut taken = HashSet::new();
    for index in 0..archive.len() {
        let entry = archive.by_index(index).map_err(text)?;
        if entry.is_dir() || entry.is_symlink() || entry.name().ends_with(['/', '\\']) {
            continue;
        }
        let Some(name) = safe_name(entry.name())? else {
            continue;
        };
        let (stem, end) = match name.rsplit_once('.') {
            Some((stem, end)) if !end.contains('/') => (stem.to_owned(), format!(".{end}")),
            _ => (name.clone(), String::new()),
        };
        let mut unique = name;
        let mut number = 2;
        while !taken.insert(unique.to_lowercase()) || folder.join(&unique).exists() {
            unique = format!("{stem} {number}{end}");
            number += 1;
        }
        let target = folder.join(&unique);
        let at = |error: std::io::Error| format!("{unique}: {error}");
        std::fs::create_dir_all(target.parent().unwrap_or(folder)).map_err(at)?;
        let mut file = std::fs::File::create_new(&target).map_err(at)?;
        // The size an entry claims is not to be trusted.
        let size = std::io::copy(&mut entry.take(left + 1), &mut file).map_err(at)?;
        left = left.checked_sub(size).ok_or("its files are too large")?;
        names.push(unique);
    }
    Ok(names)
}

/// The name of an archive's file as a path that every system can have, or
/// nothing for a file that nobody wants.
fn safe_name(name: &str) -> Result<Option<String>, String> {
    let mut parts = Vec::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(format!("{name:?} is not a path in the archive")),
            "__MACOSX" | ".DS_Store" | "Thumbs.db" | "desktop.ini" => return Ok(None),
            _ => {}
        }
        let mut safe: String = part
            .chars()
            .map(|c| {
                if c.is_control() || r#"<>:"|?*"#.contains(c) {
                    '_'
                } else {
                    c
                }
            })
            .take(120)
            .collect();
        // Keeps the extension of a name that is too long.
        if part.chars().count() > 120
            && let Some((_, end)) = part.rsplit_once('.')
            && end.len() <= 8
        {
            safe = format!("{}.{end}", safe.chars().take(110).collect::<String>());
        }
        let safe = safe.trim_end_matches(['.', ' ']).trim_start();
        let stem = safe
            .split('.')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || (stem.len() == 4
                && (stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.ends_with(|c: char| c.is_ascii_digit()));
        parts.push(match safe {
            "" => "_".to_owned(),
            _ if device => format!("_{safe}"),
            _ => safe.to_owned(),
        });
    }
    Ok((!parts.is_empty()).then(|| parts.join("/")))
}

/// Turns a picture into another format, which the names tell. Skies stay as
/// bright as they are if both have more than eight bits.
pub(super) fn convert_image(from: &Path, to: &Path) -> Result<(), String> {
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    // Decoding a .hdr cuts off what is brighter than a screen.
    if [from, to]
        .iter()
        .all(|path| extension(&path.to_string_lossy()) == "hdr")
    {
        return std::fs::copy(from, to)
            .map(|_| ())
            .map_err(|error| format!("{}: {error}", name(from)));
    }
    let picture = image::io::Reader::open(from)
        .and_then(|reader| reader.with_guessed_format())
        .map_err(|error| format!("{}: {error}", name(from)))?
        .decode()
        .map_err(|error| format!("{}: {error}", name(from)))?;
    let wrong = |error: image::ImageError| format!("{}: {error}", name(to));
    match extension(&to.to_string_lossy()).as_str() {
        "hdr" => {
            let picture = picture.to_rgb32f();
            let pixels: Vec<_> = picture.pixels().copied().collect();
            let file =
                std::fs::File::create(to).map_err(|error| format!("{}: {error}", name(to)))?;
            image::codecs::hdr::HdrEncoder::new(std::io::BufWriter::new(file))
                .encode(&pixels, picture.width() as usize, picture.height() as usize)
                .map_err(wrong)
        }
        "jpg" | "jpeg" => picture.to_rgb8().save(to).map_err(wrong),
        "png" => picture.to_rgba8().save(to).map_err(wrong),
        _ => Err(format!(
            "{}: the name must end in .png, .jpg or .hdr",
            name(to)
        )),
    }
}

/// Where the project keeps an answer that may be used again for a while.
pub(super) fn cache_file(root: &Path, address: &str) -> PathBuf {
    root.join(".neolove/plugin-cache")
        .join(super::packages::sha256(address.as_bytes()))
}

#[cfg(test)]
#[path = "libraries_tests.rs"]
mod tests;
