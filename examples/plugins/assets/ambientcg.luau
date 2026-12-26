-- ambientcg.com: materials, textures and skies, all CC0.
-- https://docs.ambientcg.com/api/ and https://docs.ambientcg.com/license/
local Common = require("./common")
local dig = Common.dig

local Library = {}

local API = "https://ambientcg.com/api/v2/full_json"
local PAGE = 30

-- The catalogue has centimetres, as numbers or as text.
local function metres(value: any): number?
	local centimetres = tonumber(value)
	return if centimetres and centimetres > 0 then centimetres / 100 else nil
end

-- The sizes of an asset: `1K-JPG` and so on for materials, `1K` for skies.
local function sizes(asset: any, sky: boolean): ({ any }, { [string]: string })
	local choices, links = {}, {}
	for _, download in dig(asset, "downloadFolders", "default", "downloadFiletypeCategories", "zip", "downloads") or {} do
		local attribute = tostring(download.attribute)
		local size = string.match(attribute, if sky then "^(%d+K)$" else "^(%d+K)%-JPG$")
		local link = download.fullDownloadPath or download.downloadLink
		if size and link then
			table.insert(choices, { id = size, name = Common.withSize(size, download.size) })
			links[size] = link
		end
	end
	return choices, links
end

local function describe(asset: any, kind: string): any
	local id = asset.assetId
	if type(id) ~= "string" or Common.safeName(id) == "" then
		return nil
	end
	local choices, links = sizes(asset, kind == "hdri")
	return {
		id = id,
		name = if asset.displayName and asset.displayName ~= "" then asset.displayName else id,
		details = Common.join(asset.displayCategory),
		author = "ambientCG",
		license = "CC0 1.0",
		page = `https://ambientcg.com/a/{Common.encode(id)}`,
		preview = dig(asset, "previewImage", "256-PNG") or dig(asset, "previewImage", "128-PNG"),
		choices = choices,
		choice = if kind == "hdri" and links["2K"] then "2K" elseif links["1K"] then "1K" else nil,
		-- These are for `install`.
		links = links,
		width = metres(asset.dimensionX),
		height = metres(asset.dimensionY),
	}
end

function Library.search(query: string, offset: number, options: any)
	local kind = options.type
	local url = `{API}?type={if kind == "hdri" then "HDRI" else "Material"}&include=downloadData,previewData,dimensionsData`
		.. `&sort=Popular&limit={PAGE}&offset={offset}`
	if query ~= "" then
		url ..= `&q={Common.encode(query)}`
	end
	local assets = dig(editor.fetchJson(url, { cache = 600 }), "foundAssets")
	if type(assets) ~= "table" then
		error("ambientCG's answer has no list of assets", 0)
	end
	local found = {}
	for _, asset in assets do
		local item = describe(asset, kind)
		if item then
			table.insert(found, item)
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

function Library.install(asset: any): string
	local id = Common.safeName(asset.id)
	local size = asset.choice or "1K"
	local link = asset.links and asset.links[size]
	if not link then
		error(`{asset.name} has no {size} download`, 0)
	end
	local temporary = editor.temporaryFolder()
	editor.download(link, `{temporary}/download.zip`)
	local files = editor.unzip(`{temporary}/download.zip`, `{temporary}/unpacked`)
	if asset.type == "hdri" then
		for _, file in files do
			if string.find(string.lower(file), "hdr%.exr$") then
				local sky = `{asset.folder}/{id}_{size}.hdr`
				editor.convertImage(file, sky)
				return sky
			end
		end
		error("the download has no .exr file", 0)
	end
	local maps = findMaps(files)
	if asset.type == "texture" then
		if not maps.color then
			error("the download has no color texture", 0)
		end
		local texture = `{asset.folder}/{id}{Common.extension(maps.color)}`
		fs.copy(maps.color, texture)
		return texture
	end
	return Common.writeMaterial(asset.folder, id, asset.name, maps, asset.width, asset.height)
end

return Library
