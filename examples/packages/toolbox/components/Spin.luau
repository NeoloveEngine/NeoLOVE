-- Turns an entity all the time. In 3D it turns around its upright axis.
local Spin = {
	-- Degrees in a second.
	speed = Inspector(90),
}
if IComponentPicker then
	IComponentPicker(Spin)
end

function Spin.update(entity, self, dt)
	entity.rotation = (entity.rotation + self.speed * dt) % 360
	entity.rotation_y = ((entity.rotation_y or 0) + self.speed * dt) % 360
end

return Spin
