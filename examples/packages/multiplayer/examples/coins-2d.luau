-- Coin rush, for a 2D project: everyone sees everyone, and collects coins.
-- Move with WASD, press I to invite friends. Copy this over main.luau to try it.
local net = packages.require("multiplayer")

input.bindAction("left", { "a", "left" })
input.bindAction("right", { "d", "right" })
input.bindAction("up", { "w", "up" })
input.bindAction("down", { "s", "down" })

app.bg = Color4(24, 28, 40, 255)

local function box(name: string, size: number, color: any): any
	local entity = ecs.newEntity(name, ecs.root, 0, 0)
	entity.size_x, entity.size_y = size, size
	local shape = ecs.addComponent(entity, core.Rect2D)
	shape.color = color
	shape.corner_radius = size / 4
	return entity
end

local COLORS = { Color4(90, 170, 255, 255), Color4(255, 120, 120, 255), Color4(120, 220, 140, 255), Color4(220, 150, 255, 255) }

net.define("Player", {
	build = function(fields)
		return box("Player", 36, COLORS[(fields.look - 1) % #COLORS + 1])
	end,
})
net.define("Coin", {
	build = function()
		return box("Coin", 18, Color4(255, 210, 70, 255))
	end,
})

-- Everyone who joins gets one, also those who join later.
net.setCharacter("Player", function(player)
	return { x = 100 + player.id * 60, y = 200, look = player.id }
end)

local function newCoin()
	net.spawn("Coin", { x = math.random(40, 600), y = math.random(80, 400) })
end

net.onStart(function()
	if net.isHost() then
		for _ = 1, 5 do
			newCoin()
		end
	end
end)

local hudEntity = ecs.newEntity("HUD", ecs.root, 16, 16)
hudEntity.size_x, hudEntity.size_y = 500, 100
local hud = ecs.addComponent(hudEntity, core.TextBox)
hud.text = "Looking for a game…"
hud.color = Color4(255, 255, 255, 255)

ecs.addSystem({
	update = function(_, dt)
		local me = net.me()
		if not me then
			return
		end
		-- You move your own player at once. The others see it glide.
		if me.character then
			local x, y = input.getVector("left", "right", "up", "down")
			me.character.x += x * 240 * dt
			me.character.y += y * 240 * dt
		end
		-- Only the host decides who gets a coin.
		if net.isHost() then
			for _, coin in net.entities("Coin") do
				for _, player in net.players() do
					local hero = player.character
					if hero and math.abs(hero.x - coin.x) < 28 and math.abs(hero.y - coin.y) < 28 then
						player.data.coins = (player.data.coins or 0) + 1
						net.despawn(coin)
						newCoin()
						break
					end
				end
			end
		end
		if input.isKeyPressed("i") then
			net.invite()
		end
		local lines = { `Code: {net.code()}` }
		for _, player in net.players() do
			table.insert(lines, `{player.name}: {player.data.coins or 0}`)
		end
		hud.text = table.concat(lines, "\n")
	end,
})

-- Joins an open game, or hosts one if there is none.
net.play()
