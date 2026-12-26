-- What the libraries of this plugin share.
local Common = {}

-- The value at a path of keys, or nil if a part of it is missing.
function Common.dig(value: any, ...: string): any
	for _, key in { ... } do
		if type(value) ~= "table" then
			return nil
		end
		value = value[key]
	end
	return value
end

-- A text for an address.
function Common.encode(text: string): string
	return (string.gsub(text, "[^%w%-_%.~]", function(character)
		return string.format("%%%02X", string.byte(character))
	end))
end

-- Only what is safe in the name of a file.
function Common.safeName(text: string): string
	return (string.gsub(text, "[^%w_%-]", ""))
end

function Common.size(bytes: any): string?
	local count = tonumber(bytes)
	if not count or count <= 0 then
		return nil
	elseif count < 1048576 then
		return string.format("%d KB", math.max(1, math.round(count / 1024)))
	end
	return string.format("%.1f MB", count / 1048576)
end

-- `2K · 5.1 MB`
function Common.withSize(name: string, bytes: any): string
	local size = Common.size(bytes)
	return if size then `{name} · {size}` else name
end

-- One line from the parts that are there.
function Common.join(...: any): string
	local parts = {}
	for index = 1, select("#", ...) do
		local part = select(index, ...)
		if type(part) == "string" and part ~= "" then
			table.insert(parts, part)
		end
	end
	return table.concat(parts, " · ")
end

-- The items of a list that have every word of the query, best first, after the
-- first `offset`. `words` gives the text to search in, `rank` a number.
function Common.page(list: { any }, query: string, offset: number, count: number, words: (any) -> string, rank: (any) -> number): { any }
	local wanted = string.split(string.lower(query), " ")
	local found = {}
	for _, item in list do
		local text = string.lower(words(item))
		local matches = true
		for _, word in wanted do
			if word ~= "" and not string.find(text, word, 1, true) then
				matches = false
				break
			end
		end
		if matches then
			table.insert(found, item)
		end
	end
	table.sort(found, function(a, b)
		local first, second = rank(a), rank(b)
		if first ~= second then
			return first > second
		end
		return a.id < b.id
	end)
	local page = {}
	for index = offset + 1, math.min(offset + count, #found) do
		table.insert(page, found[index])
	end
	return page
end

-- Text inside quotes in JSON.
local function plain(text: string): string
	return (string.gsub(text, '[%c"\\]', ""))
end

function Common.extension(path: string): string
	return string.lower(string.match(path, "%.%w+$") or "")
end

-- Writes a material and its textures into `folder`, and returns its path.
-- `maps` has the files `color`, `normal`, `roughness`, `metalness`, `occlusion`
-- and `opacity`, or `packed` for occlusion, roughness and metalness in one.
-- `width` and `height` are what one repeat covers, in metres.
function Common.writeMaterial(folder: string, id: string, name: string, maps: { [string]: string }, width: number?, height: number?): string
	if not maps.color then
		error("the download has no color texture", 0)
	end
	local function copy(from: string, target: string): string
		target ..= if Common.extension(from) == "" then ".jpg" else Common.extension(from)
		fs.copy(from, `{folder}/{target}`)
		return target
	end

	-- Leaves and the like have their transparency in a texture of its own.
	local color
	if maps.opacity then
		color = `{id}_color.png`
		editor.packImage(`{folder}/{color}`, { base = maps.color, a = maps.opacity })
	else
		color = copy(maps.color, `{id}_color`)
	end
	local textures = { `"base_color_texture": \{ "source": "{color}", "tex_coord": 0 }` }
	if maps.normal then
		local normal = copy(maps.normal, `{id}_normal`)
		table.insert(textures, `"normal_texture": \{ "source": "{normal}", "tex_coord": 0 }`)
	end
	-- One texture holds occlusion, roughness and metalness, as in glTF.
	local packed
	if maps.packed then
		packed = copy(maps.packed, `{id}_orm`)
	elseif maps.occlusion or maps.roughness or maps.metalness then
		packed = `{id}_orm.png`
		editor.packImage(`{folder}/{packed}`, { r = maps.occlusion, g = maps.roughness, b = maps.metalness })
	end
	if packed then
		table.insert(textures, `"metallic_roughness_texture": \{ "source": "{packed}", "tex_coord": 0 }`)
	end

	-- One repeat covers as much of a part as the scan did in reality.
	local across = math.clamp(width or 2, 0.05, 1000)
	local down = math.clamp(height or across, 0.05, 1000)
	local lines = {
		`"version": 1`,
		`"name": "{plain(name)}"`,
		`"base_color": [1.0, 1.0, 1.0, 1.0]`,
		`"metallic": {if maps.metalness or maps.packed then 1 else 0}`,
		`"roughness": 1.0`,
		`"emissive": [0.0, 0.0, 0.0]`,
		`"alpha_mode": "{if maps.opacity then "mask" else "opaque"}"`,
		`"alpha_cutoff": 0.5`,
		`"double_sided": {maps.opacity ~= nil}`,
		`"box_mapping": \{ "tile": [{across}, {down}] }`,
	}
	table.move(textures, 1, #textures, #lines + 1, lines)
	local path = `{folder}/{id}.neomaterial`
	fs.writeFile(path, "{\n  " .. table.concat(lines, ",\n  ") .. "\n}\n")
	return path
end

return Common
