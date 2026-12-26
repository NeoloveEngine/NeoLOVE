<!-- page: recipe-save-load | Save and load progress -->
# Save and load progress

Persist a simple game score between launches using the project's writable data
directory. This example stores a versioned text record `1:score`. A production
save with arrays or nested records can use a serializer available in the
project's language; the same file API works for its resulting text.

Most games can use [saves](saves.md) instead, which stores whole tables and also
lasts in web builds. This page is for files with a format of your own.

## File format and behavior

- Version 1 starts with the literal prefix `1:`, followed by an unsigned decimal
  score from 0 to 1,000,000, using at most seven digits.
- The first launch uses score 0. Later launches load and validate the previous
  score. Invalid records are reported and preserved.
- The demo increments the score once per launch and writes it to a temporary
  file, then renames the temporary file to the final save path. The temporary
  and final paths are in the same directory.

Use `fs.dataPath` to explicitly resolve the writable data path so a packaged
resource with the same relative name is never mistaken for a player's save.
The file API creates missing parent directories.

## Example

Place the branch for your language in the project's entry script. Native projects
use `native/src/game.*` and keep the generated registration files.

::: tabs
== Luau

```luau
local path = fs.dataPath("saves/progress.txt")
local score = 0
if fs.isFile(path) then
    local digits = fs.readFile(path):match("^1:(%d+)$")
    local loaded = digits and tonumber(digits)
    if not loaded or #digits > 7 or loaded > 1000000 then
        print("Invalid save")
        return
    end
    score = loaded
end

score = math.min(score + 1, 1000000)
fs.writeFile(path .. ".tmp", "1:" .. tostring(score))
fs.rename(path .. ".tmp", path)
print("Score", score)
```

== Python

```python
from neolove import fs

path = fs.dataPath("saves/progress.txt")

def start():
    score = 0
    if fs.isFile(path):
        text = fs.readFile(path)
        digits = text[2:]
        if not text.startswith("1:") or len(digits) > 7 or not digits.isascii() or not digits.isdigit():
            print("Invalid save")
            return
        score = int(digits)
        if score > 1_000_000:
            print("Invalid save")
            return
    score = min(score + 1, 1_000_000)
    fs.writeFile(path + ".tmp", f"1:{score}")
    fs.rename(path + ".tmp", path)
    print("Score", score)

start()
```

== C#

```csharp
using System;
using System.Globalization;
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        string path = game.Fs.DataPath("saves/progress.txt");
        int score = 0;
        if (game.Fs.IsFile(path))
        {
            string text = game.Fs.ReadFile(path);
            if (text.Length > 9 || !text.StartsWith("1:", StringComparison.Ordinal) ||
                !int.TryParse(text.AsSpan(2), NumberStyles.None,
                    CultureInfo.InvariantCulture, out score) ||
                score > 1000000)
            {
                game.Print("Invalid save");
                return;
            }
        }
        score = Math.Min(score + 1, 1000000);
        game.Fs.WriteFile(path + ".tmp", "1:" + score.ToString(CultureInfo.InvariantCulture));
        game.Fs.Rename(path + ".tmp", path);
        game.Print("Score", score);
    }
}
```

== JavaScript

```javascript
const path = fs.dataPath("saves/progress.txt");
function start() {
    let score = 0;
    if (fs.isFile(path)) {
        const text = fs.readFile(path);
        const digits = text.slice(2);
        if (!text.startsWith("1:") || digits.length === 0 || digits.length > 7 || /[^0-9]/.test(digits)) {
            print("Invalid save");
            return;
        }
        score = Number(digits);
        if (!Number.isSafeInteger(score) || score > 1000000) {
            print("Invalid save");
            return;
        }
    }
    score = Math.min(score + 1, 1000000);
    fs.writeFile(path + ".tmp", `1:${score}`);
    fs.rename(path + ".tmp", path);
    print("Score", score);
}
start();
```

== TypeScript

```typescript
const path = fs.dataPath("saves/progress.txt");
function start(): void {
    let score = 0;
    if (fs.isFile(path)) {
        const text = fs.readFile(path);
        const digits = text.slice(2);
        if (!text.startsWith("1:") || digits.length === 0 || digits.length > 7 || /[^0-9]/.test(digits)) {
            print("Invalid save");
            return;
        }
        score = Number(digits);
        if (!Number.isSafeInteger(score) || score > 1000000) {
            print("Invalid save");
            return;
        }
    }
    score = Math.min(score + 1, 1000000);
    fs.writeFile(path + ".tmp", `1:${score}`);
    fs.rename(path + ".tmp", path);
    print("Score", score);
}
start();
```

== Rust

```rust
use neolove::{api::fs, Result};

pub fn start() -> Result<()> {
    let storage = fs()?;
    let path = storage.data_path("saves/progress.txt")?;
    let mut score = 0u32;
    if storage.is_file(&path)? {
        let text = storage.read_file(&path)?;
        let value = text.strip_prefix("1:")
            .filter(|digits| !digits.is_empty() && digits.len() <= 7 && digits.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|digits| digits.parse::<u32>().ok())
            .filter(|value| *value <= 1_000_000);
        let Some(loaded) = value else {
            neolove::print("Invalid save");
            return Ok(());
        };
        score = loaded;
    }
    score = (score + 1).min(1_000_000);
    let temporary = format!("{path}.tmp");
    storage.write_file(&temporary, &format!("1:{score}"))?;
    storage.rename(&temporary, &path)?;
    neolove::print(format!("Score {score}"));
    Ok(())
}
```

== C

```c
#include "neolove_api.h"
#include <stdio.h>
#include <string.h>

void game_start(void *user) {
    (void)user;
    NeoApiFsModule storage = neo_api_fs();
    const char *path = neo_api_fs_module_data_path(storage, "saves/progress.txt");
    int score = 0;
    if (neo_api_fs_module_is_file(storage, path)) {
        NeoValue argument[] = {neo_string(path)};
        NeoValue raw = neo_invoke(storage.raw, "readFile", argument, 1);
        const char *text = neo_to_string(raw);
        size_t length = neo_len(raw);
        if (!text || length < 3 || length > 9 || strlen(text) != length || strncmp(text, "1:", 2) != 0) {
            neo_print("Invalid save");
            return;
        }
        for (const char *p = text + 2; *p; ++p) {
            if (*p < '0' || *p > '9' || score > 100000) {
                neo_print("Invalid save");
                return;
            }
            score = score * 10 + (*p - '0');
        }
        if (score > 1000000) {
            neo_print("Invalid save");
            return;
        }
    }
    if (score < 1000000) ++score;
    char message[32];
    snprintf(message, sizeof(message), "1:%d", score);
    const char *temporary = neo_api_fs_module_data_path(storage, "saves/progress.txt.tmp");
    neo_api_fs_module_write_file(storage, temporary, message);
    neo_api_fs_module_rename(storage, temporary, path);
    snprintf(message, sizeof(message), "Score %d", score);
    neo_print(message);
}
```

== C++

```cpp
#include "neolove_api.hpp"
#include <charconv>
#include <algorithm>
using namespace neo::api;

extern "C" void game_start(void *) {
    auto storage = fs();
    auto path = storage.data_path("saves/progress.txt");
    int score = 0;
    if (storage.is_file(path)) {
        auto text = storage.read_file(path);
        if (text.size() <= 2 || text.size() > 9 || text.compare(0, 2, "1:") != 0) {
            neo::print("Invalid save");
            return;
        }
        auto digits = text.substr(2);
        auto result = std::from_chars(digits.data(), digits.data() + digits.size(), score);
        if (result.ec != std::errc{} || result.ptr != digits.data() + digits.size()
            || score < 0 || score > 1000000 || digits.front() == '-') {
            neo::print("Invalid save");
            return;
        }
    }
    score = std::min(score + 1, 1000000);
    auto temporary = path + ".tmp";
    storage.write_file(temporary, "1:" + std::to_string(score));
    storage.rename(temporary, path);
    neo::print("Score " + std::to_string(score));
}
```
:::

## Edge cases

- Missing save files start at zero. An invalid version, malformed number or score
  outside the range is preserved and reported.
- File reads, writes and renames can raise I/O errors. Catch these at the point
  where gameplay initiates a save or load so the player can see a meaningful
  failure. A failed save should leave the in-memory game state available for retry.
- The temp-file approach reduces the chance of replacing a complete save with
  partially written data. Rename behavior and durability after power loss depend
  on the platform/filesystem. If a temp file remains after interruption, validate
  it before recovering it. Never blindly delete a valid previous save.
- Save paths should be fixed or generated from validated slot identifiers.
  Concurrent writers need synchronization or distinct slot paths.
- Do not assume packaged resource files are writable. The data directory
  differs between desktop, mobile and browser targets.
- Real save formats should have a version, explicit validation and migration for
  old versions. Avoid executing arbitrary save-file content as code.

See [File System API](filesystem.md) for path resolution, file metadata, copy,
rename and error behavior.
