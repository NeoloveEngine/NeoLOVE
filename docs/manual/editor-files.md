<!-- page: editor-files | Editor Files and Settings -->
# Editor Files and Settings

## Scene, prefab, and animation documents

New editor saves use compressed MessagePack documents with format headers:

- `.neoscene`: `NEOLSCN1` header;
- `.neoprefab`: `NEOLPFB1` header.

The loaders retain JSON compatibility for older or hand-authored files. A scene
stores `name`, RGBA `background`, `nearest_neighbor_scaling`, `antialiasing`,
and `entities`. Each entity stores its id, name, optional linked prefab source,
transform fields, optional parent id, active state, attached values, and
components.

`.neoanim` is JSON and uses the same `AnimationClip` shape documented in the
animation API.

At runtime, scene loading generates Luau from the document. It omits inactive
entities and every descendant of an inactive entity, creates parents before
children, requires each unique script component module once, and reuses each
unique image path. Core properties and Inspector values are assigned to new
component instances, and Attached Values are assigned directly to their entity
tables; entity/component references are resolved after their targets exist.
Scene background, image filtering, and anti-aliasing are written to `app`.

::: warning
Scene and prefab serialization is an editor interchange format, not a stable
gameplay API. Prefer editor operations, `ecs.loadScene`, and `prefabs.load`
over editing binary files directly.
:::

## Global editor configuration

`editor.json` is stored in the operating-system user config directory:

::: tabs
== Windows
`%APPDATA%\NeoLOVE\editor.json`

== macOS
`~/Library/Application Support/NeoLOVE/editor.json`

== Linux
`$XDG_CONFIG_HOME/neolove/editor.json`, or `~/.config/neolove/editor.json`
:::

An older project-local `editor.json` is read as a fallback. The global file
has these parts:

| Name | What it holds |
| --- | --- |
| `theme` | The theme in use. It is written from the settings, so change those instead. |
| `custom_themes` | Your own themes: a list of `{"name": …, "theme": …}`. |
| `custom_theme` | The one of your own themes that is in use, for older versions of NeoLOVE. |
| `recent_colors` | The colors that the color pickers offer again. |
| `layout` | Panels, snapping and view options. |
| `settings` | Everything else in the settings. |

`recent_projects.json` is stored beside the global config and contains the
Hub's at-most-12 recent project records. It is managed by the Hub/editor rather
than intended for manual editing.

### `settings` fields

| Field | Type | Default |
| --- | --- | --- |
| `theme_name` | preset id, or `custom` | `dark_plus` |
| `custom_theme_name` | string | empty |
| `theme_follow_system` | boolean | `false` |
| `theme_light`, `theme_dark` | theme | `light_plus`, `dark_plus` |
| `font_path` | string | empty, meaning built-in font |
| `show_tooltips` | boolean | `true` |
| `show_window_bounds` | boolean | `true` |
| `show_transform_hud` | boolean | `true` |
| `preview_lighting` | boolean | `true` |
| `autosave_before_run` | boolean | `true` |
| `autosave_before_build` | boolean | `true` |
| `mobile_emulator` | boolean | `false` |
| `mobile_orientation` | `portrait` or `landscape` | `portrait` |
| `mobile_wifi` | boolean | `true` |
| `mobile_cellular` | boolean | `false` |
| `mobile_low_power` | boolean | `false` |
| `viewport_camera_sensitivity` | number (`0.05..8`) | `1` |
| `viewport_camera_speed` | number (`0.1..1000`) | `10` |
| `viewport_camera_fov` | degrees (`20..140`) | `60` |
| `viewport_invert_mouse_look` | boolean | `false` |

With `theme_name` set to `custom`, `custom_theme_name` says which of your own
themes is used. With `theme_follow_system`, `theme_light` and `theme_dark` are
used instead of it. Each of those is a preset id, or `custom:` and the name of
one of your own themes, such as `custom:Sea`.

| Presets | |
| --- | --- |
| Dark | `dark_plus`, `graphite`, `slate`, `midnight`, `arctic`, `evergreen`, `rosewood`, `ember`, `gruvbox_dark`, `dracula`, `monokai`, `solarized_dark` |
| Light | `light_plus`, `paper`, `meadow`, `lilac`, `gruvbox_light`, `solarized_light` |
| High contrast | `contrast_dark`, `contrast_light` |

A theme that no longer exists is replaced by Dark+ or Light+.

### `layout` fields

| Field | Type | Default |
| --- | --- | --- |
| `left_w`, `right_w` | number | `240`, `330` |
| `hierarchy_side`, `inspector_side` | `Left` or `Right` | `Left`, `Right` |
| `left_split`, `right_split` | number | `0.5`, `0.5` |
| `snap` | boolean | `true` |
| `grid` | positive number | `32` |
| `show_grid` | boolean | `true` |
| `bin_h` | number | `170` |
| `hsv_picker` | boolean | `true` |
| `show_project`, `show_hierarchy`, `show_inspector` | boolean | `true` |
| `undock_hierarchy`, `undock_inspector`, `undock_project` | boolean | `false` |
| `view_tool` | `Move`, `Scale`, `Rotate`, or `Transform` | `Move` |

### Theme files

A `.neotheme` file is JSON with a `name`, a `corner_radius` from 0 to 11, and
`colors` as hex text. Colors that are left out are
taken from Dark+ or Light+. The same text can be copied and pasted in the settings.

```json
{
  "name": "Sunset",
  "colors": { "panel": "#2b2024", "accent": "#ff8800", "grid": "#ffffff12" }
}
```

### Theme fields

RGBA values are arrays `[r, g, b, a]`. Theme objects contain `panel`,
`panel_alt`, `toolbar`, `viewport_bg`, `border`, `text`, `text_dim`, `button`,
`button_hover`, `button_active`, `field`, `field_focus`, `accent`, `selection`,
`danger`, `splitter`, `splitter_hover`, `header`, and `grid`, plus numeric
`corner_radius`. Missing fields receive defaults.

Dark+ defaults are:

| Field | Default |
| --- | --- |
| `panel` | `[37,37,38,255]` |
| `panel_alt` | `[45,45,45,255]` |
| `toolbar` | `[60,60,60,255]` |
| `viewport_bg` | `[30,30,30,255]` |
| `border` | `[69,69,69,255]` |
| `text` | `[212,212,212,255]` |
| `text_dim` | `[166,166,166,255]` |
| `button` | `[14,99,156,255]` |
| `button_hover` | `[17,119,187,255]` |
| `button_active` | `[9,71,113,255]` |
| `field` | `[60,60,60,255]` |
| `field_focus` | `[45,45,45,255]` |
| `accent` | `[0,122,204,255]` |
| `selection` | `[255,199,89,255]` |
| `danger` | `[255,107,107,255]` |
| `splitter` | `[69,69,69,255]` |
| `splitter_hover` | `[0,122,204,255]` |
| `header` | `[51,51,51,255]` |
| `grid` | `[212,212,212,18]` |
| `corner_radius` | `4` |
