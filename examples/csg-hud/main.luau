--!strict
app.bg = Color4(30, 37, 50, 255)
app.setShowFps(false)
environment3d.setGradient(Color4(95, 118, 155, 255), Color4(30, 37, 50, 255))
environment3d.setAmbient(Color4(200, 220, 255, 255), Color4(145, 120, 100, 255), 0.4)
postprocess.add("tonemap", {operator = "aces", exposure = -0.2})

local cameraEntity = ecs.newEntity("Camera", ecs.root, 0, 3.3)
cameraEntity.position_z = 7
cameraEntity.rotation_x = -16
local camera = cameraEntity:AddComponent(core.Camera3D)
camera.fov = 48
camera:SetActive()

local sunEntity = ecs.newEntity("Sun", ecs.root, 0, 5)
sunEntity.rotation_x = -48
sunEntity.rotation_y = -25
local sun = sunEntity:AddComponent(core.Light3D)
sun.kind = "directional"
sun.intensity = 3
sun.shadow_distance = 25
sun.shadow_softness = 1.5

local lampEntity = ecs.newEntity("Fill", ecs.root, 2, 2)
lampEntity.position_z = 3
local lamp = lampEntity:AddComponent(core.Light3D)
lamp.color = Color4(100, 165, 255, 255)
lamp.intensity = 3
lamp.range = 7
lamp.falloff = 3
lamp.specular_strength = 0.6

local floor = ecs.newEntity("Floor", ecs.root, 0, -0.35)
local floorRenderer = floor:AddComponent(core.MeshRenderer3D)
floorRenderer.primitive = "cube"
floorRenderer.primitive_size_x = 12
floorRenderer.primitive_size_y = 0.3
floorRenderer.primitive_size_z = 10
floorRenderer.color = Color4(150, 161, 175, 255)
local floorCollider = floor:AddComponent(core.Collider3D)
floorCollider.size_x = 12
floorCollider.size_y = 0.3
floorCollider.size_z = 10

local arch = ecs.newEntity("Subtracted arch", ecs.root, 0, 1)
local shape = arch:AddComponent(core.MeshRenderer3D)
shape.primitive = "cube"
shape.primitive_size_x = 3
shape.primitive_size_y = 2.4
shape.primitive_size_z = 0.8
shape.csg_operation = "difference"
shape.csg_primitive = "cylinder"
shape.csg_position_y = -0.35
shape.csg_rotation_x = 90
shape.csg_scale_x = 1.6
shape.csg_scale_y = 2
shape.csg_scale_z = 1.6
shape.color = Color4(225, 155, 78, 255)
local archCollider = arch:AddComponent(core.Collider3D)
archCollider.shape = "mesh"

local ball = ecs.newEntity("Ball", ecs.root, 0, 3)
local ballRenderer = ball:AddComponent(core.MeshRenderer3D)
ballRenderer.primitive = "sphere"
ballRenderer.primitive_radius = 0.3
ballRenderer.color = Color4(79, 191, 245, 255)
local body = ball:AddComponent(core.Rigidbody3D)
body.mass = 2
body.continuous_collision = true
body.max_linear_speed = 15
local collider = ball:AddComponent(core.Collider3D)
collider.shape = "sphere"
collider.radius = 0.3
collider.restitution = 0.45

local hud = ecs.newEntity("HUD", ecs.root, 16, 16)
hud:AddComponent(core.ScreenSpace)
local buttonEntity = ecs.newEntity("Launch", hud, 0, 0)
buttonEntity.size_x = 132
buttonEntity.size_y = 42
local button = buttonEntity:AddComponent(core.Button)
button.text = "Launch ball"
button.background_color = Color4(235, 242, 250, 255)
button.hover_background_color = Color4(214, 228, 246, 255)
button.text_color = Color4(24, 43, 70, 255)
button.hover_text_color = button.text_color
button.corner_radius = 12
button.onClick = function()
    body:addImpulse({x = 0, y = 9, z = 0})
end
