local Motion = {}

-- Moves a number smoothly to `target`, equally fast at every frame rate. A higher
-- `speed` gets there sooner.
function Motion.damp(value: number, target: number, speed: number, dt: number): number
	return target + (value - target) * math.exp(-speed * dt)
end

-- Moves a number to `target` by at most `step`.
function Motion.approach(value: number, target: number, step: number): number
	if math.abs(target - value) <= step then
		return target
	end
	return value + (if target > value then step else -step)
end

-- Where `value` is between `a` and `b`, as the same place between `c` and `d`.
function Motion.remap(value: number, a: number, b: number, c: number, d: number): number
	if a == b then
		return c
	end
	return c + (value - a) / (b - a) * (d - c)
end

-- The shortest way to turn from one angle to another, in degrees.
function Motion.turn(from: number, to: number): number
	return (to - from + 180) % 360 - 180
end

-- How far apart two entities are.
function Motion.distance(a, b): number
	local x = (a.x or 0) - (b.x or 0)
	local y = (a.y or 0) - (b.y or 0)
	local z = (a.position_z or 0) - (b.position_z or 0)
	return math.sqrt(x * x + y * y + z * z)
end

-- The entity with this tag that is the closest, and how far away it is.
function Motion.nearest(entity, tag: string)
	local best, least = nil, math.huge
	for _, other in ecs.findByTag(tag) do
		local distance = Motion.distance(entity, other)
		if other ~= entity and distance < least then
			best, least = other, distance
		end
	end
	return best, least
end

return Motion
