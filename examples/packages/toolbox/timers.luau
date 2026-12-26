local Timers = {}

local waiting: { any } = {}
local running = false

local function start()
	if running then
		return
	end
	running = true
	ecs.addSystem({
		update = function(_, dt)
			-- A copy, because a function can start other timers.
			for _, timer in table.clone(waiting) do
				if timer.stopped then
					continue
				end
				timer.left -= dt
				if timer.left <= 0 then
					if timer.again then
						timer.left += timer.again
					else
						timer.stopped = true
					end
					timer.call()
				end
			end
			for index = #waiting, 1, -1 do
				if waiting[index].stopped then
					table.remove(waiting, index)
				end
			end
		end,
	})
end

local function add(seconds: number, call, again: number?)
	assert(type(seconds) == "number" and seconds >= 0, "a timer needs a number of seconds")
	start()
	local timer = { left = seconds, call = call, again = again, stopped = false }
	table.insert(waiting, timer)
	return function()
		timer.stopped = true
	end
end

-- Calls a function once, after some seconds. Returns a function that stops it.
function Timers.after(seconds: number, call)
	return add(seconds, call)
end

-- Calls a function again and again. Returns a function that stops it.
function Timers.every(seconds: number, call)
	assert(seconds > 0, "every needs more than 0 seconds")
	return add(seconds, call, seconds)
end

-- Returns a function that says true at most once in so many seconds, for shooting
-- and jumping.
function Timers.cooldown(seconds: number)
	local ready = true
	return function(): boolean
		if not ready then
			return false
		end
		ready = false
		Timers.after(seconds, function()
			ready = true
		end)
		return true
	end
end

return Timers
