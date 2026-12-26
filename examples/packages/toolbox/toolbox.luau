-- Games get this table with packages.require("toolbox").
local motion = require("./motion")
local timers = require("./timers")
local machine = require("./machine")

local Toolbox = {
	-- Movement: numbers in, numbers out.
	damp = motion.damp,
	approach = motion.approach,
	remap = motion.remap,
	turn = motion.turn,
	-- Entities, in 2D and 3D.
	distance = motion.distance,
	nearest = motion.nearest,
	-- Time.
	after = timers.after,
	every = timers.every,
	cooldown = timers.cooldown,
	-- States.
	machine = machine.new,
}

-- 125 seconds as "2:05".
function Toolbox.clock(seconds: number): string
	local whole = math.max(0, math.floor(seconds))
	return string.format("%d:%02d", whole // 60, whole % 60)
end

return Toolbox
