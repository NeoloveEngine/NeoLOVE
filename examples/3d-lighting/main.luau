--!strict
--!native
--!optimize 2

app.bg = Color4(5, 7, 12, 255)
app.setMaxFps(240)
app.setShowFps(false)
app.setAntiAliasing("high")
environment3d.setGradient(Color4(52, 72, 105, 255), Color4(5, 7, 12, 255))
environment3d.setIntensity(0.35)

local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 4.8)
cameraEntity.position_z = 12
cameraEntity.rotation_x = -18
local camera = ecs.addComponent(cameraEntity, core.Camera3D)
camera.fov = 52
camera.far_clip = 30
camera:SetActive()

local sunEntity = ecs.newEntity("Shadow sun", ecs.root, -4, 8)
sunEntity.position_z = 5
sunEntity.rotation_x = -89
sunEntity.rotation_y = 0
local sun = ecs.addComponent(sunEntity, core.Light3D)
sun.kind = "directional"
sun.color = Color4(255, 235, 205, 255)
sun.intensity = 2.5
sun.casts_shadows = true
sun.shadow_bias = 0.00035

local fillEntity = ecs.newEntity("Fill", ecs.root, 5, 3)
fillEntity.position_z = 3
local fill = ecs.addComponent(fillEntity, core.Light3D)
fill.kind = "point"
fill.color = Color4(70, 125, 255, 255)
fill.intensity = 2
fill.range = 11
fill.casts_shadows = true
fill.shadow_bias = 0.0001

local cube = assets.primitiveMesh("cube")
local groundMesh = assets.primitiveMesh("plane", {
	width = 13,
	depth = 8,
	segments_x = 3,
	segments_z = 3,
})
local groundMaterial = assets.newMaterial3D({
	name = "Shadow receiver",
	color = Color4(210, 215, 225, 255),
	metallic = 0.0,
	roughness = 0.82,
})
local ground = ecs.newEntity("Ground receiver", ecs.root, 0, -0.15)
ground.position_z = 0
local groundRenderer = ecs.addComponent(ground, core.MeshRenderer3D)
groundRenderer.primitive = "none"
groundRenderer.mesh = groundMesh
groundRenderer.material = groundMaterial
groundRenderer.casts_shadows = false
groundRenderer.receives_shadows = true
groundRenderer.double_sided = true

local colors = {
	Color4(220, 72, 58, 255),
	Color4(56, 168, 230, 255),
	Color4(232, 172, 48, 255),
	Color4(92, 210, 120, 255),
}
for index = 1, 4 do
	local x = (index - 2.5) * 2.4
	local entity = ecs.newEntity("Shadow caster " .. tostring(index), ecs.root, x, 1.1 + (index % 2) * 0.7)
	entity.position_z = -0.4 + index * 0.35
	entity.rotation_x = 12 + index * 7
	entity.rotation_y = 18 + index * 13
	entity.scale_x = 0.8
	entity.scale_y = 0.8 + index * 0.14
	entity.scale_z = 0.8
	local renderer = ecs.addComponent(entity, core.MeshRenderer3D)
	renderer.primitive = "none"
	renderer.mesh = cube
	renderer.material = assets.newMaterial3D({
		name = "Caster " .. tostring(index),
		color = colors[index],
		metallic = 0.12 * index,
		roughness = 0.6 - index * 0.08,
	})
	renderer.casts_shadows = true
	renderer.receives_shadows = true
end


environment3d.setAmbient(Color4(190, 210, 255, 255), Color4(130, 110, 90, 255), 0.35)
sun.shadow_distance = 30
sun.shadow_softness = 1.5
local spotEntity = ecs.newEntity("Spot", ecs.root, -2, 5)
spotEntity.position_z = 3
spotEntity.rotation_x = -60
local spot = ecs.addComponent(spotEntity, core.Light3D)
spot.kind = "spot"
spot.color = Color4(255, 145, 75, 255)
spot.intensity = 3.0
spot.range = 10
spot.spot_angle = 60
spot.shadow_strength = 0.8
spot.shadow_bias = 0.0001

local cutout = assets.newImage(16, 16, Color4(80, 220, 120, 255))
for y = 0, 15 do
    for x = 0, 15 do
        if (math.floor(x / 4) + math.floor(y / 4)) % 2 == 0 then
            cutout:setPixel(x, y, Color4(80, 220, 120, 0))
        end
    end
end
local cutoutEntity = ecs.newEntity("Cutout", ecs.root, 0, 2.7)
cutoutEntity.position_z = 1
cutoutEntity.scale_x = 1.25
cutoutEntity.scale_z = 1.25
local cutoutRenderer = ecs.addComponent(cutoutEntity, core.MeshRenderer3D)
cutoutRenderer.primitive = "plane"
cutoutRenderer.material = assets.newMaterial3D({
    color = Color4(255, 255, 255, 255),
    metallic = 0, roughness = 1, alpha_mode = "mask",
    alpha_cutoff = 0.5, base_color_texture = cutout, double_sided = true,
})
cutoutRenderer.casts_shadows = true
