-- Games get this table with packages.require("collectibles").
local Collectibles = {}

local totals: { [string]: number } = {}
local listeners = {}

-- Calls a function with the kind and the new total whenever something is
-- collected. Returns a function that stops that.
function Collectibles.onCollected(call)
	local listener = { call = call }
	table.insert(listeners, listener)
	return function()
		local index = table.find(listeners, listener)
		if index then
			table.remove(listeners, index)
		end
	end
end

function Collectibles.total(kind: string): number
	return totals[kind] or 0
end

function Collectibles.reset()
	table.clear(totals)
end

-- Counts something. The component calls this.
function Collectibles.collect(kind: string, worth: number)
	totals[kind] = Collectibles.total(kind) + worth
	for _, listener in table.clone(listeners) do
		listener.call(kind, totals[kind])
	end
end

return Collectibles
