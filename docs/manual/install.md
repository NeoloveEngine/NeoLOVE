<!-- page: install | Installation -->
# Installation

## Requirements

- A current stable Rust toolchain for manual builds.
- Linux: ALSA development files, `pkg-config`, Clang/libclang, and Linux V4L2
  headers. These cover native audio plus microphone/camera capture.
- macOS: the Xcode Command Line Tools (`xcode-select --install`). A Mac draws with
  the GPU through MoltenVK, which `brew install molten-vk` installs.
- Vulkan is optional. Without a Vulkan driver, NeoLOVE uses its software renderer.

On Debian or Ubuntu:

```sh
sudo apt-get install pkg-config libasound2-dev clang libclang-dev linux-libc-dev
```

## Automated installers

::: tabs
== Linux and macOS
```sh
./install.sh
```

Set `NEOLOVE_VULKAN=1` to force Vulkan or `NEOLOVE_VULKAN=0` to force the
software renderer.

== Windows PowerShell
```powershell
.\install.ps1
```

Pass `-Vulkan On` or `-Vulkan Off` to override automatic Vulkan detection. The
installer also installs the Visual Studio 2022 Desktop C++ workload.
:::

The installers provision Git, Rust, native dependencies, and NeoLOVE in a
user-local application-data directory. They are safe to re-run. Existing clean
installations are updated, interrupted staging directories are cleaned up, and
a recognizable incomplete checkout is preserved as a timestamped backup before
a new clone replaces it.

## Manual installation

```sh
git clone https://github.com/NeoloveEngine/NeoLOVE.git
cd NeoLOVE
cargo install --path .
neolove --version
```

The default build includes the Vulkan presenter and renders on the GPU. The
software renderer supports the same portable 2D and 3D fragment shaders and takes
over if Vulkan initialization fails.
`--no-default-features --features everything` builds a CPU-only engine, which is
much slower in 3D and prints a warning when a game starts.

## Release profiles

```sh
cargo build --release
cargo build --release --no-default-features --features everything   # CPU-only, no Vulkan
```

Release builds use speed optimization (opt-level 3), stripped symbols, and
unwind-enabled panic handling so runtime failures can become actionable dialogs
instead of unexplained process aborts. They are incremental: after a change to
the engine, only the parts it touches are compiled again, which takes seconds.

The engine in an [exported game](builds.md#build-times) is built with fat LTO and
one codegen unit on top of that, which makes it smaller and a little faster.
