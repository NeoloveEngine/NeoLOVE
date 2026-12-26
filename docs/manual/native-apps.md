<!-- page: native-apps | Native Apps -->
# Native apps

A **Native** project is a desktop application, not a game. You lay out windows
in a WinForms-style visual designer and the app runs with each operating
system's own controls:

| OS | Toolkit |
| --- | --- |
| Linux | Qt 6 Widgets (Qt 5 also works), with the desktop's own theme (Breeze, Fusion, ...) |
| Windows | Win32 common controls with visual styles, the controls WinForms wraps |
| macOS | AppKit (`NSButton`, `NSTextField`, `NSPopUpButton`, `NSTableView`, ...) |

Native apps support every NeoLOVE language and build **for desktop only**:
`neolove build --webasm`, `--android` and `--ios` refuse Native projects.

## Create a Native project

In the Hub, choose **Native** (next to 2D and 3D), pick a language and create
the project. From the command line:

```sh
neolove new --native --language python my-app
```

A Native project contains:

| Path | Purpose |
| --- | --- |
| `neolove.toml` | `[project] kind = "native"` and the language |
| `forms/main.form.json` | The main window, edited by the designer |
| `forms/<name>.form.json` | Optional dialog windows (see [Dialogs](#dialogs-more-windows)) |
| the language's entry file | Your code: `main.luau`, `main.py`, `main.cs`, `main.js`, `main.ts`, or `native/src/game.rs`/`.c`/`.cpp` |

On Linux the engine is built against Qt when its development files are found
with `pkg-config` (`qt6-base` on Arch, `qt6-base-dev` on Debian/Ubuntu). People
running a Linux Native app need the Qt Widgets runtime (`qt6-base` or
`libqt6widgets6`). The engine itself never links Qt: the Qt backend is loaded
only when a Native project runs.

## The designer

`neolove editor` (or opening the project from the Hub) opens the **Native
Designer** instead of the scene editor.

- **Toolbox** (left): click a control and then click the form, or drag it onto
  the form. **Forms** lists the main window and dialogs (**+** adds a dialog).
  **Controls** lists everything on the form, indented under the panel or
  group box it is in; click a row to select it.
- **Form**: drag controls to move them (they snap to a 4-pixel grid), drag the
  white handles to resize, and drag the form's bottom-right grip to resize the
  window. Arrow keys nudge the selection by one pixel (Shift: eight).
- **Zoom and move the view**: `Ctrl` + mouse wheel zooms around the
  pointer (25% to 600%), as do `Ctrl+=` / `Ctrl+-`; `Ctrl+0` returns to 100%.
  The wheel scrolls (`Shift` for sideways). Drag empty space around the
  window, or drag with the middle button, to move it around. The buttons in
  the bottom-right corner zoom out, show the zoom (click it for 100%), zoom in
  and **Fit** the whole window.
- **Project** (bottom): the project's files, one folder at a time.
  Double-click a folder to open it (the arrow or `Backspace` goes up), a form
  to edit it, or any other file to open it in its default app (scripts in your
  code editor). The header buttons add a source file (C++, C and Rust files go
  in `native/src`, where every file is compiled), add a folder, import files,
  rename (`F2`), delete (`Delete`, after asking) and show the folder in the
  file manager. Drag a picture onto the form to add an Image showing it (or
  onto an Image to change its picture), drag files onto a folder to move them
  (Image controls follow), and drop files from the OS onto the window to copy
  them in. The arrow at its left folds it away.
- **Properties** (right): the selected control's name, text, position, size,
  enabled/visible state and kind-specific values, then **Layout**, **Look**
  and **Behavior**; click a heading to fold it, and turn the wheel to scroll.
  With nothing selected it edits the form: title, size, window, menus,
  toolbar and Unify UI.
- **Double-click a control** (or use **Edit click/change handler**; **More events** lists the rest) to add an
  event handler for it to your script, in your project's language, and open
  the script, like WinForms' code-behind.
- **Save** (`Ctrl+S`), **Run** (saves, then runs the app and shows its output),
  **Build** (desktop executable for this OS, Windows or Linux) and **Script**
  (opens the entry file). `Ctrl+Z`/`Ctrl+Y` undo and redo, `Ctrl+C`/`Ctrl+V`
  and `Ctrl+D` copy and duplicate, `Delete` removes the selection.

### OS previews and Unify UI

The **Preview** buttons switch between Windows, macOS and Linux (Qt).

Every tab is a fast approximation of that platform's default look, drawn
by the designer itself. The running app always uses the OS's real controls
and theme, so press **Run** to see exactly how it looks. (MCP's
`take_screenshot` still captures the real toolkit for Native projects.)

**Unify UI** gives the app one look on every OS, based on the system you are
designing on. It stores `"unify": { "enabled": true, "base": "<os>" }` in the
form. At runtime every backend then uses that base look's palette and font.
Qt also switches to its Fusion style. Win32 and AppKit apply the colors and
font to their native controls; control shapes stay native there.

## Controls

| Control | Linux / Windows / macOS widget | Events | Properties beyond the common ones |
| --- | --- | --- | --- |
| Label | QLabel / STATIC / NSTextField label | none | `text` |
| Button | QPushButton / BUTTON / NSButton | `click` | `text` |
| Text Box | QLineEdit / EDIT / NSTextField | `change` | `text` |
| Text Area | QPlainTextEdit / multi-line EDIT / NSTextView | `change` | `text` |
| Check Box | QCheckBox / BS_AUTOCHECKBOX / NSButton checkbox | `click`, `change` | `text`, `checked` |
| Radio Button | QRadioButton / BS_RADIOBUTTON / NSButton radio | `click`, `change` | `text`, `checked`, form `group` |
| Combo Box | QComboBox / COMBOBOX / NSPopUpButton | `change` | `items`, `selectedIndex`, `selectedItem` |
| List Box | QListWidget / LISTBOX / NSTableView | `change` | `items`, `selectedIndex`, `selectedItem` |
| Progress Bar | QProgressBar / msctls_progress32 / NSProgressIndicator | none | `value`, `min`, `max` |
| Slider | QSlider / trackbar / NSSlider | `change` | `value`, `min`, `max` |
| Number Box | QDoubleSpinBox / EDIT + up-down / NSTextField + NSStepper | `change` | `value`, `min`, `max`, `step`, `decimals` |
| Group Box | QGroupBox / BS_GROUPBOX / NSBox | none | `text` (the title); holds controls |
| Panel | QFrame / STATIC (etched frame) / NSBox or NSView | none | `border`; holds controls |
| Scroll Box | QScrollArea / scrolling child window / NSScrollView | none | `border`, `scrollX`, `scrollY`; holds controls and scrolls them |
| File Picker | QLineEdit + QPushButton / EDIT + BUTTON / NSTextField + NSButton | `change` | `text` (the path), `mode`, `filter` |
| Image | a picture view drawn by NeoLOVE in each toolkit | `click`, `mousedown`, `mouseup` (with x, y) | `image`, `fit` |
| Canvas | a picture view drawn by NeoLOVE in each toolkit | `click`, `mousedown`, `mousemove`, `mouseup` (with x, y) | drawn with `forms.canvas` |
| Tabs | tab bar + pages / SysTabControl32 / NSTabView | `change` | `items` (the tabs), `selectedIndex`; holds controls on each page |
| Split Panes | two panes with a bar between them, by NeoLOVE | `change` | `value` (where the bar is), `vertical`; holds controls in each pane |
| Table | QTableWidget / list view / NSTableView | `change`, `doubleclick`, `columnclick`, `edit` | `columns`, `rows`, `selectedIndex`, `selectedIndexes`, `sortable`, `editable`, `multi` |
| Tree | QTreeWidget / tree view / NSOutlineView | `change` | `items`, `selectedIndex`, `selectedItem`, `selectedPath` |
| Date Picker | QDateEdit / date picker / NSDatePicker | `change` | `text`, like `2026-12-25` |
| Time Picker | QTimeEdit / date picker / NSDatePicker | `change` | `text`, like `14:30` |
| Link | link label / SysLink / NSButton | `click` | `text`, `url` (opened when clicked) |
| Separator | QFrame / STATIC / NSBox | none | a line, along its longer side |
| Color Button | a button showing a color | `change` | `text` (the color); a click opens the color picker |
| Toggle | a switch / a switch / NSSwitch | `click`, `change` | `checked` |

Every control also has `enabled`, `visible`, `x`, `y`, `width` and `height`.
Radio buttons with the same **Group** are mutually exclusive. Panels, group
boxes, scroll boxes, tabs and split panes are containers: controls dropped on them are inside them
(the Controls list shows the hierarchy), and their `x`/`y` are relative to the
container. `selectedIndex` is 0-based and `-1` means nothing is selected.

Every control also takes these. Empty or 0 means what the system uses:

| Property | Meaning |
| --- | --- |
| `anchor`, `dock`, `page`, `padding` | See [Layout](#layout) |
| `tooltip` | Text shown when the pointer rests on it |
| `font`, `fontSize`, `bold`, `italic`, `underline` | The text's font |
| `color`, `background` | Colors like `"#2563eb"` or `"red"` |
| `align` | `default`, `left`, `center` or `right` |
| `cursor` | The pointer over it: `default`, `hand`, `text`, `cross`, `wait`, `move`, `horizontal`, `vertical`, `no` |
| `tabIndex` | Order of the Tab key, smallest first |
| `contextMenu` | The [context menu](#menus-toolbars-and-the-status-bar) of a right click |

And some kinds have more:

| Property | Controls |
| --- | --- |
| `placeholder` | Text boxes, text areas, number boxes, file pickers: shown while empty |
| `password` | Text boxes: dots instead of the text |
| `readOnly` | Text boxes, text areas, number boxes, file pickers |
| `maxLength` | Text boxes and text areas: the most characters |
| `noWrap` | Text areas: scroll sideways instead of wrapping |
| `multi` | List boxes and tables: several rows can be selected (`selectedIndexes`) |
| `editable` | Combo boxes: any text can be typed. Tables: cells can be edited |
| `vertical` | Sliders, progress bars and split panes |
| `indeterminate` | Progress bars: busy, without a value |
| `step`, `decimals` | Number boxes: what the arrows add, and digits after the point |

### Scroll boxes

A **Scroll Box** shows scroll bars when its contents go past its edges, so it
can hold more than fits: put controls in it in the designer, or create them in
it from scripts with `parent`. Its scrollable area grows to fit what is inside.
In the designer, the mouse wheel over a scroll box scrolls it.

::: tabs
== Luau
```luau
for i, name in ipairs(mods) do
	forms.create({ kind = "checkbox", name = "mod" .. i, parent = "modList",
		x = 8, y = (i - 1) * 30 + 8, width = 260, height = 24, text = name })
end
forms.set("modList", "scrollY", 0) -- back to the top
```

== Python
```python
from neolove import forms

for i, name in enumerate(mods):
    forms.create({"kind": "checkbox", "name": f"mod{i}", "parent": "modList",
                  "x": 8, "y": i * 30 + 8, "width": 260, "height": 24, "text": name})
forms.set("modList", "scrollY", 0)  # back to the top
```

== C#
```csharp
var forms = game.forms;
for (int i = 0; i < mods.Length; i++)
{
    forms.create(new { kind = "checkbox", name = $"mod{i}", parent = "modList",
        x = 8, y = i * 30 + 8, width = 260, height = 24, text = mods[i] });
}
forms.set("modList", "scrollY", 0); // back to the top
```

== JavaScript
```javascript
mods.forEach((name, i) => {
    forms.create({ kind: "checkbox", name: `mod${i}`, parent: "modList",
        x: 8, y: i * 30 + 8, width: 260, height: 24, text: name });
});
forms.set("modList", "scrollY", 0); // back to the top
```

== TypeScript
```typescript
mods.forEach((name, i) => {
    forms.create({ kind: "checkbox", name: `mod${i}`, parent: "modList",
        x: 8, y: i * 30 + 8, width: 260, height: 24, text: name });
});
forms.set("modList", "scrollY", 0); // back to the top
```
:::

### File pickers

A **File Picker** is a path box with a **Browse...** button that opens the OS
file dialog and puts the chosen path in the box. **Dialog** (`mode`) picks
which dialog: `open` (an existing file), `save` (a new file name) or `folder`.
**File types** (`filter`) lists what the dialog offers, as
`"Images: png jpg | All files: *"`; leave it empty for any file. It fires
`change` when a path is picked or typed; read it with `forms.get(name, "text")`.
In headless tests, queue the path with an `answer` step and `click` the picker.

## Layout

Controls keep their place when the window is resized unless you say otherwise.
Both ways work inside every container too, and the designer shows them as you
resize the form.

- **Anchor** (`anchor`) lists the edges a control keeps its distance to:
  `"left top"` (the usual), `"right bottom"` for an OK button in the corner,
  `"all"` for a text area that grows with the window, `"none"` to stay centered.
- **Dock** (`dock`) puts a control against the `top`, `bottom`, `left` or
  `right` of its container, or makes it `fill` the rest. Docked controls take
  their strips in form order. **Padding** (`padding`) of the form or container
  leaves space around them.

**Tabs** and **Split Panes** divide their contents. A control in them has a
`page`: which tab, or which pane, from 0. In the designer, click a tab to see
its page and drop controls on it, and drop controls on either side of a split.
The user drags the bar between two panes.

Forms can have a smallest and largest size (`minWidth`, `minHeight`,
`maxWidth`, `maxHeight`; 0 for none), and **Remember size and position** opens
the window where the user left it.

## Menus, toolbars and the status bar

With nothing selected, the designer's **Menu bar**, **Toolbar** and **Context
menus** sections edit a form's menus: **+** adds an entry below the chosen one,
the arrows move it, and `<` `>` move it out of or into a submenu. **Edit click
handler** adds its handler to your script.

- An entry's **Name** is what scripts call it. Entries that share a name are
  one command, so Save on the toolbar and in the menu need one handler, and
  disabling or checking one does it to both.
- **Shortcut** is a key such as `Ctrl+S`, `Ctrl+Shift+Z`, `F5` or `Alt+Enter`.
  `Ctrl` is Command on macOS.
- A text of `-` is a line. `&` marks the letter that Alt picks the entry with
  (`&File`); write `&&` for a real one.
- A toolbar entry with a **Picture** shows that, and its text as a tooltip.
- **Has a check mark** makes choosing the entry switch it.

A **context menu** opens on a right click on the controls (or form) that name it in
**Right click**. **Show the status bar** adds a line of text at the bottom;
`|` in it puts the rest at the right.

Scripts handle the entries by name, on the form they belong to:

::: tabs
== Luau
```luau
forms.on("save", "click", function()
	forms.set("save", "enabled", false)
	forms.set("main", "status", "Saved | " .. forms.get("editor", "maxLength"))
end)
forms.on("wordWrap", "click", function()
	forms.set("editor", "noWrap", not forms.get("wordWrap", "checked"))
end)
-- The entries of a submenu can change while the app runs.
forms.set("recent", "items", { "notes.txt", "todo.txt" })
forms.on("recent", "click", function() print("open", forms.event().text) end)
```

== Python
```python
from neolove import forms

def save(name):
    forms.set("save", "enabled", False)
    forms.set("main", "status", f"Saved | {forms.get('editor', 'maxLength')}")

forms.on("save", "click", save)
forms.on("wordWrap", "click",
         lambda name: forms.set("editor", "noWrap", not forms.get("wordWrap", "checked")))
# The entries of a submenu can change while the app runs.
forms.set("recent", "items", ["notes.txt", "todo.txt"])
forms.on("recent", "click", lambda name: print("open", forms.event().text))
```

== C#
```csharp
var forms = game.forms;
forms.on("save", "click", (Action<string>)(name =>
{
    forms.set("save", "enabled", false);
    forms.set("main", "status", $"Saved | {forms.get("editor", "maxLength")}");
}));
forms.on("wordWrap", "click", (Action<string>)(name =>
    forms.set("editor", "noWrap", !(bool)forms.get("wordWrap", "checked"))));
// The entries of a submenu can change while the app runs.
forms.set("recent", "items", new[] { "notes.txt", "todo.txt" });
forms.on("recent", "click", (Action<string>)(name => game.Print($"open {game.Forms.Event().Text}")));
```

== JavaScript
```javascript
forms.on("save", "click", () => {
    forms.set("save", "enabled", false);
    forms.set("main", "status", `Saved | ${forms.get("editor", "maxLength")}`);
});
forms.on("wordWrap", "click", () => {
    forms.set("editor", "noWrap", !forms.get("wordWrap", "checked"));
});
// The entries of a submenu can change while the app runs.
forms.set("recent", "items", ["notes.txt", "todo.txt"]);
forms.on("recent", "click", () => console.log("open", forms.event()?.text));
```

== TypeScript
```typescript
forms.on("save", "click", () => {
    forms.set("save", "enabled", false);
    forms.set("main", "status", `Saved | ${forms.get("editor", "maxLength")}`);
});
forms.on("wordWrap", "click", () => {
    forms.set("editor", "noWrap", !forms.get("wordWrap", "checked"));
});
// The entries of a submenu can change while the app runs.
forms.set("recent", "items", ["notes.txt", "todo.txt"]);
forms.on("recent", "click", () => console.log("open", forms.event()?.text));
```
:::

`forms.setMenu(menu, form?)` replaces a whole menu bar and
`forms.popup(menu, form?)` opens a context menu at the pointer.

## Tables and trees

A **Table**'s columns are written `Title`, `Title:width` or
`Title:width:right`, and its rows are lists of cells. With **Headers sort**
(`sortable`), a click on a header sorts by it, numbers by their value; with **Cells can be
edited** (`editable`), the user types in the cells. Rows and columns count
from 0.

A **Tree**'s items are lines, each two spaces further in than the item it
belongs to: `Fruit`, `  Apple`, `  Pear`. `selectedPath` is where the selected
item is, like `Fruit/Apple`.

::: tabs
== Luau
```luau
forms.set("files", "columns", { "Name:200", "Size:80:right" })
forms.set("files", "rows", { { "notes.txt", "12" }, { "photo.png", "900" } })
forms.addRow("files", { "todo.txt", "3" })
forms.setCell("files", 0, 1, "15")
forms.sort("files", 1, true) -- by size, the largest first
forms.on("files", "change", function()
	local row = forms.get("files", "selectedIndex")
	if row >= 0 then print(forms.getCell("files", row, 0)) end
end)
forms.on("files", "edit", function()
	local cell = forms.event()
	if cell.text == "" then forms.cancelEvent() end -- the cell keeps its text
end)
forms.set("folders", "items", { "Fruit", "  Apple", "  Pear" })
```

== Python
```python
from neolove import forms

forms.set("files", "columns", ["Name:200", "Size:80:right"])
forms.set("files", "rows", [["notes.txt", "12"], ["photo.png", "900"]])
forms.addRow("files", ["todo.txt", "3"])
forms.setCell("files", 0, 1, "15")
forms.sort("files", 1, True)  # by size, the largest first

def chosen(name):
    row = forms.get("files", "selectedIndex")
    if row >= 0:
        print(forms.getCell("files", row, 0))

def edited(name):
    if forms.event().text == "":
        forms.cancelEvent()  # the cell keeps its text

forms.on("files", "change", chosen)
forms.on("files", "edit", edited)
forms.set("folders", "items", ["Fruit", "  Apple", "  Pear"])
```

== C#
```csharp
var forms = game.Forms;
forms.Set("files", "columns", new[] { "Name:200", "Size:80:right" });
forms.Set("files", "rows", new[] { new[] { "notes.txt", "12" }, new[] { "photo.png", "900" } });
forms.AddRow("files", new[] { "todo.txt", "3" });
forms.SetCell("files", 0, 1, "15");
forms.Sort("files", 1, true); // by size, the largest first
game.forms.on("files", "change", (Action<string>)(name =>
{
    double row = game.forms.get("files", "selectedIndex");
    if (row >= 0) game.Print(forms.GetCell("files", row, 0));
}));
game.forms.on("files", "edit", (Action<string>)(name =>
{
    if (forms.Event().Text == "") forms.CancelEvent(); // the cell keeps its text
}));
forms.Set("folders", "items", new[] { "Fruit", "  Apple", "  Pear" });
```

== JavaScript
```javascript
forms.set("files", "columns", ["Name:200", "Size:80:right"]);
forms.set("files", "rows", [["notes.txt", "12"], ["photo.png", "900"]]);
forms.addRow("files", ["todo.txt", "3"]);
forms.setCell("files", 0, 1, "15");
forms.sort("files", 1, true); // by size, the largest first
forms.on("files", "change", () => {
    const row = forms.get("files", "selectedIndex");
    if (row >= 0) console.log(forms.getCell("files", row, 0));
});
forms.on("files", "edit", () => {
    if (forms.event()?.text === "") forms.cancelEvent(); // the cell keeps its text
});
forms.set("folders", "items", ["Fruit", "  Apple", "  Pear"]);
```

== TypeScript
```typescript
forms.set("files", "columns", ["Name:200", "Size:80:right"]);
forms.set("files", "rows", [["notes.txt", "12"], ["photo.png", "900"]]);
forms.addRow("files", ["todo.txt", "3"]);
forms.setCell("files", 0, 1, "15");
forms.sort("files", 1, true); // by size, the largest first
forms.on("files", "change", () => {
    const row = forms.get("files", "selectedIndex");
    if (row >= 0) console.log(forms.getCell("files", row, 0));
});
forms.on("files", "edit", () => {
    if (forms.event()?.text === "") forms.cancelEvent(); // the cell keeps its text
});
forms.set("folders", "items", ["Fruit", "  Apple", "  Pear"]);
```
:::

## The `forms` API

Scripts drive the window through the `forms` global. It is the same in every
language and is available only in Native projects.

| Member | Description |
| --- | --- |
| `forms.on(control, event, callback)` | Run `callback(controlName)` when the user clicks (`"click"`) or changes (`"change"`) the control. Image and Canvas controls also raise `"mousedown"`, `"mousemove"` (Canvas only) and `"mouseup"`, and their callbacks get the mouse position: `callback(name, x, y)`. See [Events](#events) for the others. `forms.on("settings", "close", fn)` runs when the user closes the `settings` dialog. |
| `forms.get(control, property)` | Read a property: `text`, `checked`, `value`, `min`, `max`, `selectedIndex`, `selectedItem`, `items`, `enabled`, `visible`, `x`, `y`, `width`, `height`, `image`, `fit`, `group`, `parent`, `kind`, and everything under [Controls](#controls). Forms have `title`, `x`, `y`, `width`, `height`, `state`, `visible`, `status`, `topmost`, `resizable`, `icon` and the size limits; menu entries have `text`, `enabled`, `checked` and `items`. |
| `forms.set(control, property, value)` | Change a property (all of these except `parent` and `kind`). Script changes do not raise events. |
| `forms.click(control)` | Click a button, check box or radio button as the user would (raises its events). |
| `forms.controls(form?)` | The names of the controls on a form (default `main`). |
| `forms.create(spec)` | Add a control while the app runs and return its name. `spec` is a table with `kind` and any of `name`, `form`, `parent`, `x`, `y`, `width`, `height`, `text`, `items`, `value`, `min`, `max`, `selectedIndex`, `checked`, `enabled`, `visible`, `border`, `group`, `image`, `fit`, or any other property of a form file. |
| `forms.destroy(control)` | Remove a control. Destroying a panel, group box or scroll box removes everything in it. |
| `forms.exists(control)` | Whether a control exists. |
| `forms.event()` | Details of the event being handled (see [Events](#events)). |
| `forms.cancelEvent()` | Stop what the event would do next. |
| `forms.focus(control)` / `forms.focused()` | Give a control the keyboard; the name of the one that has it. |
| `forms.addRow(table, cells, index?)` / `forms.removeRow(table, index)` | Add or remove a table row. |
| `forms.getCell(table, row, column)` / `forms.setCell(table, row, column, text)` | A cell of a table. |
| `forms.sort(table, column, descending?)` | Sort a table's rows. |
| `forms.addItem(control, text, index?)` / `forms.removeItem(control, index)` | Items of lists, combo boxes, trees and tabs. |
| `forms.setMenu(menu, form?)` / `forms.popup(menu, form?)` | Replace a menu bar; open a context menu at the pointer. |
| `forms.getClipboard()` / `forms.setClipboard(text)` | The clipboard's text. |
| `forms.openUrl(target)` | Open a web address, file or folder in its app. |
| `forms.notify(text, title?)` | Show a notification. |
| `forms.setTray(options)` | Show an icon by the clock; `nil` removes it. |
| `forms.run(program, arguments?, callback?)` / `forms.stopRun(id)` | Run a program without waiting for it. |
| `forms.arguments()` | What the app was started with. |
| `forms.theme()` | `"light"` or `"dark"`, as the system is set. |
| `forms.canvas(control)` | Drawing functions for a Canvas control (see [Canvas](#canvas)). |
| `forms.forms()` | The names of every form: `main` first, then dialogs. |
| `forms.open(form, modal?)` / `forms.close(form)` | Show or hide a dialog form. `modal` defaults to the form's **Modal** setting. Closing `main` ends the app. |
| `forms.isOpen(form)` | Whether a form's window is showing. |
| `forms.messageBox(text, title?)` | Show a native message box. |
| `forms.openFile(options?)` / `forms.openFiles(options?)` | The OS open dialog: one path, or a list of paths. See [Dialogs for files, folders and colors](#dialogs-for-files-folders-and-colors). |
| `forms.saveFile(options?)` | The OS save dialog: the chosen path. |
| `forms.pickFolder(options?)` | The OS folder picker: the chosen folder. |
| `forms.confirm(text, title?)` | A Yes/No question box: `true` for Yes. |
| `forms.pickColor(initial?, title?)` | The OS color picker: `"#rrggbb"`. |
| `forms.setTitle(title, form?)` | Change a window's title (default `main`). |
| `forms.every(seconds, callback)` / `forms.after(seconds, callback)` | Repeating / one-shot timers; both return an id. |
| `forms.cancel(id)` | Stop a timer. |
| `forms.quit()` | Close the window and end the app. |
| `forms.platform` | `"windows"`, `"macos"` or `"linux"`. |
| `forms.unified` | Whether the form uses Unify UI. |

The `fs`, `saves`, `http`, `websocket`, `Rng`, `native`/`requireNative` and `require`
modules are also available. Game modules (`ecs`, `graphics`, `input`, ...) are
not: there is no game window.

## Events

Besides their own events, all controls and forms raise these:

| Event | When |
| --- | --- |
| `click`, `doubleclick`, `rightclick` | The mouse, on any control |
| `mousedown`, `mousemove`, `mouseup`, `mouseenter`, `mouseleave`, `wheel` | The mouse in detail |
| `keydown`, `keyup` | A key, on the control with the keyboard and then on its form |
| `focus`, `blur` | A control got or lost the keyboard |
| `drop` | Files were dropped on the control, or anywhere on the form |
| `resize` | The size changed |
| `closing`, `close` | Forms: the user wants to close the window, and closed it |

Mouse events pass their position from the control's corner: `callback(name, x, y)`. `forms.event()` has the
rest while a handler runs: `text`, `row`, `column`, `key`, `ctrl`, `shift`,
`alt`, `wheel` and `files`. `forms.cancelEvent()` stops what would happen next: a key
is not typed, the wheel does not scroll, an edited cell goes back, and a
window that is `closing` stays open.

A form's `acceptButton` and `cancelButton` (**Enter presses** and **Escape
presses**) need no events.

::: tabs
== Luau
```luau
forms.on("main", "closing", function()
	if unsaved and not forms.confirm("Quit without saving?") then
		forms.cancelEvent()
	end
end)
forms.on("main", "drop", function()
	for _, path in forms.event().files do print("open", path) end
end)
forms.on("editor", "keydown", function()
	local key = forms.event()
	if key.ctrl and key.key == "Enter" then
		forms.cancelEvent()
		print("send")
	end
end)
```

== Python
```python
from neolove import forms

unsaved = True

def closing(name):
    if unsaved and not forms.confirm("Quit without saving?"):
        forms.cancelEvent()

def dropped(name, x, y):
    for path in forms.event().files:
        print("open", path)

def key_pressed(name):
    key = forms.event()
    if key.ctrl and key.key == "Enter":
        forms.cancelEvent()
        print("send")

forms.on("main", "closing", closing)
forms.on("main", "drop", dropped)
forms.on("editor", "keydown", key_pressed)
```

== C#
```csharp
var forms = game.Forms;
bool unsaved = true;
game.forms.on("main", "closing", (Action<string>)(name =>
{
    if (unsaved && !forms.Confirm("Quit without saving?")) forms.CancelEvent();
}));
forms.On("main", "drop", (name, x, y) =>
{
    foreach (string path in forms.Event().Files) game.Print($"open {path}");
});
game.forms.on("editor", "keydown", (Action<string>)(name =>
{
    var key = forms.Event();
    if (key.Ctrl && key.Key == "Enter")
    {
        forms.CancelEvent();
        game.Print("send");
    }
}));
```

== JavaScript
```javascript
let unsaved = true;
forms.on("main", "closing", () => {
    if (unsaved && !forms.confirm("Quit without saving?")) forms.cancelEvent();
});
forms.on("main", "drop", () => {
    const files = forms.event()?.files ?? [];
    for (const path of files) console.log("open", path);
});
forms.on("editor", "keydown", () => {
    const key = forms.event();
    if (key?.ctrl && key.key === "Enter") {
        forms.cancelEvent();
        console.log("send");
    }
});
```

== TypeScript
```typescript
let unsaved = true;
forms.on("main", "closing", () => {
    if (unsaved && !forms.confirm("Quit without saving?")) forms.cancelEvent();
});
forms.on("main", "drop", () => {
    const files = forms.event()?.files ?? [];
    for (const path of files) console.log("open", path);
});
forms.on("editor", "keydown", () => {
    const key = forms.event();
    if (key?.ctrl && key.key === "Enter") {
        forms.cancelEvent();
        console.log("send");
    }
});
```
:::

## Hiding, disabling and pages

Every control has `visible` and `enabled`, as checkboxes in the designer and
as properties in scripts:

::: tabs
== Luau
```luau
forms.set("volume", "enabled", false) -- greyed out; the user cannot move it
forms.set("volume", "visible", false) -- gone until shown again
```

== Python
```python
from neolove import forms

forms.set("volume", "enabled", False)  # greyed out; the user cannot move it
forms.set("volume", "visible", False)  # gone until shown again
```

== C#
```csharp
game.forms.set("volume", "enabled", false); // greyed out; the user cannot move it
game.forms.set("volume", "visible", false); // gone until shown again
```

== JavaScript
```javascript
forms.set("volume", "enabled", false); // greyed out; the user cannot move it
forms.set("volume", "visible", false); // gone until shown again
```

== TypeScript
```typescript
forms.set("volume", "enabled", false); // greyed out; the user cannot move it
forms.set("volume", "visible", false); // gone until shown again
```
:::

A **Panel** is an invisible (or framed) container. Drop controls on it in the
designer to put them inside: they move with it, and hiding or disabling the
panel hides or disables everything in it. Stack panels at the same spot to
make pages ("scenes") and show one at a time:

::: tabs
== Luau
```luau
local function showPage(name)
	for _, page in { "page1", "page2", "page3" } do
		forms.set(page, "visible", page == name)
	end
end
```

== Python
```python
from neolove import forms

def show_page(name):
    for page in ("page1", "page2", "page3"):
        forms.set(page, "visible", page == name)
```

== C#
```csharp
void ShowPage(string name)
{
    foreach (var page in new[] { "page1", "page2", "page3" })
        game.forms.set(page, "visible", page == name);
}
```

== JavaScript
```javascript
function showPage(name) {
    for (const page of ["page1", "page2", "page3"]) {
        forms.set(page, "visible", page === name);
    }
}
```

== TypeScript
```typescript
function showPage(name: string) {
    for (const page of ["page1", "page2", "page3"]) {
        forms.set(page, "visible", page === name);
    }
}
```
:::

`forms.get(name, "visible")` returns the control's own setting; a control can
be hidden because its panel is. In the designer, hidden panels are drawn as a
dashed outline; select a hidden panel (or a control in it) in the **Controls**
list to see and edit its contents.

## Dialogs (more windows)

Every `forms/<name>.form.json` is a window. `main` is the app's window; the
others are dialogs, created hidden. In the designer, the **Forms** list under
the toolbox switches between them, and **+** adds one. A dialog's properties
include its **Name**, **Modal** (blocks the main window while shown), **Edit
close handler** and **Delete form**.

Scripts address a dialog's controls as `form.control`:

::: tabs
== Luau
```luau
forms.on("settingsButton", "click", function() forms.open("settings") end)
forms.on("settings.ok", "click", function()
	local dark = forms.get("settings.darkMode", "checked")
	forms.close("settings")
end)
forms.on("settings", "close", function() print("closed with the X button") end)
```

== Python
```python
from neolove import forms

def save_settings(control):
    dark = forms.get("settings.darkMode", "checked")
    forms.close("settings")

forms.on("settingsButton", "click", lambda control: forms.open("settings"))
forms.on("settings.ok", "click", save_settings)
forms.on("settings", "close", lambda form: print("closed with the X button"))
```

== C#
```csharp
var forms = game.forms;
forms.on("settingsButton", "click", (Action<string>)(control => forms.open("settings")));
forms.on("settings.ok", "click", (Action<string>)(control =>
{
    bool dark = forms.get("settings.darkMode", "checked");
    forms.close("settings");
}));
forms.on("settings", "close", (Action<string>)(form => game.Print("closed with the X button")));
```

== JavaScript
```javascript
forms.on("settingsButton", "click", () => forms.open("settings"));
forms.on("settings.ok", "click", () => {
    const dark = forms.get("settings.darkMode", "checked");
    forms.close("settings");
});
forms.on("settings", "close", () => console.log("closed with the X button"));
```

== TypeScript
```typescript
forms.on("settingsButton", "click", () => forms.open("settings"));
forms.on("settings.ok", "click", () => {
    const dark = forms.get("settings.darkMode", "checked");
    forms.close("settings");
});
forms.on("settings", "close", () => console.log("closed with the X button"));
```
:::

The user closing a dialog hides it (it can be opened again) and raises its
`close` event. Closing `main` ends the app. A plain name (`"ok"`) looks on
`main` first, then on the dialogs.

## Dialogs for files, folders and colors

These show the operating system's own dialogs and wait for the user. They
return `nil` (an empty list for `openFiles`, `false` for `confirm`) when the
user cancels.

| | Linux | Windows | macOS |
| --- | --- | --- | --- |
| Files and folders | Qt file dialog (the desktop's own, e.g. KDE's) | Explorer-style common item dialog | `NSOpenPanel` / `NSSavePanel` |
| `confirm` | `QMessageBox` | `MessageBox` (Yes/No) | `NSAlert` |
| `pickColor` | `QColorDialog` | `ChooseColor` | `NSColorPanel` |

::: tabs
== Luau
```luau
local path = forms.openFile({
	title = "Open a picture",
	folder = "assets",            -- start here (relative to the project, or absolute)
	filters = { {"Images", "png", "jpg"}, {"All files", "*"} },
})
if path then forms.set("photo", "image", path) end

for _, file in forms.openFiles({ filters = { {"Text", "txt", "md"} } }) do print(file) end

local target = forms.saveFile({ title = "Save drawing", name = "drawing.png",
	filters = { {"PNG image", "png"} } })
if target and forms.confirm("Overwrite " .. target .. "?") then
	forms.canvas("pad"):save(target)
end

local folder = forms.pickFolder({ title = "Choose an export folder" })
local color = forms.pickColor("#2563eb", "Pen color") -- "#rrggbb" or nil
```

== Python
```python
from neolove import forms

path = forms.openFile({
    "title": "Open a picture",
    "folder": "assets",  # start here (relative to the project, or absolute)
    "filters": [["Images", "png", "jpg"], ["All files", "*"]],
})
if path:
    forms.set("photo", "image", path)

for file in forms.openFiles({"filters": [["Text", "txt", "md"]]}):
    print(file)

target = forms.saveFile({"title": "Save drawing", "name": "drawing.png",
                         "filters": [["PNG image", "png"]]})
if target and forms.confirm(f"Overwrite {target}?"):
    forms.canvas("pad").save(target)

folder = forms.pickFolder({"title": "Choose an export folder"})
color = forms.pickColor("#2563eb", "Pen color")  # "#rrggbb" or None
```

== C#
```csharp
var forms = game.Forms;
string path = forms.OpenFile(new FormsFileOptions
{
    Title = "Open a picture",
    Folder = "assets", // start here (relative to the project, or absolute)
    Filters = new[] { new[] { "Images", "png", "jpg" }, new[] { "All files", "*" } },
});
if (path != null) game.forms.set("photo", "image", path);

foreach (string file in forms.OpenFiles(new FormsFileOptions { Filters = new[] { new[] { "Text", "txt", "md" } } }))
    game.Print(file);

string target = forms.SaveFile(new FormsFileOptions
{
    Title = "Save drawing",
    Name = "drawing.png",
    Filters = new[] { new[] { "PNG image", "png" } },
});
if (target != null && forms.Confirm($"Overwrite {target}?"))
    forms.Canvas("pad").Save(target);

string folder = forms.PickFolder(new FormsFileOptions { Title = "Choose an export folder" });
string color = forms.PickColor("#2563eb", "Pen color"); // "#rrggbb" or null
```

== JavaScript
```javascript
const path = forms.openFile({
    title: "Open a picture",
    folder: "assets", // start here (relative to the project, or absolute)
    filters: [["Images", "png", "jpg"], ["All files", "*"]],
});
if (path) forms.set("photo", "image", path);

for (const file of forms.openFiles({ filters: [["Text", "txt", "md"]] })) console.log(file);

const target = forms.saveFile({ title: "Save drawing", name: "drawing.png",
    filters: [["PNG image", "png"]] });
if (target && forms.confirm(`Overwrite ${target}?`)) forms.canvas("pad").save(target);

const folder = forms.pickFolder({ title: "Choose an export folder" });
const color = forms.pickColor("#2563eb", "Pen color"); // "#rrggbb" or null
```

== TypeScript
```typescript
const path = forms.openFile({
    title: "Open a picture",
    folder: "assets", // start here (relative to the project, or absolute)
    filters: [["Images", "png", "jpg"], ["All files", "*"]],
});
if (path) forms.set("photo", "image", path);

for (const file of forms.openFiles({ filters: [["Text", "txt", "md"]] })) console.log(file);

const target = forms.saveFile({ title: "Save drawing", name: "drawing.png",
    filters: [["PNG image", "png"]] });
if (target && forms.confirm(`Overwrite ${target}?`)) forms.canvas("pad").save(target);

const folder = forms.pickFolder({ title: "Choose an export folder" });
const color = forms.pickColor("#2563eb", "Pen color"); // "#rrggbb" or null
```
:::

Filters are a list of `{description, extension, ...}`; `"*"` means any file.
Returned paths are absolute. The macOS color panel has no Cancel button, so
closing it returns the color it shows.

In headless tests (`run_native_test`), dialogs are not shown: queue the
user's answer with an `answer` step before the step that opens the dialog
(`{"action": "answer", "value": "assets/cat.png"}`; a list of paths for
`openFiles`, `true`/`false` for `confirm`, a color for `pickColor`, `null` to
cancel), and check with `expect_dialog`. A dialog with no queued answer is
cancelled.

## The system: clipboard, tray, other programs

::: tabs
== Luau
```luau
forms.setClipboard("copied text")
print(forms.getClipboard(), forms.theme()) -- "light" or "dark"
forms.openUrl("https://example.com") -- or a file or folder
forms.notify("The export is done")

-- An icon by the clock. Its menu is one of the main form's context menus.
forms.setTray({ icon = "assets/icon.png", tooltip = "My App", menu = "trayMenu" })
forms.on("tray", "click", function() forms.set("main", "visible", true) end)

-- Run a program without freezing the window.
forms.run("git", { "--version" }, function(result)
	print(result.ok, result.code, result.output, result.errors)
end)

for _, path in forms.arguments() do print("started with", path) end
forms.set("main", "state", "maximized") -- normal, minimized, maximized, fullscreen
```

== Python
```python
from neolove import forms

forms.setClipboard("copied text")
print(forms.getClipboard(), forms.theme())  # "light" or "dark"
forms.openUrl("https://example.com")  # or a file or folder
forms.notify("The export is done")

# An icon by the clock. Its menu is one of the main form's context menus.
forms.setTray({"icon": "assets/icon.png", "tooltip": "My App", "menu": "trayMenu"})
forms.on("tray", "click", lambda name, x, y: forms.set("main", "visible", True))

# Run a program without freezing the window.
forms.run("git", ["--version"],
          lambda result: print(result.ok, result.code, result.output, result.errors))

for path in forms.arguments():
    print("started with", path)
forms.set("main", "state", "maximized")  # normal, minimized, maximized, fullscreen
```

== C#
```csharp
var forms = game.Forms;
forms.SetClipboard("copied text");
game.Print($"{forms.GetClipboard()} {forms.Theme()}"); // "light" or "dark"
forms.OpenUrl("https://example.com"); // or a file or folder
forms.Notify("The export is done");

// An icon by the clock. Its menu is one of the main form's context menus.
forms.SetTray(new FormsTray { Icon = "assets/icon.png", Tooltip = "My App", Menu = "trayMenu" });
forms.On("tray", "click", (name, x, y) => forms.Set("main", "visible", true));

// Run a program without freezing the window.
forms.Run("git", new[] { "--version" }, result => game.Print($"{result.Ok} {result.Code} {result.Output}"));

foreach (string path in forms.Arguments()) game.Print($"started with {path}");
forms.Set("main", "state", "maximized"); // normal, minimized, maximized, fullscreen
```

== JavaScript
```javascript
forms.setClipboard("copied text");
console.log(forms.getClipboard(), forms.theme()); // "light" or "dark"
forms.openUrl("https://example.com"); // or a file or folder
forms.notify("The export is done");

// An icon by the clock. Its menu is one of the main form's context menus.
forms.setTray({ icon: "assets/icon.png", tooltip: "My App", menu: "trayMenu" });
forms.on("tray", "click", () => forms.set("main", "visible", true));

// Run a program without freezing the window.
forms.run("git", ["--version"], (result) => {
    console.log(result.ok, result.code, result.output, result.errors);
});

for (const path of forms.arguments()) console.log("started with", path);
forms.set("main", "state", "maximized"); // normal, minimized, maximized, fullscreen
```

== TypeScript
```typescript
forms.setClipboard("copied text");
console.log(forms.getClipboard(), forms.theme()); // "light" or "dark"
forms.openUrl("https://example.com"); // or a file or folder
forms.notify("The export is done");

// An icon by the clock. Its menu is one of the main form's context menus.
forms.setTray({ icon: "assets/icon.png", tooltip: "My App", menu: "trayMenu" });
forms.on("tray", "click", () => forms.set("main", "visible", true));

// Run a program without freezing the window.
forms.run("git", ["--version"], (result) => {
    console.log(result.ok, result.code, result.output, result.errors);
});

for (const path of forms.arguments()) console.log("started with", path);
forms.set("main", "state", "maximized"); // normal, minimized, maximized, fullscreen
```
:::

`forms.run` starts the program itself, not a shell, in the project's folder;
`forms.stopRun(id)` ends it. A Canvas's `copy()` puts its picture on the
clipboard and `paste(x, y)` draws the clipboard's picture.

## Differences between systems

- Only Linux desktops with a system tray show the icon of `forms.setTray` (GNOME needs an
  extension). Without one, `setTray` raises an error.
- On macOS the menu bar is at the top of the screen, and either mouse button
  opens the tray icon's menu. Text areas show no `placeholder`, progress bars
  cannot be upright, and there is no `wait` pointer.
- Each form is one window: opening a form that is open brings it forward.

## Images

An **Image** control shows a picture file from the project (PNG, JPEG, GIF,
BMP, WebP, ICO, TGA). In the designer, **Browse...** picks one; a file from
outside the project is copied into `assets/`. **Fit** is `contain` (whole
picture, letterboxed), `cover` (fills, cropping), `stretch` or `center`
(original size). Scripts can change both:

::: tabs
== Luau
```luau
forms.set("photo", "image", "assets/cat.png")
forms.set("photo", "fit", "cover")
forms.on("photo", "click", function(name, x, y) print("clicked at", x, y) end)
```

== Python
```python
from neolove import forms

forms.set("photo", "image", "assets/cat.png")
forms.set("photo", "fit", "cover")
forms.on("photo", "click", lambda name, x, y: print("clicked at", x, y))
```

== C#
```csharp
var forms = game.forms;
forms.set("photo", "image", "assets/cat.png");
forms.set("photo", "fit", "cover");
forms.on("photo", "click", (Action<string, double, double>)((name, x, y) => game.Print($"clicked at {x} {y}")));
```

== JavaScript
```javascript
forms.set("photo", "image", "assets/cat.png");
forms.set("photo", "fit", "cover");
forms.on("photo", "click", (name, x, y) => console.log("clicked at", x, y));
```

== TypeScript
```typescript
forms.set("photo", "image", "assets/cat.png");
forms.set("photo", "fit", "cover");
forms.on("photo", "click", (name, x, y) => console.log("clicked at", x, y));
```
:::

## Canvas

A **Canvas** is a white surface scripts draw on. Drawings stay until cleared
and are shown at the end of each event, timer tick or script start.
Coordinates are in form pixels from the canvas's top-left corner. Colors are
`"#rgb"`, `"#rrggbb"`, `"#rrggbbaa"`, names such as `"red"`, or
`{r = 255, g = 0, b = 0, a = 255}`.

::: tabs
== Luau
```luau
local pad = forms.canvas("pad")
pad:clear("white")
pad:fillRect(10, 10, 80, 40, "#2563eb")
pad:strokeRect(10, 60, 80, 40, "black", 2)
pad:line(0, 0, 100, 100, "red", 3)
pad:polyline({ 0, 0, 50, 20, 100, 0 }, "green", 2)
pad:fillPolygon({ 120, 10, 160, 60, 80, 60 }, "orange")
pad:fillCircle(200, 50, 20, "purple")
pad:strokeCircle(200, 50, 30, "black", 1)
pad:text("Score: 10", 10, 120, "black", 16)
pad:image("assets/icon.png", 250, 10, 32, 32)
pad:setPixel(5, 5, "red")
print(pad:getPixel(5, 5), pad:width(), pad:height())
pad:save("drawing.png")
```

== Python
```python
from neolove import forms

pad = forms.canvas("pad")
pad.clear("white")
pad.fillRect(10, 10, 80, 40, "#2563eb")
pad.strokeRect(10, 60, 80, 40, "black", 2)
pad.line(0, 0, 100, 100, "red", 3)
pad.polyline([0, 0, 50, 20, 100, 0], "green", 2)
pad.fillPolygon([120, 10, 160, 60, 80, 60], "orange")
pad.fillCircle(200, 50, 20, "purple")
pad.strokeCircle(200, 50, 30, "black", 1)
pad.text("Score: 10", 10, 120, "black", 16)
pad.image("assets/icon.png", 250, 10, 32, 32)
pad.setPixel(5, 5, "red")
print(pad.getPixel(5, 5), pad.width(), pad.height())
pad.save("drawing.png")
```

== C#
```csharp
var pad = game.Forms.Canvas("pad");
pad.Clear("white");
pad.FillRect(10, 10, 80, 40, "#2563eb");
pad.StrokeRect(10, 60, 80, 40, "black", 2);
pad.Line(0, 0, 100, 100, "red", 3);
pad.Polyline(new double[] { 0, 0, 50, 20, 100, 0 }, "green", 2);
pad.FillPolygon(new double[] { 120, 10, 160, 60, 80, 60 }, "orange");
pad.FillCircle(200, 50, 20, "purple");
pad.StrokeCircle(200, 50, 30, "black", 1);
pad.Text("Score: 10", 10, 120, "black", 16);
pad.Image("assets/icon.png", 250, 10, 32, 32);
pad.SetPixel(5, 5, "red");
game.Print($"{pad.GetPixel(5, 5)} {pad.Width()} {pad.Height()}");
pad.Save("drawing.png");
```

== JavaScript
```javascript
const pad = forms.canvas("pad");
pad.clear("white");
pad.fillRect(10, 10, 80, 40, "#2563eb");
pad.strokeRect(10, 60, 80, 40, "black", 2);
pad.line(0, 0, 100, 100, "red", 3);
pad.polyline([0, 0, 50, 20, 100, 0], "green", 2);
pad.fillPolygon([120, 10, 160, 60, 80, 60], "orange");
pad.fillCircle(200, 50, 20, "purple");
pad.strokeCircle(200, 50, 30, "black", 1);
pad.text("Score: 10", 10, 120, "black", 16);
pad.image("assets/icon.png", 250, 10, 32, 32);
pad.setPixel(5, 5, "red");
console.log(pad.getPixel(5, 5), pad.width(), pad.height());
pad.save("drawing.png");
```

== TypeScript
```typescript
const pad = forms.canvas("pad");
pad.clear("white");
pad.fillRect(10, 10, 80, 40, "#2563eb");
pad.strokeRect(10, 60, 80, 40, "black", 2);
pad.line(0, 0, 100, 100, "red", 3);
pad.polyline([0, 0, 50, 20, 100, 0], "green", 2);
pad.fillPolygon([120, 10, 160, 60, 80, 60], "orange");
pad.fillCircle(200, 50, 20, "purple");
pad.strokeCircle(200, 50, 30, "black", 1);
pad.text("Score: 10", 10, 120, "black", 16);
pad.image("assets/icon.png", 250, 10, 32, 32);
pad.setPixel(5, 5, "red");
console.log(pad.getPixel(5, 5), pad.width(), pad.height());
pad.save("drawing.png");
```
:::

A simple paint program:

::: tabs
== Luau
```luau
local drawing, lastX, lastY = false, 0, 0
forms.on("pad", "mousedown", function(_, x, y) drawing, lastX, lastY = true, x, y end)
forms.on("pad", "mousemove", function(_, x, y)
	if drawing then pad:line(lastX, lastY, x, y, "black", 3); lastX, lastY = x, y end
end)
forms.on("pad", "mouseup", function() drawing = false end)
```

== Python
```python
from neolove import forms

pad = forms.canvas("pad")
last = None

def press(name, x, y):
    global last
    last = (x, y)

def move(name, x, y):
    global last
    if last:
        pad.line(*last, x, y, "black", 3)
        last = (x, y)

def release(name, x, y):
    global last
    last = None

forms.on("pad", "mousedown", press)
forms.on("pad", "mousemove", move)
forms.on("pad", "mouseup", release)
```

== C#
```csharp
var pad = game.Forms.Canvas("pad");
bool drawing = false;
double lastX = 0, lastY = 0;
game.Forms.On("pad", "mousedown", (name, x, y) => (drawing, lastX, lastY) = (true, x, y));
game.Forms.On("pad", "mousemove", (name, x, y) =>
{
    if (!drawing) return;
    pad.Line(lastX, lastY, x, y, "black", 3);
    (lastX, lastY) = (x, y);
});
game.Forms.On("pad", "mouseup", (name, x, y) => drawing = false);
```

== JavaScript
```javascript
const pad = forms.canvas("pad");
let drawing = false, lastX = 0, lastY = 0;
forms.on("pad", "mousedown", (name, x, y) => { drawing = true; lastX = x; lastY = y; });
forms.on("pad", "mousemove", (name, x, y) => {
    if (!drawing) return;
    pad.line(lastX, lastY, x, y, "black", 3);
    lastX = x; lastY = y;
});
forms.on("pad", "mouseup", () => { drawing = false; });
```

== TypeScript
```typescript
const pad = forms.canvas("pad");
let drawing = false, lastX = 0, lastY = 0;
forms.on("pad", "mousedown", (name, x, y) => { drawing = true; lastX = x; lastY = y; });
forms.on("pad", "mousemove", (name, x, y) => {
    if (!drawing) return;
    pad.line(lastX, lastY, x, y, "black", 3);
    lastX = x; lastY = y;
});
forms.on("pad", "mouseup", () => { drawing = false; });
```
:::

## Creating and destroying controls

::: tabs
== Luau
```luau
local name = forms.create({ kind = "button", parent = "page2", x = 10, y = 80,
	width = 160, height = 30, text = "Remove me" })
forms.on(name, "click", function() forms.destroy(name) end)
```

== Python
```python
from neolove import forms

name = forms.create({"kind": "button", "parent": "page2", "x": 10, "y": 80,
                     "width": 160, "height": 30, "text": "Remove me"})
forms.on(name, "click", lambda control: forms.destroy(control))
```

== C#
```csharp
var forms = game.forms;
string name = forms.create(new { kind = "button", parent = "page2", x = 10, y = 80,
    width = 160, height = 30, text = "Remove me" });
forms.on(name, "click", (Action<string>)(control => forms.destroy(control)));
```

== JavaScript
```javascript
const name = forms.create({ kind: "button", parent: "page2", x: 10, y: 80,
    width: 160, height: 30, text: "Remove me" });
forms.on(name, "click", () => forms.destroy(name));
```

== TypeScript
```typescript
const name = forms.create({ kind: "button", parent: "page2", x: 10, y: 80,
    width: 160, height: 30, text: "Remove me" });
forms.on(name, "click", () => forms.destroy(name));
```
:::

Without a `name`, one is generated (`button1`, ...). `x`/`y` are relative to
`parent` when given. Positions and sizes of existing controls can be changed
with `forms.set(name, "x", 40)` and so on.

::: tabs
== Luau
```lua
forms.on("helloButton", "click", function()
	local name = forms.get("nameBox", "text")
	forms.set("output", "text", "Hello, " .. (name ~= "" and name or "world") .. "!")
end)
```
== Python
```python
from neolove import forms

def helloButton_click(control):
    forms.set("output", "text", f"Hello, {forms.get('nameBox', 'text') or 'world'}!")

forms.on("helloButton", "click", helloButton_click)
```
== C#
```csharp
using System;
using NeoLOVE;

public class Game : IGame
{
    public void Start(GameContext game)
    {
        var forms = game.forms;
        forms.on("helloButton", "click", (Action<string>)(control =>
        {
            string name = forms.get("nameBox", "text");
            forms.set("output", "text", $"Hello, {(name == "" ? "world" : name)}!");
        }));
    }
}
```
== JavaScript
```js
forms.on("helloButton", "click", () => {
    const name = forms.get("nameBox", "text") || "world";
    forms.set("output", "text", `Hello, ${name}!`);
});
```
== Rust
```rust
use neolove::{function, global, Value};

pub fn start() -> neolove::Result<()> {
    global("forms")?.invoke("on", ("helloButton", "click", function(|_| {
        let forms = global("forms")?;
        let name = forms.invoke("get", ("nameBox", "text"))?;
        let name = name.as_str().filter(|name| !name.is_empty()).unwrap_or("world").to_string();
        forms.invoke("set", ("output", "text", format!("Hello, {name}!")))?;
        Ok(Value::Nil)
    })))?;
    Ok(())
}
```
== C++
```cpp
#include "neolove.hpp"

extern "C" void game_start(void *) {
    neo::global("forms").invoke("on", "helloButton", "click", neo::function([](neo::Args) {
        neo::Value forms = neo::global("forms");
        std::string name = forms.invoke("get", "nameBox", "text").string();
        forms.invoke("set", "output", "text", "Hello, " + (name.empty() ? std::string("world") : name) + "!");
    }));
}
```
:::

Generated scripts contain a `@neolove-handlers` comment; the designer inserts
new handlers directly above it. C scripts have a second marker,
`@neolove-handler-functions`, for the handler functions themselves. If you
delete the marker, Luau, Python, JavaScript and TypeScript handlers are
appended to the end of the script instead.

## Form file

`forms/main.form.json` is plain JSON, so it diffs well and can be edited by hand:

```json
{
  "title": "My App",
  "width": 640,
  "height": 420,
  "resizable": true,
  "unify": { "enabled": false, "base": "linux" },
  "controls": [
    { "name": "helloButton", "kind": "button", "x": 296, "y": 53,
      "width": 110, "height": 30, "text": "Say hello" }
  ]
}
```

Control `kind` values: `label`, `button`, `textbox`, `textarea`, `checkbox`,
`radiobutton`, `combobox`, `listbox`, `progressbar`, `slider`, `numberbox`,
`groupbox`, `panel`, `scrollbox`, `filepicker`, `image`, `canvas`, `tabs`,
`split`, `table`, `tree`, `datepicker`, `timepicker`, `link`, `separator`,
`colorbutton`, `toggle`. Other
fields (`enabled`, `visible`, `checked`, `value`, `min`, `max`, `items`,
`selected`, `group`, `parent`, `image`, `fit`, `border`, `mode`, `filter`,
and the properties under [Controls](#controls)) are optional; those with their
usual value are left out. A control with `parent` sits inside
that panel, group box or scroll box, and its `x`/`y` are relative to it. Dialog forms
(`forms/settings.form.json`, ...) use the same format plus `"modal": true`. Names must start with a
letter or `_`, contain only letters, digits and `_`, and be unique.

Forms can also have `minWidth`, `minHeight`, `maxWidth`, `maxHeight`,
`padding`, `icon`, `topmost`, `remember`, `state`, `acceptButton`,
`cancelButton`, `statusBar`, `status`, `contextMenu`, and menus:

```json
{
  "menu": [
    { "text": "&File", "items": [
      { "name": "save", "text": "&Save", "shortcut": "Ctrl+S" },
      { "text": "-" },
      { "name": "wordWrap", "text": "Word wrap", "checkable": true, "checked": true }
    ] }
  ],
  "toolbar": [ { "name": "save", "text": "Save", "image": "assets/save.png" } ],
  "contextMenus": [ { "name": "rowMenu", "items": [ { "name": "deleteRow", "text": "Delete" } ] } ]
}
```

## Building

`neolove build` (or **Build** in the designer) produces a desktop executable in
`dist/`, exactly like a game. `--windows` and `--linux` cross-build as usual;
build macOS apps on a Mac. The executable embeds the form and scripts.
Python, C# and JavaScript/TypeScript apps still need their runtime installed,
and Linux apps need the Qt Widgets runtime.
