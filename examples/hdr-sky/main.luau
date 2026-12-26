--!strict

-- The sky is the only light here: there is no Light3D.
app.setAntiAliasing("high")
local environment = ecs.newEntity("Environment", ecs.root, 0, 0)
local sky = ecs.addComponent(environment, core.Environment3D)
sky.mode = "equirectangular"
sky.texture = assets.loadImage("assets/evening.hdr")
sky.rotation = 150
-- Like a shorter exposure: the picture gets darker, and the sun stays bright.
sky.intensity = 0.4

local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 1.6)
cameraEntity.position_z = 7
cameraEntity.rotation_x = -5
local camera = ecs.addComponent(cameraEntity, core.Camera3D)
camera.fov = 55
camera:SetActive()

local function ball(name: string, x: number, y: number, color: Color4Value, metallic: number, roughness: number)
	local entity = ecs.newEntity(name, ecs.root, x, y)
	local renderer = ecs.addComponent(entity, core.MeshRenderer3D)
	renderer.primitive = "sphere"
	renderer.material = assets.newMaterial3D({
		color = color,
		metallic = metallic,
		roughness = roughness,
	})
end

-- From polished to rough: metal above, plastic below.
for index = 0, 4 do
	local x = (index - 2) * 1.5
	ball("Metal " .. index, x, 2.2, Color4(240, 225, 205), 1, index / 4)
	ball("Plastic " .. index, x, 0.7, Color4(200, 60, 45), 0, index / 4)
end

local floor = ecs.newEntity("Floor", ecs.root, 0, 0)
floor.scale_x = 14
floor.scale_z = 10
local floorRenderer = ecs.addComponent(floor, core.MeshRenderer3D)
floorRenderer.primitive = "plane"
floorRenderer.material = assets.newMaterial3D({ color = Color4(150, 150, 150), metallic = 0, roughness = 0.9 })
