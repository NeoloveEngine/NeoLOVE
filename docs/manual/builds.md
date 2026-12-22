<!-- page: builds | Packaging and Builds -->
# Packaging and Builds

## Desktop

Desktop export first builds a compact packaged runtime and appends a compressed
copy of the project. The complete native image is then Deflate-compressed inside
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

Cross-building Windows from Linux requires the
`x86_64-pc-windows-gnu` Rust target and MinGW-w64. The MinGW C/C++ runtimes are
linked statically. Cross-building Linux from Windows requires a Linux GNU cross
linker.

## WebAssembly

`neolove build --webasm` writes:

- the browser bundle under `dist/webasm/`; and
- `dist/<project-name>-webasm.zip`, ready for itch.io upload.

Serve the bundle through `http://` or `https://`; browsers do not reliably load
the Emscripten files from `file://`. Browser CORS, autoplay, filesystem, and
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
| Images | PNG, JPEG, GIF, BMP, TGA, TIFF, PNM, WebP, HDR, DDS | Decoded by the engine image path. |
| Audio | WAV, MP3, OGG/Vorbis, FLAC | Browser decoding additionally permits common AAC/M4A and AIFF files. |
| Fonts | TTF and OTF project files, plus built-in Open Sans | Web fonts are loaded through the browser `FontFace` path. |
| Shaders | GLSL fragment source | Portable 2D shaders work with software, Vulkan, and web exports. Custom mesh shaders use Vulkan or WebGL. |
