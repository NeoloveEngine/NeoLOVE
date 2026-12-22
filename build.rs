fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/web_bridge.c");
    println!("cargo:rerun-if-env-changed=CC_wasm32-unknown-emscripten");
    println!("cargo:rerun-if-env-changed=CC_wasm32_unknown_emscripten");
    println!("cargo:rerun-if-env-changed=TARGET_CC");
    println!("cargo:rerun-if-env-changed=CC");
    println!("cargo:rerun-if-env-changed=AR_wasm32-unknown-emscripten");
    println!("cargo:rerun-if-env-changed=AR_wasm32_unknown_emscripten");
    println!("cargo:rerun-if-env-changed=TARGET_AR");
    println!("cargo:rerun-if-env-changed=AR");
    println!("cargo:rerun-if-env-changed=PATH");
    println!("cargo:rerun-if-env-changed=HOME");
    println!("cargo:rerun-if-env-changed=USERPROFILE");
    println!("cargo:rerun-if-env-changed=NEOLOVE_PACKAGED_RUNTIME");
    println!("cargo:rerun-if-env-changed=NEOLOVE_PACKAGED_PROJECT_KIND");
    println!("cargo:rustc-check-cfg=cfg(neolove_packaged)");
    println!("cargo:rustc-check-cfg=cfg(neolove_2d)");
    // Set by the web exporter when it links a project's native/ code into the engine.
    println!("cargo:rustc-check-cfg=cfg(neolove_web_native)");
    println!("cargo:rustc-check-cfg=cfg(neolove_web_native_rust)");

    if std::env::var_os("NEOLOVE_PACKAGED_RUNTIME").is_some_and(|value| !value.is_empty()) {
        println!("cargo:rustc-cfg=neolove_packaged");
        if std::env::var("NEOLOVE_PACKAGED_PROJECT_KIND").as_deref() == Ok("2d") {
            println!("cargo:rustc-cfg=neolove_2d");
        }
    }

    emit_git_revision();
    emit_manual_sources();

    let target_arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if std::env::var_os("CARGO_FEATURE_EMBEDDED_NODE").is_some()
        && target_arch != "wasm32"
        && target_os != "android"
    {
        build_node_host(&target_os);
    }

    println!("cargo:rustc-check-cfg=cfg(neolove_qt)");
    if target_os == "linux" {
        build_qt_shim();
    }

    if target_os == "macos" {
        embed_macos_privacy_plist();
    }
    if target_os == "windows" {
        embed_windows_icon();
    }

    if target_arch == "wasm32" && target_os == "emscripten" {
        println!("cargo:rerun-if-env-changed=NEOLOVE_WEB_PROJECT");
        if let Ok(project) = std::env::var("NEOLOVE_WEB_PROJECT") {
            println!("cargo:rerun-if-changed={project}");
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
    let Some((module, cflags, libs)) =
        ["Qt6Widgets", "Qt5Widgets"].into_iter().find_map(|module| {
            Some((
                module,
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
    let status = std::process::Command::new(compiler.path())
        .args(["-std=c++17", "-shared", "-fPIC", "-O2", "-Wl,--as-needed"])
        .args(&cflags)
        .arg(source)
        .arg("-o")
        .arg(&output)
        .args(&libs)
        .status();
    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-cfg=neolove_qt");
            println!("cargo:rustc-env=NEOLOVE_QT_SHIM={}", output.display());
        }
        _ => println!(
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

fn embed_windows_icon() {
    use std::{env, fs, path::PathBuf, process::Command};

    const ICON: &str = "src/editor/assets/neolove.ico";
    println!("cargo:rerun-if-changed={ICON}");
    let target = env::var("TARGET").expect("Cargo should set TARGET");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets this"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets this"));
    fs::copy(root.join(ICON), out.join("neolove.ico")).expect("copy bundled Windows icon");
    fs::write(out.join("neolove.rc"), "1 ICON \"neolove.ico\"\n")
        .expect("write Windows icon resource");

    let (mut command, resource) = if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let mut command = cc::windows_registry::find_tool(&target, "rc.exe")
            .map(|tool| tool.to_command())
            .unwrap_or_else(|| Command::new("rc.exe"));
        command.args(["/nologo", "/fo", "neolove.res", "neolove.rc"]);
        (command, "neolove.res")
    } else {
        let cross_tool = format!(
            "{}-w64-mingw32-windres",
            target.split('-').next().unwrap_or("x86_64")
        );
        let compiler = find_tool_on_path(&cross_tool)
            .or_else(|| find_tool_on_path("windres"))
            .unwrap_or_else(|| panic!("Windows icon resources require {cross_tool} or windres"));
        let mut command = Command::new(compiler);
        // windres defaults to a host C preprocessor on some installations.
        let cross_gcc = cross_tool.replace("-windres", "-gcc");
        if let Some(gcc) = find_tool_on_path(&cross_gcc) {
            command.arg("--preprocessor").arg(gcc).args([
                "--preprocessor-arg=-E",
                "--preprocessor-arg=-xc",
                "--preprocessor-arg=-DRC_INVOKED",
            ]);
        }
        command.args(["neolove.rc", "-O", "coff", "-o", "neolove-icon.o"]);
        (command, "neolove-icon.o")
    };
    let status = command
        .current_dir(&out)
        .status()
        .expect("run Windows resource compiler");
    assert!(
        status.success(),
        "Windows resource compiler failed: {status}"
    );
    println!(
        "cargo:rustc-link-arg-bin=neolove={}",
        out.join(resource).display()
    );
    if env::var_os("CARGO_FEATURE_PACKAGED_LAUNCHER").is_some() {
        println!(
            "cargo:rustc-link-arg-bin=neolove-launcher={}",
            out.join(resource).display()
        );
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

fn emit_git_revision() {
    let manifest_dir =
        std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default());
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
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&manifest_dir)
        .output();
    let revision = output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "unknown".to_string());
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

fn find_tool_on_path(tool_name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(tool_name))
            .find(|candidate| candidate.is_file())
    })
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
