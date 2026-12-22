<!-- page: text | Text Components -->
# Text Components

## Shared text style

**Shared API contract (Luau type notation):**

```luau
export type TextScaleMode = "none" | "fit" | "fit_width" | "fit_height"
export type TextAlignX = "left" | "center" | "right"
export type TextAlignY = "top" | "center" | "bottom"
export type TextWrapMode = "none" | "word" | "char"
export type TextBoundsMode = "content" | "entity" | "box" | "bounds"

export type TextFontOptions = {
    path: string?,
    file: string?,
    source: string?,
    builtin: string?,
    name: string?,
}
export type TextFont = string | TextFontOptions

export type UiTextStyle = {
    scale: number,
    min_scale: number,
    align_x: TextAlignX,
    align_y: TextAlignY,
    text_scale: TextScaleMode,
    wrap: TextWrapMode | boolean,
    padding: number,
    padding_x: number,
    padding_y: number,
    line_spacing: number,
    letter_spacing: number,
    tab_size: number,
    tab_width: number?,
    font: TextFont?,
    antialiasing: "inherit" | "off" | "standard" | "high",
    alignX: TextAlignX?,
    alignY: TextAlignY?,
    vertical_align: TextAlignY?,
    verticalAlign: TextAlignY?,
    textScale: TextScaleMode?,
}
```

`font` may be `nil`/`"default"`, a project-relative font path, or an options
table. `path`, `file`, and `source` are path aliases; `builtin`/`name` select a
built-in name. `wrap = true` means word wrap and `false` means none.
`padding_x/y` override `padding`. `tab_width` aliases `tab_size`.
Compatibility fallbacks are `alignX`, `alignY`,
`vertical_align`/`verticalAlign`, and `textScale`; canonical snake-case fields
take precedence.

`text_scale = fit` scales both axes to fit, `fit_width` constrains width, and
`fit_height` constrains height, never below `min_scale`. `antialiasing = inherit`
uses `app.antiAliasing`.

## `core.TextBox`, `TextLabel`, and `RudimentaryTextLabel`

See [TextBox](component-textbox.md), [TextLabel](component-textlabel.md), [RudimentaryTextLabel](component-rudimentarytextlabel.md).

## `core.TextInput`

See [TextInput](component-textinput.md).
