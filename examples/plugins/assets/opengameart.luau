-- opengameart.org: 2D art, textures, models, sounds and music. It has no API, so
-- this reads its pages: one for each search, and the page of an asset when it is
-- opened. Licenses differ, and only the page of an asset tells them.
local Common = require("./common")

local Library = {}

local SITE = "https://opengameart.org"
local PAGE = 24
local TYPES = { sprite = 9, model = 10, texture = 14, sound = 13, music = 12 }
-- The numbers that the site's search has for licenses.
local LICENSES = {
	-- CC0
	free = { 4 },
	-- CC0, CC-BY 3.0 and 4.0, OGA-BY 3.0 and 4.0
	credit = { 4, 2, 17981, 10310, 31772 },
}

-- ---- Reading HTML -----------------------------------------------------------

local ENTITIES = { amp = "&", lt = "<", gt = ">", quot = '"', apos = "'", nbsp = " ", hellip = "…", ndash = "–", mdash = "—", rsquo = "’", lsquo = "‘", ldquo = "“", rdquo = "”" }

local function unescape(text: string): string
	text = string.gsub(text, "&#(%d+);", function(number)
		local code = tonumber(number)
		return if code and code > 0 and code <= 0x10FFFF and (code < 0xD800 or code > 0xDFFF) then utf8.char(code) else ""
	end)
	return (string.gsub(text, "&(%a+);", ENTITIES))
end

-- The text of a piece of a page, on one line.
local function plain(html: string): string
	local text = string.gsub(html, "<[^>]*>", " ")
	text = string.gsub(unescape(text), "%s+", " ")
	return (string.match(text, "^%s*(.-)%s*$"))
end

local function address(link: string): string
	link = unescape(link)
	if string.sub(link, 1, 2) == "//" then
		return "https:" .. link
	elseif string.sub(link, 1, 1) == "/" then
		return SITE .. link
	end
	return link
end

-- The value of the first attribute with this name, in either kind of quotes.
local function attribute(html: string, name: string): string?
	return string.match(html, name .. '%s*=%s*"([^"]*)"') or string.match(html, name .. "%s*=%s*'([^']*)'")
end

-- The part of an asset's page that shows one of its fields.
local function field(html: string, name: string): string?
	local _, start = string.find(html, `field%-name%-{name}[ "'][^>]*>`)
	if not start then
		return nil
	end
	local finish = string.find(html, '<%w+[^<>]*class=["\'][^"\'<>]*field%-name%-', start)
	return string.sub(html, start + 1, (finish or #html + 1) - 1)
end

local function sound(html: string): string?
	for _, extension in { "ogg", "mp3", "wav" } do
		local link = string.match(html, `["']([^"'<>%s]+%.{extension})["']`)
		if link then
			return address(link)
		end
	end
	return nil
end

-- ---- Searching ----------------------------------------------------------------

function Library.search(query: string, offset: number, options: any)
	-- The site counts pages. One that was not full was the last.
	if offset % PAGE ~= 0 then
		return {}
	end
	local art = TYPES[options.type]
	local url = `{SITE}/art-search-advanced?keys={Common.encode(query)}&field_art_type_tid%5B%5D={art}`
	for _, license in LICENSES[options.license] or {} do
		url ..= `&field_art_licenses_tid%5B%5D={license}`
	end
	url ..= `&sort_by={if query == "" then "count" else "score"}&sort_order=DESC&items_per_page={PAGE}&page={offset // PAGE}`
	local html = editor.fetchText(url, { cache = 3600 })

	local found = {}
	local position = string.find(html, 'class="[^"]*view%-content')
	while position do
		local start = string.find(html, 'class="[^"]*views%-row', position)
		if not start then
			break
		end
		local finish = string.find(html, 'class="[^"]*views%-row', start + 20)
		local row = string.sub(html, start, (finish or #html + 1) - 1)
		position = finish
		-- The first link with a text is the title.
		local id, name
		for link, text in string.gmatch(row, 'href=["\'][^"\']-/content/([^"\'/?#]+)["\'][^>]*>(.-)</a>') do
			if plain(text) ~= "" then
				id, name = link, plain(text)
				break
			end
		end
		if id then
			local picture = string.match(row, "<img[^>]*>")
			local preview = picture and attribute(picture, "src")
			table.insert(found, {
				id = id,
				name = name,
				page = `{SITE}/content/{id}`,
				preview = if preview then address(preview) else nil,
				sound = if options.type == "sound" or options.type == "music" then sound(row) else nil,
				more = true,
			})
		end
	end
	if #found == 0 and not string.find(html, "view%-art") then
		error("OpenGameArt answered with a page that this plugin can't read", 0)
	end
	return found
end

-- ---- The page of an asset --------------------------------------------------------

local ADDRESSES = {
	{ "publicdomain/zero", "CC0" },
	{ "licenses/by%-sa/([%d%.]+)", "CC-BY-SA" },
	{ "licenses/by/([%d%.]+)", "CC-BY" },
	{ "oga%-by[%-/]([%d%.]+)", "OGA-BY" },
	{ "gpl%-([%d%.]+)", "GPL" },
}

-- What the page says, and nothing if it says nothing.
local function licenses(html: string): string
	local names = {}
	for name in string.gmatch(html, "license%-name[\"'][^>]*>(.-)<") do
		if plain(name) ~= "" and not table.find(names, plain(name)) then
			table.insert(names, plain(name))
		end
	end
	if #names == 0 then
		for link in string.gmatch(html, "href=[\"']([^\"']+)") do
			for _, known in ADDRESSES do
				local version = string.match(string.lower(link), known[1])
				if version then
					local name = if string.find(version, "^%d") then `{known[2]} {string.gsub(version, "%.$", "")}` else known[2]
					if not table.find(names, name) then
						table.insert(names, name)
					end
					break
				end
			end
		end
	end
	return table.concat(names, ", ")
end

local UNITS = { b = 1, bytes = 1, kb = 1024, mb = 1048576, gb = 1073741824 }

local function filesOf(html: string): { any }
	local files = {}
	local position = 1
	while true do
		local start, finish, tag = string.find(html, "<a([^>]*)>", position)
		if not start then
			break
		end
		local after = string.find(html, "<a[%s>]", finish + 1) or #html + 1
		position = after
		local link = attribute(tag, "href")
		if link and string.find(link, "/sites/default/files/", 1, true) then
			local name = string.match(link, "([^/?#]+)[^/]*$") or "file"
			name = string.gsub(name, "%%(%x%x)", function(code)
				return string.char(tonumber(code, 16) :: number)
			end)
			-- Not every name on the web is a proper text.
			name = if utf8.len(name) then unescape(name) else string.gsub(name, "[\128-\255]", "_")
			name = string.gsub(name, '[%c/\\<>:"|%?%*]', "_")
			local bytes = tonumber(string.match(tag, "length=(%d+)"))
			if not bytes then
				local number, unit = string.match(plain(string.sub(html, finish + 1, after - 1)), "([%d%.]+) ?(%a+) ?%[")
				local factor = unit and UNITS[string.lower(unit)]
				bytes = if factor and tonumber(number) then tonumber(number) * factor else nil
			end
			table.insert(files, { name = name, url = address(link), size = bytes })
		end
	end
	return files
end

function Library.details(asset: any)
	local html = editor.fetchText(asset.page, { cache = 3600 })
	local submitter = field(html, "author%-submitter")
	local author = submitter and string.match(submitter, "<a[^>]*>(.-)</a>")
	if not author then
		author = submitter and string.match(submitter, "username[\"'][^>]*>(.-)<")
	end
	local files = filesOf(field(html, "field%-art%-files") or "")
	if #files == 0 then
		error("the page of this asset has no files; open it to see why", 0)
	end
	local choices, total = {}, 0
	for index, file in files do
		total += file.size or 0
		table.insert(choices, { id = tostring(index), name = Common.withSize(file.name, file.size) })
	end
	if #files > 1 then
		table.insert(choices, 1, { id = "all", name = Common.withSize(`All {#files} files`, total) })
	end
	local about = plain(field(html, "body") or "")
	return {
		author = if author then plain(author) else nil,
		license = licenses(field(html, "field%-art%-licenses") or ""),
		credit = (string.gsub(plain(field(html, "field%-art%-attribution") or ""), "^[^:]*[Aa]ttribution[^:]*: *", "")),
		description = about,
		sound = asset.sound or sound(html),
		choices = choices,
		-- Large ones often have the artist's own files, too.
		choice = if #files > 1 and total > 60 * 1048576 then "1" else choices[1].id,
		files = files,
	}
end

function Library.install(asset: any): any
	local more = {}
	if not asset.files then
		more = Library.details(asset)
		asset.files = more.files
	end
	local choice = asset.choice or more.choice
	local only = tonumber(choice)
	if only and not asset.files[only] then
		error("this asset no longer has that file; search again", 0)
	end
	local temporary = editor.temporaryFolder()
	for index, file in asset.files do
		if only and index ~= only then
			continue
		end
		if Common.extension(file.name) == ".zip" then
			local archive = `{temporary}/{index}.zip`
			editor.download(file.url, archive)
			editor.unzip(archive, asset.folder)
		else
			editor.download(file.url, `{asset.folder}/{file.name}`)
		end
	end
	-- The editor finds the best file, and writes down what the page said.
	return more
end

return Library
