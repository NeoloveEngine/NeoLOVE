-- Materials from ambientcg.com for the editor's material picker.
local Materials = {}

local API = "https://ambientcg.com/api/v2/full_json"
local FOLDER = "assets/materials/ambientcg"
local PAGE = 30

-- The value at a path of keys, or nil if a part of it is missing.
local function dig(value: any, ...: string): any
	for _, key in { ... } do
		if type(value) ~= "table" then
			return nil
		end
		value = value[key]
	end
	return value
end

local function encode(text: string): string
	return (string.gsub(text, "[^%w%-_%.~]", function(character)
		return string.format("%%%02X", string.byte(character))
	end))
end

-- Only what is safe in the name of a folder.
local function safeName(id: string): string
	return (string.gsub(id, "[^%w_%-]", ""))
end

local function materialPath(id: string): string
	return `{FOLDER}/{id}/{id}.neomaterial`
end

-- The catalogue has centimetres, as numbers or as text.
local function metres(value: any): number?
	local centimetres = tonumber(value)
	return if centimetres and centimetres > 0 then centimetres / 100 else nil
end

local function describe(asset: any): any
	local id = asset.assetId
	if type(id) ~= "string" or safeName(id) == "" then
		return nil
	end
	local download
	for _, candidate in dig(asset, "downloadFolders", "default", "downloadFiletypeCategories", "zip", "downloads") or {} do
		if candidate.attribute == "1K-JPG" then
			download = candidate
			break
		end
	end
	local name = if asset.displayName and asset.displayName ~= "" then asset.displayName else id
	local details = {}
	if asset.displayCategory and asset.displayCategory ~= "" then
		table.insert(details, asset.displayCategory)
	end
	if tonumber(dig(download, "size")) then
		table.insert(details, string.format("%.1f MB download", tonumber(download.size) / 1048576))
	end
	table.insert(details, "CC0")
	return {
		id = id,
		name = name,
		details = table.concat(details, " · "),
		preview = dig(asset, "previewImage", "128-PNG"),
		path = materialPath(safeName(id)),
		-- These are for `install`.
		download = dig(download, "fullDownloadPath") or dig(download, "downloadLink"),
		width = metres(asset.dimensionX),
		height = metres(asset.dimensionY),
	}
end

function Materials.search(query: string, offset: number)
	local url = `{API}?type=Material&include=downloadData,previewData,dimensionsData`
		.. `&sort=Popular&limit={PAGE}&offset={offset}`
	if query ~= "" then
		url ..= `&q={encode(query)}`
	end
	local assets = dig(editor.fetchJson(url), "foundAssets")
	if type(assets) ~= "table" then
		error("ambientCG's reply has no list of materials", 0)
	end
	local found = {}
	for _, asset in assets do
		local material = describe(asset)
		if material then
			table.insert(found, material)
		end
	end
	return found
end

-- Which texture a file of the archive is.
local KINDS = {
	{ "_color%.", "color" },
	{ "_normalgl%.", "normal" },
	{ "_roughness%.", "roughness" },
	{ "_metalness%.", "metalness" },
	{ "_ambientocclusion%.", "occlusion" },
	{ "_opacity%.", "opacity" },
}

local function findMaps(files: { string }): { [string]: string }
	local maps = {}
	for _, file in files do
		local name = string.lower(file)
		if string.find(name, "%.jpg$") or string.find(name, "%.png$") then
			for _, kind in KINDS do
				if string.find(name, kind[1]) then
					maps[kind[2]] = file
					break
				end
			end
		end
	end
	return maps
end

-- Text inside quotes in JSON.
local function plain(text: string): string
	return (string.gsub(text, '[%c"\\]', ""))
end

function Materials.install(material: any): string
	local id = safeName(material.id)
	if not material.download then
		error(`{material.name} has no 1K download`, 0)
	end
	local temporary = editor.temporaryFolder()
	editor.download(material.download, `{temporary}/material.zip`)
	local maps = findMaps(editor.unzip(`{temporary}/material.zip`, `{temporary}/maps`))
	if not maps.color then
		error("the download has no color texture", 0)
	end

	local folder = `{FOLDER}/{id}`
	fs.createDir(folder)
	local function copy(from: string, name: string): string
		name ..= string.lower(string.match(from, "%.%w+$") or ".jpg")
		fs.copy(from, `{folder}/{name}`)
		return name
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
	if maps.occlusion or maps.roughness or maps.metalness then
		local packed = `{id}_orm.png`
		editor.packImage(`{folder}/{packed}`, { r = maps.occlusion, g = maps.roughness, b = maps.metalness })
		table.insert(textures, `"metallic_roughness_texture": \{ "source": "{packed}", "tex_coord": 0 }`)
	end

	fs.writeFile(
		`{folder}/SOURCE.txt`,
		`{material.name} ({material.id})\nhttps://ambientcg.com/a/{material.id}\n`
			.. "License: CC0 1.0 Universal (public domain). Credit is appreciated, not required.\n"
	)
	-- One repeat covers as much of a part as the scan did in reality.
	local width = math.clamp(material.width or 2, 0.05, 1000)
	local height = math.clamp(material.height or width, 0.05, 1000)
	-- The material comes last: once it exists, everything it needs does, too.
	local path = materialPath(id)
	local lines = {
		`"version": 1`,
		`"name": "{plain(material.name)}"`,
		`"base_color": [1.0, 1.0, 1.0, 1.0]`,
		`"metallic": {if maps.metalness then 1 else 0}`,
		`"roughness": 1.0`,
		`"emissive": [0.0, 0.0, 0.0]`,
		`"alpha_mode": "{if maps.opacity then "mask" else "opaque"}"`,
		`"alpha_cutoff": 0.5`,
		`"double_sided": {maps.opacity ~= nil}`,
		`"box_mapping": \{ "tile": [{width}, {height}] }`,
	}
	table.move(textures, 1, #textures, #lines + 1, lines)
	fs.writeFile(path, "{\n  " .. table.concat(lines, ",\n  ") .. "\n}\n")
	return path
end

return Materials
