<!-- page: mcp | MCP Server -->
# NeoLOVE MCP server

Run the desktop engine as a local stdio MCP server:

```sh
neolove mcp --project /absolute/path/to/project
```

To register it with Codex:

```sh
codex mcp add neolove -- /absolute/path/to/neolove mcp --project /absolute/path/to/project
```

A generic MCP client configuration is:

```json
{
  "mcpServers": {
    "neolove": {
      "command": "/absolute/path/to/neolove",
      "args": ["mcp", "--project", "/absolute/path/to/project"]
    }
  }
}
```

The server supports legacy MCP initialization and the 2026-07-28 per-request
metadata protocol. It writes only JSON-RPC messages to stdout. No separate
Python/Node MCP package or network listener is needed.

## Tools

| Tool | Purpose |
| --- | --- |
| `project_info`, `list_files`, `list_scenes` | Inspect the project and its files |
| `read_file`, `write_file` | Read/edit scripts, configuration, and project docs |
| `read_scene`, `create_scene`, `edit_scene` | Read/create/edit native scenes |
| `component_schema` | Discover core components and their typed defaults |
| `read_prefab`, `create_prefab`, `instantiate_prefab` | Work with native prefabs and linked instances |
| `import_asset` | Import local files or complete asset directories |
| `take_screenshot` | Return an engine-rendered PNG and entity snapshot |
| `run_test` | Games: run headless with simulated input, then check entities and logs |
| `read_form`, `edit_form`, `add_event_handler` | Native apps: read/edit forms and add script event handlers |
| `run_native_test` | Native apps: run headless with the real toolkit, click/type/select, check controls |
| `read_docs`, `search_docs` | Read/search the bundled engine manual and API definitions |

Paths are relative to the configured project. An optional `project` argument on
any tool selects a subproject beneath that root, making one connection useful
for a workspace containing multiple games. Asset import sources are absolute
local paths. Destination paths stay inside the selected project.

Edits target saved project files. Open editors automatically detect scene, prefab,
and asset changes, including inactive tabs, and refresh previews without a manual
reload. Independent scene edits merge; unsaved editor values win conflicts.
Material and animation drafts stay intact while you edit them. Scene and prefab
tools use the editor's native binary formats and preserve typed data.
Existing files require their current revision before replacement.

## Scene editing

Read a scene with `read_scene`, then pass its `revision` to `edit_scene`:

```json
{
  "scene": "scene.neoscene",
  "expected_revision": "REVISION_FROM_READ_SCENE",
  "operations": [
    {"op": "create_entity", "name": "Player", "alias": "player", "fields": {"x": 40, "y": 60, "size_x": 32, "size_y": 32}},
    {"op": "add_component", "entity": "player", "core": "Rect2D", "properties": {"color": [220, 60, 40, 255]}}
  ]
}
```

A batch commits atomically. A failed operation, invalid hierarchy, or stale
revision leaves the file unchanged. Entities may be identified by numeric ID,
a unique name, or an alias created earlier in the same batch. Component indices
are zero-based. Supported operations are `create_entity`, `set_entity`,
`reparent`, `delete_entity`, `add_component`, `set_component`, and
`remove_component`. Deletion includes descendants by default.

`component_schema` returns authoritative property names, types and enum values.
Supply natural JSON values for core properties. For script components, use
`script` instead of `core`; inspector variables use native scene data such as
`{"name":"speed","value":{"type":"Number","value":10}}`.

## Testing

Both test tools run headless and make no sound: the engine never opens an audio
device in MCP workers. You can force this anywhere with `NEOLOVE_MUTE=1`. Each
tool returns a one-line `PASSED`/`FAILED` summary, then any failures, then the
full JSON result. Start with `project_info`; its `workflow` field lists the
suggested steps for the project's kind.

`run_test` runs a game's code for `frames` frames (default 60) at a fixed `dt`.
`inputs` simulates the keyboard and mouse on given frames. `key_press` and
`click` hold for one frame. Key names are the ones scripts use. `expect` is
checked after the last frame:

```json
{
  "frames": 90,
  "inputs": [
    {"frame": 0, "action": "key_down", "key": "right"},
    {"frame": 30, "action": "key_up", "key": "right"},
    {"frame": 31, "action": "key_press", "key": "space"},
    {"frame": 40, "action": "click", "x": 480, "y": 270}
  ],
  "expect": [
    {"entity": "Player", "field": "x", "greater_than": 150},
    {"entity": "Player", "field": "score", "equals": 1},
    {"entity": "Coin", "exists": false},
    {"log_contains": "Level complete"},
    {"log_absent": "nil"}
  ]
}
```

`field` is `x`, `y`, `rotation`, `scale`, `enabled`, a public field the script
set on the entity, or `Component.field`. Operators are `equals` (with optional
`tolerance`), `not_equals`, `greater_than`, `less_than`, `at_least`, `at_most`,
`contains` and `exists`. Script errors fail the test unless `allow_errors` is
true. A runtime error stops the run and reports its frame. `screenshot: true`
adds the last frame as an image, and `include_entities: true` adds the full
entity snapshot.

`run_native_test` starts a Native app with the real OS toolkit. On Linux it
renders offscreen, so no window appears. It performs `steps` like a user:

```json
{
  "steps": [
    {"action": "type", "control": "nameBox", "text": "Ada"},
    {"action": "click", "control": "helloButton"},
    {"action": "expect", "control": "output", "equals": "Hello, Ada!"},
    {"action": "select", "control": "comboBox1", "item": "Large"},
    {"action": "set", "control": "slider1", "property": "value", "value": 40},
    {"action": "wait", "seconds": 0.5},
    {"action": "expect", "control": "status", "contains": "done", "within": 5},
    {"action": "expect_message", "contains": "Saved"}
  ]
}
```

`type`, `select` and `set` raise the same `change` (and, for check boxes and
radio buttons, `click`) events a user would. Disabled controls refuse actions,
just as they would for a user. `expect` reads any `forms.get` property; the
default is `text`. `within` keeps retrying, which suits timers and HTTP
callbacks. Message boxes are recorded instead of shown, so `expect_message` can
check them. File, folder, confirm and color dialogs are not shown either: an
`answer` step queues the reply for the next one (`{"action": "answer",
"value": "assets/cat.png"}`; `true`/`false` for `forms.confirm`, `null` to
cancel), and `expect_dialog` checks that one appeared (by kind, such as
`saveFile`, or title). `click` on an Image or Canvas takes `x`/`y`, `drag`
draws on a Canvas, and `open`/`close` show and close dialog forms. The result includes every control's final values, `print` output
and script errors. If the app calls `forms.quit()`, the remaining steps are
reported as not run.

## Native apps

In Native projects (`project_info` reports `"kind": "native"`), `read_form`
returns `forms/main.form.json` with a revision. `edit_form` applies an atomic
batch of `set_form`, `add_control`, `set_control` and `remove_control`
operations and validates the result. `add_event_handler` adds a handler in the
project's language, exactly like double-clicking a control in the designer.
`take_screenshot` captures the form drawn by the host's real toolkit.

## Screenshots and docs

`take_screenshot` defaults to a saved-scene preview with gameplay and physics
paused. Supply `mode: "game"` to execute the project's entry point, or a chosen
scene, for a requested number of frames. It runs in a separate engine process
and returns PNG image content, dimensions, logs and live entity snapshots.
Software rendering supports 2D/3D without a window server. GPU-only canvas
features require their native renderer and are not available in this capture
backend. Timeout/cancellation stops the capture worker. Optional `output` saves
a new `.png` inside the project.

`read_docs` with no page lists the bundled manual. Select a page and line range,
or use `search_docs` for matching excerpts. API pages are `api/luau`,
`api/python`, `api/csharp`, and `api/typescript`. MCP resources expose the same
manual under `neolove://docs/...`, project information at `neolove://project`,
and native documents as JSON through `neolove://scene/{path}` and
`neolove://prefab/{path}`.
