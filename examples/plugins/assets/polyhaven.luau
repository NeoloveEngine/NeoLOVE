-- polyhaven.com: skies, materials, textures and models, all CC0.
-- https://polyhaven.com/our-api and https://polyhaven.com/license
local Common = require("./common")
local dig = Common.dig

local Library = {}

local API = "https://api.polyhaven.com"
local PAGE = 30
local KINDS = { hdri = "hdris", material = "textures", texture = "textures", model = "models" }
-- The list of everything is one answer, so it is kept for a day.
local DAY = 86400

local function keys(values: any): { string }
	local names = {}
	for name in values or {} do
		table.insert(names, tostring(name))
	end
	table.sort(names)
	return names
end

function Library.search(query: string, offset: number, options: any)
	local kind = options.type
	local all = editor.fetchJson(`{API}/assets?type={KINDS[kind]}`, { cache = DAY })
	if type(all) ~= "table" then
		error("Poly Haven's answer has no list of assets", 0)
	end
	local list = {}
	for id, asset in all do
		if type(asset) == "table" then
			table.insert(list, { id = id, asset = asset })
		end
	end
	local page = Common.page(list, query, offset, PAGE, function(item)
		local asset = item.asset
		return `{item.id} {asset.name} {table.concat(asset.tags or {}, " ")} {table.concat(asset.categories or {}, " ")}`
	end, function(item)
		return tonumber(item.asset.download_count) or 0
	end)
	local found = {}
	for _, item in page do
		local asset = item.asset
		local size = asset.dimensions or {}
		table.insert(found, {
			id = item.id,
			name = asset.name or item.id,
			details = table.concat(asset.categories or {}, ", ", 1, math.min(3, #(asset.categories or {}))),
			description = asset.description,
			author = table.concat(keys(asset.authors), ", "),
			license = "CC0 1.0",
			page = `https://polyhaven.com/a/{Common.encode(item.id)}`,
			preview = `https://cdn.polyhaven.com/asset_img/thumbs/{Common.encode(item.id)}.png?width=256&height=256&format=png`,
			more = true,
			-- These are for `details` and `install`.
			kind = kind,
			width = if tonumber(size[1]) then tonumber(size[1]) / 1000 else nil,
			height = if tonumber(size[2]) then tonumber(size[2]) / 1000 else nil,
		})
	end
	return found
end

local function filesOf(id: string): any
	return editor.fetchJson(`{API}/files/{Common.encode(id)}`, { cache = DAY })
end

-- Maps have other names in a few assets.
local function map(files: any, ...: string): any
	for _, name in { ... } do
		if type(files[name]) == "table" then
			return files[name]
		end
	end
	return nil
end

local function colorOf(files: any): any
	return map(files, "Diffuse", "diffuse", "Color", "col_01", "col_1", "coll1", "col1", "diff")
end

local function picture(sizes: any, size: string): any
	return dig(sizes, size, "jpg") or dig(sizes, size, "png")
end

-- What to download for a size: its files, by the names that they get.
local function downloads(files: any, kind: string, id: string, size: string): { [string]: any }?
	local wanted = {}
	if kind == "hdri" then
		wanted[`{id}_{size}.hdr`] = dig(files, "hdri", size, "hdr")
	elseif kind == "model" then
		local model = dig(files, "gltf", size, "gltf")
		if model then
			wanted[`{id}.gltf`] = model
			for path, file in model.include or {} do
				wanted[path] = file
			end
		end
	else
		wanted.color = picture(colorOf(files), size)
		if kind == "material" and wanted.color then
			wanted.normal = picture(map(files, "nor_gl"), size)
			wanted.packed = picture(map(files, "arm"), size)
			if not wanted.packed then
				wanted.roughness = picture(map(files, "Rough", "rough"), size)
				wanted.occlusion = picture(map(files, "AO", "ao"), size)
				wanted.metalness = picture(map(files, "Metal", "metal"), size)
			end
			wanted.opacity = picture(map(files, "Mask", "mask", "Alpha", "alpha", "Opacity"), size)
		end
	end
	return if next(wanted) then wanted else nil
end

function Library.details(asset: any)
	local files = filesOf(asset.id)
	local choices, has = {}, {}
	for _, size in { "1k", "2k", "4k", "8k", "16k" } do
		local wanted = downloads(files, asset.kind, asset.id, size)
		if wanted then
			local bytes = 0
			for _, file in wanted do
				bytes += tonumber(file.size) or 0
			end
			table.insert(choices, { id = size, name = Common.withSize(string.upper(size), bytes) })
			has[size] = true
		end
	end
	if #choices == 0 then
		error(`{asset.name} has no files that NeoLOVE can use`, 0)
	end
	return { choices = choices, choice = if asset.kind == "hdri" and has["2k"] then "2k" else choices[1].id }
end

function Library.install(asset: any): string
	local id = Common.safeName(asset.id)
	local size = asset.choice or (if asset.type == "hdri" then "2k" else "1k")
	local wanted = downloads(filesOf(asset.id), asset.type, id, size)
	if not wanted then
		error(`{asset.name} has no {size} download`, 0)
	end
	if asset.type == "hdri" or asset.type == "model" then
		for name, file in wanted do
			editor.download(file.url, `{asset.folder}/{name}`)
		end
		return `{asset.folder}/{id}{if asset.type == "hdri" then `_{size}.hdr` else ".gltf"}`
	end
	local function fetch(name: string, folder: string): string
		local extension = string.match(wanted[name].url, "%.%w+$") or ".jpg"
		local path = `{folder}/{name}{extension}`
		editor.download(wanted[name].url, path)
		return path
	end
	if asset.type == "texture" then
		local color = fetch("color", editor.temporaryFolder())
		local texture = `{asset.folder}/{id}{Common.extension(color)}`
		fs.copy(color, texture)
		return texture
	end
	local maps = {}
	for name in wanted do
		maps[name] = fetch(name, editor.temporaryFolder())
	end
	return Common.writeMaterial(asset.folder, id, asset.name, maps, asset.width, asset.height)
end

return Library
