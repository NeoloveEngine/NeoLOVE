//! Builds the dependency-free .NET adapter together with a project's C# sources.
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
};

pub(crate) fn command() -> Command {
    let mut command = Command::new(crate::language_tools::dotnet());
    command
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1");
    command
}

/// The folders of the installed .NET SDKs. Asking takes a moment, so the answer
/// is kept for as long as the same `dotnet` is used.
pub(crate) fn sdk_roots() -> Result<Vec<PathBuf>, String> {
    static KNOWN: Mutex<Option<(OsString, Vec<PathBuf>)>> = Mutex::new(None);
    let program = crate::language_tools::dotnet();
    let mut known = KNOWN.lock().map_err(|e| e.to_string())?;
    if let Some((_, roots)) = known.as_ref().filter(|(of, _)| *of == program) {
        return Ok(roots.clone());
    }
    let output = command()
        .arg("--list-sdks")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| missing(&e.to_string()))?;
    let mut roots = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if let Some((_, path)) = line.split_once('[')
            && let Some(parent) = Path::new(path.trim_end_matches(']')).parent()
            && !roots.contains(&parent.to_owned())
        {
            roots.push(parent.to_owned());
        }
    }
    if roots.is_empty() {
        return Err(missing("no SDK is installed"));
    }
    *known = Some((program, roots.clone()));
    Ok(roots)
}

fn missing(reason: &str) -> String {
    format!(
        "C# could not start: {reason}; {}",
        crate::language_tools::how_to_get(crate::ProjectLanguage::CSharp)
    )
}

/// The .NET version to build for: 8, or else the newest the SDK can target
/// without downloading a package.
pub(crate) fn framework() -> Result<String, String> {
    let versions: Vec<u32> = sdk_roots()?
        .iter()
        .filter_map(|root| std::fs::read_dir(root.join("packs/Microsoft.NETCore.App.Ref")).ok())
        .flat_map(|entries| entries.flatten())
        .filter_map(|entry| entry.file_name().to_str()?.split('.').next()?.parse().ok())
        .filter(|version| *version >= 8)
        .collect();
    let version = if versions.contains(&8) { Some(8) } else { versions.into_iter().max() };
    version
        .map(|version| format!("net{version}.0"))
        .ok_or_else(|| missing("no SDK for .NET 8 or newer is installed"))
}
fn xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn sources(root: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if entry.file_type().map_err(|e| e.to_string())?.is_symlink() {
            continue;
        }
        if path.is_dir() {
            if !matches!(
                entry.file_name().to_str(),
                Some(".git" | ".neolove" | "dist" | "bin" | "obj" | "types" | ".venv")
            ) {
                sources(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "cs") {
            out.push(path);
        }
    }
    Ok(())
}
fn write_changed(path: &Path, contents: &str) -> Result<(), String> {
    if std::fs::read_to_string(path).ok().as_deref() != Some(contents) {
        std::fs::write(path, contents).map_err(|e| e.to_string())?;
    }
    Ok(())
}
pub(crate) fn prepare(root: &Path) -> Result<Command, String> {
    let root = root.canonicalize().map_err(|e| e.to_string())?;
    let cache = root.join(".neolove/csharp");
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let build_lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join("build.lock"))
        .map_err(|e| e.to_string())?;
    build_lock.lock().map_err(|e| e.to_string())?;
    write_changed(&cache.join("Bridge.cs"), include_str!("csharp/Bridge.cs"))?;
    write_changed(&cache.join("Native.cs"), include_str!("csharp/Native.cs"))?;
    write_changed(
        &cache.join("Engine.cs"),
        include_str!("project_template/Engine.cs"),
    )?;
    let mut files = Vec::new();
    sources(&root, &mut files)?;
    if let Some(entry) = std::env::var_os("NEOLOVE_EDITOR_ENTRY") {
        let entry = PathBuf::from(entry)
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if entry.extension().is_some_and(|extension| extension == "cs")
            && entry != root.join("main.cs")
        {
            if !entry.starts_with(&root) {
                return Err("C# preview entry must be inside the project".into());
            }
            files.retain(|path| path != &root.join("main.cs"));
            if !files.contains(&entry) {
                files.push(entry);
            }
        }
    }
    files.sort();
    let framework = framework()?;
    let includes: String = files
        .iter()
        .map(|path| format!("<Compile Include=\"{}\" />\n", xml(&path.to_string_lossy())))
        .collect();
    let project = format!(
        r#"<Project Sdk="Microsoft.NET.Sdk">
<PropertyGroup><OutputType>Exe</OutputType><UseAppHost>false</UseAppHost><TargetFramework>{framework}</TargetFramework><RollForward>Major</RollForward><StartupObject>NeoLOVE.Bridge</StartupObject><EnableDefaultCompileItems>false</EnableDefaultCompileItems><ImplicitUsings>enable</ImplicitUsings><Nullable>disable</Nullable><NuGetAudit>false</NuGetAudit><RestoreIgnoreFailedSources>true</RestoreIgnoreFailedSources><AllowUnsafeBlocks>true</AllowUnsafeBlocks></PropertyGroup>
<ItemGroup><Compile Include="Bridge.cs" /><Compile Include="Native.cs" /><Compile Include="Engine.cs" />{includes}</ItemGroup>
</Project>"#
    );
    write_changed(&cache.join("NeoLOVE.Game.csproj"), &project)?;
    // No external NuGet packages are used. The SDK's local reference packs suffice.
    write_changed(
        &cache.join("NuGet.Config"),
        "<configuration><packageSources><clear /></packageSources></configuration>",
    )?;

    // Starting MSBuild costs about a second even when it decides there is
    // nothing to do, which is paid on every Run. Record what went into the last
    // successful build and skip the build entirely while that still holds.
    let assembly = cache.join(format!("bin/Release/{framework}/NeoLOVE.Game.dll"));
    let stamp_path = cache.join("build.stamp");
    let mut stamp = project.clone();
    for path in files.iter().chain([
        &cache.join("Bridge.cs"),
        &cache.join("Native.cs"),
        &cache.join("Engine.cs"),
    ]) {
        let metadata = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |age| age.as_nanos());
        stamp.push_str(&format!(
            "\n{} {} {modified}",
            path.display(),
            metadata.len()
        ));
    }
    if assembly.exists() && std::fs::read_to_string(&stamp_path).ok().as_deref() == Some(&stamp) {
        let mut run = command();
        run.arg(assembly);
        return Ok(run);
    }
    // Removed first: a stale stamp must never outlive a failed build.
    let _ = std::fs::remove_file(&stamp_path);

    let output = command()
        .args([
            "build",
            "NeoLOVE.Game.csproj",
            "--configuration",
            "Release",
            "--nologo",
            "--verbosity",
            "quiet",
        ])
        .current_dir(&cache)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| missing(&e.to_string()))?;
    if !output.status.success() {
        return Err(format!(
            "C# compilation failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    write_changed(&stamp_path, &stamp)?;
    let mut run = command();
    run.arg(assembly);
    Ok(run)
}

#[cfg(feature = "embedded-csharp")]
pub(crate) fn prepare_host() -> Result<(PathBuf, PathBuf), String> {
    use std::hash::{Hash, Hasher};
    let source = include_str!("csharp/NativeHost.cs");
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hash);
    let base = std::env::var_os("XDG_CACHE_HOME")
        .or_else(|| std::env::var_os("LOCALAPPDATA"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    let cache = base
        .join("neolove/dotnet-host")
        .join(format!("{:016x}", hash.finish()));
    std::fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let build_lock = std::fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(cache.join("build.lock"))
        .map_err(|e| e.to_string())?;
    build_lock.lock().map_err(|e| e.to_string())?;
    let framework = framework()?;
    let assembly = cache.join(format!("bin/Release/{framework}/NeoLOVE.NativeHost.dll"));
    let config = assembly.with_extension("runtimeconfig.json");
    if !assembly.exists() || !config.exists() {
        write_changed(&cache.join("NativeHost.cs"), source)?;
        write_changed(
            &cache.join("NeoLOVE.NativeHost.csproj"),
            &r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><TargetFramework>{framework}</TargetFramework><RollForward>Major</RollForward><GenerateRuntimeConfigurationFiles>true</GenerateRuntimeConfigurationFiles><AllowUnsafeBlocks>true</AllowUnsafeBlocks><ImplicitUsings>enable</ImplicitUsings><Nullable>disable</Nullable><NuGetAudit>false</NuGetAudit></PropertyGroup></Project>"#
                .replace("{framework}", &framework),
        )?;
        write_changed(
            &cache.join("NuGet.Config"),
            "<configuration><packageSources><clear /></packageSources></configuration>",
        )?;
        let output = command()
            .args([
                "build",
                "NeoLOVE.NativeHost.csproj",
                "-c",
                "Release",
                "--nologo",
                "-v",
                "quiet",
            ])
            .current_dir(&cache)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "C# native host compilation failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    Ok((assembly, config))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Launching a C# project used to run MSBuild every time, which costs about
    /// a second even when it decides there is nothing to do.
    #[test]
    fn unchanged_sources_skip_the_dotnet_build() -> Result<(), String> {
        let root =
            std::env::temp_dir().join(format!("neolove_csharp_stamp_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let source = root.join("main.cs");
        std::fs::write(
            &source,
            "using NeoLOVE;\npublic static class Game { public static void Start() { } }\n",
        )
        .map_err(|e| e.to_string())?;

        prepare(&root)?;
        let object_dir = root.join(".neolove/csharp/obj");
        assert!(object_dir.exists(), "the first launch must build");

        // MSBuild recreates its intermediate directory whenever it runs, so its
        // absence afterwards is proof the build was skipped rather than merely
        // deciding it was up to date.
        std::fs::remove_dir_all(&object_dir).map_err(|e| e.to_string())?;
        prepare(&root)?;
        assert!(
            !object_dir.exists(),
            "an unchanged project must not invoke the build"
        );

        std::fs::write(
            &source,
            "using NeoLOVE;\npublic static class Game { public static void Start() { int n = 1; } }\n",
        )
        .map_err(|e| e.to_string())?;
        prepare(&root)?;
        assert!(object_dir.exists(), "an edited source must rebuild");

        std::fs::remove_dir_all(root).map_err(|e| e.to_string())?;
        Ok(())
    }
}
