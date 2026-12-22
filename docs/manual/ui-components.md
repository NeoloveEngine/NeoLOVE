<!-- page: ui-components | UI Components -->
# UI Components

UI widgets use transformed entity bounds for drawing and pointer input. Popups
register an overlay region so controls behind an open dropdown do not receive
the same click. Every callback receives `(entity, component, ...)`.

## Panel image fields

Panel-style widgets accept `background_image` and
`slice_left`/`slice_right`/`slice_top`/`slice_bottom`. A live image with any
positive slice draws nine-sliced; otherwise the solid background and rounded
border are used. `border_width` and `corner_radius` are clamped non-negative.
All panel-style widgets also read `borderWidth`, `cornerRadius`, `sliceLeft`,
`sliceRight`, `sliceTop`, and `sliceBottom` as compatibility fallbacks.

## `core.Panel` and `core.Frame`

See [Panel](component-panel.md), [Frame](component-frame.md).

## `core.Button`

See [Button](component-button.md).

## `core.Slider`

See [Slider](component-slider.md).

## `core.Dropdown`

See [Dropdown](component-dropdown.md).
