local Machine = {}

-- Something that is always in one of several states, such as an enemy:
--
--   machine({
--       idle = { update = function(self) if seen() then self.go("chase") end end },
--       chase = { enter = roar, update = run, leave = rest },
--   }, "idle")
--
-- Call its `update(dt)` every frame.
function Machine.new(states, first: string)
	local self = { state = nil :: string? }

	function self.go(name: string)
		local new = states[name]
		assert(new, `the machine has no state named {name}`)
		local old = states[self.state]
		if old and old.leave then
			old.leave(self)
		end
		self.state = name
		if new.enter then
			new.enter(self)
		end
	end

	function self.update(dt: number)
		local state = states[self.state]
		if state.update then
			state.update(self, dt)
		end
	end

	self.go(first)
	return self
end

return Machine
