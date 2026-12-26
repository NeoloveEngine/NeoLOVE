-- fontsource.org: open source fonts, also those of Google Fonts.
-- https://fontsource.org/docs/api/introduction
local Common = require("./common")

local Library = {}

local API = "https://api.fontsource.org/v1/fonts"
local PAGE = 30
local DAY = 86400
local WEIGHTS = {
	["100"] = "Thin", ["200"] = "Extra Light", ["300"] = "Light", ["400"] = "Regular", ["500"] = "Medium",
	["600"] = "Semi Bold", ["700"] = "Bold", ["800"] = "Extra Bold", ["900"] = "Black",
}

function Library.search(query: string, offset: number, _options: any)
	local all = editor.fetchJson(API, { cache = DAY })
	if type(all) ~= "table" or type(all[1]) ~= "table" then
		error("Fontsource's answer has no list of fonts", 0)
	end
	local list = {}
	for _, font in all do
		if type(font.id) == "string" and font.category ~= "icons" then
			table.insert(list, font)
		end
	end
	local page = Common.page(list, query, offset, PAGE, function(font)
		return `{font.id} {font.family} {font.category}`
	end, function(font)
		-- Those with more weights are the ones that are used more.
		return #(font.weights or {})
	end)
	local found = {}
	for _, font in page do
		table.insert(found, {
			id = font.id,
			name = font.family or font.id,
			details = Common.join(font.category, `{#(font.weights or {})} weights`),
			license = font.license,
			page = `https://fontsource.org/fonts/{Common.encode(font.id)}`,
			more = true,
		})
	end
	return found
end

-- The .ttf files of a font, by weight and style.
local function filesOf(id: string): ({ any }, any)
	local font = editor.fetchJson(`{API}/{Common.encode(id)}`, { cache = DAY })
	local files = {}
	for weight = 100, 900, 100 do
		for _, style in { "normal", "italic" } do
			local subsets = Common.dig(font, "variants", tostring(weight), style)
			local subset = Common.dig(subsets, font.defSubset or "latin") or Common.dig(subsets, "latin")
			local link = Common.dig(subset, "url", "ttf")
			if link then
				local name = WEIGHTS[tostring(weight)] .. (if style == "italic" then " Italic" else "")
				table.insert(files, { id = `{weight}{style}`, name = name, url = link })
			end
		end
	end
	return files, font
end

function Library.details(asset: any)
	local files, font = filesOf(asset.id)
	if #files == 0 then
		error(`{asset.name} has no .ttf files`, 0)
	end
	local choices, choice = {}, nil
	for _, file in files do
		table.insert(choices, { id = file.id, name = file.name })
		if file.id == "400normal" then
			choice = file.id
		end
	end
	if #files > 1 then
		table.insert(choices, { id = "all", name = `All {#files} styles` })
	end
	return { choices = choices, choice = choice or choices[1].id, license = font.license or asset.license }
end

function Library.install(asset: any): string
	local files = filesOf(asset.id)
	local choice = asset.choice or "400normal"
	local name = Common.safeName(asset.id)
	local first
	for _, file in files do
		if choice == "all" or file.id == choice then
			local path = `{asset.folder}/{name}-{Common.safeName(file.name)}.ttf`
			editor.download(file.url, path)
			if not first or file.id == "400normal" then
				first = path
			end
		end
	end
	if not first then
		error(`{asset.name} does not have this style`, 0)
	end
	return first
end

return Library
