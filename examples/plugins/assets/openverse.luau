-- openverse.org finds openly licensed sounds and music of Freesound, Jamendo,
-- Wikimedia Commons and others. https://api.openverse.org/v1/
local Common = require("./common")

local Library = {}

local API = "https://api.openverse.org/v1/audio/"
-- As much as it gives without an account.
local PAGE = 20
local MOST = 240
local LICENSES = { free = "cc0,pdm", credit = "cc0,pdm,by" }

local function licenseName(license: any, version: any): string
	if type(license) ~= "string" then
		return ""
	elseif license == "cc0" then
		return "CC0"
	elseif license == "pdm" then
		return "Public Domain"
	elseif license == "sampling+" then
		return "Sampling Plus"
	end
	return `CC-{string.upper(license)}{if version then ` {version}` else ""}`
end

local function duration(milliseconds: any): string?
	local seconds = tonumber(milliseconds)
	if not seconds or seconds <= 0 then
		return nil
	end
	seconds = math.max(1, math.round(seconds / 1000))
	return string.format("%d:%02d", seconds // 60, seconds % 60)
end

function Library.search(query: string, offset: number, options: any)
	if offset % PAGE ~= 0 or offset >= MOST then
		return {}
	end
	local url = `{API}?page={offset // PAGE + 1}&page_size={PAGE}`
		.. `&category={if options.type == "music" then "music" else "sound_effect"}`
	if query ~= "" then
		url ..= `&q={Common.encode(query)}`
	end
	if LICENSES[options.license] then
		url ..= `&license={LICENSES[options.license]}`
	end
	local results = Common.dig(editor.fetchJson(url, { cache = 3600 }), "results")
	if type(results) ~= "table" then
		error("Openverse's answer has no list of sounds", 0)
	end
	local found = {}
	for _, item in results do
		if type(item.id) == "string" and type(item.url) == "string" then
			table.insert(found, {
				id = item.id,
				name = item.title or item.id,
				details = Common.join(duration(item.duration), item.filetype, Common.size(item.filesize), item.source),
				author = item.creator,
				license = licenseName(item.license, item.license_version),
				credit = item.attribution,
				page = item.foreign_landing_url,
				preview = item.thumbnail,
				sound = item.url,
				-- For `install`.
				format = item.filetype,
			})
		end
	end
	return found
end

function Library.install(asset: any): string
	local extension = string.match(asset.sound, "%.(%w+)$") or asset.format or "mp3"
	local name = string.sub(Common.safeName((string.gsub(asset.name, "%s+", "-"))), 1, 60)
	local path = `{asset.folder}/{if name == "" then "sound" else name}.{string.lower(extension)}`
	editor.download(asset.sound, path)
	return path
end

return Library
