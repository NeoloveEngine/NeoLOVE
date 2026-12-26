//! Native code (Rust, C, C++) for NeoLOVE projects.
//!
//! A project's `native/` folder is compiled into one shared library that runs
//! in the engine process and talks to the game through the same value ABI as
//! the embedded C# and Node runtimes (see [`crate::native_runtime`]):
//!
//! * `native/Cargo.toml` present: a Rust `cdylib` built with Cargo.
//! * otherwise every `*.c`, `*.cc`, `*.cpp` and `*.cxx` file under
//!   `native/` is compiled with the system C/C++ compiler and linked together
//!   with the SDK runtime (`native/sdk/neolove_sdk.c`).
//!
//! Every language reaches the library through the `native` global
//! (`native.require()`), and component scripts through `requireNative(path)`.
//! Builds are cached in `.neolove/native/`; packaged games load the library
//! the exporter placed in `native/lib/`.
//!
//! Web exports have no shared libraries: the exporter compiles `native/` for
//! WebAssembly and links it into the engine itself (`neolove_web_native`), so
//! the same entry points are plain symbols there. Building and loading are
//! desktop-only.
#![cfg_attr(target_os = "emscripten", allow(dead_code, unused_imports))]
use std::{
    cell::RefCell,
    collections::hash_map::DefaultHasher,
    ffi::{CStr, c_char},
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
    rc::{Rc, Weak},
};

use mlua::{Lua, Value};

use crate::native_runtime::NativeRuntime;

pub(crate) const SDK_HEADER: &str = include_str!("native_sdk/neolove.h");
pub(crate) const SDK_RUNTIME: &str = include_str!("native_sdk/neolove_sdk.c");
pub(crate) const SDK_CPP: &str = include_str!("native_sdk/neolove.hpp");
pub(crate) const SDK_RUST_MANIFEST: &str = include_str!("native_sdk/rust/Cargo.toml");
pub(crate) const SDK_RUST: &str = include_str!("native_sdk/rust/lib.rs");
pub(crate) const SDK_RUST_API: &str = include_str!("native_sdk/rust/api.rs");
pub(crate) const SDK_CPP_API: &str = include_str!("native_sdk/neolove_api.hpp");
pub(crate) const SDK_C_API: &str = include_str!("native_sdk/neolove_api.h");
const ABI_VERSION: u32 = 1;
/// Generated before each Cargo build: registers `src/*.rs` component files.
const RUST_COMPONENTS: &str = "neolove_components.rs";

type AbiFn = unsafe extern "C" fn() -> u32;
type OpenFn = unsafe extern "C" fn(u64, usize, *mut u64, *mut usize) -> *const c_char;
type CloseFn = unsafe extern "C" fn(u64);

/// Entry points of a loaded native library. The library stays mapped for the
/// rest of the process: closures it handed out may still be referenced from
/// unwinding Lua state, and unloading Rust/C++ code with live thread-locals is
/// not reliably safe.
pub(crate) struct Library {
    open: OpenFn,
    close: CloseFn,
}
impl Library {
    pub(crate) fn open(&self, context: u64, callback: usize) -> Result<(u64, usize), String> {
        let mut session = 0u64;
        let mut dispatch = 0usize;
        // SAFETY: the symbols were resolved from a library that reported our
        // ABI version, and the callback has the engine_call signature.
        let error = unsafe { (self.open)(context, callback, &mut session, &mut dispatch) };
        if !error.is_null() {
            return Err(unsafe { CStr::from_ptr(error) }.to_string_lossy().into_owned());
        }
        if dispatch == 0 {
            return Err("native library returned no dispatch entry point".into());
        }
        Ok((session, dispatch))
    }
    pub(crate) fn close(&self, session: u64) {
        unsafe { (self.close)(session) }
    }
}

/// Write the SDK into `native/sdk/` when it is missing or outdated.
pub(crate) fn write_sdk(root: &Path) -> std::io::Result<()> {
    let sdk = root.join("native").join("sdk");
    for (path, text) in [
        ("neolove.h", SDK_HEADER),
        ("neolove_sdk.c", SDK_RUNTIME),
        ("neolove.hpp", SDK_CPP),
        ("rust/Cargo.toml", SDK_RUST_MANIFEST),
        ("rust/lib.rs", SDK_RUST),
        ("rust/api.rs", SDK_RUST_API),
        ("neolove_api.hpp", SDK_CPP_API),
        ("neolove_api.h", SDK_C_API),
    ] {
        let path = sdk.join(path);
        if std::fs::read_to_string(&path).is_ok_and(|current| current == text) {
            continue;
        }
        std::fs::create_dir_all(path.parent().unwrap_or(&sdk))?;
        std::fs::write(path, text)?;
    }
    Ok(())
}

pub(crate) fn is_c_source(path: &Path) -> Option<bool> {
    match path.extension()?.to_str()? {
        "c" => Some(false),
        "cc" | "cpp" | "cxx" | "c++" => Some(true),
        _ => None,
    }
}
/// Folders in `native/` that hold no sources of the game.
fn skipped_folder(name: &str) -> bool {
    matches!(name, "target" | "sdk" | "lib" | "build") || name.starts_with('.')
}
fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
    entries.sort();
    for path in entries {
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
        if path.is_dir() {
            if !skipped_folder(name) {
                walk(&path, out);
            }
        } else {
            out.push(path);
        }
    }
}
/// C and C++ sources (excluding the SDK), sorted for stable builds.
pub(crate) fn c_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    walk(&root.join("native"), &mut files);
    files.retain(|path| is_c_source(path).is_some());
    files
}

fn is_rust(root: &Path) -> bool {
    root.join("native").join("Cargo.toml").is_file()
}

/// Whether `native/` has Rust or C/C++ sources to compile.
pub(crate) fn has_sources(root: &Path) -> bool {
    is_rust(root) || !c_sources(root).is_empty()
}

/// The `native/src/` files that define `pub fn component`, with their module names.
fn rust_components(root: &Path) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    walk(&root.join("native").join("src"), &mut files);
    files
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "rs"))
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
        .filter(|(name, path)| {
            is_identifier(name)
                && !RUST_ROOTS.contains(&name.as_str())
                && std::fs::read_to_string(path).is_ok_and(|text| text.contains("pub fn component("))
        })
        .collect()
}

/// The files whose components the native libraries of the project and its
/// plugins can hold.
pub(crate) fn component_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = own_component_sources(root);
    for plugin in crate::plugins::enabled_folders(root) {
        files.extend(own_component_sources(&plugin));
    }
    files
}
fn own_component_sources(root: &Path) -> Vec<PathBuf> {
    if is_rust(root) {
        rust_components(root).into_iter().map(|(_, path)| path).collect()
    } else {
        c_sources(root)
    }
}

/// Files in `native/src/` that are never components.
const RUST_ROOTS: [&str; 4] = ["lib", "main", "mod", "neolove_components"];
/// Words Rust does not allow as a module name.
const RUST_KEYWORDS: [&str; 51] = [
    "Self", "abstract", "as", "async", "await", "become", "box", "break", "const", "continue",
    "crate", "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

fn is_identifier(name: &str) -> bool {
    name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic())
        && name.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())
}

/// Where New Script puts the native component `file` (a path in `native/src/`),
/// or why the project could not use a component of that name.
pub(crate) fn new_component_path(root: &Path, file: &str) -> Result<PathBuf, String> {
    let path = Path::new(file);
    let name = path.file_stem().and_then(|name| name.to_str()).unwrap_or("");
    let rust = path.extension().is_some_and(|extension| extension == "rs");
    if !is_identifier(name) {
        return Err("Native script names must be valid identifiers".into());
    }
    for folder in path.parent().into_iter().flat_map(Path::components) {
        match folder {
            std::path::Component::Normal(folder) if !skipped_folder(&folder.to_string_lossy()) => {}
            _ => return Err(format!("{file} is not in a folder NeoLOVE compiles; use one inside native/src")),
        }
    }
    if rust && (RUST_KEYWORDS.contains(&name) || RUST_ROOTS.contains(&name)) {
        return Err(format!("\"{name}\" is reserved in Rust; choose another script name"));
    }
    if rust != is_rust(root) && has_sources(root) {
        return Err(if rust {
            "native/ holds C or C++ code, so it cannot hold a Rust script too".into()
        } else {
            "native/ is a Rust crate, so C and C++ scripts would not be compiled; create a .rs script".into()
        });
    }
    if rust && !is_rust(root) {
        return Err("Rust scripts need native/Cargo.toml; see Native Code in the Docs window".into());
    }
    let path = root.join("native").join("src").join(path);
    // The library finds a component by its file name, whatever folder it is in.
    let taken = component_sources(root).into_iter().find(|other| {
        other.file_stem().is_some_and(|other| other.eq_ignore_ascii_case(name))
    });
    match taken.or_else(|| path.exists().then(|| path.clone())) {
        Some(taken) => Err(format!(
            "{} already exists; native scripts need different names",
            taken.strip_prefix(root).unwrap_or(&taken).display()
        )),
        None => Ok(path),
    }
}

/// Whether the project has native code to build or a packaged library.
pub(crate) fn available(root: &Path) -> bool {
    has_sources(root) || packaged_library(root).is_file()
}

fn library_extension() -> &'static str {
    if cfg!(windows) {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}
/// The prebuilt library an exported game ships, per platform.
pub(crate) fn packaged_library(root: &Path) -> PathBuf {
    root.join("native").join("lib").join(library_name())
}
/// Such as `linux-x86_64.so`.
pub(crate) fn library_name() -> String {
    format!("{}-{}.{}", std::env::consts::OS, std::env::consts::ARCH, library_extension())
}

fn run(mut command: Command, what: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|error| format!("{what}: could not start {:?}: {error}", command.get_program()))?;
    if output.status.success() {
        return Ok(());
    }
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stdout));
    Err(format!("{what} failed:\n{}", text.trim_end()))
}

/// The compiler to use, as a program and its first arguments: the one `env`
/// names, the one NeoLOVE downloaded, or the first of `candidates` that runs.
fn compiler(env: &str, cpp: bool, candidates: &[&str]) -> Result<Vec<String>, String> {
    if let Ok(value) = std::env::var(env)
        && !value.trim().is_empty()
    {
        return Ok(vec![value]);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    if let Some(downloaded) = crate::language_tools::c_compiler(cpp) {
        return Ok(downloaded);
    }
    candidates
        .iter()
        .find(|candidate| {
            Command::new(candidate)
                .arg("--version")
                .output()
                .is_ok_and(|output| output.status.success())
        })
        .map(|candidate| vec![candidate.to_string()])
        .ok_or_else(|| {
            format!(
                "no C/C++ compiler found (tried {}); {}, or set {env}",
                candidates.join(", "),
                how_to_get(if cpp { crate::project_language::ProjectLanguage::Cpp } else { crate::project_language::ProjectLanguage::C })
            )
        })
}

fn how_to_get(language: crate::project_language::ProjectLanguage) -> String {
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    return crate::language_tools::how_to_get(language);
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    return format!("install one for {}", language.label());
}

fn compile_with(compiler: &[String]) -> Command {
    let mut command = Command::new(&compiler[0]);
    command.args(&compiler[1..]);
    command
}

fn hash_file(hasher: &mut DefaultHasher, path: &Path) {
    path.hash(hasher);
    std::fs::read(path).unwrap_or_default().hash(hasher);
}

/// The compiler arguments in `native/<file>`, one per line, which is how clangd
/// reads compile_flags.txt. Relative paths in them start in `native/`.
fn flags(root: &Path, file: &str) -> Vec<String> {
    std::fs::read_to_string(root.join("native").join(file))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Compile the project's C/C++ files and the SDK's into `objects_dir`, several at
/// a time. The project's files also get the flags in compile_flags.txt. An object is
/// named after everything that went into it, so what was compiled before is reused.
/// `command` returns the compiler, with its flags, for C++ (true) or C.
pub(crate) fn compile_objects(
    root: &Path,
    objects_dir: &Path,
    command: impl Fn(bool) -> Result<Command, String>,
) -> Result<Vec<PathBuf>, String> {
    let sdk = root.join("native").join("sdk");
    // Headers can affect every object, so they key every object.
    let mut headers = DefaultHasher::new();
    let mut files = Vec::new();
    walk(&root.join("native"), &mut files);
    walk(&sdk, &mut files);
    for path in files.iter().filter(|path| {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e, "h" | "hh" | "hpp" | "hxx" | "inl"))
    }) {
        hash_file(&mut headers, path);
    }
    ABI_VERSION.hash(&mut headers);
    let headers = headers.finish();
    std::fs::create_dir_all(objects_dir).map_err(|error| error.to_string())?;
    let flags = flags(root, "compile_flags.txt");
    let mut objects = Vec::new();
    let mut missing = Vec::new();
    for source in c_sources(root).iter().chain([&sdk.join("neolove_sdk.c")]) {
        let plus = is_c_source(source) == Some(true);
        let mut command = command(plus)?;
        command
            .current_dir(root.join("native"))
            .arg(if plus { "-std=c++17" } else { "-std=c11" })
            .arg("-I")
            .arg(&sdk)
            .arg("-I")
            .arg(root.join("native").join("src"));
        if !source.starts_with(&sdk) {
            // A project can mix both languages; a standard is for one of them.
            command.args(flags.iter().filter(|flag| {
                flag.strip_prefix("-std=").is_none_or(|standard| standard.contains("++") == plus)
            }));
        }
        let mut hasher = DefaultHasher::new();
        headers.hash(&mut hasher);
        command.get_program().hash(&mut hasher);
        command.get_args().for_each(|argument| argument.hash(&mut hasher));
        hash_file(&mut hasher, source);
        let object = objects_dir.join(format!("{:016x}.o", hasher.finish()));
        if !object.is_file() {
            command.arg("-c").arg(source).arg("-o").arg(&object);
            let shown = source.strip_prefix(root).unwrap_or(source).display().to_string();
            // Written the same on every system, as in the manual.
            let shown = if cfg!(windows) { shown.replace('\\', "/") } else { shown };
            missing.push((command, format!("compiling {shown}")));
        }
        objects.push(object);
    }
    run_all(missing)?;
    Ok(objects)
}

/// Run commands side by side, one per processor, and return every error, in the
/// commands' order.
fn run_all(commands: Vec<(Command, String)>) -> Result<(), String> {
    let workers = std::thread::available_parallelism().map_or(1, |count| count.get());
    let workers = workers.min(commands.len());
    let queue = std::sync::Mutex::new(commands.into_iter().enumerate());
    let failures = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().map(|mut queue| queue.next()).ok().flatten();
                    let Some((index, (command, what))) = next else { break };
                    if let Err(error) = run(command, &what)
                        && let Ok(mut failures) = failures.lock()
                    {
                        failures.push((index, error));
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().map_err(|error| error.to_string())?;
    if failures.is_empty() {
        return Ok(());
    }
    failures.sort();
    Err(failures.into_iter().map(|(_, error)| error).collect::<Vec<_>>().join("\n\n"))
}

/// Build the C/C++ sources; objects are cached by content.
fn build_c(root: &Path, out: &Path) -> Result<PathBuf, String> {
    let sources = c_sources(root);
    if sources.is_empty() {
        return Err("native/ has no .c, .cc or .cpp files".into());
    }
    let cpp = sources.iter().any(|path| is_c_source(path) == Some(true));
    let cc = compiler("NEOLOVE_CC", false, &["cc", "clang", "gcc"])?;
    let cxx = if cpp {
        compiler("NEOLOVE_CXX", true, &["c++", "clang++", "g++"])?
    } else {
        Vec::new()
    };
    let objects = compile_objects(root, &out.join("obj"), |plus| {
        let mut command = compile_with(if plus { &cxx } else { &cc });
        command.args(["-O2", "-g", "-fPIC", "-fvisibility=hidden"]);
        Ok(command)
    })?;
    let link_flags = flags(root, "link_flags.txt");
    let mut hasher = DefaultHasher::new();
    objects.hash(&mut hasher);
    link_flags.hash(&mut hasher);
    let library = out.join(format!("game-{:016x}.{}", hasher.finish(), library_extension()));
    if !library.is_file() {
        let mut command = compile_with(if cpp { &cxx } else { &cc });
        command.current_dir(root.join("native"));
        // Libraries come after the objects that use them.
        command.arg("-shared").args(&objects).arg("-o").arg(&library).args(&link_flags);
        if cfg!(target_os = "macos") {
            command.args(["-undefined", "dynamic_lookup"]);
        }
        run(command, "linking the native library")?;
    }
    Ok(library)
}

/// Register every Rust file in `native/src/` that defines `pub fn component` so
/// that component scripts work without editing `lib.rs`.
pub(crate) fn write_rust_components(root: &Path) -> Result<(), String> {
    let src = root.join("native").join("src");
    let shown = |path: &Path| path.strip_prefix(root).unwrap_or(path).display().to_string();
    let mut modules = rust_components(root);
    modules.sort();
    for (index, (name, path)) in modules.iter().enumerate() {
        if RUST_KEYWORDS.contains(&name.as_str()) {
            return Err(format!("{}: \"{name}\" is reserved in Rust; rename the file", shown(path)));
        }
        if let Some((_, other)) =
            modules[..index].iter().find(|(other, _)| other.eq_ignore_ascii_case(name))
        {
            return Err(format!(
                "{} and {} are both named {name}; native components need different names",
                shown(other),
                shown(path)
            ));
        }
    }
    let mut text = String::from(
        "// Generated by NeoLOVE before each native build: registers every file in src/\n\
         // that defines `pub fn component`. Call `neolove_components::register(native)`\n\
         // from `neolove::entry!` in lib.rs.\n",
    );
    for (name, path) in &modules {
        let path = path.strip_prefix(&src).unwrap_or(path).to_string_lossy().replace('\\', "/");
        text.push_str(&format!("#[path = \"{path}\"]\npub mod {name};\n"));
    }
    text.push_str("\n#[allow(unused_variables)]\npub fn register(native: &mut ::neolove::Native) {\n");
    for (name, _) in &modules {
        text.push_str(&format!("    native.component(\"{name}\", {name}::component);\n"));
    }
    text.push_str("}\n");
    let path = src.join(RUST_COMPONENTS);
    if std::fs::read_to_string(&path).is_ok_and(|current| current == text) {
        return Ok(());
    }
    std::fs::create_dir_all(&src).map_err(|error| error.to_string())?;
    std::fs::write(path, text).map_err(|error| error.to_string())
}

/// Bring the generated files in `native/` up to date.
pub(crate) fn refresh(root: &Path) -> Result<(), String> {
    write_sdk(root).map_err(|error| format!("could not write native/sdk: {error}"))?;
    if is_rust(root) { write_rust_components(root) } else { Ok(()) }
}

fn build_rust(root: &Path, out: &Path) -> Result<PathBuf, String> {
    write_rust_components(root)?;
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    let mut cargo = crate::language_tools::cargo();
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    let mut cargo = Command::new("cargo");
    let output = cargo
        .current_dir(root)
        .args(["build", "--release", "--message-format=json-render-diagnostics", "--manifest-path"])
        .arg(root.join("native").join("Cargo.toml"))
        .arg("--target-dir")
        .arg(out.join("target"))
        .output()
        .map_err(|error| {
            format!(
                "could not run cargo to build native/Cargo.toml: {error}; {}, or set NEOLOVE_CARGO",
                how_to_get(crate::project_language::ProjectLanguage::Rust)
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "cargo build of native/ failed:\n{}",
            String::from_utf8_lossy(&output.stderr).trim_end()
        ));
    }
    // The last cdylib artifact Cargo reports is the project's library.
    let mut library = None;
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(message) = serde_json::from_str::<serde_json::Value>(line) else { continue };
        if message["reason"] != "compiler-artifact"
            || !message["target"]["kind"]
                .as_array()
                .is_some_and(|kinds| kinds.iter().any(|kind| kind == "cdylib"))
        {
            continue;
        }
        if let Some(files) = message["filenames"].as_array() {
            library = files
                .iter()
                .filter_map(|file| file.as_str())
                .find(|file| file.ends_with(library_extension()))
                .map(PathBuf::from)
                .or(library);
        }
    }
    library.ok_or_else(|| {
        "native/Cargo.toml built no cdylib; set `crate-type = [\"cdylib\"]` under [lib]".into()
    })
}

/// Compile `native/` (when it has sources) and return the library to load.
pub(crate) fn build(root: &Path) -> Result<PathBuf, String> {
    let prebuilt = packaged_library(root);
    let rust = is_rust(root);
    if cfg!(neolove_packaged) || (!rust && c_sources(root).is_empty()) {
        return if prebuilt.is_file() {
            Ok(prebuilt)
        } else {
            Err(format!(
                "this game has no native library for {}-{}",
                std::env::consts::OS,
                std::env::consts::ARCH
            ))
        };
    }
    write_sdk(root).map_err(|error| format!("could not write native/sdk: {error}"))?;
    let out = root.join(".neolove").join("native");
    std::fs::create_dir_all(&out).map_err(|error| error.to_string())?;
    if rust { build_rust(root, &out) } else { build_c(root, &out) }
}

/// Load a built library. It is copied first so that rebuilding while the game
/// runs (or Windows' file locks) never touch the mapped file.
#[cfg(not(target_os = "emscripten"))]
pub(crate) fn load(root: &Path, library: &Path) -> Result<Library, String> {
    let dir = root.join(".neolove").join("native").join("load");
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    // Copies from earlier runs; ones still mapped elsewhere fail to delete.
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let copy = dir.join(format!("{}.{}", uuid::Uuid::new_v4(), library_extension()));
    std::fs::copy(library, &copy)
        .map_err(|error| format!("could not stage {}: {error}", library.display()))?;
    // SAFETY: loading runs the library's initialisers; this is the game's own
    // native code, which the developer chose to run.
    let loaded = unsafe { libloading::Library::new(&copy) }
        .map_err(|error| format!("could not load {}: {error}", library.display()))?;
    let symbols = unsafe {
        let abi = loaded.get::<AbiFn>(b"neolove_native_abi\0").map_err(|_| {
            "native library exports no neolove_native_abi; C/C++ projects must link native/sdk/neolove_sdk.c and Rust projects must call neolove::entry!".to_string()
        })?;
        let version = abi();
        if version != ABI_VERSION {
            return Err(format!(
                "native library uses NeoLOVE native ABI {version}, but this engine needs {ABI_VERSION}; rebuild with the SDK in native/sdk"
            ));
        }
        let open = *loaded
            .get::<OpenFn>(b"neolove_native_open\0")
            .map_err(|error| error.to_string())?;
        let close = *loaded
            .get::<CloseFn>(b"neolove_native_close\0")
            .map_err(|error| error.to_string())?;
        Library { open, close }
    };
    std::mem::forget(loaded);
    Ok(symbols)
}

/// A web export's native code, linked into the engine by the exporter.
#[cfg(all(target_os = "emscripten", neolove_web_native))]
mod linked {
    use super::{ABI_VERSION, Library, c_char};
    // A Rust `native/` crate is linked as an rlib; `extern crate` keeps it.
    #[cfg(neolove_web_native_rust)]
    extern crate neolove_web_game as _;
    unsafe extern "C" {
        fn neolove_native_abi() -> u32;
        fn neolove_native_open(
            context: u64,
            callback: usize,
            session: *mut u64,
            dispatch: *mut usize,
        ) -> *const c_char;
        fn neolove_native_close(session: u64);
    }
    pub(super) fn library() -> Result<Library, String> {
        let version = unsafe { neolove_native_abi() };
        if version != ABI_VERSION {
            return Err(format!(
                "native code uses NeoLOVE native ABI {version}, but this engine needs {ABI_VERSION}"
            ));
        }
        Ok(Library { open: neolove_native_open, close: neolove_native_close })
    }
}

/// The project's native library, started on first use and shared by the
/// `native`/`requireNative` globals and native-language project entry points.
pub(crate) struct NativeModules {
    root: PathBuf,
    lua: mlua::WeakLua,
    runtime: RefCell<Option<Rc<NativeRuntime>>>,
    exports: [RefCell<std::collections::HashMap<String, mlua::Table>>; 2],
    clone_table: mlua::Function,
    /// The libraries of plugins and packages, each compiled and loaded on its own.
    plugins: RefCell<std::collections::HashMap<String, Rc<NativeModules>>>,
    /// Use the library that came with the plugin rather than compiling it.
    prebuilt: bool,
}
impl NativeModules {
    /// Install `native` and `requireNative`. The returned value owns the
    /// library session; the globals hold only weak references.
    pub(crate) fn install(lua: &Lua, root: &Path) -> mlua::Result<Rc<Self>> {
        let modules = Rc::new(Self::new(lua, root, false)?);
        let weak = Rc::downgrade(&modules);
        let require = lua.create_function(
            move |_, (path, options): (Option<String>, Option<mlua::Table>)| {
                let data_only = data_only(options.as_ref())?;
                upgrade(&weak)?.require(path.as_deref().unwrap_or(""), data_only)
            },
        )?;
        lua.globals().set("requireNative", require.clone())?;
        let native = lua.create_table()?;
        #[cfg(not(target_os = "emscripten"))]
        native.set("available", available(root))?;
        #[cfg(target_os = "emscripten")]
        native.set("available", cfg!(neolove_web_native))?;
        native.set("require", require)?;
        let weak = Rc::downgrade(&modules);
        native.set(
            "rebuild",
            lua.create_function(move |_, ()| {
                #[cfg(target_os = "emscripten")]
                {
                    let _ = &weak;
                    Err::<(), _>(mlua::Error::external(
                        "native.rebuild() is not available in web builds: native code is compiled when the game is exported",
                    ))
                }
                #[cfg(not(target_os = "emscripten"))]
                build(&upgrade(&weak)?.root).map(|_| ()).map_err(mlua::Error::external)
            })?,
        )?;
        lua.globals().set("native", native)?;
        Ok(modules)
    }
    fn new(lua: &Lua, root: &Path, prebuilt: bool) -> mlua::Result<Self> {
        Ok(Self {
            root: root.to_path_buf(),
            lua: lua.weak(),
            runtime: RefCell::new(None),
            exports: Default::default(),
            clone_table: lua.globals().get::<mlua::Table>("table")?.get("clone")?,
            plugins: RefCell::default(),
            prebuilt,
        })
    }
    /// The library of a plugin or package. Its `on_start` functions run first.
    fn plugin(&self, family: crate::plugins::Family, name: &str) -> mlua::Result<Rc<Self>> {
        let place = format!("{}/{name}", family.folder());
        if let Some(plugin) = self.plugins.borrow().get(&place) {
            return Ok(plugin.clone());
        }
        let lua =
            self.lua.try_upgrade().ok_or_else(|| mlua::Error::external("Lua state closed"))?;
        let root = self.root.join(&place);
        let installed = crate::plugins::records(&self.root, family)
            .is_ok_and(|records| records.contains_key(name));
        let plugin = Rc::new(Self::new(&lua, &root, installed)?);
        let failed = |error| mlua::Error::external(format!("{} {name}: {error}", family.noun()));
        let runtime = plugin.runtime().map_err(failed)?;
        self.plugins.borrow_mut().insert(place, plugin.clone());
        runtime.run(&root).map_err(failed)?;
        Ok(plugin)
    }
    pub(crate) fn runtime(&self) -> mlua::Result<Rc<NativeRuntime>> {
        if let Some(runtime) = self.runtime.borrow().as_ref() {
            return Ok(runtime.clone());
        }
        let lua = self
            .lua
            .try_upgrade()
            .ok_or_else(|| mlua::Error::external("Lua state closed"))?;
        let library = self.library().map_err(mlua::Error::external)?;
        let runtime = NativeRuntime::start_library(&lua, library)?;
        *self.runtime.borrow_mut() = Some(runtime.clone());
        Ok(runtime)
    }
    #[cfg(not(target_os = "emscripten"))]
    fn library(&self) -> Result<Library, String> {
        if !available(&self.root) {
            return Err(
                "this project has no native code: add native/Cargo.toml (Rust) or .c/.cpp files under native/ (see the Native code docs)".into(),
            );
        }
        let prebuilt = packaged_library(&self.root);
        let library = if self.prebuilt && prebuilt.is_file() { prebuilt } else { build(&self.root)? };
        load(&self.root, &library)
    }
    #[cfg(target_os = "emscripten")]
    fn library(&self) -> Result<Library, String> {
        #[cfg(neolove_web_native)]
        if !crate::plugins::is_installed_folder(&self.root) {
            return linked::library();
        }
        #[cfg(neolove_web_native)]
        return Err("native code of plugins and packages does not run in web builds".into());
        #[cfg(not(neolove_web_native))]
        Err("this web build has no native code: the project had no native/ sources when it was exported".into())
    }
    pub(crate) fn require(&self, path: &str, data_only: bool) -> mlua::Result<Value> {
        if let Some((family, name, path)) = crate::plugins::split_path(path) {
            return self.plugin(family, name)?.require(path, data_only);
        }
        // A session has a fixed library. Share immutable entries and callback
        // leases, never mutable defaults or callbacks across access modes.
        let cache = &self.exports[data_only as usize];
        let hit = cache.borrow().get(path).cloned();
        if let Some(table) = hit {
            return self.clone_table.call(table);
        }
        let value = self.runtime()?.require(path, data_only)?;
        if let Value::Table(table) = &value
            && cache.borrow().len() < 256
            && table.pairs::<Value, Value>().all(|pair| {
                matches!(
                    pair,
                    Ok((
                        Value::String(_),
                        Value::Boolean(_)
                            | Value::Number(_)
                            | Value::Integer(_)
                            | Value::String(_)
                            | Value::Function(_)
                    ))
                )
            })
        {
            let copy = self.clone_table.call::<mlua::Table>(table.clone())?;
            cache.borrow_mut().insert(path.to_owned(), copy);
        }
        Ok(value)
    }
    /// Start a native-language project. Editor previews stage a generated
    /// loader outside `native/`; it only names a scene, so load that directly.
    pub(crate) fn run_entry(&self, path: &Path) -> mlua::Result<()> {
        let lua = self
            .lua
            .try_upgrade()
            .ok_or_else(|| mlua::Error::external("Lua state closed"))?;
        if !path.starts_with(self.root.join("native")) {
            let text = std::fs::read_to_string(path).map_err(mlua::Error::external)?;
            let scene = text
                .lines()
                .find_map(|line| line.strip_prefix(crate::project_language::SCENE_MARKER))
                .and_then(|value| serde_json::from_str::<String>(value.trim()).ok())
                .ok_or_else(|| {
                    mlua::Error::external(format!(
                        "{} is not inside native/ and names no scene",
                        path.display()
                    ))
                })?;
            let ecs: mlua::Table = lua.globals().get("ecs")?;
            return ecs.get::<mlua::Function>("loadScene")?.call(scene);
        }
        self.runtime()?.run(path)
    }
}
/// Reads `{ access = "data" | "engine" }` from a `requireNative` options table.
fn data_only(options: Option<&mlua::Table>) -> mlua::Result<bool> {
    let Some(options) = options else { return Ok(false) };
    for pair in options.pairs::<Value, Value>() {
        let (key, _) = pair?;
        if !matches!(&key, Value::String(name) if name.as_bytes().as_ref() == b"access") {
            return Err(mlua::Error::external(format!(
                "unknown requireNative option {}; the only option is access",
                key.to_string().unwrap_or_else(|_| key.type_name().to_owned())
            )));
        }
    }
    match options.get::<Option<String>>("access")?.as_deref() {
        None | Some("engine") => Ok(false),
        Some("data") => Ok(true),
        Some(other) => Err(mlua::Error::external(format!(
            "requireNative access must be \"data\" or \"engine\", not {other:?}"
        ))),
    }
}
fn upgrade(weak: &Weak<NativeModules>) -> mlua::Result<Rc<NativeModules>> {
    weak.upgrade()
        .ok_or_else(|| mlua::Error::external("native code runtime stopped"))
}

/// The starter `native/` folder for a new Rust, C or C++ project. `entry` is
/// the editor-owned start file ([`crate::project_language::ProjectLanguage::entry`]).
pub(crate) fn create_project(
    root: &Path,
    language: crate::project_language::ProjectLanguage,
    greeting: &str,
) -> Result<(), String> {
    use crate::project_language::ProjectLanguage;
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(root)).map_err(|error| error.to_string())?;
        std::fs::write(&path, text).map_err(|error| format!("failed to write {}: {error}", path.display()))
    };
    const HEADER: &str = "// Generated by the NeoLOVE visual editor. Edits may be overwritten.\n";
    match language {
        ProjectLanguage::Rust => {
            write(
                "native/Cargo.toml",
                "[package]\nname = \"game\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n\
                 # NeoLOVE loads this library into the game process.\n\
                 [lib]\ncrate-type = [\"cdylib\"]\n\n\
                 [dependencies]\nneolove = { path = \"sdk/rust\" }\n\n\
                 # Keeps this crate independent of any enclosing Cargo workspace.\n[workspace]\n",
            )?;
            write(
                "native/src/lib.rs",
                "//! Your game's native code. NeoLOVE compiles this crate (with Cargo) when\n\
                 //! the game starts and reloads it on every run.\n\
                 mod game;\n\
                 mod neolove_components;\n\n\
                 use neolove::Value;\n\n\
                 neolove::entry!(|native| {\n\
                 \x20   // Component scripts (src/*.rs files with `pub fn component`).\n\
                 \x20   neolove_components::register(native);\n\
                 \x20   // Callable from every language: native.require().add(2, 3)\n\
                 \x20   native.export(\"add\", |args| Ok(Value::from(args[0].as_f64() + args[1].as_f64())));\n\
                 \x20   // The project's entry point; the editor regenerates game.rs.\n\
                 \x20   native.on_start(game::start);\n\
                 });\n",
            )?;
            write(
                ProjectLanguage::Rust.entry(),
                &format!(
                    "{HEADER}// Registered in lib.rs with `native.on_start(game::start)`.\n\
                     pub fn start() -> neolove::Result<()> {{\n\
                     \x20   neolove::print({greeting});\n\
                     \x20   Ok(())\n\
                     }}\n"
                ),
            )?;
            write_rust_components(root)?;
        }
        ProjectLanguage::C | ProjectLanguage::Cpp => {
            let cpp = language == ProjectLanguage::Cpp;
            let (main, linkage) = if cpp { ("main.cpp", "extern \"C\" ") } else { ("main.c", "") };
            let main_text = if cpp {
                "// Your game's native code. NeoLOVE compiles every .c/.cpp file in native/\n\
                 // when the game starts. See native/sdk/neolove.hpp for the C++ API.\n\
                 #include \"neolove.hpp\"\n\n\
                 extern \"C\" void game_start(void *user); // game.cpp (regenerated by the editor)\n\n\
                 NEO_REGISTER {\n\
                 \x20   // Callable from every language: native.require().add(2, 3)\n\
                 \x20   neo::export_fn(\"add\", [](neo::Args args) { return args[0].number() + args[1].number(); });\n\
                 \x20   neo_on_start(game_start, nullptr);\n\
                 }\n"
                    .to_string()
            } else {
                r#"// Your game's native code. NeoLOVE compiles every .c file in native/.
#include "neolove_api.h"

void game_start(void *user);

NEO_TYPED_NUMBER_BINARY(add) {
    return left + right;
}

NEO_REGISTER {
    // Callable from every NeoLOVE language.
    neo_export("add", add, NULL);
    neo_on_start(game_start, NULL);
}
"#
                    .to_string()
            };
            write(&format!("native/src/{main}"), &main_text)?;
            let header = if cpp { "neolove_api.hpp" } else { "neolove_api.h" };
            write(
                language.entry(),
                &format!(
                    "{HEADER}// Registered in {main} with neo_on_start(game_start, NULL).\n\
                     #include \"{header}\"\n\n\
                     {linkage}void game_start(void *user) {{\n\
                     \x20   (void)user;\n\
                     \x20   neo_print({greeting});\n\
                     }}\n"
                ),
            )?;
            // Editors (clangd) find the SDK headers through this file.
            write("native/compile_flags.txt", if cpp { "-std=c++17\n-Isdk\n-Isrc\n" } else { "-std=c11\n-Isdk\n-Isrc\n" })?;
        }
        _ => return Err(format!("{} is not a native language", language.label())),
    }
    write_sdk(root).map_err(|error| format!("could not write native/sdk: {error}"))
}

/// The New Script template for a native component named `name`.
pub(crate) fn component_template(
    language: crate::project_language::ProjectLanguage,
    name: &str,
) -> String {
    use crate::project_language::ProjectLanguage;
    match language {
        ProjectLanguage::Rust => format!(
            r#"//! {name}
#[allow(unused_imports)]
use neolove::api::*;
use neolove::Component;

pub fn component(script: &mut Component) {{
    script.field("speed", 100.0);
    // `entity` is a typed api::Entity; `state` is this component's live state.
    script.on_update(|entity, state, dt| {{
        // let speed = state.get("speed")?.as_f64();
        // entity.set_x(entity.x()? + speed * dt)?;
        let _ = (entity, state, dt);
        Ok(())
    }});
}}
"#
        ),
        ProjectLanguage::Cpp => format!(
            r#"#include "neolove_api.hpp"
using namespace neo::api;

NEO_COMPONENT({name}) {{
    neo::field("speed", 100);
    // Typed engine API: see native/sdk/neolove_api.hpp.
    on_update([](Entity entity, ComponentInstance state, double dt) {{
        // entity.set_x(entity.x() + state["speed"].number() * dt);
        (void)entity; (void)state; (void)dt;
    }});
}}
"#
        ),
        _ => format!(
            r#"#include "neolove_api.h"

NEO_TYPED_UPDATE(update) {{
    // double speed = neo_api_component_field_number(state, "speed");
    // neo_api_entity_set_x(entity, neo_api_entity_get_x(entity) + speed * dt);
    (void)entity; (void)state; (void)dt;
}}

NEO_COMPONENT({name}) {{
    neo_api_define_number_field("speed", 100.0);
    neo_module_function("update", update, NULL);
}}
"#,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_language::ProjectLanguage;

    fn project(language: ProjectLanguage) -> PathBuf {
        let root = std::env::temp_dir().join(format!("neolove_native_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        create_project(&root, language, "\"hello from native\"").unwrap();
        root
    }
    /// A tiny stand-in for the engine API: an entity table, a scene loader and print.
    fn lua() -> Lua {
        let lua = Lua::new();
        lua.load(
            r#"
            printed = {}
            function print(...) table.insert(printed, table.concat({...}, " ")) end
            ecs = { root = { name = "root" } }
            function ecs.newEntity(name, parent, x, y) return { name = name, parent = parent, x = x, y = y } end
            function ecs.loadScene(path) loaded = path end
            "#,
        )
        .exec()
        .unwrap();
        lua
    }

    fn exercise(root: &Path, language: ProjectLanguage, component: &str, source: &str) {
        std::fs::write(root.join("native/src").join(component), source).unwrap();
        let extension = component.rsplit_once('.').unwrap().1;
        std::fs::write(root.join(format!("native/src/sample.{extension}")),
            component_template(language, "sample")).unwrap();
        let lua = lua();
        let modules = NativeModules::install(&lua, root).unwrap();
        modules.run_entry(&root.join(language.entry())).unwrap();
        lua.load(
            r#"
            assert(printed[1] == "hello from native", tostring(printed[1]))
            assert(native.available)
            local sample = requireNative("sample")
            assert(sample.speed == 100)
            sample.update({}, sample, 0.1)
            local lib = native.require()
            assert(lib.add(2, 3) == 5)
            local mover = requireNative("native/src/mover")
            assert(mover.speed == 7, tostring(mover.speed))
            local another = native.require("native/src/mover")
            assert(another ~= mover and another.update == mover.update)
            another.speed, another.update = 99, nil
            assert(requireNative("native/src/mover").speed == 7)
            assert(requireNative("native/src/mover").update == mover.update)
            local entity = ecs.newEntity("Player", ecs.root, 1, 2)
            local state = { speed = mover.speed }
            for _ = 1, 1000 do mover.update(entity, state, 0.5) end
            assert(entity.x == 1 + 1000 * 3.5, tostring(entity.x))
            -- engine access: create entities and call back into Lua from native code
            local spawned = mover.spawn("Enemy")
            assert(spawned.name == "Enemy" and spawned.parent == ecs.root)
            local doubled = mover.map({ 1, 2, 3 }, function(v) return v * 2 end)
            assert(doubled[1] == 2 and doubled[3] == 6)
            local ok, err = pcall(mover.fail)
            assert(not ok and tostring(err):find("boom"), tostring(err))
            -- callbacks stored by native code survive across calls
            mover.keep(function(v) return v + 1 end)
            collectgarbage()
            assert(mover.call_kept(41) == 42)
            local input = { scale = 2, points = { { x = 1, y = 2 }, { x = 3, y = 4 } } }
            assert(mover.total(input) == 20)
            -- access = "data": same functions, plain-data arguments, no engine
            local pure = requireNative("native/src/mover", { access = "data" })
            assert(pure.speed == 7)
            assert(pure.total(input) == 20, tostring(pure.total(input)))
            assert(pure.total({ scale = 1, points = { { x = 1, y = 1, owner = entity } } }) == 2)
            local ok, err = pcall(pure.spawn, "Enemy")
            assert(not ok and tostring(err):find('access = "data"', 1, true), tostring(err))
            local before = entity.x
            ok, err = pcall(pure.update, entity, state, 1)
            assert(not ok and entity.x == before, tostring(err))
            ok, err = pcall(pure.map, { 1 }, function(v) return v end)
            assert(not ok and tostring(err):find("plain data", 1, true), tostring(err))
            local loop = {}
            loop.self = loop
            ok, err = pcall(pure.total, loop)
            assert(not ok and tostring(err):find("contains itself", 1, true), tostring(err))
            -- the engine-access copy of the module still works afterwards
            assert(mover.spawn("Again").name == "Again")
            ok, err = pcall(requireNative, "native/src/mover", { access = "everything" })
            assert(not ok and tostring(err):find("access must be", 1, true), tostring(err))
            "#,
        )
        .exec()
        .unwrap();
        // Editor previews stage a generated loader outside native/.
        let staged = root.join(".neolove/play/stage.rs");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(
            &staged,
            language.scene_loader(&crate::scene::Scene::default(), "scenes/level.neoscene"),
        )
        .unwrap();
        modules.run_entry(&staged).unwrap();
        assert_eq!(lua.globals().get::<String>("loaded").unwrap(), "scenes/level.neoscene");
        drop(modules);
        remove_project(root);
    }

    const C_COMPONENT: &str = r#"
#include "neolove.h"
static NeoValue kept;
static NeoValue update(const NeoValue *a, size_t n, void *u) {
    (void)n; (void)u;
    double speed = neo_to_number(neo_get(a[1], "speed"));
    double x = neo_to_number(neo_get(a[0], "x"));
    neo_set(a[0], "x", neo_number(x + speed * neo_to_number(a[2])));
    return neo_nil();
}
static NeoValue spawn(const NeoValue *a, size_t n, void *u) {
    (void)n; (void)u;
    NeoValue ecs = neo_global("ecs");
    NeoValue args[4] = { a[0], neo_get(ecs, "root"), neo_int(0), neo_int(0) };
    return neo_invoke(ecs, "newEntity", args, 4);
}
static NeoValue map(const NeoValue *a, size_t n, void *u) {
    (void)n; (void)u;
    NeoValue items = neo_table_values(a[0]);
    NeoValue out[16];
    size_t count = neo_len(items);
    for (size_t i = 0; i < count && i < 16; i++) {
        NeoValue item = neo_at(items, i);
        out[i] = neo_call(a[1], &item, 1);
    }
    return neo_array(out, count);
}
static NeoValue fail(const NeoValue *a, size_t n, void *u) { (void)a; (void)n; (void)u; neo_raise("boom %d", 1); return neo_nil(); }
static NeoValue keep(const NeoValue *a, size_t n, void *u) { (void)n; (void)u; neo_release(kept); kept = neo_keep(a[0]); return neo_nil(); }
static NeoValue call_kept(const NeoValue *a, size_t n, void *u) { (void)n; (void)u; return neo_call(kept, a, 1); }
static NeoValue total(const NeoValue *a, size_t n, void *u) {
    (void)n; (void)u;
    NeoValue points = neo_get(a[0], "points");
    double sum = 0;
    for (int64_t i = 1; i <= neo_table_len(points); i++) {
        NeoValue p = neo_get_index(points, i);
        sum += neo_to_number(neo_get(p, "x")) + neo_to_number(neo_get(p, "y"));
    }
    return neo_number(sum * neo_to_number(neo_get(a[0], "scale")));
}
NEO_COMPONENT(mover) {
    neo_module_field("speed", neo_number(7));
    neo_module_function("update", update, NULL);
    neo_module_function("spawn", spawn, NULL);
    neo_module_function("map", map, NULL);
    neo_module_function("fail", fail, NULL);
    neo_module_function("keep", keep, NULL);
    neo_module_function("call_kept", call_kept, NULL);
    neo_module_function("total", total, NULL);
}
"#;

    /// Windows can't delete a library that is loaded, and the engine never
    /// unloads one (see `Library`), so there the folder is left behind.
    fn remove_project(root: impl AsRef<Path>) {
        let removed = std::fs::remove_dir_all(root);
        if !cfg!(windows) {
            removed.unwrap();
        }
    }

    fn tool(name: &str) -> bool {
        Command::new(name).arg("--version").output().is_ok_and(|o| o.status.success())
    }

    #[test]
    #[ignore = "native bridge benchmark, requires native compilers"]
    fn benchmark_native_calls() {
        for language in [
            ProjectLanguage::C,
            ProjectLanguage::Cpp,
            ProjectLanguage::Rust,
        ] {
            let root = project(language);
            let lua = lua();
            let modules = NativeModules::install(&lua, &root).unwrap();
            modules.run_entry(&root.join(language.entry())).unwrap();
            for code in [
                "for i=1,50000 do assert(native.require().add(1, 2) == 3) end",
                "local add = native.require().add; for i=1,50000 do assert(add(1, 2) == 3) end",
                "local add = requireNative('', {access='data'}).add; for i=1,50000 do assert(add(1, 2) == 3) end",
            ] {
                let start = std::time::Instant::now();
                lua.load(code).exec().unwrap();
                eprintln!("{language:?} {:?} {code}", start.elapsed());
            }
            drop(modules);
            remove_project(root);
        }
    }

    #[test]
    fn c_project_builds_and_reaches_the_engine() {
        if !tool("cc") {
            eprintln!("skipped: no C compiler");
            return;
        }
        let root = project(ProjectLanguage::C);
        exercise(&root, ProjectLanguage::C, "mover.c", C_COMPONENT);
    }

    #[test]
    fn c_files_compile_together_and_only_when_changed() {
        if !tool("cc") {
            eprintln!("skipped: no C compiler");
            return;
        }
        let root = project(ProjectLanguage::C);
        write_sdk(&root).unwrap();
        let src = root.join("native").join("src");
        for index in 0..6 {
            let text = format!("int part_{index}(void) {{ return {index}; }}\n");
            std::fs::write(src.join(format!("part_{index}.c")), text).unwrap();
        }
        let objects = root.join("objects");
        let compile = |flag: &'static str| {
            compile_objects(&root, &objects, |_| {
                let mut command = Command::new("cc");
                command.arg(flag);
                Ok(command)
            })
        };
        let changed = |a: &[PathBuf], b: &[PathBuf]| a.iter().zip(b).filter(|(a, b)| a != b).count();
        let first = compile("-O0").unwrap();
        assert!(first.len() > 6 && first.iter().all(|object| object.is_file()));
        assert_eq!(compile("-O0").unwrap(), first);
        assert_eq!(changed(&compile("-O1").unwrap(), &first), first.len());
        std::fs::write(src.join("part_3.c"), "int part_3(void) { return 33; }\n").unwrap();
        assert_eq!(changed(&compile("-O0").unwrap(), &first), 1);
        // Every file with a mistake is reported, in order.
        for name in ["part_2.c", "part_4.c"] {
            std::fs::write(src.join(name), "mistake\n").unwrap();
        }
        let error = compile("-O0").unwrap_err();
        let position = |name: &str| error.find(&format!("compiling native/src/{name} failed"));
        assert!(position("part_2.c").unwrap() < position("part_4.c").unwrap(), "{error}");
        let _ = std::fs::remove_dir_all(root);
    }

    /// The samples in docs/manual/inspector.md, in a subfolder.
    #[test]
    fn inspector_fields_start_with_their_defaults() {
        for (language, tool_name, file, source) in [
            (ProjectLanguage::Rust, "cargo", "slime.rs", r#"
use neolove::api::*;
use neolove::{Component, FromValue};
pub fn component(script: &mut Component) {
    script.component_picker();
    script.slider_field("lives", 1, 10);
    script.slider_field("opacity", 0.5, 1.0);
    script.color_field("tint", 255, 120, 80, 128);
    script.entity_field("target").component_field("renderer").image_field("sprite");
    script.audio_field("sound").shader_field("material").animation_field("clip");
    script.on_update(|entity, state, _dt| {
        if let Some(target) = Option::<Entity>::from_value(state.get("target")?)? {
            entity.set_x(target.x()?)?;
        }
        Ok(())
    });
}
"#),
            (ProjectLanguage::C, "cc", "slime.c", r#"
#include "neolove_api.h"
NEO_TYPED_UPDATE(update) {
    (void)dt;
    NeoValue target = neo_get(state.raw, "target");
    if (!neo_is_nil(target)) {
        neo_api_entity_set_x(entity, neo_api_entity_get_x(neo_api_entity_from_value(target)));
    }
}
NEO_COMPONENT(slime) {
    neo_component_picker();
    neo_slider_field("lives", 1, 10);
    neo_slider_field("opacity", 0.5, 1.0);
    neo_color_field("tint", 255, 120, 80, 128);
    neo_entity_field("target");
    neo_component_field("renderer");
    neo_image_field("sprite");
    neo_audio_field("sound");
    neo_shader_field("material");
    neo_animation_field("clip");
    neo_module_function("update", update, NULL);
}
"#),
            (ProjectLanguage::Cpp, "c++", "slime.cpp", r#"
#include "neolove_api.hpp"
using namespace neo::api;
NEO_COMPONENT(slime) {
    neo::component_picker();
    neo::slider_field("lives", 1, 10);
    neo::slider_field("opacity", 0.5, 1.0);
    neo::color_field("tint", 255, 120, 80, 128);
    neo::entity_field("target");
    neo::component_field("renderer");
    neo::image_field("sprite");
    neo::audio_field("sound");
    neo::shader_field("material");
    neo::animation_field("clip");
    on_update([](Entity entity, ComponentInstance state, double) {
        neo::Value target = state["target"];
        if (!target.is_nil()) entity.set_x(Entity(target).x());
    });
}
"#),
        ] {
            if !tool(tool_name) {
                eprintln!("skipped: no {tool_name}");
                continue;
            }
            let root = project(language);
            std::fs::create_dir_all(root.join("native/src/enemies")).unwrap();
            std::fs::write(root.join("native/src/enemies").join(file), source).unwrap();
            let lua = lua();
            let modules = NativeModules::install(&lua, &root).unwrap();
            lua.load(format!(
                r#"
                local slime = requireNative("native/src/enemies/{file}")
                assert(slime.lives == 1 and slime.opacity == 0.5)
                local tint = slime.tint
                assert(tint.r == 255 and tint.g == 120 and tint.b == 80 and tint.a == 128)
                for _, name in {{ "target", "renderer", "sprite", "sound", "material", "clip" }} do
                    assert(slime[name] == nil, name)
                end
                local entity = ecs.newEntity("Slime", ecs.root, 1, 2)
                slime.update(entity, {{}}, 0)
                assert(entity.x == 1)
                slime.update(entity, {{ target = ecs.newEntity("Player", ecs.root, 9, 2) }}, 0)
                assert(entity.x == 9)
                "#
            ))
            .exec()
            .unwrap();
            drop(modules);
            remove_project(root);
        }
    }

    #[test]
    fn rust_component_names_must_be_usable() {
        let root = project(ProjectLanguage::Rust);
        let src = root.join("native/src");
        let source = component_template(ProjectLanguage::Rust, "any");
        let write = |file: &str| std::fs::write(src.join(file), &source).unwrap();
        std::fs::create_dir_all(src.join("enemies")).unwrap();
        write("slime.rs");
        write("enemies/ghost.rs");
        write_rust_components(&root).unwrap();
        write("enemies/Slime.rs");
        let error = write_rust_components(&root).unwrap_err();
        assert!(error.contains("different names"), "{error}");
        std::fs::remove_file(src.join("enemies/Slime.rs")).unwrap();
        write("enemies/match.rs");
        let error = write_rust_components(&root).unwrap_err();
        assert!(error.contains("reserved in Rust"), "{error}");
        remove_project(root);
    }

    #[test]
    fn flag_files_reach_the_compiler_and_linker() {
        if !tool("c++") {
            eprintln!("skipped: no C++ compiler");
            return;
        }
        let root = project(ProjectLanguage::Cpp);
        let native = root.join("native");
        std::fs::create_dir_all(root.join("vendor")).unwrap();
        std::fs::write(root.join("vendor/bonus.h"), "static const double bonus = BONUS;\n").unwrap();
        // A C file next to C++ ones: the C++ standard is not for it.
        std::fs::write(
            native.join("src/bonus.c"),
            "#include \"neolove.h\"\n#include <bonus.h>\nNEO_COMPONENT(bonus) { neo_module_field(\"value\", neo_number(bonus)); }\n",
        )
        .unwrap();
        std::fs::write(
            native.join("compile_flags.txt"),
            "-std=c++17\n-Isdk\n-Isrc\n\n-I../vendor\n-DBONUS=5\n",
        )
        .unwrap();
        let first = build(&root).unwrap();
        let lua = lua();
        let modules = NativeModules::install(&lua, &root).unwrap();
        lua.load("assert(requireNative('bonus').value == 5)").exec().unwrap();
        std::fs::write(native.join("link_flags.txt"), "-L../vendor\n").unwrap();
        assert_ne!(build(&root).unwrap(), first, "new link flags link again");
        std::fs::write(native.join("link_flags.txt"), "-lneolove_no_such_library\n").unwrap();
        let error = build(&root).unwrap_err();
        assert!(error.contains("neolove_no_such_library"), "{error}");
        drop(modules);
        remove_project(root);
    }

    #[test]
    fn cpp_project_builds_and_reaches_the_engine() {
        if !tool("c++") {
            eprintln!("skipped: no C++ compiler");
            return;
        }
        let root = project(ProjectLanguage::Cpp);
        exercise(
            &root,
            ProjectLanguage::Cpp,
            "mover.cpp",
            r#"
#include "neolove.hpp"
#include <stdexcept>
static neo::Kept kept;
NEO_COMPONENT(mover) {
    neo::field("speed", 7);
    neo::method("update", [](neo::Args a) {
        a[0].set("x", a[0]["x"].number() + a[1]["speed"].number() * a[2].number());
    });
    neo::method("spawn", [](neo::Args a) {
        neo::Value ecs = neo::global("ecs");
        return ecs.invoke("newEntity", a[0], ecs["root"], 0, 0);
    });
    neo::method("map", [](neo::Args a) {
        std::vector<neo::Value> out;
        for (const neo::Value &item : a[0].values()) out.push_back(a[1](item));
        return neo::Value::array(out);
    });
    neo::method("fail", [](neo::Args) -> neo::Value { throw std::runtime_error("boom"); });
    neo::method("keep", [](neo::Args a) { kept = neo::Kept(a[0]); });
    neo::method("call_kept", [](neo::Args a) { return (*kept)(a[0]); });
    neo::method("total", [](neo::Args a) {
        double sum = 0;
        for (const neo::Value &p : a[0]["points"].values()) sum += p["x"].number() + p["y"].number();
        return sum * a[0]["scale"].number();
    });
}
"#,
        );
    }

    #[test]
    fn c_typed_api_reaches_the_engine() {
        if !tool("cc") {
            eprintln!("skipped: no C compiler");
            return;
        }
        let root = project(ProjectLanguage::C);
        std::fs::write(
            root.join("native/src/typed.c"),
            r#"
#include "neolove_api.h"

NEO_TYPED_UPDATE(update) {
    double speed = neo_api_component_field_number(state, "speed");
    neo_api_entity_set_x(entity, neo_api_entity_get_x(entity) + speed * dt);
}

static NeoValue spawn(const NeoValue *args, size_t count, void *user) {
    (void)count; (void)user;
    NeoApiEcsModule world = neo_api_ecs();
    NeoApiEntity entity = neo_api_ecs_module_new_entity(
        world, neo_to_string(args[0]), neo_api_ecs_module_get_root(world),
        neo_api_optional_number_some(3.0), neo_api_optional_number_none());
    NeoApiLight3D light = neo_api_entity_add_light_3d(entity);
    if (!neo_api_light_3d_set_kind(light, NEO_API_LIGHT_3D_KIND_SPOT)
        || !neo_api_light_3d_set_shadow_distance(light, 40.0)
        || neo_api_light_3d_get_shadow_distance(light) != 40.0) {
        neo_raise("typed light properties failed");
    }
    NeoApiColor4Value color = {220.0, 180.0, 80.0, 255.0};
    neo_api_light_3d_set_color(light, color);
    NeoApiColor4Value read = neo_api_light_3d_get_color(light);
    if (read.r != color.r || read.g != color.g || read.a != color.a) {
        neo_raise("typed color round trip failed");
    }
    return neo_api_entity_to_value(entity);
}

static NeoValue tagged(const NeoValue *args, size_t count, void *user) {
    (void)args; (void)count; (void)user;
    NeoApiEntityList result = neo_api_ecs_module_find_by_tag(neo_api_ecs(), "enemy");
    if (neo_api_entity_list_length(result) != 2) neo_raise("typed list length");
    return neo_api_entity_to_value(neo_api_entity_list_at(result, 1));
}

static void on_click(NeoApiEntity entity, NeoApiEntityListenInfo event, void *user) {
    (void)user;
    if (event.kind == NEO_API_ENTITY_LISTEN_EVENT_LEFT_CLICK)
        neo_api_entity_set_x(entity, event.x);
}

static NeoValue listen(const NeoValue *args, size_t count, void *user) {
    (void)count; (void)user;
    NeoApiEntity entity = neo_api_entity_from_value(args[0]);
    NeoApiConnection connection = neo_api_entity_listen(
        entity, "leftClick", neo_api_entity_listen_callback_callback_make(on_click, NULL));
    return neo_api_connection_to_value(connection);
}

NEO_COMPONENT(typed) {
    neo_api_define_number_field("speed", 7.0);
    neo_module_function("update", update, NULL);
    neo_module_function("spawn", spawn, NULL);
    neo_module_function("tagged", tagged, NULL);
    neo_module_function("listen", listen, NULL);
}
"#,
        )
        .expect("write typed C component");
        let lua = lua();
        lua.load(
            r#"
            core = { Light3D = {} }
            function ecs.addComponent(entity, component)
                local light = { entity = entity }
                entity.light = light
                return light
            end
            function ecs.findByTag(tag)
                return {{name = "First"}, {name = "Second"}}
            end
            "#,
        ).exec().expect("typed engine fixtures");
        let modules = NativeModules::install(&lua, &root).expect("install C module");
        modules.run_entry(&root.join(ProjectLanguage::C.entry())).expect("run C entry");
        lua.load(
            r#"
            local typed = requireNative("native/src/typed")
            local entity = ecs.newEntity("Player", ecs.root, 1, 2)
            typed.update(entity, {speed = typed.speed}, 2)
            assert(entity.x == 15)
            local spawned = typed.spawn("Enemy")
            assert(spawned.parent == ecs.root and spawned.x == 3 and spawned.y == nil)
            assert(spawned.light.kind == "spot" and spawned.light.shadow_distance == 40)
            assert(spawned.light.color.r == 220 and spawned.light.color.a == 255)
            assert(typed.tagged().name == "Second")
            function entity:listen(event, callback)
                callback(self, {kind = event, type = event, button = "left", x = 25, y = 5,
                    mouseX = 25, mouseY = 5, localX = 1, localY = 1, wheelX = 0, wheelY = 0, amount = 0})
                return {disconnect = function() end}
            end
            typed.listen(entity)
            assert(entity.x == 25)
            "#,
        ).exec().expect("typed C engine calls");
        drop(modules);
        remove_project(root);
    }

    #[test]
    fn cpp_typed_api_reaches_the_engine() {
        if !tool("c++") {
            eprintln!("skipped: no C++ compiler");
            return;
        }
        let root = project(ProjectLanguage::Cpp);
        std::fs::write(
            root.join("native/src/typed.cpp"),
            r#"
#include "neolove_api.hpp"
using namespace neo::api;
NEO_COMPONENT(typed) {
    neo::field("speed", 7);
    neo::method("update", [](neo::Args a) {
        Entity entity(a[0]);
        entity.set_x(entity.x() + a[1]["speed"].number() * a[2].number());
    });
    neo::method("spawn", [](neo::Args a) {
        EcsModule world = ecs();
        Entity entity = world.new_entity(a[0].string(), world.root(), 3.0);
        if (entity.name() != a[0].string()) throw neo::Error("typed name");
        return static_cast<neo::Value>(entity);
    });
    neo::method("tint", [](neo::Args a) {
        Color4Value color = detail::Convert<Color4Value>::from(a[0]);
        color.a = 0.5;
        return detail::Convert<Color4Value>::to(color);
    });
}
"#,
        )
        .unwrap();
        let lua = lua();
        let modules = NativeModules::install(&lua, &root).unwrap();
        modules
            .run_entry(&root.join(ProjectLanguage::Cpp.entry()))
            .unwrap();
        lua.load(
            r#"
            local typed = requireNative("native/src/typed")
            local entity = ecs.newEntity("Player", ecs.root, 1, 2)
            typed.update(entity, { speed = typed.speed }, 2)
            assert(entity.x == 15, tostring(entity.x))
            local spawned = typed.spawn("Enemy")
            assert(spawned.name == "Enemy" and spawned.parent == ecs.root and spawned.x == 3 and spawned.y == nil)
            local color = typed.tint({ r = 1, g = 2, b = 3, a = 4 })
            assert(color.r == 1 and color.g == 2 and color.b == 3 and color.a == 0.5)
            "#,
        )
        .exec()
        .unwrap();
        drop(modules);
        remove_project(root);
    }

    #[test]
    fn rust_typed_api_reaches_the_engine() {
        if !tool("cargo") {
            eprintln!("skipped: no cargo");
            return;
        }
        let root = project(ProjectLanguage::Rust);
        std::fs::write(
            root.join("native/src/typed.rs"),
            r#"
use neolove::api::*;
use neolove::{Component, FromValue, Value};
pub fn component(c: &mut Component) {
    c.field("speed", 7);
    c.on_update(|entity, state, dt| {
        let speed = f64::from_value(state.get("speed")?)?;
        entity.set_x(entity.x()? + speed * dt)
    });
    c.method("spawn", |a| {
        let ecs = ecs()?;
        let name = a[0].as_str().unwrap_or("?").to_owned();
        let entity = ecs.new_entity(&name, Some(&ecs.root()?), Some(3.0), None)?;
        assert_eq!(entity.name()?, name);
        Ok(entity.into())
    });
    c.method("tint", |a| {
        let mut color = Color4Value::from_value(a[0].clone())?;
        color.a = 0.5;
        Ok(color.into())
    });
}
"#,
        )
        .unwrap();
        let lua = lua();
        let modules = NativeModules::install(&lua, &root).unwrap();
        modules
            .run_entry(&root.join(ProjectLanguage::Rust.entry()))
            .unwrap();
        lua.load(
            r#"
            local typed = requireNative("native/src/typed")
            local entity = ecs.newEntity("Player", ecs.root, 1, 2)
            typed.update(entity, { speed = typed.speed }, 2)
            assert(entity.x == 15, tostring(entity.x))
            local spawned = typed.spawn("Enemy")
            assert(spawned.name == "Enemy" and spawned.parent == ecs.root and spawned.x == 3 and spawned.y == nil)
            local color = typed.tint({ r = 1, g = 2, b = 3, a = 4 })
            assert(color.r == 1 and color.g == 2 and color.b == 3 and color.a == 0.5)
            "#,
        )
        .exec()
        .unwrap();
        drop(modules);
        remove_project(root);
    }

    #[test]
    fn rust_project_builds_and_reaches_the_engine() {
        if !tool("cargo") {
            eprintln!("skipped: no cargo");
            return;
        }
        let root = project(ProjectLanguage::Rust);
        exercise(
            &root,
            ProjectLanguage::Rust,
            "mover.rs",
            r#"
use neolove::{function, global, Component, Value};
use std::cell::RefCell;
thread_local! { static KEPT: RefCell<Value> = RefCell::new(Value::Nil); }
pub fn component(c: &mut Component) {
    c.field("speed", 7);
    c.method("update", |a| {
        let x = a[0].get("x")?.as_f64() + a[1].get("speed")?.as_f64() * a[2].as_f64();
        a[0].set("x", x)?;
        Ok(Value::Nil)
    });
    c.method("spawn", |a| {
        let ecs = global("ecs")?;
        ecs.invoke("newEntity", (a[0].clone(), ecs.get("root")?, 0, 0))
    });
    c.method("map", |a| {
        let out: neolove::Result<Vec<Value>> = a[0].values()?.into_iter().map(|v| a[1].call((v,))).collect();
        Ok(Value::Array(out?))
    });
    c.method("fail", |_| Err("boom".into()));
    c.method("keep", |a| { KEPT.with(|k| *k.borrow_mut() = a[0].clone()); Ok(Value::Nil) });
    c.method("call_kept", |a| KEPT.with(|k| k.borrow().call((a[0].clone(),))));
    c.method("total", |a| {
        let points = a[0].get("points")?;
        let mut sum = 0.0;
        for i in 1..=points.len()? {
            let p = points.index(i)?;
            sum += p.get("x")?.as_f64() + p.get("y")?.as_f64();
        }
        Ok(Value::from(sum * a[0].get("scale")?.as_f64()))
    });
    let _ = function(|_| Ok(Value::Nil));
}
"#,
        );
    }
}
