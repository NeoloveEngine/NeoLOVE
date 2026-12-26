-- Moves an entity up and down around the place that it starts at.
local Bob = {
	height = Inspector(10),
	-- How long it takes to go up and down once.
	seconds = Inspector(2),
}
if IComponentPicker then
	IComponentPicker(Bob)
end

function Bob.awake(_, self)
	self.time = 0
	self.offset = 0
end

function Bob.update(entity, self, dt)
	self.time += dt
	-- Only the difference, so that other scripts can move the entity, too.
	local offset = math.sin(self.time / math.max(self.seconds, 0.01) * math.pi * 2) * self.height
	entity.y += offset - self.offset
	self.offset = offset
end

return Bob
