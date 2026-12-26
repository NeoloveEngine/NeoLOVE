-- A small arena, for a 3D project. The host decides where everyone is, so that nobody can
-- cheat, and prediction makes it feel as if there was no network. WASD moves, space jumps,
-- the mouse looks around and shoots. Copy this over main.luau to try it.
local net = packages.require("multiplayer")

input.bindAction("left", { "a", "left" })
input.bindAction("right", { "d", "right" })
input.bindAction("up", { "w", "up" })
input.bindAction("down", { "s", "down" })

local SPEED, JUMP, GRAVITY = 6, 7, 18

-- ---- The arena ------------------------------------------------------------------

local function block(name: string, x: number, y: number, z: number, sx: number, sy: number, sz: number, color: any)
	local entity = ecs.newEntity(name, ecs.root, x, y)
	entity.position_z = z
	local mesh = entity:addComponent(core.MeshRenderer3D)
	mesh.primitive = "cube"
	mesh.primitive_size_x, mesh.primitive_size_y, mesh.primitive_size_z = sx, sy, sz
	mesh.color = color
	local collider = entity:addComponent(core.Collider3D)
	collider.size_x, collider.size_y, collider.size_z = sx, sy, sz
end
block("Floor", 0, -0.5, 0, 40, 1, 40, Color4(120, 130, 145, 255))
block("Wall", 0, 1.5, -4, 8, 3, 1, Color4(225, 155, 78, 255))
block("Step", 6, 0.5, 3, 4, 1, 4, Color4(100, 165, 255, 255))

local sun = ecs.newEntity("Sun", ecs.root, 0, 10)
sun.rotation_x, sun.rotation_y = -50, -30
local light = sun:addComponent(core.Light3D)
light.kind = "directional"
light.intensity = 3

local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 2)
cameraEntity:addComponent(core.Camera3D):setActive()
local yaw, pitch = 0, 0

-- ---- The players ----------------------------------------------------------------

net.define("Hero", {
	build = function()
		local hero = ecs.newEntity("Hero", ecs.root, 0, 2)
		local body = hero:addComponent(core.CharacterController3D)
		body.radius, body.height = 0.4, 1.8
		local mesh = hero:addComponent(core.MeshRenderer3D)
		mesh.primitive = "cube"
		mesh.primitive_size_x, mesh.primitive_size_y, mesh.primitive_size_z = 0.7, 1.8, 0.7
		return hero
	end,
	-- Everyone sees the health.
	sync = { "health" },
	-- What `step` remembers from one step to the next.
	state = { "fall", "grounded" },
	-- Asked on the computer of the player.
	input = function()
		local x, z = input.getVector("left", "right", "up", "down")
		return { x = x, z = z, jump = input.isKeyDown("space"), yaw = yaw }
	end,
	-- Runs for the player at once, and for real on the host.
	step = function(hero, keys, dt)
		local body = hero:getComponent("CharacterController3D")
		local angle = math.rad(keys.yaw or 0)
		local x = (keys.x or 0) * math.cos(angle) + (keys.z or 0) * math.sin(angle)
		local z = (keys.z or 0) * math.cos(angle) - (keys.x or 0) * math.sin(angle)
		hero.fall = (hero.fall or 0) - GRAVITY * dt
		if keys.jump and hero.grounded then
			hero.fall = JUMP
		end
		local result = body:move(x * SPEED * dt, hero.fall * dt, z * SPEED * dt)
		hero.grounded = result.grounded
		if result.grounded then
			hero.fall = 0
		end
		hero.rotation_y = keys.yaw or 0
	end,
})
net.setCharacter("Hero", function(player)
	return { x = player.id * 2 - 4, y = 1.5, position_z = 6, health = 100 }
end)

-- ---- Shooting -------------------------------------------------------------------

net.onServer("shoot", function(player, dx, dy, dz)
	local hero = player.character
	if not hero or type(dx) ~= "number" or type(dy) ~= "number" or type(dz) ~= "number" then
		return
	end
	-- Where everyone was when the player saw them.
	local hit = net.rewind(player, function()
		return physics3d.raycast(hero.x + dx, hero.y + 0.6 + dy, hero.position_z + dz, dx, dy, dz, 60)
	end)
	for _, other in net.players() do
		local target = other.character
		if hit and target and target ~= hero and hit.entity_id == target.id then
			target.health -= 25
			if target.health <= 0 then
				player.data.wins = (player.data.wins or 0) + 1
				net.respawn(other)
			end
		end
	end
end)

ecs.addSystem({
	update = function()
		local me = net.me()
		local hero = me and me.character
		if not hero then
			return
		end
		local dx, dy = input.getMouseDelta()
		yaw -= dx * 0.15
		pitch = math.clamp(pitch - dy * 0.15, -80, 80)
		cameraEntity.x, cameraEntity.y, cameraEntity.position_z = hero.x, hero.y + 0.6, hero.position_z
		cameraEntity.rotation_x, cameraEntity.rotation_y = pitch, yaw
		if input.isMousePressed("left") then
			input.setMouseLocked(true)
			local up, side = math.rad(pitch), math.rad(yaw)
			net.toServer("shoot", -math.sin(side) * math.cos(up), math.sin(up), -math.cos(side) * math.cos(up))
		end
		if input.isKeyPressed("escape") then
			input.setMouseLocked(false)
		end
	end,
})

net.play()
