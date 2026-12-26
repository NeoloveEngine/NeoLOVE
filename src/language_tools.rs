//! The runtimes and compilers that project languages need: Python, Node.js,
//! .NET, Rust and a C/C++ compiler.
//!
//! NeoLOVE uses, in this order, the program an environment variable names, a
//! copy it downloaded itself, and what is installed on the computer. Downloads
//! are the pinned archives in `language_downloads.json`. They are checked
//! against their checksums before anything is unpacked, and live in
//! `~/.neolove/toolchains`, so removing that folder undoes them.
//!
//! A download is its own process (`neolove language install python`), because
//! the Hub that starts it closes when the editor opens. It holds a lock file and
//! writes its progress next to it, which [`LanguageTools`] reads in both.
use crate::ProjectLanguage;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tool {
    Python,
    Node,
    DotNet,
    Rust,
    /// Zig, which is a complete C and C++ compiler and linker in one archive.
    C,
}

impl Tool {
    /// Its folder in `~/.neolove/toolchains` and its key in the download list.
    fn id(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Node => "node",
            Self::DotNet => "dotnet",
            Self::Rust => "rust",
            Self::C => "c",
        }
    }

    #[cfg(not(neolove_packaged))]
    fn name(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::Node => "Node.js",
            Self::DotNet => ".NET",
            Self::Rust => "Rust",
            Self::C => "Zig (C/C++ compiler)",
        }
    }

    fn program(self) -> &'static str {
        match (self, cfg!(windows)) {
            (Self::Python, true) => "python.exe",
            (Self::Python, false) => "bin/python3",
            (Self::Node, true) => "node.exe",
            (Self::Node, false) => "bin/node",
            (Self::DotNet, true) => "dotnet.exe",
            (Self::DotNet, false) => "dotnet",
            (Self::Rust, true) => "bin/cargo.exe",
            (Self::Rust, false) => "bin/cargo",
            (Self::C, true) => "zig.exe",
            (Self::C, false) => "zig",
        }
    }
}

fn toolchains() -> Option<PathBuf> {
    Some(crate::user_home_dir()?.join(".neolove").join("toolchains"))
}

/// Written last, so a folder without it is not a finished download.
const INSTALLED: &str = ".neolove-version";

fn installed_in(root: &Path, tool: Tool) -> Option<PathBuf> {
    let folder = root.join(tool.id());
    folder.join(INSTALLED).is_file().then_some(folder)
}

/// The program of a tool that NeoLOVE downloaded.
pub(crate) fn downloaded(tool: Tool) -> Option<PathBuf> {
    installed_in(&toolchains()?, tool).map(|folder| folder.join(tool.program()))
}

fn from_environment(variable: &str) -> Option<OsString> {
    std::env::var_os(variable).filter(|value| !value.is_empty())
}

pub(crate) fn python() -> OsString {
    let system = || if cfg!(windows) { "python" } else { "python3" }.into();
    if let Some(program) = from_environment("NEOLOVE_PYTHON") {
        return program;
    }
    // An active virtual environment is a deliberate choice, too.
    if std::env::var_os("VIRTUAL_ENV").is_some() {
        return system();
    }
    downloaded(Tool::Python).map_or_else(system, Into::into)
}

pub(crate) fn node() -> OsString {
    from_environment("NEOLOVE_NODE")
        .or_else(|| downloaded(Tool::Node).map(Into::into))
        .unwrap_or_else(|| "node".into())
}

pub(crate) fn dotnet() -> OsString {
    from_environment("NEOLOVE_DOTNET")
        .or_else(|| downloaded(Tool::DotNet).map(Into::into))
        .unwrap_or_else(|| "dotnet".into())
}

/// Cargo, with the downloaded compiler and linker where those are used.
pub(crate) fn cargo() -> Command {
    let chosen = from_environment("NEOLOVE_CARGO").or_else(|| from_environment("CARGO"));
    let command = match (chosen, downloaded(Tool::Rust)) {
        (Some(cargo), _) => Command::new(cargo),
        (None, None) => Command::new("cargo"),
        (None, Some(cargo)) => {
            let mut command = Command::new(&cargo);
            if let Some(folder) = cargo.parent() {
                command.env("RUSTC", folder.join(program_name("rustc")));
                let path = std::env::var_os("PATH").unwrap_or_default();
                let folders = std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&path));
                if let Ok(path) = std::env::join_paths(folders) {
                    command.env("PATH", path);
                }
            }
            command
        }
    };
    // Rust on Windows brings its own linker; elsewhere it uses the C compiler's.
    #[cfg(unix)]
    let command = with_downloaded_linker(command);
    command
}

#[cfg(unix)]
fn with_downloaded_linker(mut command: Command) -> Command {
    command.envs(linker());
    command
}

/// The variables that make Rust use the downloaded C compiler.
#[cfg(unix)]
fn linker() -> Vec<(String, OsString)> {
    let Some(zig) = downloaded(Tool::C) else { return Vec::new() };
    let host = format!("{}_{}", std::env::consts::ARCH, rust_system()).to_uppercase();
    [(format!("CARGO_TARGET_{host}_LINKER"), "cc"), ("CC".into(), "cc"), ("CXX".into(), "c++")]
        .map(|(variable, program)| (variable, zig.with_file_name(program).into()))
        .into()
}

/// The folders of the downloaded programs and the variables they need, for
/// code editors, whose extensions run these programs themselves.
#[cfg(not(neolove_packaged))]
pub(crate) fn editor_environment() -> (Vec<PathBuf>, Vec<(String, OsString)>) {
    let tools = [Tool::Python, Tool::Node, Tool::DotNet, Tool::Rust, Tool::C];
    let folders = tools
        .into_iter()
        .filter_map(|tool| Some(downloaded(tool)?.parent()?.to_path_buf()))
        .collect();
    let mut variables = Vec::new();
    if let Some(folder) = downloaded(Tool::DotNet).as_deref().and_then(Path::parent) {
        variables.push(("DOTNET_ROOT".into(), folder.into()));
    }
    #[cfg(unix)]
    variables.extend(linker());
    (folders, variables)
}

#[cfg(unix)]
fn rust_system() -> &'static str {
    if cfg!(target_os = "macos") { "apple_darwin" } else { "unknown_linux_gnu" }
}

fn program_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The downloaded compiler and the argument that makes it one for C or C++.
pub(crate) fn c_compiler(cpp: bool) -> Option<Vec<String>> {
    let zig = downloaded(Tool::C)?.to_str()?.to_owned();
    Some(vec![zig, if cpp { "c++" } else { "cc" }.to_owned()])
}

/// What to tell someone whose computer cannot run `language`.
pub(crate) fn how_to_get(language: ProjectLanguage) -> String {
    if cfg!(neolove_packaged) {
        return format!("install {} and start the game again", needed_name(language));
    }
    format!(
        "NeoLOVE can download {} for you: press Play in the editor, or run `neolove language install {}`",
        needed_name(language),
        language.as_str()
    )
}

pub(crate) fn needed_name(language: ProjectLanguage) -> &'static str {
    match language {
        ProjectLanguage::Luau => "nothing",
        ProjectLanguage::Python => "Python 3.10 or newer",
        ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => "Node.js 22.18 or newer",
        ProjectLanguage::CSharp => "the .NET SDK 8 or newer",
        ProjectLanguage::Rust => "Rust",
        ProjectLanguage::C | ProjectLanguage::Cpp => "a C/C++ compiler",
    }
}

#[cfg(not(neolove_packaged))]
pub(crate) use downloads::{LanguageTools, State, command, hide_console};

#[cfg(not(neolove_packaged))]
mod downloads {
    use super::*;
    use serde::Deserialize;
    use std::collections::HashMap;
    use std::fs::{self, File, TryLockError};
    use std::io::Write;
    use std::sync::{Arc, LazyLock, OnceLock};
    use std::time::{Duration, Instant};

    const TOOLS: [Tool; 5] = [Tool::Python, Tool::Node, Tool::DotNet, Tool::Rust, Tool::C];

    #[derive(Deserialize)]
    struct Archive {
        url: String,
        /// SHA-256 or SHA-512, whichever its makers publish.
        checksum: String,
        size: u64,
        /// The folder in the archive to unpack.
        prefix: String,
    }

    #[derive(Deserialize)]
    struct Release {
        version: String,
        #[serde(flatten)]
        platforms: HashMap<String, Vec<Archive>>,
    }

    static RELEASES: LazyLock<HashMap<String, Release>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("language_downloads.json"))
            .expect("language_downloads.json is valid")
    });

    /// The archives for this computer, unless its platform has none.
    fn archives(tool: Tool) -> Option<&'static [Archive]> {
        let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        Some(RELEASES.get(tool.id())?.platforms.get(&platform)?.as_slice())
    }

    fn download_size(tool: Tool) -> u64 {
        archives(tool).unwrap_or_default().iter().map(|archive| archive.size).sum()
    }

    fn megabytes(bytes: u64) -> u64 {
        bytes.div_ceil(1_000_000)
    }

    /// Everything `language` needs. Rust links with the C compiler's linker,
    /// except on Windows, where it has its own.
    fn needed(language: ProjectLanguage) -> &'static [Tool] {
        match language {
            ProjectLanguage::Luau => &[],
            ProjectLanguage::Python => &[Tool::Python],
            ProjectLanguage::JavaScript | ProjectLanguage::TypeScript => &[Tool::Node],
            ProjectLanguage::CSharp => &[Tool::DotNet],
            ProjectLanguage::Rust if cfg!(windows) => &[Tool::Rust],
            ProjectLanguage::Rust => &[Tool::Rust, Tool::C],
            ProjectLanguage::C | ProjectLanguage::Cpp => &[Tool::C],
        }
    }

    // ---- What the computer already has --------------------------------------

    fn output(program: impl AsRef<std::ffi::OsStr>, arguments: &[&str]) -> Option<String> {
        let program = program.as_ref();
        // Without Apple's developer tools these are stubs that open a dialog.
        #[cfg(target_os = "macos")]
        if let Some(name) = program.to_str().filter(|name| !name.contains('/')) {
            static DEVELOPER_TOOLS: LazyLock<bool> = LazyLock::new(|| {
                Command::new("xcode-select")
                    .arg("-p")
                    .output()
                    .is_ok_and(|output| output.status.success())
            });
            let path = std::env::var_os("PATH").unwrap_or_default();
            let found = std::env::split_paths(&path).find(|folder| folder.join(name).is_file());
            if found.is_some_and(|folder| folder == Path::new("/usr/bin")) && !*DEVELOPER_TOOLS {
                return None;
            }
        }
        let mut command = Command::new(program);
        command.args(arguments).stdin(std::process::Stdio::null());
        hide_console(&mut command);
        let output = command.output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Whether `text`, such as `v24.13.1`, is at least `wanted`.
    pub(super) fn at_least(text: &str, wanted: (u32, u32)) -> bool {
        let mut parts = text.trim().trim_start_matches('v').split('.').map(|part| part.parse().unwrap_or(0));
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= wanted
    }

    /// Whether the computer has `tool` without a download.
    fn on_computer(tool: Tool) -> bool {
        let any = |programs: &[&str]| programs.iter().any(|program| output(program, &["--version"]).is_some());
        match tool {
            Tool::Python => output(
                python(),
                &["-c", "import sys; print('%d.%d' % sys.version_info[:2])"],
            )
            .is_some_and(|version| at_least(&version, (3, 10))),
            Tool::Node => output(node(), &["--version"]).is_some_and(|version| at_least(&version, (22, 18))),
            Tool::DotNet => crate::csharp_runtime::framework().is_ok(),
            Tool::Rust => cargo().arg("--version").output().is_ok_and(|output| output.status.success()),
            Tool::C => {
                (from_environment("NEOLOVE_CC").is_some() || any(&["cc", "clang", "gcc"]))
                    && (from_environment("NEOLOVE_CXX").is_some() || any(&["c++", "clang++", "g++"]))
            }
        }
    }

    pub(crate) fn hide_console(command: &mut Command) {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(not(windows))]
        let _ = command;
    }

    // ---- Installing ----------------------------------------------------------

    /// The files through which a download and the windows showing it talk.
    struct Files {
        lock: PathBuf,
        progress: PathBuf,
        error: PathBuf,
        cancel: PathBuf,
        archive: PathBuf,
        unpacked: PathBuf,
    }

    impl Files {
        fn new(root: &Path, tool: Tool) -> Self {
            let folder = root.join(".downloads");
            let file = |end: &str| folder.join(format!("{}.{end}", tool.id()));
            Self {
                lock: file("lock"),
                progress: file("progress"),
                error: file("error"),
                cancel: file("cancel"),
                archive: file("archive"),
                unpacked: file("unpacked"),
            }
        }

        fn open_lock(&self) -> std::io::Result<File> {
            fs::create_dir_all(self.lock.parent().expect("a file in .downloads"))?;
            File::options().read(true).write(true).create(true).truncate(false).open(&self.lock)
        }

        /// Whether a download is running right now, in any process.
        fn locked(&self) -> bool {
            File::open(&self.lock)
                .is_ok_and(|lock| matches!(lock.try_lock_shared(), Err(TryLockError::WouldBlock)))
        }

        fn clean(&self) {
            for file in [&self.progress, &self.cancel, &self.archive] {
                let _ = fs::remove_file(file);
            }
            let _ = fs::remove_dir_all(&self.unpacked);
        }
    }

    #[derive(Debug, PartialEq)]
    pub(super) enum Stopped {
        Canceled,
        Failed(String),
    }

    impl From<String> for Stopped {
        fn from(error: String) -> Self {
            Self::Failed(error)
        }
    }

    fn at(path: &Path) -> impl Fn(std::io::Error) -> String {
        move |error| format!("{}: {error}", path.display())
    }

    /// Downloads and unpacks `tool`, unless another process just did.
    fn install(root: &Path, tool: Tool, show: &mut dyn FnMut(u64, u64)) -> Result<(), Stopped> {
        let release = RELEASES.get(tool.id()).expect("every tool is listed");
        let archives = archives(tool).ok_or_else(|| {
            format!("there is no download for {} on {}", std::env::consts::OS, std::env::consts::ARCH)
        })?;
        install_archives(root, tool, &release.version, archives, show)
    }

    fn install_archives(
        root: &Path,
        tool: Tool,
        version: &str,
        archives: &[Archive],
        show: &mut dyn FnMut(u64, u64),
    ) -> Result<(), Stopped> {
        let files = Files::new(root, tool);
        let lock = files.open_lock().map_err(at(&files.lock))?;
        lock.lock().map_err(at(&files.lock))?;
        if installed_in(root, tool).is_some() {
            return Ok(());
        }
        files.clean();
        let _ = fs::remove_file(&files.error);
        let result = (|| {
            let total = archives.iter().map(|archive| archive.size).sum();
            let mut before = 0;
            for archive in archives {
                let mut shown = None::<Instant>;
                fetch(archive, &files, &mut |done| {
                    if shown.is_none_or(|shown| shown.elapsed() > Duration::from_millis(100)) {
                        shown = Some(Instant::now());
                        let _ = fs::write(&files.progress, format!("{} {total}", before + done));
                        show(before + done, total);
                    }
                })?;
                before += archive.size;
                // All of it, and still busy: unpacking.
                let _ = fs::write(&files.progress, format!("{before} {total}"));
                show(before, total);
                unpack(archive, &files)?;
            }
            finish(root, tool, version, &files)
        })();
        files.clean();
        if let Err(Stopped::Failed(error)) = &result {
            let _ = fs::write(&files.error, error);
        }
        result
    }

    /// Downloads one archive and checks it. A dropped connection continues where
    /// it stopped.
    fn fetch(archive: &Archive, files: &Files, progress: &mut dyn FnMut(u64)) -> Result<(), Stopped> {
        use ring::digest::{Context, SHA256, SHA512};
        let mut output = File::create(&files.archive).map_err(at(&files.archive))?;
        let mut digest = Context::new(if archive.checksum.len() == 64 { &SHA256 } else { &SHA512 });
        let mut done = 0;
        let mut failures = 0;
        while done < archive.size {
            let start = done;
            let mut stop = None;
            let result = crate::http::stream(&archive.url, start, &mut |bytes| {
                if files.cancel.exists() {
                    stop = Some(Stopped::Canceled);
                } else if done + bytes.len() as u64 > archive.size {
                    stop = Some(Stopped::Failed("the download is larger than it should be".into()));
                } else if let Err(error) = output.write_all(bytes) {
                    stop = Some(Stopped::Failed(at(&files.archive)(error)));
                } else {
                    digest.update(bytes);
                    done += bytes.len() as u64;
                    progress(done);
                    return true;
                }
                false
            });
            if let Some(stop) = stop {
                return Err(stop);
            }
            // Only failures in a row count.
            failures = if done > start { 0 } else { failures + 1 };
            if failures == 4 {
                let error = result.err().unwrap_or_else(|| "the server sent nothing".into());
                return Err(Stopped::Failed(format!("could not download {}: {error}", archive.url)));
            }
            if done < archive.size {
                std::thread::sleep(Duration::from_millis(500 << failures));
                if files.cancel.exists() {
                    return Err(Stopped::Canceled);
                }
            }
        }
        let found: String = digest.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        if found != archive.checksum {
            return Err(Stopped::Failed(format!("{} did not match its checksum", archive.url)));
        }
        Ok(())
    }

    /// Where an entry goes, or `None` for one that isn't wanted.
    pub(super) fn destination(folder: &Path, name: &Path, prefix: &str) -> Option<PathBuf> {
        use std::path::Component;
        let name: PathBuf = name.components().filter(|part| *part != Component::CurDir).collect();
        let relative = name.strip_prefix(prefix).ok()?;
        let safe = relative.components().all(|part| matches!(part, Component::Normal(_)));
        (safe && !relative.as_os_str().is_empty()).then(|| folder.join(relative))
    }

    fn unpack(archive: &Archive, files: &Files) -> Result<(), Stopped> {
        let folder = &files.unpacked;
        let source = File::open(&files.archive).map_err(at(&files.archive))?;
        let source = std::io::BufReader::with_capacity(1 << 20, source);
        let bad = |error: &dyn std::fmt::Display| format!("could not unpack {}: {error}", archive.url);
        let check = || if files.cancel.exists() { Err(Stopped::Canceled) } else { Ok(()) };
        let make_parent = |path: &Path| fs::create_dir_all(path.parent().unwrap_or(folder)).map_err(at(path));
        if archive.url.ends_with(".tar.gz") {
            let mut tar = tar::Archive::new(flate2::bufread::GzDecoder::new(source));
            for entry in tar.entries().map_err(|error| bad(&error))? {
                check()?;
                let mut entry = entry.map_err(|error| bad(&error))?;
                let name = entry.path().map_err(|error| bad(&error))?.into_owned();
                let Some(target) = destination(folder, &name, &archive.prefix) else { continue };
                make_parent(&target)?;
                if entry.header().entry_type().is_hard_link() {
                    let link = entry.link_name().map_err(|error| bad(&error))?;
                    let original = link
                        .and_then(|link| destination(folder, &link, &archive.prefix))
                        .ok_or_else(|| bad(&"a link leads outside"))?;
                    fs::copy(&original, &target).map_err(at(&original))?;
                } else {
                    entry.unpack(&target).map_err(|error| bad(&error))?;
                }
            }
        } else {
            let mut zip = zip::ZipArchive::new(source).map_err(|error| bad(&error))?;
            for index in 0..zip.len() {
                check()?;
                let mut entry = zip.by_index(index).map_err(|error| bad(&error))?;
                let Some(target) = destination(folder, Path::new(entry.name()), &archive.prefix) else { continue };
                if entry.is_dir() {
                    continue;
                }
                make_parent(&target)?;
                let mut output = File::create(&target).map_err(at(&target))?;
                std::io::copy(&mut entry, &mut output).map_err(at(&target))?;
                #[cfg(unix)]
                if let Some(mode) = entry.unix_mode() {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = fs::Permissions::from_mode(mode & 0o755);
                    fs::set_permissions(&target, mode).map_err(at(&target))?;
                }
            }
        }
        Ok(())
    }

    fn finish(root: &Path, tool: Tool, version: &str, files: &Files) -> Result<(), Stopped> {
        let program = files.unpacked.join(tool.program());
        if !program.is_file() {
            return Err(Stopped::Failed(format!("the download has no {}", tool.program())));
        }
        #[cfg(unix)]
        if tool == Tool::C {
            use std::os::unix::fs::PermissionsExt;
            // Programs that take a compiler's path, such as Cargo, cannot also
            // pass the argument that makes Zig one.
            for name in ["cc", "c++"] {
                let path = files.unpacked.join(name);
                fs::write(&path, format!("#!/bin/sh\nexec \"${{0%/*}}/zig\" {name} \"$@\"\n")).map_err(at(&path))?;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).map_err(at(&path))?;
            }
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).map_err(at(&program))?;
        }
        let marker = files.unpacked.join(INSTALLED);
        fs::write(&marker, version).map_err(at(&marker))?;
        let target = root.join(tool.id());
        if target.exists() {
            // Without its marker it is a leftover, never a working download.
            fs::remove_dir_all(&target).map_err(at(&target))?;
        }
        fs::rename(&files.unpacked, &target).map_err(at(&target))?;
        Ok(())
    }

    // ---- `neolove language` ----------------------------------------------------

    /// Prints a line. Nobody listening, as in `neolove language | head -1`, is
    /// no reason to stop a download.
    macro_rules! say {
        ($($text:tt)*) => { let _ = writeln!(std::io::stdout(), $($text)*); };
    }

    macro_rules! say_same_line {
        ($($text:tt)*) => { let _ = write!(std::io::stdout(), $($text)*); };
    }

    pub(crate) fn command(arguments: &[String]) -> Result<(), String> {
        let root = toolchains().ok_or("could not find your home folder")?;
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        match arguments[..] {
            [] => {
                for language in ProjectLanguage::ALL {
                    let missing: Vec<_> = missing(&root, language).collect();
                    let size = megabytes(missing.iter().map(|tool| download_size(*tool)).sum());
                    let state = if missing.is_empty() {
                        "ready".to_owned()
                    } else {
                        format!("needs {} ({size} MB download)", needed_name(language))
                    };
                    say!("{:<12}{state}", language.label());
                }
                Ok(())
            }
            ["install", name] => {
                let language = ProjectLanguage::parse(name)?;
                let tools: Vec<_> = missing(&root, language).collect();
                for tool in tools {
                    let release = &RELEASES[tool.id()].version;
                    let mut percent = 101;
                    let result = install(&root, tool, &mut |done, total| {
                        let now = done * 100 / total.max(1);
                        if now != percent {
                            percent = now;
                            say_same_line!("\rDownloading {} {release}: {now}% of {} MB", tool.name(), megabytes(total));
                            let _ = std::io::stdout().flush();
                        }
                    });
                    say!("");
                    match result {
                        Ok(()) => (),
                        Err(Stopped::Canceled) => return Err("the download was canceled".into()),
                        Err(Stopped::Failed(error)) => return Err(error),
                    }
                }
                say!("{} is ready.", language.label());
                Ok(())
            }
            ["remove", name] => {
                let language = ProjectLanguage::parse(name)?;
                for tool in needed(language) {
                    let Some(folder) = installed_in(&root, *tool) else { continue };
                    // The marker goes first: what is left is then a leftover.
                    fs::remove_file(folder.join(INSTALLED)).map_err(at(&folder))?;
                    fs::remove_dir_all(&folder).map_err(at(&folder))?;
                    say!("Removed {}", folder.display());
                }
                Ok(())
            }
            _ => Err("expected: neolove language [install|remove <language>]".into()),
        }
    }

    fn missing(root: &Path, language: ProjectLanguage) -> impl Iterator<Item = Tool> {
        needed(language)
            .iter()
            .copied()
            .filter(|tool| installed_in(root, *tool).is_none() && !on_computer(*tool))
    }

    // ---- For the Hub and the editor ----------------------------------------------

    #[derive(Clone, Debug, PartialEq)]
    pub(crate) enum State {
        /// Not known yet; it takes a moment to ask every program its version.
        Checking,
        Ready,
        /// How many megabytes the download is.
        Missing(u64),
        /// Megabytes so far and in all. Equal means unpacking.
        Downloading(u64, u64),
        Failed(String),
        /// Nothing to download for this computer.
        Unavailable,
    }

    impl State {
        /// One line about a download that is running, for `language`.
        pub(crate) fn progress_text(&self, language: ProjectLanguage) -> Option<String> {
            match self {
                Self::Downloading(done, total) if done == total => {
                    Some(format!("Unpacking {}", language.label()))
                }
                Self::Downloading(done, total) => {
                    Some(format!("Downloading {}: {done} of {total} MB", language.label()))
                }
                _ => None,
            }
        }

        /// How far a download is, from 0 to 1.
        pub(crate) fn fraction(&self) -> f32 {
            match self {
                Self::Downloading(done, total) => *done as f32 / (*total).max(1) as f32,
                _ => 0.0,
            }
        }
    }

    /// Starts the download in a process of its own, which outlives this one.
    fn start(program: &Path, language: ProjectLanguage) -> Result<(), String> {
        let mut command = Command::new(program);
        command
            .args(["language", "install", language.as_str()])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        hide_console(&mut command);
        // Closing the terminal the Hub was started from must not stop it.
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        let mut child = command.spawn().map_err(|error| format!("could not start the download: {error}"))?;
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    /// Knows which languages can run here, and starts and follows downloads.
    pub(crate) struct LanguageTools {
        root: Option<PathBuf>,
        found: Arc<[OnceLock<bool>; 5]>,
        states: [State; 5],
        /// When this process asked for a download that has yet to start.
        asked: [Option<Instant>; 5],
        looked: Option<Instant>,
    }

    impl LanguageTools {
        /// Looks for what `languages` need. Others count as ready.
        pub(crate) fn new(languages: &[ProjectLanguage]) -> Self {
            let found: Arc<[OnceLock<bool>; 5]> = Arc::default();
            for tool in TOOLS {
                if cfg!(test) || !languages.iter().any(|language| needed(*language).contains(&tool)) {
                    let _ = found[tool as usize].set(true);
                    continue;
                }
                let found = found.clone();
                std::thread::spawn(move || found[tool as usize].set(on_computer(tool)));
            }
            Self::with(toolchains(), found)
        }

        fn with(root: Option<PathBuf>, found: Arc<[OnceLock<bool>; 5]>) -> Self {
            Self {
                root,
                found,
                states: [const { State::Checking }; 5],
                asked: [None; 5],
                looked: None,
            }
        }

        #[cfg(test)]
        pub(crate) fn for_test(root: &Path, on_computer: &[Tool]) -> Self {
            let found: Arc<[OnceLock<bool>; 5]> = Arc::default();
            for tool in TOOLS {
                let _ = found[tool as usize].set(on_computer.contains(&tool));
            }
            Self::with(Some(root.to_owned()), found)
        }

        #[cfg(test)]
        pub(crate) fn show_for_test(&mut self, tool: Tool, state: State) {
            self.states[tool as usize] = state;
            self.looked = Some(Instant::now() + Duration::from_secs(3600));
        }

        /// Looks again, at most ten times a second. True while something is
        /// going on that the window should keep drawing.
        pub(crate) fn poll(&mut self) -> bool {
            if self.looked.is_none_or(|looked| {
                Instant::now().checked_duration_since(looked).is_some_and(|age| age > Duration::from_millis(100))
            }) {
                self.looked = Some(Instant::now());
                for tool in TOOLS {
                    self.states[tool as usize] = self.look(tool);
                }
            }
            self.states.iter().any(|state| matches!(state, State::Checking | State::Downloading(..)))
        }

        fn look(&mut self, tool: Tool) -> State {
            let index = tool as usize;
            let Some(root) = &self.root else { return State::Unavailable };
            if installed_in(root, tool).is_some() {
                return State::Ready;
            }
            let files = Files::new(root, tool);
            let size = megabytes(download_size(tool));
            if files.locked() {
                self.asked[index] = None;
                let text = fs::read_to_string(&files.progress).unwrap_or_default();
                let mut numbers = text.split(' ').map_while(|number| number.parse().ok());
                return match (numbers.next(), numbers.next()) {
                    (Some(done), Some(total)) => State::Downloading(megabytes(done), megabytes(total)),
                    _ => State::Downloading(0, size),
                };
            }
            if let Some(asked) = self.asked[index] {
                if asked.elapsed() < Duration::from_secs(10) && !files.error.exists() {
                    return State::Downloading(0, size);
                }
                self.asked[index] = None;
            }
            match self.found[index].get() {
                None => State::Checking,
                Some(true) => State::Ready,
                Some(false) => match fs::read_to_string(&files.error) {
                    Ok(error) => State::Failed(error),
                    Err(_) if size == 0 => State::Unavailable,
                    Err(_) => State::Missing(size),
                },
            }
        }

        pub(crate) fn state(&self, language: ProjectLanguage) -> State {
            let states = || needed(language).iter().map(|tool| &self.states[*tool as usize]);
            if let Some(state) = states()
                .find(|state| matches!(state, State::Failed(_) | State::Unavailable))
                .or_else(|| states().find(|state| **state == State::Checking))
            {
                return state.clone();
            }
            let downloading = states().any(|state| matches!(state, State::Downloading(..)));
            let (mut done, mut total) = (0, 0);
            for state in states() {
                match state {
                    State::Downloading(some, all) => (done, total) = (done + some, total + all),
                    State::Missing(all) => total += all,
                    _ => (),
                }
            }
            match (downloading, total) {
                (true, _) => State::Downloading(done, total),
                (false, 0) => State::Ready,
                (false, _) => State::Missing(total),
            }
        }

        /// Starts the download for `language` if it needs one.
        pub(crate) fn get(&mut self, language: ProjectLanguage) -> Result<(), String> {
            if !matches!(self.state(language), State::Missing(_) | State::Failed(_)) {
                return Ok(());
            }
            let Some(root) = self.root.clone() else { return Ok(()) };
            for tool in needed(language) {
                let index = *tool as usize;
                if matches!(self.states[index], State::Missing(_) | State::Failed(_)) {
                    let _ = fs::remove_file(Files::new(&root, *tool).error);
                    self.asked[index] = Some(Instant::now());
                    self.states[index] = State::Downloading(0, megabytes(download_size(*tool)));
                }
            }
            if cfg!(test) {
                return Ok(());
            }
            let program = crate::editor::own_executable().map_err(|error| error.to_string())?;
            start(&program, language)
        }

        /// Stops a download that is running for `language`.
        pub(crate) fn cancel(&mut self, language: ProjectLanguage) {
            let Some(root) = &self.root else { return };
            for tool in needed(language) {
                let files = Files::new(root, *tool);
                if files.locked() {
                    let _ = fs::write(files.cancel, "");
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Read;
        use std::net::TcpListener;

        fn folder(name: &str) -> PathBuf {
            let folder = std::env::temp_dir().join(format!("neolove-tools-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder).unwrap();
            folder
        }

        fn python_archive() -> Vec<u8> {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
            for (name, text) in [("python/bin/python3.14", "program"), ("other/readme", "not wanted")] {
                let mut header = tar::Header::new_gnu();
                header.set_size(text.len() as u64);
                header.set_mode(0o755);
                tar.append_data(&mut header, name, text.as_bytes()).unwrap();
            }
            let mut link = tar::Header::new_gnu();
            link.set_entry_type(tar::EntryType::Symlink);
            link.set_size(0);
            tar.append_link(&mut link, "python/bin/python3", "python3.14").unwrap();
            tar.into_inner().unwrap().finish().unwrap()
        }

        fn sha256(bytes: &[u8]) -> String {
            let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
            digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
        }

        /// Serves `bytes`, hanging up after `piece` bytes of every answer.
        fn serve(bytes: Vec<u8>, piece: usize) -> String {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = format!("http://{}/python.tar.gz", listener.local_addr().unwrap());
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    // The request can arrive in pieces.
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let mut piece = [0; 4096];
                        let read = stream.read(&mut piece).unwrap();
                        assert!(read > 0, "the request ended early");
                        request.extend_from_slice(&piece[..read]);
                    }
                    let request = String::from_utf8_lossy(&request).to_lowercase();
                    let start: usize = request
                        .split_once("range: bytes=")
                        .map_or(0, |(_, rest)| rest.split('-').next().unwrap().parse().unwrap());
                    let status = if start > 0 { "206 Partial Content" } else { "200 OK" };
                    let rest = &bytes[start..];
                    let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n", rest.len());
                    let _ = stream.write_all(&rest[..rest.len().min(piece)]);
                }
            });
            address
        }

        fn archive(url: String, bytes: &[u8]) -> Archive {
            Archive { url, checksum: sha256(bytes), size: bytes.len() as u64, prefix: "python/".into() }
        }

        #[cfg(unix)]
        #[test]
        fn downloads_continue_after_a_dropped_connection_and_install_whole() {
            let root = folder("install");
            let bytes = python_archive();
            let archives = [archive(serve(bytes.clone(), bytes.len() / 2 + 1), &bytes)];
            let mut tools = LanguageTools::for_test(&root, &[]);
            tools.poll();
            assert!(matches!(tools.state(ProjectLanguage::Python), State::Missing(_)));
            let mut shown = 0;
            install_archives(&root, Tool::Python, "3.14", &archives, &mut |done, _| shown = done).unwrap();
            assert_eq!(shown, bytes.len() as u64);
            let program = installed_in(&root, Tool::Python).unwrap().join("bin/python3");
            assert_eq!(fs::read_to_string(program).unwrap(), "program");
            assert!(!root.join("python/readme").exists());
            assert_eq!(fs::read_dir(root.join(".downloads")).unwrap().count(), 1, "only the lock stays");
            tools.looked = None;
            assert!(!tools.poll());
            assert_eq!(tools.state(ProjectLanguage::Python), State::Ready);
            fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn a_changed_archive_is_never_unpacked() {
            let root = folder("checksum");
            let bytes = python_archive();
            let mut wrong = archive(serve(bytes.clone(), usize::MAX), &bytes);
            wrong.checksum = "0".repeat(64);
            let error = install_archives(&root, Tool::Python, "3.14", &[wrong], &mut |_, _| ());
            assert!(matches!(&error, Err(Stopped::Failed(error)) if error.contains("checksum")), "{error:?}");
            assert!(installed_in(&root, Tool::Python).is_none());
            let mut tools = LanguageTools::for_test(&root, &[]);
            tools.poll();
            assert!(matches!(tools.state(ProjectLanguage::Python), State::Failed(error) if error.contains("checksum")));
            // Asking again forgets the failure.
            tools.get(ProjectLanguage::Python).unwrap();
            assert!(matches!(tools.state(ProjectLanguage::Python), State::Downloading(0, _)));
            fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn a_running_download_is_seen_and_can_be_canceled() {
            let root = folder("cancel");
            let files = Files::new(&root, Tool::Node);
            let lock = files.open_lock().unwrap();
            lock.lock().unwrap();
            fs::write(&files.progress, "30000000 60000000").unwrap();
            let mut tools = LanguageTools::for_test(&root, &[Tool::C]);
            assert!(tools.poll());
            assert_eq!(tools.state(ProjectLanguage::TypeScript), State::Downloading(30, 60));
            assert_eq!(tools.state(ProjectLanguage::Cpp), State::Ready);
            tools.cancel(ProjectLanguage::TypeScript);
            let bytes = python_archive();
            let stopped = fetch(&archive(serve(bytes.clone(), usize::MAX), &bytes), &files, &mut |_| ());
            assert_eq!(stopped, Err(Stopped::Canceled));
            fs::remove_dir_all(root).unwrap();
        }

        #[cfg(unix)]
        #[test]
        fn a_download_is_a_process_of_its_own() {
            use std::os::unix::fs::PermissionsExt;
            let root = folder("start");
            let program = root.join("neolove");
            let script = "#!/bin/sh\necho \"$@\" $(ps -o pgid= -p $$) $$ > \"${0%/*}/new\"\nmv \"${0%/*}/new\" \"${0%/*}/seen\"\n";
            fs::write(&program, script).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            start(&program, ProjectLanguage::CSharp).unwrap();
            let since = Instant::now();
            while !root.join("seen").exists() {
                assert!(since.elapsed() < Duration::from_secs(20), "it never ran");
                std::thread::sleep(Duration::from_millis(10));
            }
            let seen = fs::read_to_string(root.join("seen")).unwrap();
            let words: Vec<_> = seen.split_whitespace().collect();
            assert_eq!(words[..3], ["language", "install", "csharp"]);
            assert_eq!(words[3], words[4], "closing the Hub's terminal would stop it");
            fs::remove_dir_all(root).unwrap();
        }

        #[test]
        fn entries_stay_inside_their_folder() {
            let to = |name: &str, prefix| destination(Path::new("to"), Path::new(name), prefix);
            assert_eq!(to("./sdk/dotnet.dll", ""), Some("to/sdk/dotnet.dll".into()));
            assert_eq!(to("node/bin/node", "node/"), Some("to/bin/node".into()));
            for name in ["node/", "other/bin/node", "node/../../escape", "/etc/passwd"] {
                assert_eq!(to(name, "node/"), None, "{name}");
            }
        }

        #[test]
        fn versions_compare_as_numbers() {
            assert!(at_least("v24.13.1\n", (22, 18)));
            assert!(at_least("3.10", (3, 10)));
            assert!(!at_least("3.9", (3, 10)));
            assert!(!at_least("v22.9.0", (22, 18)));
        }

        #[test]
        fn every_platform_has_every_download() {
            for tool in TOOLS {
                let release = &RELEASES[tool.id()];
                for platform in ["linux-x86_64", "linux-aarch64", "macos-x86_64", "macos-aarch64", "windows-x86_64"] {
                    for archive in &release.platforms[platform] {
                        assert!(archive.url.starts_with("https://"), "{}", archive.url);
                        assert!(matches!(archive.checksum.len(), 64 | 128), "{}", archive.url);
                        assert!([".tar.gz", ".zip", ".whl"].iter().any(|end| archive.url.ends_with(end)));
                    }
                }
            }
        }
    }
}
