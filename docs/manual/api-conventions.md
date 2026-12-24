<!-- page: api-conventions | API Conventions -->
# API Conventions

Every language reaches the same engine API, so the reference describes each
function once. Gameplay samples follow the reader's language. Where a sample has
no version in that language yet, it is shown in Luau and labelled as such. The
translation is mechanical: see [One API, every language](programming-languages.md#one-api-every-language)
for calls and methods, and its value table for types.

Signatures use a compact type notation, shared by all languages. Functions, fields,
units, and semantics apply to every language unless a platform or language
restriction is stated. Language standard libraries (Luau's `table`/`coroutine`,
Python's modules, and so on) remain language-specific.

The notation is:

- `T?` means `T | nil`.
- `{ T }` is an array-like table.
- `{ [K]: V }` is a keyed table.
- `() -> (A, B)` returns multiple values.
- `...any` is a variable-length value pack.
- Method signatures include an explicit `self`. The receiver is bound for you:
  `entity:Method()` in Luau, `entity.Method()` in Python, C#, JavaScript, and
  TypeScript, and `invoke("Method", ...)` in Rust, C, and C++.

## Aliases

Aliases reference the same module or operation unless noted:

| Canonical | Alias |
| --- | --- |
| `input` | `userInput` |
| `commands` | `command` |
| `prefabs` | `prefab` |
| `tweening` | `tween` |
| `animation` | `animations` |
| `transform` | `transforms` |
| `postprocess` | `postProcess` |
| `physics2d` | `physics2D` |
| `physics3d` | `physics3D` |
| `environment3d` | `environment3D`, `skybox` |
| `microphone` | `media.microphone` |
| `microphone.listDevices` | `microphone.enumerateDevices` |
| `core.Panel` | `core.Frame` |
| `core.TextBox` | `core.TextLabel`, `core.RudimentaryTextLabel` |
| `core.NineSliceSprite2D` | `core["9SliceSprite2D"]` |
| `core.Rope2D` | `core.String2D` |

Many entity, connection, particle, animation-controller, spatial-audio, and
handle methods provide both `camelCase` and `PascalCase` spellings. Every alias
is shown in its type definition.

## Mutable tables

Entities, component instances, systems, app state, clips, prefab templates,
and most response records are engine tables, which every language reads and
writes as live objects. Unless a field is described
as derived/read-only, assignment takes effect on the next relevant update.
Handle userdata (`ImageHandle`, `SoundHandle`, `ShaderHandle`) expose methods
but not mutable table fields.

## Errors

Invalid argument types raise engine errors, surfaced as exceptions in Python, C#,
JavaScript, TypeScript, and C++, and as `Err` in Rust or a pending error in C. Synchronous filesystem, shader,
asset, scene, prefab, and animation loads also raise on failure. APIs which
represent expected operational failure return `false`, `nil`, or a result table
with `ok = false` as documented.

In the function-reference tables, **Parameters** names every argument other
than an implicit method `self`. **Returns** lists every normal result; `()`
means the call has no return value. Unless an entry explicitly says otherwise,
passing a value of the wrong type raises an argument error before the
operation starts. Canonical spellings head each entry and exact aliases are
listed in that same entry rather than documented as separate operations.
