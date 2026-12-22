# Writing NeoLOVE documentation

The [engine manual](manual/overview.md) consists of individual Markdown pages in
`docs/manual/` and a few standalone guides registered in
`src/manual_source.rs`. The editor and MCP documentation tools embed the same
catalog when NeoLOVE is built. Each Markdown file defines one page. New files in `docs/manual/` are
discovered automatically at build time.

## Create or update a page

Create a Markdown file in `docs/manual/` with the slug as its filename. Use
a unique, persistent slug and a short title. For a component, use
`component-<lowercase-name>`. For a practical guide, use `recipe-<task>`.
The editor groups these pages under Components and How-to guides. The first
level-one heading supplies the navigation title. To use a shorter navigation
title, include an optional page marker on the first line as shown below.

```markdown
<!-- page: component-example2d | Example2D -->
# Example2D

Explain what the component does and when a developer attaches it.

## Fields

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| ... | ... | ... | ... |

## Methods and events

Document the signatures and behavior of each public method or callback.

## Example

Show the necessary setup and a working example.

## Edge cases

Describe behavior at the limits of the API.

## Related pages

Link to other manual pages using their slugs.
```

Keep the page marker outside code fences. Each page starts with one unique level-one
heading. Subheadings should use levels two and three. Keep existing page slugs
and heading anchors stable so links and MCP clients continue to work. Within an individual page file, use
`[Fields](#fields)` for a heading on the current page. Link to another individual
page with `[Sprite2D](component-sprite2d.md)` or
`[Sprite2D fields](component-sprite2d.md#fields)`. From a file outside the
manual directory, use the correct relative path, e.g.
`[Sprite2D](manual/component-sprite2d.md)` from a file in `docs/`. These links
work in the embedded manual and in the repository.

## Document the contract

Start with the purpose and prerequisites. Use short paragraphs and tables for
parameter and field reference where it makes the information easier to scan.

- Name fields, parameters, return types and defaults exactly as implemented.
- State units, coordinate spaces, value ranges, nil/null handling, index bases,
  ordering, ownership and lifetime where they matter.
- For methods, explain effects, return values, errors and behavior for missing
  entities or components, disabled state, invalid inputs and repeated calls.
- For callbacks, state when they fire, their arguments, order and what happens
  when the entity or component is removed.
- Identify platform and runtime differences and give the applicable alternatives.
- Distinguish actual engine behavior from recommendations and implementation
  details. Shared field names and aliases should link to the same contract.

Verify claims in the runtime implementations (for example `src/core.rs`,
`src/physics3d.rs`, or the module responsible for the API). The editor component
defaults and inspector schema live in `src/editor/scene.rs`. Compare the public
declarations in `src/project_template/` and `src/native_sdk/` with the runtime.
Declarations alone do not establish edge-case behavior.

## Language-adaptive examples

NeoLOVE supports Luau, Python, C#, JavaScript, TypeScript, Rust, C and C++.
Write the explanation in language-neutral terms. Use the names developers see in
their binding and provide examples in all supported languages wherever the API is
available. For native code, verify the actual native SDK. If a binding or platform
does not expose the API, explicitly identify that limitation and its workaround
when one exists.

The following is the supported language-tab format. Each branch contains ordinary
Markdown and one or more fenced code blocks. Include a blank line around the
fences.

~~~~markdown
::: tabs
== Luau

```luau
print("Hello")
```

== Python

```python
print("Hello")
```

== C#

```csharp
game.Print("Hello");
```

== JavaScript

```javascript
console.log("Hello");
```

== TypeScript

```typescript
console.log("Hello");
```

== Rust

```rust
neolove::print("Hello");
```

== C

```c
neo_print("Hello");
```

== C++

```cpp
neo::print("Hello");
```
:::
~~~~

The samples above are fragments to place inside a script or native callback.
Use the engine logger so output appears in the editor Runtime console.

Follow the language's project templates in `src/project_template/` and native
SDKs. New component examples should use idiomatic lifecycle patterns:

| Language | Component pattern |
| --- | --- |
| Luau | Module table with lifecycle functions, returned by the script |
| Python | `@component` class with `self.entity` |
| C# | `ScriptComponent`, `OnUpdate(dt)`, typed `game.Ecs` and `game.Core` |
| JavaScript / TypeScript | `neolove.component({...})` and `this.entity` |
| Rust | Registration function `component(script)` with `script.on_update` |
| C | `NEO_TYPED_UPDATE` and `NEO_COMPONENT` |
| C++ | `NEO_COMPONENT` and `on_update` |

Use normal boolean and null checks appropriate for the language. Prefer typed
APIs where exposed. Remember that native fields and functions may have snake_case
names. C represents some string choices as enums, so copy the exact constant
from `neolove_api.h`. Lua relative imports start with `./`, `../`, or `@`;
Node TypeScript relative imports include the `.ts` extension. Standard C11
does not define `M_PI`. Engine sequence indices are one-based when accessing
the engine directly, while the native SDK list adapters and ordinary host
arrays can expose zero-based indexing. `GetComponent` finds an
entity's components; see [Finding components](manual/ecs.md#finding-components).

Describe coordinate conventions near any relevant examples. NeoLOVE 2D
`rotation` is radians. 3D positions use `x`, `y`, and `position_z`. 3D Euler `rotation_x/y/z` are degrees, with forward
along -Z at zero yaw and positive yaw rotating toward -X.

A Luau definition block introduced by "**Shared API contract**" is replaced for
every other language with that language's own declaration of the same type. If
the binding has no such declaration, the block is left out. Luau examples need
language tabs: the documentation tests reject a bare Luau fence that a reader
of another language would see.

The editor selects the project's language automatically. The reader can override
it in the Docs window. When a group has no matching branch, the editor can show
a labelled Luau fallback. Do not rely on that fallback for public APIs that support
other languages. Use ordinary fenced blocks for language-independent shell,
configuration, GLSL or JSON, and label any snippets that apply to a specific
platform or runtime. Keep code fences short enough to read at narrow window
sizes. Code fences are highlighted according to their language tag.

## Write a practical guide

A recipe covers a concrete task, such as following a path or implementing a
first-person controller. Include the scene setup, relevant components, script
location and lifecycle, a complete working example, expected results and
failure cases. Explain the algorithm and choices independently of the syntax.
Link from the recipe to each component reference it uses.

## Review before merging

Run the recipe examples in small projects for each supported language, including
representative invalid inputs. Launch `neolove mcp --project DIR` and call
`run_test` with scripted input and assertions. For example, the following
arguments test a movement script and a startup log:

```json
{
  "frames": 30,
  "inputs": [
    {"frame": 0, "action": "key_down", "key": "right"},
    {"frame": 29, "action": "key_up", "key": "right"}
  ],
  "expect": [
    {"entity": "Player", "field": "x", "greater_than": 0},
    {"log_contains": "Controller ready"}
  ]
}
```

See the [MCP testing reference](mcp.md) for additional assertions. For an
example with platform-specific capabilities, test on the applicable platform.
Check field defaults and behavior against the source. Ask another reviewer to
explain how they would apply the page without additional context. Have them
identify ambiguous wording, missing prerequisites, inconsistencies between
language branches, edge cases and incorrect API names. Resolve those findings.

Open the Docs window and inspect the page in each example language. Check that
heading links, code copy, search, wrapping, tables, navigation and the outline
work. Run the documentation tests with:

```sh
cargo test --bin neolove editor::docs
```

When the page or its slug changes, verify the MCP `read_docs` and `search_docs`
tools still find it.
