#[path = "launcher/windows_icon.rs"]
mod windows_icon;
use windows_icon::find_tool_on_path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=launcher/windows_icon.rs");
    println!("cargo:rerun-if-env-changed=NEOLOVE_PACKAGED_RUNTIME");
    println!("cargo:rerun-if-env-changed=NEOLOVE_PACKAGED_PROJECT_KIND");
    println!("cargo:rustc-check-cfg=cfg(neolove_packaged)");
    println!("cargo:rustc-check-cfg=cfg(neolove_2d)");
    // Set by the web exporter when it links a project's native/ code into the engine.
    println!("cargo:rustc-check-cfg=cfg(neolove_web_native)");
    println!("cargo:rustc-check-cfg=cfg(neolove_web_native_rust)");

    // Whatever this script watches recompiles the whole engine when it changes, so
    // watch only what the build uses. That is not PATH or HOME, which differ
    // between a terminal and an editor started from the desktop.
    let packaged =
        std::env::var_os("NEOLOVE_PACKAGED_RUNTIME").is_some_and(|value| !value.is_empty());
    if packaged {
        println!("cargo:rustc-cfg=neolove_packaged");
        if std::env::var("NEOLOVE_PACKAGED_PROJECT_KIND").as_deref() == Ok("2d") {
            println!("cargo:rustc-cfg=neolove_2d");
        }
    }

    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    // The web and Android have only exported games, without the editor and its manual.
    let exported = packaged || target_arch == "wasm32" || target_os == "android";
    emit_git_revision(exported);
    if !exported {
        emit_manual_sources();
    }

    if std::env::var_os("CARGO_FEATURE_EMBEDDED_NODE").is_some()
        && target_arch != "wasm32"
        && target_os != "android"
    {
        build_node_host(&target_os);
    }

    println!("cargo:rustc-check-cfg=cfg(neolove_qt)");
    if target_os == "linux" && std::env::var_os("CARGO_FEATURE_NATIVE_UI").is_some() {
        build_qt_shim();
    }

    if target_os == "macos" {
        embed_macos_privacy_plist();
    }
    if target_os == "windows" {
        windows_icon::embed("neolove", "src/editor/assets/neolove.ico");
    }

    if target_arch == "wasm32" && target_os == "emscripten" {
        println!("cargo:rerun-if-changed=src/web_bridge.c");
        for tool in ["CC", "AR"] {
            for prefix in ["", "TARGET_"] {
                println!("cargo:rerun-if-env-changed={prefix}{tool}");
            }
            for target in ["wasm32-unknown-emscripten", "wasm32_unknown_emscripten"] {
                println!("cargo:rerun-if-env-changed={tool}_{target}");
            }
        }

        let compiler = emscripten_compiler().unwrap_or_else(|| {
            panic!(
                "wasm32-unknown-emscripten builds require `emcc` on PATH or a configured \
                 CC_wasm32-unknown-emscripten/CC_wasm32_unknown_emscripten/TARGET_CC/CC"
            )
        });
        let archiver = emscripten_archiver().unwrap_or_else(|| {
            panic!(
                "wasm32-unknown-emscripten builds require `emar` on PATH or a configured \
                 AR_wasm32-unknown-emscripten/AR_wasm32_unknown_emscripten/TARGET_AR/AR"
            )
        });

        cc::Build::new()
            .compiler(compiler)
            .archiver(archiver)
            .file("src/web_bridge.c")
            .compile("neolove_web_bridge");

        let out_dir = std::path::PathBuf::from(
            std::env::var_os("OUT_DIR").expect("Cargo should set OUT_DIR for build scripts"),
        );
        println!(
            "cargo:rustc-link-arg-bin=neolove={}",
            out_dir.join("libneolove_web_bridge.a").display()
        );
        println!("cargo:rustc-link-lib=static=neolove_web_bridge");
    }
}

/// Discover individually maintained manual pages for the offline documentation
/// catalog. The directory watch also rebuilds when a page is added or removed.
fn emit_manual_sources() {
    use std::{fs, path::PathBuf};

    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets this"));
    let directory = root.join("docs/manual");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut files: Vec<_> = fs::read_dir(&directory)
        .expect("read docs/manual")
        .map(|entry| entry.expect("read manual page").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "md"))
        .collect();
    let start = [
        "overview",
        "install",
        "quick-start",
        "programming-languages",
        "project-layout",
        "project-config",
    ];
    files.sort_by(|a, b| {
        let order = |path: &std::path::Path| {
            start
                .iter()
                .position(|slug| path.file_stem().is_some_and(|stem| stem == *slug))
                .unwrap_or(start.len())
        };
        order(a).cmp(&order(b)).then_with(|| a.cmp(b))
    });
    let mut generated = String::from("&[\n");
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
        let slug = file
            .file_stem()
            .and_then(|name| name.to_str())
            .expect("UTF-8 manual filename");
        generated.push_str(&format!("    ({slug:?}, include_str!({file:?})),\n"));
    }
    generated.push_str("]\n");
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo sets this"));
    fs::write(output.join("manual_sources.rs"), generated).expect("write manual catalog");
}

/// Compile the Qt Widgets backend used by Native projects on Linux into a
/// shared library the engine embeds (src/native_app/qt.rs loads it on demand,
/// so the engine binary itself never links Qt). Without Qt development files
/// the engine still builds; Native projects then report how to install Qt.
fn build_qt_shim() {
    let source = "src/native_app/qt_shim.cpp";
    println!("cargo:rerun-if-changed={source}");
    println!("cargo:rerun-if-env-changed=PKG_CONFIG_PATH");
    println!("cargo:rerun-if-env-changed=NEOLOVE_NO_QT");
    if std::env::var_os("NEOLOVE_NO_QT").is_some() {
        return;
    }
    let pkg_config = |args: &[&str]| -> Option<Vec<String>> {
        let output = std::process::Command::new("pkg-config")
            .args(args)
            .output()
            .ok()?;
        output.status.success().then(|| {
            String::from_utf8_lossy(&output.stdout)
                .split_whitespace()
                .map(str::to_string)
                .collect()
        })
    };
    let Some((module, version, cflags, libs)) =
        ["Qt6Widgets", "Qt5Widgets"].into_iter().find_map(|module| {
            Some((
                module,
                pkg_config(&["--modversion", module])?,
                pkg_config(&["--cflags", module])?,
                pkg_config(&["--libs", module])?,
            ))
        })
    else {
        println!(
            "cargo:warning=Qt Widgets development files were not found with pkg-config; Native projects will not run on this Linux build"
        );
        return;
    };
    let out_dir = std::path::PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR"));
    let output = out_dir.join("libneolove_qt.so");
    let compiler = cc::Build::new().cpp(true).get_compiler();
    let mut command = std::process::Command::new(compiler.path());
    command
        .args(["-std=c++17", "-shared", "-fPIC", "-O2", "-Wl,--as-needed"])
        .args(&cflags)
        .arg(source)
        .arg("-o")
        .arg(&output)
        .args(&libs);
    // This takes seconds, and the script also runs for every commit.
    let stamp_path = out_dir.join("libneolove_qt.stamp");
    let stamp = format!(
        "{version:?}\n{command:?}\n{}",
        std::fs::read_to_string(source).unwrap_or_default()
    );
    let current =
        output.is_file() && std::fs::read_to_string(&stamp_path).is_ok_and(|old| old == stamp);
    let built = current || {
        let _ = std::fs::remove_file(&stamp_path);
        let built = command.status().is_ok_and(|status| status.success());
        if built {
            let _ = std::fs::write(&stamp_path, &stamp);
        }
        built
    };
    match built {
        true => {
            println!("cargo:rustc-cfg=neolove_qt");
            println!("cargo:rustc-env=NEOLOVE_QT_SHIM={}", output.display());
        }
        false => println!(
            "cargo:warning=could not compile the {module} backend for Native projects; they will not run on this Linux build"
        ),
    }
}

fn build_node_host(target_os: &str) {
    println!("cargo:rerun-if-changed=src/node/host.cpp");
    println!("cargo:rerun-if-env-changed=NEOLOVE_NODE_INCLUDE_DIR");
    println!("cargo:rerun-if-env-changed=NEOLOVE_NODE_LIB_DIR");
    let include = std::env::var_os("NEOLOVE_NODE_INCLUDE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| "/usr/include/node".into());
    assert!(
        include.join("node.h").is_file(),
        "embedded-node needs matching Node 22.18+ headers and libnode; set NEOLOVE_NODE_INCLUDE_DIR and NEOLOVE_NODE_LIB_DIR"
    );
    cc::Build::new()
        .cpp(true)
        .std("c++20")
        .warnings(false)
        .opt_level(3)
        .include(include)
        .file("src/node/host.cpp")
        .compile("neolove_node_host");
    if let Some(directory) = std::env::var_os("NEOLOVE_NODE_LIB_DIR") {
        println!(
            "cargo:rustc-link-search=native={}",
            directory.to_string_lossy()
        );
        if target_os == "linux" {
            println!(
                "cargo:rustc-link-arg=-Wl,--disable-new-dtags,-rpath,{}",
                directory.to_string_lossy()
            );
        } else if target_os == "macos" {
            println!(
                "cargo:rustc-link-arg=-Wl,-rpath,{}",
                directory.to_string_lossy()
            );
        }
    }
    println!("cargo:rustc-link-lib=dylib=node");
    if target_os != "windows" {
        println!("cargo:rustc-link-lib=dylib=uv");
    }
}

/// Bare command-line Mach-O executables do not have an app-bundle plist for
/// TCC to inspect. Embed the required capture purpose strings in the binary's
/// `__TEXT,__info_plist` section so both `neolove run` and single-file packaged
/// games can request camera/microphone permission without macOS terminating
/// the process.
fn embed_macos_privacy_plist() {
    let out_dir = std::path::PathBuf::from(
        std::env::var_os("OUT_DIR").expect("Cargo build scripts always receive OUT_DIR"),
    );
    let plist_path = out_dir.join("NeoLOVE-Privacy-Info.plist");
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "https://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>org.neolove.runtime</string>
  <key>CFBundleName</key>
  <string>NeoLOVE</string>
  <key>NSCameraUsageDescription</key>
  <string>This game can request camera access for developer-defined gameplay features.</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>This game can request microphone access for developer-defined gameplay features.</string>
</dict>
</plist>
"#;
    std::fs::write(&plist_path, plist).expect("failed to write embedded macOS privacy plist");
    println!(
        "cargo:rustc-link-arg-bin=neolove=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        plist_path.display()
    );
}

/// The commit that the engine was built from. The updater compares it, so the
/// engine and editor follow every commit. In an exported game it only appears in
/// error reports, so there it follows the engine's sources: a commit that leaves
/// them alone must not recompile every exported engine.
fn emit_git_revision(exported: bool) {
    let manifest_dir =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(&manifest_dir)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|value| value.trim().to_string())
    };
    let mut revision = git(&["rev-parse", "HEAD"])
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
    if exported {
        let sources = ["src", "vendor", "Cargo.toml", "Cargo.lock"];
        for source in sources {
            println!("cargo:rerun-if-changed={source}");
        }
        let status = ["--no-optional-locks", "status", "--porcelain", "--"]
            .into_iter()
            .chain(sources)
            .collect::<Vec<_>>();
        if git(&status).is_some_and(|changes| !changes.is_empty()) {
            revision.push_str(" with changes");
        }
    } else {
        let git_dir = resolve_git_dir(&manifest_dir);
        let head_path = git_dir.join("HEAD");
        println!("cargo:rerun-if-changed={}", head_path.display());
        if let Ok(head) = std::fs::read_to_string(&head_path)
            && let Some(reference) = head.trim().strip_prefix("ref: ")
        {
            println!(
                "cargo:rerun-if-changed={}",
                git_dir.join(reference).display()
            );
        }
    }
    println!("cargo:rustc-env=NEOLOVE_GIT_REVISION={revision}");
}

fn resolve_git_dir(manifest_dir: &std::path::Path) -> std::path::PathBuf {
    let dot_git = manifest_dir.join(".git");
    if dot_git.is_dir() {
        return dot_git;
    }
    let Ok(contents) = std::fs::read_to_string(&dot_git) else {
        return dot_git;
    };
    let Some(path) = contents.trim().strip_prefix("gitdir: ") else {
        return dot_git;
    };
    let path = std::path::PathBuf::from(path);
    if path.is_absolute() {
        path
    } else {
        manifest_dir.join(path)
    }
}

fn emscripten_compiler() -> Option<std::path::PathBuf> {
    configured_tool([
        "CC_wasm32-unknown-emscripten",
        "CC_wasm32_unknown_emscripten",
        "TARGET_CC",
        "CC",
    ])
    .or_else(|| find_tool_on_path(emcc_binary_name()))
    .or_else(|| find_local_emsdk_tool(emcc_binary_name()))
}

fn emscripten_archiver() -> Option<std::path::PathBuf> {
    configured_tool([
        "AR_wasm32-unknown-emscripten",
        "AR_wasm32_unknown_emscripten",
        "TARGET_AR",
        "AR",
    ])
    .or_else(|| find_tool_on_path(emar_binary_name()))
    .or_else(|| find_local_emsdk_tool(emar_binary_name()))
}

fn configured_tool<const N: usize>(variables: [&str; N]) -> Option<std::path::PathBuf> {
    variables
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
}

fn find_local_emsdk_tool(tool_name: &str) -> Option<std::path::PathBuf> {
    home_dir()
        .map(|home| {
            home.join(".neolove")
                .join("toolchains")
                .join("emsdk")
                .join("upstream")
                .join("emscripten")
                .join(tool_name)
        })
        .filter(|candidate| candidate.is_file())
}

fn home_dir() -> Option<std::path::PathBuf> {
    ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|value| !value.is_empty())
        .map(std::path::PathBuf::from)
}

fn emcc_binary_name() -> &'static str {
    #[cfg(windows)]
    {
        "emcc.bat"
    }

    #[cfg(not(windows))]
    {
        "emcc"
    }
}

fn emar_binary_name() -> &'static str {
    #[cfg(windows)]
    {
        "emar.bat"
    }

    #[cfg(not(windows))]
    {
        "emar"
    }
}
