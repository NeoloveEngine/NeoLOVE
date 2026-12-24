//! Mac application bundles: folders named `<name>.app` that hold a program, its
//! icon and a description. Finder shows them as one app, whereas it opens a bare
//! program in the Terminal.

use image::{DynamicImage, ImageOutputFormat};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};

pub(crate) struct App<'a> {
    pub(crate) name: &'a str,
    /// The program's file name.
    pub(crate) program: &'a str,
    pub(crate) identifier: &'a str,
}

impl App<'_> {
    /// Creates or updates the bundle `folder`, and says whether it changed.
    pub(crate) fn write(
        &self,
        folder: &Path,
        program: &[u8],
        icon: &DynamicImage,
    ) -> Result<bool, String> {
        let contents = folder.join("Contents");
        let program_path = contents.join("MacOS").join(self.program);
        let mut changed = replace_file(&program_path, program)?;
        #[cfg(unix)]
        if changed {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&program_path, fs::Permissions::from_mode(0o755)).map_err(
                |error| format!("failed to make {} executable: {error}", program_path.display()),
            )?;
        }
        changed |= replace_file(&contents.join("Resources").join("AppIcon.icns"), &icns(icon)?)?;
        changed |= replace_file(&contents.join("Info.plist"), self.info_plist().as_bytes())?;
        Ok(changed)
    }

    fn info_plist(&self) -> String {
        // The oldest macOS that Rust's standard library supports. Without the
        // architecture, a Mac with Apple silicon takes a script for an Intel
        // program and offers to install Rosetta.
        let (architecture, minimum_system) = if cfg!(target_arch = "aarch64") {
            ("arm64", "11.0")
        } else {
            ("x86_64", "10.13")
        };
        let [name, program, identifier] =
            [self.name, self.program, self.identifier].map(crate::xml_escape);
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleExecutable</key>
  <string>{program}</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>{identifier}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>{name}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>0.1.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSArchitecturePriority</key>
  <array>
    <string>{architecture}</string>
  </array>
  <key>LSMinimumSystemVersion</key>
  <string>{minimum_system}</string>
  <key>NSCameraUsageDescription</key>
  <string>NeoLOVE games can request camera access for developer-defined gameplay features.</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>NeoLOVE games can request microphone access for developer-defined gameplay features.</string>
</dict>
</plist>
"#
        )
    }
}

/// Writes a new file and moves it into place. macOS remembers the signature of a
/// program that ran, and kills it if its file is written to instead.
fn replace_file(path: &Path, contents: &[u8]) -> Result<bool, String> {
    if fs::read(path).is_ok_and(|existing| existing == contents) {
        return Ok(false);
    }
    let failed = |error| format!("failed to write {}: {error}", path.display());
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(format!(".{}", std::process::id()));
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, contents).map_err(failed)?;
    fs::rename(&temporary, path).map_err(|error| {
        let _ = fs::remove_file(&temporary);
        failed(error)
    })?;
    Ok(true)
}

/// Apple's icon format: the same picture as PNG files of several sizes.
fn icns(icon: &DynamicImage) -> Result<Vec<u8>, String> {
    // ic11 and ic12 are 16 and 32 points on a high-resolution display.
    let sizes = [(b"ic11", 32), (b"ic12", 64), (b"ic07", 128), (b"ic08", 256), (b"ic09", 512)];
    let mut file = b"icns\0\0\0\0".to_vec();
    for (kind, size) in sizes {
        let mut png = Vec::new();
        DynamicImage::ImageRgba8(crate::desktop_icon::fit_square(icon, size))
            .write_to(&mut Cursor::new(&mut png), ImageOutputFormat::Png)
            .map_err(|error| format!("failed to create the app icon: {error}"))?;
        file.extend_from_slice(kind);
        file.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
        file.extend_from_slice(&png);
    }
    let length = file.len() as u32;
    file[4..8].copy_from_slice(&length.to_be_bytes());
    Ok(file)
}

/// The bundle that `program` is in, if any.
pub(crate) fn containing(program: &Path) -> Option<&Path> {
    let folder = program.parent()?;
    let contents = folder.parent()?;
    let app = contents.parent()?;
    (folder.ends_with("Contents/MacOS") && app.extension().is_some_and(|extension| extension == "app"))
        .then_some(app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundles_have_a_program_an_icon_and_a_description() {
        let root = std::env::temp_dir().join(format!("neolove-app-{}", uuid::Uuid::new_v4()));
        let folder = root.join("Cats & Dogs.app");
        let icon = image::load_from_memory(crate::desktop_icon::LOGO_PNG).unwrap();
        let app = App { name: "Cats & Dogs", program: "cats", identifier: "com.neolove.cats" };
        assert!(app.write(&folder, b"program", &icon).unwrap());
        assert!(!app.write(&folder, b"program", &icon).unwrap());
        assert!(app.write(&folder, b"new program", &icon).unwrap());

        let program = folder.join("Contents/MacOS/cats");
        assert_eq!(fs::read(&program).unwrap(), b"new program");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&program).unwrap().permissions().mode() & 0o777, 0o755);
        }
        assert_eq!(fs::read_dir(program.parent().unwrap()).unwrap().count(), 1);
        let plist = fs::read_to_string(folder.join("Contents/Info.plist")).unwrap();
        assert!(plist.contains("<string>Cats &amp; Dogs</string>"));
        assert!(plist.contains("<string>com.neolove.cats</string>"));

        let icon = fs::read(folder.join("Contents/Resources/AppIcon.icns")).unwrap();
        assert_eq!(&icon[..4], b"icns");
        let length = |at: usize| u32::from_be_bytes(icon[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(length(4), icon.len());
        let mut at = 8;
        for size in [32, 64, 128, 256, 512] {
            let end = at + length(at + 4);
            let picture = image::load_from_memory(&icon[at + 8..end]).unwrap();
            assert_eq!((picture.width(), picture.height()), (size, size));
            at = end;
        }
        assert_eq!(at, icon.len());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn programs_know_their_bundle() {
        assert_eq!(
            containing(Path::new("/games/Cats.app/Contents/MacOS/cats")),
            Some(Path::new("/games/Cats.app"))
        );
        assert_eq!(containing(Path::new("/games/cats/Contents/MacOS/cats")), None);
        assert_eq!(containing(Path::new("/games/cats")), None);
    }
}
