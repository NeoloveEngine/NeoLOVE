//! `neolove vscode`: the VS Code extension, and the editors it works in.
//!
//! The extension in `editors/vscode` is plain JavaScript without dependencies,
//! so the engine packs and installs it itself, and it always fits this engine.
use crate::language_tools::{editor_environment, hide_console};
use serde_json::json;
use std::ffi::OsString;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FILES: &[(&str, &[u8])] = &[
    ("package.json", include_bytes!("../editors/vscode/package.json")),
    ("extension.js", include_bytes!("../editors/vscode/extension.js")),
    ("client.js", include_bytes!("../editors/vscode/client.js")),
    ("README.md", include_bytes!("../editors/vscode/README.md")),
    ("icon.png", include_bytes!("../editors/vscode/icon.png")),
    ("LICENSE.txt", include_bytes!("../LICENSE")),
];

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension=".json" ContentType="application/json"/><Default Extension=".js" ContentType="application/javascript"/><Default Extension=".md" ContentType="text/markdown"/><Default Extension=".png" ContentType="image/png"/><Default Extension=".txt" ContentType="text/plain"/><Default Extension=".vsixmanifest" ContentType="text/xml"/></Types>
"#;

const MANIFEST: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<PackageManifest Version="2.0.0" xmlns="http://schemas.microsoft.com/developer/vsx-schema/2011">
  <Metadata>
    <Identity Language="en-US" Id="neolove" Version="0.1.0" Publisher="neolove"/>
    <DisplayName>NeoLOVE</DisplayName>
    <Description xml:space="preserve">Language support for NeoLOVE games</Description>
    <Categories>Programming Languages,Linters,Other</Categories>
    <Properties>
      <Property Id="Microsoft.VisualStudio.Code.Engine" Value="^1.75.0"/>
      <Property Id="Microsoft.VisualStudio.Code.ExtensionKind" Value="workspace"/>
    </Properties>
    <License>extension/LICENSE.txt</License>
    <Icon>extension/icon.png</Icon>
  </Metadata>
  <Installation><InstallationTarget Id="Microsoft.VisualStudio.Code"/></Installation>
  <Dependencies/>
  <Assets>
    <Asset Type="Microsoft.VisualStudio.Code.Manifest" Path="extension/package.json" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Content.Details" Path="extension/README.md" Addressable="true"/>
    <Asset Type="Microsoft.VisualStudio.Services.Icons.Default" Path="extension/icon.png" Addressable="true"/>
  </Assets>
</PackageManifest>
"#;

/// Tells versions of the extension apart, since the engine's own number stays
/// the same between updates.
pub(crate) fn build() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in FILES.iter().flat_map(|(_, contents)| contents.iter()) {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The extension as a `.vsix`, which starts `program` as its language server.
fn package(program: &Path) -> Result<Vec<u8>, String> {
    let installed = json!({ "path": program, "build": build() }).to_string();
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let mut add = |name: &str, contents: &[u8]| -> Result<(), String> {
        archive.start_file(name, options).map_err(|error| error.to_string())?;
        archive.write_all(contents).map_err(|error| error.to_string())
    };
    add("[Content_Types].xml", CONTENT_TYPES.as_bytes())?;
    add("extension.vsixmanifest", MANIFEST.as_bytes())?;
    for (name, contents) in FILES {
        add(&format!("extension/{name}"), contents)?;
    }
    add("extension/neolove.json", installed.as_bytes())?;
    Ok(archive.finish().map_err(|error| error.to_string())?.into_inner())
}

/// VS Code or an editor made from it.
struct Editor {
    name: &'static str,
    program: PathBuf,
    /// In front of the editor's own arguments, for `flatpak run`.
    arguments: Vec<&'static str>,
}

/// Its command, its name, and its app on a Mac.
const EDITORS: &[(&str, &str, &str)] = &[
    ("code", "VS Code", "Visual Studio Code"),
    ("code-insiders", "VS Code Insiders", "Visual Studio Code - Insiders"),
    ("codium", "VSCodium", "VSCodium"),
    ("cursor", "Cursor", "Cursor"),
    ("windsurf", "Windsurf", "Windsurf"),
];

const FLATPAKS: &[(&str, &str)] = &[
    ("com.visualstudio.code", "VS Code from Flatpak"),
    ("com.visualstudio.code.insiders", "VS Code Insiders from Flatpak"),
    ("com.vscodium.codium", "VSCodium from Flatpak"),
];

/// Where a command of an editor can be.
fn places(command: &str, app: &str) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut places: Vec<PathBuf> = std::env::split_paths(&path)
        .map(|folder| folder.join(if cfg!(windows) { format!("{command}.cmd") } else { command.to_owned() }))
        .collect();
    // Apps on a Mac don't get the PATH of the terminal, and may not be in it.
    if cfg!(target_os = "macos") {
        let home = crate::user_home_dir().map(|home| home.join("Applications"));
        for folder in std::iter::once(PathBuf::from("/Applications")).chain(home) {
            places.push(folder.join(format!("{app}.app/Contents/Resources/app/bin/{command}")));
            places.push(folder.join(format!("{app}.app/Contents/Resources/app/bin/code")));
        }
    }
    places
}

fn editors() -> impl Iterator<Item = Editor> {
    let installed = EDITORS.iter().filter_map(|(command, name, app)| {
        let program = places(command, app).into_iter().find(|place| place.is_file())?;
        Some(Editor { name, program, arguments: Vec::new() })
    });
    let flatpaks = FLATPAKS.iter().filter(|_| cfg!(target_os = "linux")).filter_map(|(id, name)| {
        let known = Command::new("flatpak")
            .args(["info", id])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        known.then(|| Editor { name, program: "flatpak".into(), arguments: vec!["run", id] })
    });
    installed.chain(flatpaks)
}

impl Editor {
    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.args(&self.arguments).stdin(Stdio::null());
        hide_console(&mut command);
        command
    }
}

const NONE_FOUND: &str = "VS Code was not found. If it is installed, run \"Shell Command: Install 'code' command \
                          in PATH\" from its Command Palette, or start NeoLOVE again after installing it";

/// Opens a project and returns the editor's name.
pub(crate) fn open(project: &Path) -> Result<&'static str, String> {
    let editor = editors().next().ok_or(NONE_FOUND)?;
    let mut command = editor.command();
    // Its extensions need the compilers that NeoLOVE downloaded.
    if editor.arguments.is_empty() {
        let (folders, variables) = editor_environment();
        let path = std::env::var_os("PATH").unwrap_or_default();
        if let Ok(path) = std::env::join_paths(folders.into_iter().chain(std::env::split_paths(&path))) {
            command.env("PATH", path);
        }
        for (name, value) in variables {
            if std::env::var_os(&name).is_none() {
                command.env(name, value);
            }
        }
    }
    let mut child = command
        .arg("--reuse-window")
        .arg(project)
        .spawn()
        .map_err(|error| format!("could not open {}: {error}", editor.name))?;
    // The command ends once the window is there. Nobody else would notice.
    std::thread::spawn(move || child.wait());
    Ok(editor.name)
}

/// Installs the extension in every editor and returns their names.
pub(crate) fn install() -> Result<Vec<&'static str>, String> {
    let program = std::env::current_exe().map_err(|error| format!("could not find neolove: {error}"))?;
    let folder = crate::user_home_dir().ok_or("could not find your home folder")?.join(".neolove/vscode");
    // Not a temporary folder, which editors from Flatpak have their own of.
    let file = folder.join("neolove.vsix");
    let failed = |error: std::io::Error| format!("could not write {}: {error}", file.display());
    std::fs::create_dir_all(&folder).map_err(failed)?;
    std::fs::write(&file, package(&program)?).map_err(failed)?;

    let mut installed = Vec::new();
    let mut errors = Vec::new();
    for editor in editors() {
        let output = editor.command().arg("--install-extension").arg(&file).arg("--force").output();
        match output {
            Ok(output) if output.status.success() => installed.push(editor.name),
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stderr);
                errors.push(format!("{}: {}", editor.name, text.trim()));
            }
            Err(error) => errors.push(format!("{}: {error}", editor.name)),
        }
    }
    let by_hand = format!("You can install {} by hand: \"Extensions: Install from VSIX…\"", file.display());
    match (installed.is_empty(), errors.is_empty()) {
        (false, true) => Ok(installed),
        (true, true) => Err(format!("{NONE_FOUND}. {by_hand}")),
        (_, false) => Err(format!("{}\n{by_hand}", errors.join("\n"))),
    }
}

/// `neolove vscode`
pub(crate) fn command(arguments: &[String]) -> Result<(), String> {
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => {
            let editors = install()?.join(", ");
            println!("Installed the NeoLOVE extension in {editors}.");
            println!("Reload the windows that are open with \"Developer: Reload Window\".");
            Ok(())
        }
        // For the extension itself, which passes it on to the others.
        ["--environment"] => {
            let (folders, variables) = editor_environment();
            let text = |value: OsString| value.into_string().ok();
            let folders: Vec<_> = folders.into_iter().filter_map(|folder| text(folder.into())).collect();
            let variables: serde_json::Map<_, _> =
                variables.into_iter().filter_map(|(name, value)| Some((name, text(value)?.into()))).collect();
            println!("{}", json!({ "path": folders, "variables": variables }));
            Ok(())
        }
        _ => Err("usage: neolove vscode".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn the_package_has_everything_that_its_manifests_name() {
        let bytes = package(Path::new("/opt/neo \"love\"/neolove")).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut read = |name: &str| {
            let mut contents = Vec::new();
            archive.by_name(name).unwrap_or_else(|_| panic!("no {name}")).read_to_end(&mut contents).unwrap();
            contents
        };
        let manifest: serde_json::Value = serde_json::from_slice(&read("extension/package.json")).unwrap();
        for key in ["main", "icon"] {
            read(&format!("extension/{}", manifest[key].as_str().unwrap().trim_start_matches("./")));
        }
        for key in ["name", "version", "publisher"] {
            assert!(MANIFEST.contains(&format!("=\"{}\"", manifest[key].as_str().unwrap())), "{key}");
        }
        assert!(MANIFEST.contains(manifest["engines"]["vscode"].as_str().unwrap()));
        for path in MANIFEST.split("Path=\"").skip(1) {
            read(path.split('"').next().unwrap());
        }
        let installed: serde_json::Value = serde_json::from_slice(&read("extension/neolove.json")).unwrap();
        assert_eq!(installed["path"], "/opt/neo \"love\"/neolove");
        assert_eq!(installed["build"], build());
    }
}
