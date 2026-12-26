<!-- page: builds | Packaging and Builds -->
# Packaging and Builds

## Desktop

Desktop export first builds a compact packaged runtime and appends a compressed
copy of the project. The complete native image is then LZMA-compressed inside
a small launcher. On first launch it is atomically cached in the operating
system's user cache directory; later launches reuse the cache. Project resources
use a separate temporary resource directory and writes still use `<game>_data`
beside the distributed executable. A project marked `kind = "2d"` omits 3D
component and material registration from its specialized runtime; change the
kind to `3d` before building a project that consumes those APIs.

The output is `dist/<project-output-name>` on Unix-like targets and
`dist/<project-output-name>.exe` on Windows. Exported Windows executables use
the GUI subsystem and do not open a separate console; fatal errors are shown in
a native dialog.

On a Mac, `dist/<project-output-name>.app` is written as well. It contains the same
game with the project's icon, and is the one to open in Finder, which runs a bare
executable in the Terminal. The app shows fatal errors in a dialog and keeps
`<game>_data` in `~/Library/Application Support`, because macOS can run a downloaded
app from a read-only copy. An app runs on Macs with the same kind of processor as
the one that built it.

Exported apps are not signed by a registered developer, so macOS blocks them once
they were downloaded. A player can allow one with
`xattr -dr com.apple.quarantine <name>.app`. A Mac without
[MoltenVK](install.md#requirements) draws on the CPU, unless the app brings it along:
copy `libMoltenVK.dylib` to `Contents/Frameworks` in the app, or to a folder `vulkan`
next to a bare executable, and include MoltenVK's license.

Cross-building Windows from Linux requires the
`x86_64-pc-windows-gnu` Rust target and MinGW-w64. The MinGW C/C++ runtimes are
linked statically. Cross-building Linux from Windows requires a Linux GNU cross
linker. The same applies on a Mac, where Homebrew has `mingw-w64`.

## Smaller games

An exported game contains the engine, but only the parts of it that the project
uses. The exporter reads the project's files to find out, and prints its choice:

```text
Optional engine parts in this game: jpeg, vorbis
```

| Part | Included when the project |
| --- | --- |
| `net` | mentions `http`, `https`, `websocket`, `servers`, `updater` or `steam` in code |
| `capture` | mentions `media` or `microphone` |
| `dialogs` | mentions `fs.pickFile` or `fs.pickFolder` |
| `shader-compiler` | has a shader file, or mentions shaders |
| `scripting` | uses a language other than Luau, or `native/` code |
| `native-ui` | has the kind `native` |
| `jpeg`, `gif`, `bmp`, `tga`, `tiff`, `pnm`, `webp`, `hdr`, `exr`, `dds`, `ico` | contains an image in that format |
| `mp3`, `flac`, `vorbis` | contains a sound in that format |

PNG and WAV always work. `net` and `dialogs` bring in every format, because
downloaded and picked files can have any. Code that makes up names as it runs,
such as `loadstring` or `_G[name]`, brings in everything.

To add a part that the exporter can't know about, for example because players
add their own JPEG files to a folder, name it in `neolove.toml`:

```toml
[build]
include = ["jpeg"] # or ["everything"]
```

Using a part that was left out is an error that names the part to add.

To keep a game small, remove the files it doesn't use, and avoid having a single
file in a format that nothing else uses.

## Build times

The first export for a target compiles the engine with full optimization, which
takes minutes. The result is kept in `target/` in the engine's folder, so later
exports only package the game and take seconds. The engine is compiled again
when:

- the engine itself changes, for example after an update;
- the game needs a different set of [optional parts](#smaller-games), or has
  another `kind`. Sets that were built before are kept, too;
- `native/` code changes in a web export, which contains it, or a web export of
  another game with different `native/` code came in between.

## WebAssembly

`neolove build --webasm` writes:

- the browser bundle under `dist/webasm/`; and
- `dist/<project-name>-webasm.zip`, ready for itch.io upload.

The first web build may install the Emscripten Rust target and a toolchain under
`~/.neolove/toolchains/emsdk`.

Serve the bundle through `http://` or `https://`; browsers do not reliably load
the Emscripten files from `file://`. To test it, run `python3 -m http.server 8000`
in `dist/webasm` and open `http://localhost:8000`. Browser CORS, autoplay, filesystem, and
process restrictions apply.

## Android

`neolove build --android` writes
`dist/<project-name>-android-arm64.apk`. The APK targets API 35, uses minimum
SDK 24, and contains the arm64-v8a runtime plus the compressed project payload.
The first build may install a local JDK, Android SDK/build-tools 35.0.0, NDK
27.2.12479018, and the `aarch64-linux-android` Rust target beneath
`~/.neolove/toolchains/`.

## iOS Simulator

`neolove build --ios` writes
`dist/<project-name>-ios-simulator.app`. It is available only on macOS with
Xcode and targets the simulator, not a signed physical device or App Store
archive.

## Embedded asset formats

| Kind | Native support | Web notes |
| --- | --- | --- |
| Images | PNG, JPEG, GIF, BMP, TGA, TIFF, PNM, WebP, HDR, OpenEXR, DDS | Decoded by the engine image path. |
| Audio | WAV, MP3, OGG/Vorbis, FLAC | Browser decoding additionally permits common AAC/M4A and AIFF files. |
| Fonts | TTF and OTF project files, plus built-in Open Sans | Web fonts are loaded through the browser `FontFace` path. |
| Shaders | GLSL fragment source | Portable 2D shaders work with software, Vulkan, and web exports. Custom mesh shaders use Vulkan or WebGL. |
