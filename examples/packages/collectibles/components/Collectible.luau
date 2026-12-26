-- Something that the player picks up by touching it, in 2D and 3D.
local collectibles = require("../collectibles")
local toolbox = packages.require("toolbox")

local Collectible = {
	kind = Inspector("coin"),
	-- How much it adds to the total.
	worth = Inspector(1),
	-- Who can take it: entities with this tag.
	collector = Inspector("Player"),
	-- How close they have to be.
	radius = Inspector(48),
	sound = Inspector(IAudio),
}
if IComponentPicker then
	IComponentPicker(Collectible)
end

function Collectible.update(entity, self)
	local collector, distance = toolbox.nearest(entity, self.collector)
	if not collector or distance > self.radius then
		return
	end
	-- An empty field holds the type itself.
	if self.sound and self.sound ~= IAudio then
		audio.playOnce(self.sound, 0.6)
	end
	collectibles.collect(self.kind, self.worth)
	ecs.deleteEntity(entity)
end

return Collectible
