-- Written by NeoLOVE; changes are overwritten. Luau's language server runs this
-- over every script before it checks its types. It fills in the types of the
-- callbacks that the engine calls, so `entity`, `self` and `dt` are known
-- without anyone writing `function Player.update(entity: Entity, ...)`.
-- Other parameters without a type become `any`: Luau would treat them as
-- `unknown` and call every calculation with them an error.

local CALLBACKS = { awake = true, update = true, draw = true, destroy = true, onDestroy = true }

-- The same text with the contents of comments and strings blanked out, so that
-- nothing in them is taken for code. Every byte keeps its place.
local function code_only(source: string): string
	local out = {}
	local at = 1
	local function blank(to: number)
		table.insert(out, (string.gsub(string.sub(source, at, to), "[^\n]", " ")))
		at = to + 1
	end
	while at <= #source do
		local from = string.find(source, "[-\"'`%[]", at)
		if not from then
			break
		end
		table.insert(out, string.sub(source, at, from - 1))
		at = from
		local comment = string.match(source, "^%-%-()", at)
		local level = string.match(source, "^%[(=*)%[", comment or at)
		if level and (comment or string.sub(source, at, at) == "[") then
			local _, finish = string.find(source, "]" .. level .. "]", at, true)
			blank(finish or #source)
		elseif comment then
			blank((string.find(source, "\n", at, true) or #source + 1) - 1)
		else
			local quote = string.sub(source, at, at)
			if quote == "-" or quote == "[" then
				table.insert(out, quote)
				at += 1
			else
				local finish = at + 1
				while finish <= #source do
					local c = string.sub(source, finish, finish)
					if c == "\\" then
						finish += 1
					elseif c == quote or (c == "\n" and quote ~= "`") then
						break
					end
					finish += 1
				end
				blank(math.min(finish, #source))
			end
		end
	end
	table.insert(out, string.sub(source, at))
	return table.concat(out)
end

return {
	transformSource = function(source, _context)
		local code = code_only(source)
		-- The table that the script returns is its component.
		local component = string.match(code, "%f[%w_]return%s+([%a_][%w_]*)%s*;?%s*$")
		if component and not string.find(code, "%f[%w_]local%s+" .. component .. "%f[^%w_]") then
			component = nil
		end

		local edits = {}
		local line, line_start, scanned = 1, 1, 1
		local function insert(position: number, text: string)
			for newline in string.gmatch(string.sub(code, scanned, position - 1), "()\n") do
				line += 1
				line_start = scanned + newline
			end
			scanned = position
			local column = position - line_start + 1
			table.insert(edits, {
				startLine = line,
				startColumn = column,
				endLine = line,
				endColumn = column,
				newText = text,
			})
		end

		for name, open, parameters in string.gmatch(code, "%f[%w_]function%s*([%w_%.:]*)%s*%(()([^%(%)]*)%)") do
			local owner, callback = string.match(name, "^([%w_]+)%.([%w_]+)$")
			local is_callback = component ~= nil and owner == component and CALLBACKS[callback]
			local index = 0
			for at, parameter, after in string.gmatch(parameters, "()([%a_][%w_]*)()") do
				-- Only names of parameters, not the types that are already written.
				local before = string.match(string.sub(parameters, 1, at - 1), "([^%s])%s*$")
				if before ~= nil and before ~= "," then
					continue
				end
				index += 1
				if string.find(parameters, "^%s*:", after) then
					continue
				end
				local kind = nil
				if is_callback then
					kind = if index == 1
						then "Entity"
						elseif index == 2 then `typeof({component}) & ComponentInstance`
						elseif index == 3 then "number"
						else nil
				elseif parameter == "entity" then
					kind = "Entity"
				elseif parameter == "dt" then
					kind = "number"
				elseif parameter == "self" and component and not string.find(name, ":", 1, true) then
					kind = `typeof({component}) & ComponentInstance`
				elseif parameter == "self" and name == "" and index == 2 then
					-- entity:AddComponent({ update = function(entity, self, dt) ... })
					kind = "ComponentInstance"
				elseif name ~= "" and parameter ~= "self" then
					-- A function without a name gets its types from where it is passed.
					kind = "any"
				end
				if kind then
					insert(open + after - 1, ": " .. kind)
				end
			end
		end
		return edits
	end,
}
