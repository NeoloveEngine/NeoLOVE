<!-- page: commands | Commands API -->
# Commands API

Globals: `commands`, `command` (same table)

**Shared API contract (Luau type notation):**

```luau
export type CommandRunResult = {
    ok: boolean,
    statusCode: number,
    status_code: number,
    stdout: string,
    stderr: string,
    error: string?,
}

export type CommandDetachedResult = {
    ok: boolean,
    pid: number,
    error: string?,
}

export type CommandsModule = {
    run: (command: string, args: { string }?, cwd: string?) -> CommandRunResult,
    runDetached: (command: string, args: { string }?, cwd: string?) -> CommandDetachedResult,
}
```

| Function | Parameters | Returns | Behavior, outputs, and edge cases |
| --- | --- | --- | --- |
| `commands.run(command, args?, cwd?)` | Executable name/path; optional array of literal argument strings; optional working directory. | `CommandRunResult`: `ok` is true only for exit code `0`; `statusCode`/`status_code` are the exit status; captured `stdout` and `stderr`; `error` is a launch/wait diagnostic or `nil`. | Waits synchronously. A nonzero child exit is a completed result with `ok = false` but normally no launch `error`. Launch failure/no exit code uses status `-1`. Empty command returns an error record. Output is decoded to strings by the platform process layer. |
| `commands.runDetached(command, args?, cwd?)` | Same executable/argument/cwd contract. | `CommandDetachedResult`: `ok`, spawned `pid` (`0` on failure), and optional `error`. | Returns after spawn with stdio disconnected and does not report the later exit status. Empty command returns an error record. The process can outlive the game. |

`cwd` defaults to the project root. Relative values resolve beneath it;
normalized values which escape the project raise an error. The command is
executed directly, not through a shell, so pass arguments as separate strings.

Web builds expose the same functions but always return `ok = false` with
`"commands are not available in web builds"`. Their shared unsupported record
also includes `statusCode = status_code = -1`, `pid = 0`, and empty
`stdout`/`stderr`, regardless of which function was called.

In C and C++, `<stdio.h>` may define `stdout` and `stderr` as macros, which hides
the members with those names on Windows. `result.stdout_` and `result.stderr_` in
C, and `result.stdout_()` and `result.stderr_()` in C++, work on every platform.

::: tabs
== Luau
```luau
local result = commands.run("git", { "rev-parse", "--short", "HEAD" })
if result.ok then
    print("revision", result.stdout)
else
    print("git failed", result.statusCode, result.error or result.stderr)
end
```

== Python
```python
import math
import neolove as neo
from neolove import *

result = commands.run("git", ["rev-parse", "--short", "HEAD"])
if bool(result.ok):
    print("revision", result.stdout)

else:
    print("git failed", result.statusCode, (result.error or result.stderr))
```

== C#
```csharp
dynamic result = commands.run("git", new object[] { "rev-parse", "--short", "HEAD" });
if (Engine.Truth(result.ok)) {
    print("revision", result.stdout);
}
else {
    print("git failed", result.statusCode, (Engine.Truth(result.error) ? result.error : result.stderr));
}
```

== JavaScript
```javascript
let result = commands.run("git", ["rev-parse", "--short", "HEAD"]);
if (neolove.truth(result.ok)) {
    print("revision", result.stdout);
}
else {
    print("git failed", result.statusCode, (neolove.truth(result.error) ? result.error : result.stderr));
}
```

== TypeScript
```typescript
let result = commands.run("git", ["rev-parse", "--short", "HEAD"]);
if (neolove.truth(result.ok)) {
    print("revision", result.stdout);
}
else {
    print("git failed", result.statusCode, (neolove.truth(result.error) ? result.error : result.stderr));
}
```
:::
