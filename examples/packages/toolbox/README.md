# Toolbox

Small things that most games need, for 2D and 3D projects in every language.

## Install

Open **Packages…** in the editor's menu, click **Install a file…** and choose
`toolbox.neopackage`. In a terminal, inside the project's folder:

```sh
neolove package add toolbox.neopackage
```

## Components

They are in the editor's **Add Component** list.

| Component | What it does |
| --- | --- |
| `Spin` | Turns an entity all the time. |
| `Bob` | Moves an entity up and down. |
| `Follow` | Moves smoothly after another entity, or the closest one with a tag. |
| `Lifetime` | Removes an entity after some seconds. |

## Functions

```luau
local toolbox = packages.require("toolbox")

entity.x = toolbox.damp(entity.x, target.x, 5, dt)
toolbox.after(2, function() print("Two seconds later") end)
```

| Function | What it does |
| --- | --- |
| `damp(value, target, speed, dt)` | Moves a number smoothly to another. |
| `approach(value, target, step)` | Moves a number by at most `step`. |
| `remap(value, a, b, c, d)` | Turns a number between `a` and `b` into one between `c` and `d`. |
| `turn(from, to)` | The shortest way between two angles, in degrees. |
| `distance(a, b)` | How far apart two entities are. |
| `nearest(entity, tag)` | The closest entity with a tag, and its distance. |
| `after(seconds, call)`, `every(seconds, call)` | Timers. They return a function that stops them. |
| `cooldown(seconds)` | A function that says `true` at most once in so many seconds. |
| `machine(states, first)` | A state machine. `machine.luau` shows how to use it. |
| `clock(seconds)` | 125 seconds as `2:05`. |
