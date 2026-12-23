//! Shared by the build scripts of the engine and the launcher.

/// Links the icon at `icon`, relative to the crate, into the Windows executable
/// `program`.
pub fn embed(program: &str, icon: &str) {
    use std::{env, fs, path::PathBuf, process::Command};

    println!("cargo:rerun-if-changed={icon}");
    let target = env::var("TARGET").expect("Cargo should set TARGET");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets this"));
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets this"));
    fs::copy(root.join(icon), out.join("neolove.ico")).expect("copy bundled Windows icon");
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
        "cargo:rustc-link-arg-bin={program}={}",
        out.join(resource).display()
    );
}

pub fn find_tool_on_path(tool_name: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(tool_name))
            .find(|candidate| candidate.is_file())
    })
}
