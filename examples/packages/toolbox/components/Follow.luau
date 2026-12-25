-- Moves smoothly after another entity, in 2D and 3D.
local toolbox = require("../motion")

local Follow = {
	target = Inspector(IEntity),
	-- Used if no target is set: the closest entity with this tag.
	tag = Inspector("Player"),
	speed = Inspector(5),
	-- It stays this far away.
	distance = Inspector(0),
}
if IComponentPicker then
	IComponentPicker(Follow)
end

function Follow.update(entity, self, dt)
	local target = self.target or toolbox.nearest(entity, self.tag)
	if not target or toolbox.distance(entity, target) <= self.distance then
		return
	end
	entity.x = toolbox.damp(entity.x, target.x, self.speed, dt)
	entity.y = toolbox.damp(entity.y, target.y, self.speed, dt)
	entity.position_z = toolbox.damp(entity.position_z or 0, target.position_z or 0, self.speed, dt)
end

return Follow
