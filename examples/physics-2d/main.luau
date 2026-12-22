-- Run with: neolove run examples/physics-2d
window.x, window.y = 640, 360

local function rectangle(name, parent, x, y, width, height, color)
    local entity = ecs.newEntity(name, parent, x, y)
    entity.size_x, entity.size_y = width, height
    local renderer = entity:AddComponent(core.Rect2D)
    renderer.color = color
    return entity
end
local background = rectangle("Background", ecs.root, 0, 0, 640, 360, Color4(248, 249, 251))
background.z = -100
local floor = rectangle("Floor", ecs.root, 0, 320, 640, 40, Color4(83, 94, 108))
local floorCollider = floor:AddComponent(core.Collider2D)
floorCollider.restitution = 0

-- A resting stack: the solver can sleep the whole island.
for i = 1, 6 do
    local box = rectangle("Stack " .. i, ecs.root, 90, 320 - i * 28, 28, 28, Color4(48, 125, 190))
    local body = box:AddComponent(core.Rigidbody2D)
    body.restitution = 0
    local collider = box:AddComponent(core.Collider2D)
    collider.restitution = 0
end

-- The parent has no shape: child hitboxes provide its collision and mass distribution.
local assembly = ecs.newEntity("Compound body", ecs.root, 230, 70)
local body = assembly:AddComponent(core.Rigidbody2D)
body.mass, body.restitution, body.freeze_rotation = 3, 0, true
local child = rectangle("Child hitbox", assembly, 10, 20, 50, 70, Color4(202, 99, 65))
local childCollider = child:AddComponent(core.Collider2D)
childCollider.restitution = 0

-- A kinematic platform transfers friction to a dynamic passenger.
local platform = rectangle("Moving platform", ecs.root, 410, 245, 140, 16, Color4(59, 139, 103))
local platformBody = platform:AddComponent(core.Rigidbody2D)
platformBody.is_kinematic = true
local collider = platform:AddComponent(core.Collider2D)
collider.friction, collider.restitution = 1, 0
platform:AddComponent({
    awake = function(_, self) self.time = 0 end,
    update = function(entity, self, dt)
        self.time += dt
        entity.x = 410 + math.sin(self.time) * 55
    end,
})
local passenger = rectangle("Passenger", ecs.root, 460, 210, 28, 28, Color4(207, 157, 48))
local passengerBody = passenger:AddComponent(core.Rigidbody2D)
passengerBody.restitution = 0
local passengerCollider = passenger:AddComponent(core.Collider2D)
passengerCollider.friction, passengerCollider.restitution = 1, 0
