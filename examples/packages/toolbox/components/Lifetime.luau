-- Removes an entity after some time, such as an effect or a bullet.
local Lifetime = {
	seconds = Inspector(3),
}
if IComponentPicker then
	IComponentPicker(Lifetime)
end

function Lifetime.awake(_, self)
	self.left = self.seconds
end

function Lifetime.update(entity, self, dt)
	self.left -= dt
	if self.left <= 0 then
		ecs.deleteEntity(entity)
	end
end

return Lifetime
