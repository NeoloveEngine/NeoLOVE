# Platform APIs and diagnostics

## Filesystem

`fs.stat(path)` returns `nil` for a missing path. Other I/O failures raise an error with the operation and path. Existing paths return `path`, `name`, `kind` (`file`, `directory`, or `symlink`), `isFile`, `isDir`, `isSymlink`, `size` (bytes), `readonly`, and `modified` (Unix seconds, or nil if unavailable). The same fields are present in `fs.walk` entries. Symlink metadata describes the link itself. Directory size is filesystem-specific, not a recursive total.

`fs.writeFile` and `fs.appendFile` accept arbitrary Lua string bytes, including NUL and invalid UTF-8. Use `fs.readBytes` for binary reads; `fs.readFile` remains a UTF-8 text operation. Relative reads prefer saved data and fall back to packaged resources; writes target `fs.getDataDirectory()`. Absolute paths are supported. These APIs do not sandbox desktop file access.

Recursive walks list symlinks without following them. Recursive copy rejects symlink sources and destinations resolving inside the source tree, including directory aliases. `fs.isWebasm()` and `fs.isWebAssembly()` now correctly return false on native Windows. Use those only to detect WebAssembly, not to infer microphone support or filesystem permissions.

## Microphone

Access is asynchronous and begins only when the game requests it. Use `microphone.isSupported()`, then `microphone.requestAccess(constraints, callback)`. Always inspect `result.ok`, `result.code`, and `result.error`. Call `stream:stop()` when capture is no longer needed; pending requests can be cancelled. Native Android capture remains unsupported.

Both `stream:readAudio(maxFrames)` and `stream:readAudioBytes(maxFrames)` return `peak` and `rms` in addition to format, frame count, channels, sample rate, and dropped sample count. These are linear amplitudes computed over all channels in the returned chunk. No buffered frames returns nil. Reads consume the buffer; do not call both expecting the same samples. `readAudioBytes` avoids allocating a Lua number table and supplies interleaved little-endian float32 PCM, not a WAV file. For dBFS use `20 * math.log10(math.max(chunk.rms, 0.000001))`.

Desktop capture requires an available input device. Browser capture requires HTTPS or localhost and permission. Check `stream:isActive()` and `stream:getLastError()` to handle disconnected devices. The `microphone-meter` sample demonstrates requesting, cancelling, polling, and stopping without recording anything to disk.

## Crash reports

Desktop fatal errors and Rust panic hooks write individual reports under the system temporary directory's `neolove-logs` folder. Set `NEOLOVE_LOG_DIR` to choose a persistent location. Reports include the engine version and Git revision, OS, architecture, whether Vulkan was compiled in, executable and working directory, and the diagnostic. Panic reports additionally include source location, thread, and a captured backtrace. Stripped release binaries may have limited backtrace symbols. A compiled Vulkan feature does not prove that a particular frame used Vulkan.

Lua external errors preserve their causal chain as well as callback context and traceback. Report writing is best effort; stderr and the error dialogs of Windows and Mac apps remain available. Reports can contain project paths and script-provided error text; review them before sharing. No upload occurs.

## Installation and updates

Installers build with the lockfile, install into a separate `bin` directory, register PATH/application shortcuts, and launch that copy. This keeps Cargo builds separate from the executable being updated. Rerun an installer to repair an installation. Close NeoLOVE before replacing an existing Windows installation.

`neolove update --restart` reopens the editor after installation; the editor's update action uses it. On Windows, the candidate is staged beside the installed executable before the updater exits. A helper retries replacement for up to two minutes and retains `neolove.previous.exe`. Consult `neolove.update.log` beside the executable for the result. Failed replacement leaves the staged candidate for diagnosis. Updates still require a clean source checkout and Rust build tools. Windows runtime validation must be performed on Windows.

The replacement uses [.NET File.Replace](https://learn.microsoft.com/en-us/dotnet/api/system.io.file.replace), with the candidate and backup on the destination volume.

## Samples

Under `/home/khakixd/Documents/apps/samples`:

- `lantern-post`: a 60-second signal-matching arcade game with a fixed entity pool.
- `tidal-locks`: a cross-toggle puzzle scrambled using legal moves from a solved board.
- `microphone-meter`: permission lifecycle, native audio meters, and disconnection handling.
- `filesystem-metadata`: binary round-trip and metadata queries.
- `empty-vulkan`: empty 2D project for measuring standalone export size.

Run a sample with `neolove run <directory>`. Desktop rendering uses Vulkan when built with that feature and the selected backend supports it. Web exports use the browser rendering path, not Vulkan.
