//! Works out which optional parts of the engine an exported game needs.
//!
//! Every game carries a copy of the engine, and some of its parts are large:
//! encryption for `https`, camera capture, decoders for a dozen file formats.
//! An export only compiles in the ones that the project's own files call for.
//! The Cargo features in `everything` (Cargo.toml) switch them.
//!
//! A part that is left out by mistake breaks a game, and one that is kept by
//! mistake only makes it larger, so whatever is unclear is kept. A project can
//! also ask for parts by name:
//!
//! ```toml
//! [build]
//! include = ["net", "jpeg"] # or ["everything"]
//! ```
use crate::{ProjectKind, ProjectLanguage};
use std::collections::BTreeSet;
use std::io::Read;
use std::path::{Path, PathBuf};

pub(crate) const EVERYTHING: &str = "everything";

const IMAGES: [&str; 11] =
    ["jpeg", "gif", "bmp", "tga", "tiff", "pnm", "webp", "hdr", "exr", "dds", "ico"];
const SOUNDS: [&str; 3] = ["mp3", "flac", "vorbis"];
const SYSTEMS: [&str; 6] =
    ["net", "capture", "scripting", "native-ui", "dialogs", "shader-compiler"];

/// What scenes and prefabs saved by the editor start with. The rest is
/// compressed; see src/editor/scene.rs.
const SAVED_SCENES: [&[u8]; 2] = [b"NEOLSCN1", b"NEOLPFB1"];

/// How to read the names in a file.
#[derive(Clone, Copy, PartialEq)]
enum Text {
    Luau,
    /// Code in another language.
    Code,
    /// Anything else, including binary files.
    Data,
}

fn known(name: &str) -> Option<&'static str> {
    [EVERYTHING]
        .into_iter()
        .chain(IMAGES)
        .chain(SOUNDS)
        .chain(SYSTEMS)
        .find(|feature| *feature == name)
        .or((name == "shaders").then_some("shader-compiler"))
}

/// The features to export a project with. `files` are the ones that go into the
/// game, and `include` is the project's own list.
pub(crate) fn detect(
    files: &[PathBuf],
    kind: ProjectKind,
    language: ProjectLanguage,
    include: &[String],
) -> Result<BTreeSet<&'static str>, String> {
    let mut features = BTreeSet::new();
    for name in include {
        let feature = known(name).ok_or_else(|| {
            format!(
                "neolove.toml: [build] include has the unknown part \"{name}\"; the parts are {EVERYTHING}, {}",
                SYSTEMS.iter().chain(&IMAGES).chain(&SOUNDS).copied().collect::<Vec<_>>().join(", ")
            )
        })?;
        features.insert(feature);
    }
    if kind == ProjectKind::Native {
        features.insert("native-ui");
    }
    if language != ProjectLanguage::Luau {
        features.insert("scripting");
    }
    for file in files {
        let bytes = std::fs::read(file)
            .map_err(|error| format!("failed to read {}: {error}", file.display()))?;
        if let Some(packed) = SAVED_SCENES.iter().find_map(|magic| bytes.strip_prefix(*magic)) {
            let mut scene = Vec::new();
            flate2::read::ZlibDecoder::new(packed)
                .read_to_end(&mut scene)
                .map_err(|error| format!("failed to read {}: {error}", file.display()))?;
            inspect(file, &scene, &mut features);
        } else {
            inspect(file, &bytes, &mut features);
        }
    }
    // Downloaded and picked files can have any format.
    if features.contains("net") || features.contains("dialogs") {
        features.extend(IMAGES);
        features.extend(SOUNDS);
    }
    if features.contains(EVERYTHING) {
        features.retain(|feature| *feature == EVERYTHING);
    }
    Ok(features)
}

fn inspect(path: &Path, bytes: &[u8], features: &mut BTreeSet<&'static str>) {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    // By content too: the engine doesn't look at an image's extension.
    let by_extension = match extension.as_str() {
        "jpg" | "jpeg" => Some("jpeg"),
        "tif" | "tiff" => Some("tiff"),
        "pbm" | "pgm" | "ppm" | "pnm" | "pam" => Some("pnm"),
        "ogg" | "oga" => Some("vorbis"),
        "glsl" | "frag" | "vert" | "fs" | "vs" | "comp" => Some("shader-compiler"),
        // Compiled code can call anything.
        "so" | "dll" | "dylib" | "wasm" | "pyd" | "node" => Some(EVERYTHING),
        "py" | "cs" | "js" | "mjs" | "cjs" | "ts" => Some("scripting"),
        other => known(other).filter(|name| IMAGES.contains(name) || SOUNDS.contains(name)),
    };
    features.extend(by_extension);
    features.extend(format_of(bytes));

    let declarations =
        path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(".d.ts"));
    match extension.as_str() {
        // Notes about the project, and files that can't name anything.
        "md" | "png" | "wav" | "ttf" | "otf" | "ttc" => {}
        _ if declarations => {}
        "luau" | "lua" => inspect_code(bytes, Text::Luau, features),
        "py" | "cs" | "js" | "mjs" | "cjs" | "ts" | "rs" | "c" | "cc" | "cpp" | "cxx" | "h"
        | "hpp" => inspect_code(bytes, Text::Code, features),
        // Scenes, prefabs, models and data can name shaders and textures, or
        // hold scripts and images themselves.
        _ if by_extension.is_none() && format_of(bytes).is_none() => {
            inspect_code(bytes, Text::Data, features);
            for (marker, format) in [
                (&b"image/jpeg"[..], "jpeg"),
                (b"\xff\xd8\xff", "jpeg"),
                (b"image/webp", "webp"),
                (b"WEBPVP8", "webp"),
            ] {
                if !features.contains(format)
                    && bytes.windows(marker.len()).any(|window| window == marker)
                {
                    features.insert(format);
                }
            }
        }
        _ => {}
    }
}

/// The format of an image or sound from its first bytes. PNG and WAV are always
/// supported, and TGA has no signature.
fn format_of(bytes: &[u8]) -> Option<&'static str> {
    const SIGNATURES: [(&[u8], &str); 16] = [
        (b"\xff\xd8\xff", "jpeg"),
        (b"GIF8", "gif"),
        (b"BM", "bmp"),
        (b"II*\0", "tiff"),
        (b"MM\0*", "tiff"),
        (b"P4\n", "pnm"),
        (b"P5\n", "pnm"),
        (b"P6\n", "pnm"),
        (b"P7\n", "pnm"),
        (b"#?", "hdr"),
        (b"\x76\x2f\x31\x01", "exr"),
        (b"DDS ", "dds"),
        (b"\0\0\x01\0", "ico"),
        (b"ID3", "mp3"),
        (b"fLaC", "flac"),
        (b"OggS", "vorbis"),
    ];
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some("webp");
    }
    SIGNATURES
        .iter()
        .find(|(signature, _)| bytes.starts_with(signature))
        .map(|(_, format)| *format)
}

/// Looks for the names of engine modules in source code. Comments and strings
/// count, because telling them apart isn't worth a mistake.
fn inspect_code(bytes: &[u8], text: Text, features: &mut BTreeSet<&'static str>) {
    let word = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'_';
    let mut rest = bytes;
    while let Some(start) = rest.iter().position(word) {
        rest = &rest[start..];
        let end = rest.iter().position(|byte| !word(byte)).unwrap_or(rest.len());
        let (name, after) = rest.split_at(end);
        rest = after;
        if name.len() > 64 {
            continue;
        }
        // `pick_file` in Python is `pickFile` in Luau and `PickFile` in C#.
        let plain = name
            .iter()
            .filter(|byte| **byte != b'_')
            .map(|byte| byte.to_ascii_lowercase() as char)
            .collect::<String>();
        match plain.as_str() {
            "http" | "https" if after.starts_with(b"://") => {}
            "http" | "https" | "websocket" | "servers" | "updater" | "steam" => {
                features.insert("net");
            }
            "media" | "microphone" => {
                features.insert("capture");
            }
            "pickfile" | "pickfolder" => {
                features.insert("dialogs");
            }
            "requirenative" => {
                features.insert("scripting");
            }
            "native" if after.starts_with(b".") || after.starts_with(b"[") => {
                features.insert("scripting");
            }
            // Code that makes up names as it runs.
            "loadstring" | "getfenv" => {
                features.insert(EVERYTHING);
            }
            // Binary files contain a stray `_G` now and then.
            "g" if name == b"_G"
                && (after.starts_with(b"[")
                    || text == Text::Luau && !after.starts_with(b".")) =>
            {
                features.insert(EVERYTHING);
            }
            // Not Python's `global score` or C#'s `global::System`.
            "global" if text == Text::Code && after.starts_with(b"[") => {
                features.insert(EVERYTHING);
            }
            "getattr" | "eval" | "exec" | "globals" | "globalthis" | "reflection" | "getglobal"
            | "readglobal"
                if text == Text::Code =>
            {
                features.insert(EVERYTHING);
            }
            // The compiler for gpu programs is the same.
            "gpu" => {
                features.insert("shader-compiler");
            }
            _ if plain.contains("shader") => {
                features.insert("shader-compiler");
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(name: &str, contents: &[u8]) -> Vec<&'static str> {
        let mut features = BTreeSet::new();
        inspect(Path::new(name), contents, &mut features);
        features.into_iter().collect()
    }

    #[test]
    fn a_plain_game_needs_nothing_extra() {
        let code = b"-- Docs: https://example.com\nlocal e = ecs.newEntity('A', ecs.root, 0, 0)\n_G.score = 1\n";
        assert!(found("main.luau", code).is_empty());
        assert!(found("scene.neoscene", b"{\"name\": \"Night\"}").is_empty());
        assert!(found("README.md", b"Has shaders and http").is_empty());
        assert!(found("a.png", b"\x89PNG\r\n\x1a\n _G http ").is_empty());
        assert!(found("a.bin", b"\0_G\0").is_empty());
    }

    #[test]
    fn code_brings_in_the_modules_it_names() {
        for (code, feature) in [
            ("http.request('https://a.b', f)", "net"),
            ("local h = https", "net"),
            ("servers.host('a', 1)", "net"),
            ("updater.available()", "net"),
            ("media.enumerateDevices(f)", "capture"),
            ("microphone.start()", "capture"),
            ("fs.pickFile()", "dialogs"),
            ("shaders.loadFragment('x')", "shader-compiler"),
            ("gpu.load('x.comp')", "shader-compiler"),
            ("requireNative('x')", "scripting"),
            ("_G['ht' .. 'tp'].get()", EVERYTHING),
            ("for name in _G do end", EVERYTHING),
            ("loadstring(code)()", EVERYTHING),
        ] {
            assert_eq!(found("main.luau", code.as_bytes()), [feature], "{code}");
        }
        assert_eq!(found("main.py", b"global score"), ["scripting"]);
        assert_eq!(found("main.js", b"global['ht' + 'tp']"), [EVERYTHING, "scripting"]);
        assert_eq!(found("neolove.d.ts", b"declare const http: Http;"), ["scripting"]);
        assert_eq!(found("main.py", b"fs.pick_file()"), ["dialogs", "scripting"]);
        assert_eq!(found("Main.cs", b"Engine.Http.Get(url, f);"), ["net", "scripting"]);
    }

    #[test]
    fn assets_bring_in_their_decoder_whatever_their_name() {
        assert_eq!(found("a.jpg", b""), ["jpeg"]);
        assert_eq!(found("wrong.png", b"\xff\xd8\xff\xe0"), ["jpeg"]);
        assert_eq!(found("a.webp", b"RIFF\0\0\0\0WEBPVP8 "), ["webp"]);
        assert_eq!(found("a.tga", b"\0\0\x02"), ["tga"]);
        assert_eq!(found("sky.bin", b"#?RGBE\n"), ["hdr"]);
        assert_eq!(found("sky.bin", b"\x76\x2f\x31\x01\x02"), ["exr"]);
        assert_eq!(found("music.ogg", b"OggS"), ["vorbis"]);
        assert_eq!(found("model.glb", b"glTF....\xff\xd8\xff"), ["jpeg"]);
        assert_eq!(found("sky.fs", b"void main() {}"), ["shader-compiler"]);
        assert_eq!(found("native/lib/libgame.so", b"\x7fELF"), [EVERYTHING]);
    }

    #[test]
    fn projects_can_ask_for_parts_and_misspellings_are_errors() {
        let detect = |include: &[&str]| {
            let include = include.iter().map(|name| name.to_string()).collect::<Vec<_>>();
            detect(&[], ProjectKind::TwoD, ProjectLanguage::Luau, &include)
        };
        assert!(detect(&[]).expect("nothing").is_empty());
        assert_eq!(detect(&["shaders"]).expect("alias").len(), 1);
        assert!(detect(&["net"]).expect("net").contains("jpeg"));
        assert_eq!(detect(&["net", "everything"]).expect("all").len(), 1);
        assert!(detect(&["jpg"]).expect_err("unknown").contains("jpeg"));
    }

    #[test]
    fn scenes_saved_by_the_editor_are_unpacked() {
        let mut scene = crate::scene::Scene::default();
        scene.entities[0].name = "loadstring http".into();
        let folder = std::env::temp_dir().join(format!("neolove-parts-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("a.neoscene");
        scene.save(&file).expect("save");
        let parts = detect(&[file], ProjectKind::TwoD, ProjectLanguage::Luau, &[]);
        std::fs::remove_dir_all(folder).expect("clean up");
        assert_eq!(parts.expect("parts").into_iter().collect::<Vec<_>>(), [EVERYTHING]);
    }

    /// Forgetting one here would leave it out of every export.
    #[test]
    fn the_list_matches_cargo_toml() {
        let manifest = include_str!("../Cargo.toml");
        let (_, list) = manifest.split_once("\neverything = [").expect("everything feature");
        let (list, _) = list.split_once(']').expect("end of list");
        let listed = list.split('"').skip(1).step_by(2).collect::<BTreeSet<_>>();
        let known = IMAGES.into_iter().chain(SOUNDS).chain(SYSTEMS).collect::<BTreeSet<_>>();
        assert_eq!(listed, known);
    }
}
