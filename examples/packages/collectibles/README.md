# Collectibles

Coins, gems and hearts to pick up, with pictures and sounds, for 2D and 3D games.
It uses the package `toolbox`.

## Install

Add `toolbox` first, then `collectibles.neopackage`. In a terminal, inside the
project's folder:

```sh
neolove package add toolbox.neopackage
neolove package add collectibles.neopackage
```

## Use

1. Give the player a **Tag** component with the tag `Player`.
2. Open **Packages…**, choose Collectibles, and click **Place** next to a prefab.
   `coin`, `gem` and `heart` are for 2D scenes, `coin-3d` for 3D.

They disappear with a sound when the player touches them. To count them:

```luau
local collectibles = packages.require("collectibles")

collectibles.onCollected(function(kind, total)
	print(kind, total)
end)
packages.spawn("collectibles", "prefabs/coin", nil, { x = 200, y = 120 })
```

| Function | What it does |
| --- | --- |
| `onCollected(call)` | Calls a function with the kind and the new total. Returns a function that stops that. |
| `total(kind)` | How many of a kind were collected. |
| `reset()` | Starts to count from 0. |

The component `Collectible` turns an entity of your own into something to pick up.
