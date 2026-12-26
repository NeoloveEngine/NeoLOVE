# Multiplayer

Play together over Steam, in 2D and 3D games, in any language. You say what everyone
should see, and the package does the rest: lobbies, friends and invitations, moving things
smoothly, prediction, and lag compensation. Without Steam it plays over the local network,
so you can try your game with two windows on one computer.

This is a whole game in which everyone sees everyone:

```luau
local net = packages.require("multiplayer")

net.define("Player", {
	build = function()
		local entity = ecs.newEntity("Player", ecs.root, 0, 0)
		entity.size_x, entity.size_y = 40, 40
		ecs.addComponent(entity, core.Rect2D)
		return entity
	end,
})
net.setCharacter("Player", { x = 200, y = 200 })
net.play()

ecs.addSystem({
	update = function(_, dt)
		local me = net.me()
		if me and me.character and input.isKeyDown("d") then
			me.character.x += 200 * dt
		end
	end,
})
```

Start it twice. The second window joins the first one, and each moves its own square.

Two larger games are in the folder `examples` of the package: `coins-2d.luau` and
`arena-3d.luau`. Copy one over your `main.luau` to play it.

## Install

In the editor, open **Packages…** in the menu at the top left, click **Install a file…** and
choose `multiplayer.neopackage`. In a terminal, inside the project's folder:

```sh
neolove package add multiplayer.neopackage
```

It has libraries for Windows (x64), Linux (x64 and ARM) and macOS (Intel and Apple), so
nothing needs to be compiled. It does not work on phones and on the web.

### Steam

1. Get the [Steamworks SDK](https://partner.steamgames.com/downloads/list). Copy the library
   for your system from its folder `redistributable_bin` to the same place in a folder
   `steamworks` of your project. This package can't include Valve's files.

   | System | File |
   | --- | --- |
   | Windows | `steamworks/win64/steam_api64.dll` |
   | Linux | `steamworks/linux64/libsteam_api.so` |
   | macOS | `steamworks/osx/libsteam_api.dylib` |

2. Write your App ID in a file `steam_appid.txt` in the project. Until you have one, use
   `480`, which Valve gives everyone for tests. Do not ship that one: with it you share the
   lobbies of everyone who tests something.
3. Start Steam, and then the game. `net.stats().transport` says `steam` if it works. If not,
   the reason is printed.

Two players on Steam need two accounts on two computers. To test alone, use
`net.config{ transport = "lan" }`.

## The idea

One player is the **host**. The game runs there for real, and the others see it. The host
is the first one who plays, so you need no server.

- **What the host spawns, everyone gets**, also those who join later.
- **What belongs to a player, that player moves.** Everything else is moved by the host.
- **Set fields as always.** There is nothing to call after `entity.x = 5`.

`net.isHost()` is also `true` when nobody is online, so a game with
`if net.isHost() then` works alone, too.

## Play, host and join

```luau
net.play()                       -- joins an open game, or hosts one
net.host({ maxPlayers = 4 })     -- hosts one
net.join("ABCDE")                -- joins with the code that net.code() gave the host
net.invite()                     -- opens Steam's window to invite friends
net.leave()
```

Friends can also choose **Join Game** in Steam. For a list of games in a menu:

```luau
net.list(function(games)
	for _, game in games do
		print(game.title, game.players, game.maxPlayers, game.password)
	end
	if games[1] then
		net.join(games[1])
	end
end)
```

`net.join` and `net.play` can have a function at the end, which gets `true`, or `false` and
the reason. `net.host`, `net.play`, `net.join`, `net.list` and `net.config` take these
options:

| Option | Meaning | Without it |
| --- | --- | --- |
| `maxPlayers` | How many can play, with the host. 250 at most. | 8 |
| `title` | The name of this game in lists | The title of the window |
| `password` | Who joins must give the same | None |
| `hidden` | Not in lists. The code and invitations work. | `false` |
| `friendsOnly` | Only friends on Steam see it | `false` |
| `name` | The name of the player | The one on Steam |
| `transport` | `"auto"`, `"steam"`, `"lan"` or `"offline"` | `"auto"`: Steam if it can be used, or else the local network |
| `version` | Only the same versions play together | `version` in `neolove.toml` |
| `game` | Tells games apart | `name` in `neolove.toml` |
| `appId` | The App ID, instead of the file | |
| `sendRate` | How often the world is sent, 5 to 60 times a second | 30 |
| `messagesPerSecond` | How many messages a player may send | 120 |
| `port` | For the local network | 27780 |
| `dedicated` | The host is not a player | `false` |

## Players

```luau
net.onJoin(function(player) print(player.name, "is here") end)
net.onLeave(function(player, reason) print(player.name, "left:", reason) end)
```

| Field | Meaning |
| --- | --- |
| `id`, `name`, `steamId` | The number, from 1 for the host, the name, and the Steam ID as text |
| `isMe`, `isHost`, `ping` | `ping` is in milliseconds |
| `character` | The entity that the player controls, if there is one now |
| `data` | What the host writes in it, everyone reads: `player.data.score = 3` |

`net.setCharacter(name, fields)` gives everyone a character. `fields` can be a function
that gets the player, to give each a place or a color. `net.respawn(player)` makes a new one.
A character disappears with its player.

## Things that everyone sees

`net.spawn` makes one, on the host. Its name is that of a prefab, such as
`"prefabs/crate"`, or one that you described with `net.define`:

```luau
net.define("Crate", {
	prefab = "prefabs/crate",
	sync = { "health", "open" },
})
local crate = net.spawn("Crate", { x = 100, y = 50, health = 30 })
crate.health -= 5
net.despawn(crate)
```

Places, sizes and rotations always travel. Name other fields in `sync`. Give an entity
to a player with `net.spawn("Car", { owner = player })` or `net.setOwner(car, player)`.

| Field of `net.define` | Meaning |
| --- | --- |
| `prefab`, `build` | What it looks like: a prefab, or a function that gets the fields and returns an entity |
| `sync` | Names of fields that everyone gets |
| `smooth` | Names of those that glide from number to number |
| `range` | Only players whose character is this near get it. Large worlds need it. |
| `ownerOnly` | Only its owner gets it, such as an inventory |
| `movedBy` | `"host"` if the owner must not move it |
| `maxSpeed` | How far the owner may move it in a second. The host corrects more than that. |
| `input`, `step`, `state` | For [prediction](#no-cheating-and-no-waiting) |

A script of an entity runs for everybody. If only its owner should do something, start with:

```luau
if not net.isMine(entity) then
	return
end
```

### Entities of a scene

Add the component **Networked** of this package to an entity in the editor. The host moves it
and everyone sees it. **Sync** and **Smooth** name fields, with commas between them. In
code, `net.share(entity)` does the same. `net.loadScene("scenes/two.neoscene")` takes
everyone to another scene.

## Messages

```luau
-- A player asks, the host decides.
net.toServer("open", door)
net.onServer("open", function(player, door)
	door.open = true
	net.toAll("sound", "creak")
end)
net.onClient("sound", function(name) print(name) end)

-- A question with an answer.
net.answer("price", function(player, item) return 25 end)
net.ask("price", "sword", function(price) print(price) end)
```

Numbers, texts, booleans, tables, players and shared entities can be sent. They arrive, and
in order. Messages that come many times a second and may get lost, such as where someone
points, can be `net.fast("point")`.

:::warning
Players can change their game. On the host, check what a message says before you
believe it: is the player near the door, and is the number a number?
:::

What everybody should know, also those who come later, belongs in `net.state`:

```luau
if net.isHost() then
	net.state.round = 2
end
net.onChange("round", function(round) print("Round", round) end)
```

## No cheating, and no waiting

A player who moves its own character can also fly. If that matters, let the host move it.
Then a key would take effect only after a trip to the host and back, so the package
**predicts**: the player's computer does the step at once, the host does it for real, and
if they do not agree, the player's computer goes back and does the steps since then again.
You write only the step:

```luau
net.define("Hero", {
	build = newHero,
	state = { "fall" },
	input = function(hero)
		return { x = input.getAxis("left", "right"), jump = input.isKeyDown("space") }
	end,
	step = function(hero, keys, dt)
		if hero.y < 200 then
			hero.fall = (hero.fall or 0) + 900 * dt
		else
			hero.fall = if keys.jump then -400 else 0
		end
		hero.x += keys.x * 200 * dt
		hero.y = math.min(hero.y + hero.fall * dt, 200)
	end,
})
```

`input` runs only for its player. `step` runs 60 times a second and must do the same with
the same keys: use only the entity, the keys and `dt`, and name every field that it
remembers in `state`. Keep sounds and effects out of it, or ask `net.isReplaying()`.

**Shots** hit what the player saw. The others move on while a shot travels, so let the
host look at the past:

```luau
net.onServer("shoot", function(player, x, y, z, dx, dy, dz)
	local hit = net.rewind(player, function()
		return physics3d.raycast(x, y, z, dx, dy, dz, 100)
	end)
end)
```

In the function, everything that is shared is where that player saw it.

## Test it like the internet

```luau
net.simulate({ ping = 120, jitter = 30, loss = 5 })   -- milliseconds, and percent
print(net.stats().ping, net.stats().loss)
```

## All functions

| Function | What it does |
| --- | --- |
| `config(options)` | Sets options for all later games |
| `host(options)`, `play(options, call)`, `join(where, options, call)`, `list(options, call)`, `leave()` | Start and end a game. `where` is a code, a game of a list, or an address on the local network. |
| `invite(steamId)` | Invites a friend, or opens Steam's window. Returns `false` if it can't. |
| `kick(player, reason)`, `ban(player, reason)` | Remove a player |
| `status()` | `offline`, `searching`, `joining`, `playing` or `hosting` |
| `isOnline()`, `isHost()`, `code()`, `address()` | About this game |
| `me()`, `players()`, `player(id)` | Players |
| `setCharacter(name, fields)`, `respawn(player)` | Characters |
| `setFocus(player, x, y, z)` | On the host: where `range` counts from, instead of the character |
| `define(name, options)`, `spawn(name, fields)`, `despawn(entity)`, `share(entity, name, options)` | Shared entities |
| `isMine(entity)`, `owner(entity)`, `setOwner(entity, player)` | Who moves it |
| `teleport(entity, x, y, z, rotation)` | Puts it there without gliding |
| `show(entity, players)` | Only these players see it. Without players, all do. |
| `entities(name)` | The shared entities of a name, or all |
| `loadScene(path)` | Everyone goes to a scene |
| `toServer(name, ...)`, `toAll(name, ...)`, `toPlayer(player, name, ...)`, `toOthers(player, name, ...)` | Send a message. `toOthers` goes to all but that player. |
| `onServer(name, call)`, `onClient(name, call)` | Get messages |
| `fast(names...)`, `ask(name, ..., call)`, `answer(name, call)` | See [Messages](#messages) |
| `state`, `onChange(name, call)`, `onChange(entity, field, call)`, `onData(name, call)` | Values, and what to do when they change |
| `rewind(player, call)`, `isReplaying()` | See [No cheating, and no waiting](#no-cheating-and-no-waiting) |
| `time()`, `ping(player)`, `stats()`, `simulate(options)` | Numbers. `time()` is the same for everyone. |
| `onStart`, `onStop(reason)`, `onCode`, `onJoin`, `onLeave`, `onSpawn(entity, name)`, `onDespawn`, `onCharacter`, `onOwner`, `onScene` | Call a function when it happens. Each returns a function that ends that. |

## Good to know

- When the host leaves, the game ends for all. `net.onStop` says why.
- Over Steam, Valve encrypts everything and hides the addresses of players. The local
  network is **not** encrypted. Use it for tests and among friends.
- Physics bodies are simulated by their owner, and glide for the others.

## Make the package

From the folder of a project that has this folder in `packages/multiplayer`:

```sh
neolove package pack multiplayer
```

This compiles the library for your own system. The code is in `native`, and
`cargo test --lib` there runs its tests.
