<!-- page: filesystem | File System API -->
# File System API

Global: `fs`

**Shared API contract (Luau type notation):**

```luau
export type FsWalkEntry = {
    path: string,
    name: string,
    kind: "file" | "directory" | "symlink",
    isSymlink: boolean,
    size: number,
    readonly: boolean,
    modified: number?,
    isFile: boolean,
    isDir: boolean,
    is_file: boolean,
    is_dir: boolean,
}

export type FsModule = {
    stat: (path: string) -> FsWalkEntry?,
    isWebasm: () -> boolean,
    isWebAssembly: () -> boolean,
    isMobile: () -> boolean,
    isAndroid: () -> boolean,
    openFilePicker: () -> string?,
    openFolderPicker: () -> string?,
    getDataDirectory: () -> string,
    dataPath: (path: string) -> string,
    readFile: (path: string) -> string,
    readBytes: (path: string) -> string,
    writeFile: (path: string, content: string) -> (),
    appendFile: (path: string, content: string) -> (),
    exists: (path: string) -> boolean,
    isFile: (path: string) -> boolean,
    isDir: (path: string) -> boolean,
    createDir: (path: string) -> (),
    walk: (path: string?, recursive: boolean?) -> { FsWalkEntry },
    rename: (from: string, to: string) -> (),
    copy: (from: string, to: string) -> (),
    removeFile: (path: string) -> boolean,
}
```

## Complete function reference

| Canonical function | Parameters | Returns | Result, path behavior, and edge cases |
| --- | --- | --- | --- |
| `isWebasm()` (`isWebAssembly` alias) | None. | `boolean`. | `true` only in the Emscripten browser target; mobile emulation does not affect it. |
| `isMobile()` | None. | `boolean`. | `true` on native Android/iOS and while desktop mobile emulation is active. |
| `isAndroid()` | None. | `boolean`. | `true` only on Android; Android-like emulation still returns `false`. |
| `openFilePicker()` | None. | Selected native path string, or `nil`. | Returns `nil` on cancel, picker failure/unavailability, web, and Android. It does not copy the selected file into the project/data root. |
| `openFolderPicker()` | None. | Selected native directory string, or `nil`. | Same cancellation/platform behavior as the file picker. |
| `getDataDirectory()` | None. | Absolute/default writable-root string. | The directory may not exist until the first write. The exact location is platform/build dependent. |
| `dataPath(path)` | Relative or absolute path string. | Resolved writable-path string. | Relative paths are joined to the data root; absolute paths stay absolute under normal platform rules. This resolves only—it does not create or validate the target. |
| `readFile(path)` | Read path. | UTF-8 text string. | Searches writable data before packaged resources. Missing files, directories, invalid UTF-8, and I/O failures raise. Use `readBytes` for arbitrary data. |
| `readBytes(path)` | Read path. | Byte-preserving Luau string. | Uses the same resolution order as `readFile`; missing/unreadable paths raise. Embedded NUL bytes are retained. |
| `writeFile(path, content)` | Writable destination and replacement string bytes. | `()` | Replaces/creates a file and creates parent directories. Relative destinations use data, never overwrite packaged resources. Permission/I/O failures raise. |
| `appendFile(path, content)` | Writable destination and bytes to append. | `()` | Creates the file/parents if absent; an empty string is a valid no-content append. I/O failures raise. |
| `stat(path)` | Read path. | `FsWalkEntry?`. | Returns metadata (including byte size, modification Unix timestamp, and symlink status), or nil for missing paths. Other I/O failures raise. |
| `exists(path)` | Read path. | `boolean`. | Tests data/resource resolution and returns `false` for missing/unresolvable targets rather than raising for ordinary absence. Either files or directories count. |
| `isFile(path)` | Read path. | `boolean`. | `true` only for a resolved regular file; missing paths/directories return `false`. |
| `isDir(path)` | Read path. | `boolean`. | `true` only for a resolved directory; missing paths/files return `false`. |
| `createDir(path)` | Writable directory path. | `()` | Recursively creates parents and succeeds when the directory already exists; a conflicting file or I/O failure raises. |
| `walk(path?, recursive?)` | Optional starting path (default data root) and optional recursion flag (default `true`). | Array of `FsWalkEntry` records. | Returns sorted entries for the resolved directory. A file or symlink start returns one entry; a nonexistent start returns an empty array. Unreadable paths raise. Lists symlinks without following them recursively. |
| `rename(from, to)` | Two writable paths. | `()` | Renames and creates destination parents. Source absence, cross-device restrictions, destination conflicts, and I/O errors raise. Packaged-only resources cannot be renamed. |
| `copy(from, to)` | Read-resolved source and writable destination. | `()` | Copies one file or a directory tree and creates destination parents. It does not mutate the source. Missing source/conflicts/I/O errors raise. |
| `removeFile(path)` | Writable file path. | `true` if removed; `false` if absent. | Does not remove directories or packaged resources. Other failures, including a directory at the path, raise. |

Pickers return `nil` on web and Android. `removeFile` does not remove
directories. I/O errors otherwise raise with the operation and resolved path.

::: tabs
== Luau
```luau
fs.createDir("saves")
fs.writeFile("saves/slot1.json", "{\"level\":3}")
if fs.isFile("saves/slot1.json") then
    local bytes = fs.readBytes("saves/slot1.json")
    fs.copy("saves/slot1.json", "saves/slot1.backup.json")
    print(#bytes)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

fs.createDir("saves")
fs.writeFile("saves/slot1.json", "{\"level\":3}")
if bool(fs.isFile("saves/slot1.json")):
    bytes = fs.readBytes("saves/slot1.json")
    fs.copy("saves/slot1.json", "saves/slot1.backup.json")
    print(len(bytes))
```

== C#
```csharp
fs.createDir("saves");
fs.writeFile("saves/slot1.json", "{\"level\":3}");
if (Engine.Truth(fs.isFile("saves/slot1.json"))) {
    dynamic bytes = fs.readBytes("saves/slot1.json");
    fs.copy("saves/slot1.json", "saves/slot1.backup.json");
    print(Engine.Length(bytes));
}
```

== JavaScript
```javascript
fs.createDir("saves");
fs.writeFile("saves/slot1.json", "{\"level\":3}");
if (neolove.truth(fs.isFile("saves/slot1.json"))) {
    let bytes = fs.readBytes("saves/slot1.json");
    fs.copy("saves/slot1.json", "saves/slot1.backup.json");
    print(neolove.length(bytes));
}
```

== TypeScript
```typescript
fs.createDir("saves");
fs.writeFile("saves/slot1.json", "{\"level\":3}");
if (neolove.truth(fs.isFile("saves/slot1.json"))) {
    let bytes = fs.readBytes("saves/slot1.json");
    fs.copy("saves/slot1.json", "saves/slot1.backup.json");
    print(neolove.length(bytes));
}
```
:::
