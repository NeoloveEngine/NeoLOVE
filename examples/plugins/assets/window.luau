-- The window "Get Assets": choose what to look for and where, search, look at one
-- asset, download it and use it. The libraries are those of all plugins, so that
-- another plugin can add a site.

local TYPES = {
	{ id = "sprite", name = "2D art", icon = "image" },
	{ id = "material", name = "Materials", icon = "texture" },
	{ id = "texture", name = "Textures", icon = "grid" },
	{ id = "model", name = "3D models", icon = "cube" },
	{ id = "hdri", name = "Skies", icon = "sun" },
	{ id = "sound", name = "Sounds", icon = "sound" },
	{ id = "music", name = "Music", icon = "music" },
	{ id = "font", name = "Fonts", icon = "font" },
}

local LICENSES = {
	{ id = "any", name = "Any license" },
	{ id = "credit", name = "Free, or with credit" },
	{ id = "free", name = "Free, no credit" },
}

local FILE_ICONS = { model = "cube", sound = "sound", music = "music", font = "font", hdri = "sun" }

type Download = { job: number, name: string, targets: { number }? }

-- What the person chose.
local kind = "sprite"
local site = 0 -- the library's id
local license = "any"
local words = ""

-- The results of the search.
local searched = "" -- everything that the search is for, as one text
local assets: { any } = {}
local given = 0 -- how many the site gave, also those that the filter hides
local searching: number? = nil -- a job
local more = false
local status = ""

-- The asset that is shown in detail.
local opened: any = nil

local downloads: { [string]: Download } = {} -- by folder
local lastPlace = ""

local function megabytes(bytes: number): string
	return string.format("%.1f MB", bytes / 1048576)
end

local function iconOf(type: string): string
	for _, known in TYPES do
		if known.id == type then
			return known.icon
		end
	end
	return "file"
end

local function has(list: { string }, value: string): boolean
	return table.find(list, value) ~= nil
end

-- ---- Searching ------------------------------------------------------------------

local function search(library: any)
	searching = editor.searchLibrary(library.id, {
		type = kind,
		query = words,
		offset = given,
		license = license,
	})
	status = `Searching {library.title}…`
end

local function takeResults(library: any)
	if not searching then
		return
	end
	local job = editor.job(searching)
	if job.running then
		return
	end
	searching = nil
	if job.error then
		-- Scrolling must not ask again and again.
		more = false
		status = `{library.title}: {job.error}`
		return
	end
	local result = job.result
	if not result then
		return
	end
	for _, asset in result.assets do
		table.insert(assets, asset)
	end
	given += result.count
	more = result.count > 0
	if #assets == 0 and more then
		-- The filter hid the whole page.
		search(library)
	elseif #assets == 0 then
		status = if words == "" then `{library.title} has nothing like this` else `Nothing in {library.title} matches "{words}"`
	else
		status = `{#assets} from {library.title}` .. (if more then ", scroll for more" else "")
	end
end

-- ---- One asset ------------------------------------------------------------------

local function askForDetails()
	opened.problem = nil
	if opened.asset.more then
		opened.job = editor.assetDetails(opened.library, opened.asset)
	end
end

local function firstChoice(asset: any): string?
	local choices = asset.choices or {}
	for _, choice in choices do
		if choice.id == asset.choice then
			return choice.id
		end
	end
	return if choices[1] then choices[1].id else asset.choice
end

local function open(library: any, asset: any)
	opened = { library = library.id, title = library.title, kind = kind, asset = asset, choice = firstChoice(asset) }
	askForDetails()
end

local function takeDetails()
	if not (opened and opened.job) then
		return
	end
	local job = editor.job(opened.job)
	if job.running then
		return
	end
	opened.job = nil
	if job.error then
		opened.problem = job.error
	elseif job.result then
		opened.asset = job.result
		opened.choice = firstChoice(job.result)
		for index, asset in assets do
			if asset.id == job.result.id then
				assets[index] = job.result
			end
		end
	end
end

local function download(folder: string)
	if downloads[folder] then
		return
	end
	opened.problem = nil
	local asset = opened.asset
	downloads[folder] = {
		job = editor.installAsset(opened.library, opened.kind, asset, opened.choice),
		name = asset.name,
		-- Materials go on what is selected now, not on what is selected later.
		targets = if opened.kind == "material" and editor.useLabel("x.neomaterial") then editor.selection() else nil,
	}
	status = `Downloading {asset.name}…`
end

local function takeDownloads()
	for folder, download in downloads do
		local job = editor.job(download.job)
		if job.running then
			continue
		end
		downloads[folder] = nil
		if job.stopped then
			status = `Stopped the download of {download.name}`
		elseif job.error then
			status = `{download.name}: {job.error}`
			if opened and editor.installedAsset(opened.library, opened.kind, opened.asset.id).folder == folder then
				opened.problem = job.error
			end
		else
			status = `Added {download.name} to {folder}`
			if download.targets then
				editor.use(job.result, download.targets)
			end
		end
		editor.message(status)
	end
end

-- The only button at the bottom: what to do next.
local function drawNextStep(place: any)
	local running = downloads[place.folder]
	if running then
		local job = editor.job(running.job)
		panel.row(function()
			panel.progress(job.part, { text = if job.received > 0 then megabytes(job.received) else "Downloading…" })
			if panel.button("Stop", { id = "stop download" }) then
				editor.stop(running.job)
			end
		end)
	elseif opened.job then
		panel.text("Asking the site…", { color = "dim" })
	elseif place.installed then
		panel.row(function()
			local label = place.main and editor.useLabel(place.main)
			if label then
				if panel.button(label, { id = "use", primary = true }) then
					editor.use(place.main)
				end
			elseif panel.button("Show in project", { icon = "folder" }) then
				editor.showFile(place.folder)
			end
			local again = "Download again. This replaces its files, also those that you changed"
			if panel.button("Download again", { icon = "download", compact = true, tooltip = again }) then
				download(place.folder)
			end
		end)
	elseif opened.asset.more and opened.problem then
		if panel.button("Try again", { icon = "refresh" }) then
			askForDetails()
		end
	else
		local applies = opened.kind == "material" and editor.useLabel("x.neomaterial")
		if panel.button(if applies then "Download and apply" else "Download", { id = "download", icon = "download", primary = true }) then
			download(place.folder)
		end
	end
end

local function drawFiles(place: any)
	panel.text("In your project")
	if panel.list("folder", { { id = place.folder, icon = "folder", tooltip = "Show this folder in the project panel" } }) then
		editor.showFile(place.folder)
	end
	-- Hundreds of them only make the window slow.
	for index = 1, math.min(#place.files, 200) do
		local file: string = place.files[index]
		local lower = file:lower()
		local isSound = lower:match("%.ogg$") or lower:match("%.wav$") or lower:match("%.mp3$") or lower:match("%.flac$")
		local isPicture = lower:match("%.png$") or lower:match("%.jpe?g$") or lower:match("%.gif$") or lower:match("%.webp$")
		panel.row(function()
			if isSound then
				panel.listen(file, { width = 26 })
			else
				panel.image(if isPicture then file else "", { width = 26, height = 24, icon = FILE_ICONS[opened.kind] or "file" })
			end
			-- Sites repeat the asset's name in every file.
			local shown, id = file:sub(#place.folder + 2), opened.asset.id
			if #shown > 24 and shown:sub(1, #id) == id then
				shown = "…" .. shown:sub(#id + 1)
			end
			panel.text(shown, { size = "small", lines = 1, width = 190 })
			local label = editor.useLabel(file)
			if label and panel.button(label, { id = `use {file}`, icon = "add", compact = true }) then
				editor.use(file)
			end
		end)
	end
end

local function drawOpened(place: any)
	local asset = opened.asset
	if asset.preview and asset.preview ~= "" then
		panel.image(asset.preview, { icon = iconOf(opened.kind) })
	end
	panel.text(asset.name, { size = "large", lines = 3 })
	local name = asset.license or ""
	local terms = editor.licenseTerms(name)
	if name == "" then
		panel.badge(if opened.job then "Looking up the license…" else "Unknown license", { color = "dim" })
	else
		panel.badge(name, { color = terms.color })
	end
	if asset.author and asset.author ~= "" then
		panel.text(`by {asset.author}`, { color = "dim", lines = 2 })
	end
	if asset.details and asset.details ~= "" then
		panel.text(asset.details, { size = "small", color = "dim", lines = 2 })
	end
	if not (name == "" and opened.job) then
		panel.text(terms.meaning, { size = "small", color = "dim" })
	end
	if opened.problem then
		panel.text(opened.problem, { size = "small", color = "bad", lines = 6 })
	end
	if asset.sound and asset.sound ~= "" then
		panel.listen(asset.sound)
	end
	if place.installed then
		drawFiles(place)
	end
	local choices = asset.choices or {}
	if #choices > 1 then
		panel.text(if place.installed then "Download again" else "Download")
		opened.choice = panel.tabs("choice", opened.choice, choices, { vertical = true })
	end
	if asset.description and asset.description ~= "" then
		panel.text(asset.description, { size = "small", color = "dim", lines = 14 })
	end
end

local function drawAsset(alone: boolean)
	local place = editor.installedAsset(opened.library, opened.kind, opened.asset.id)
	local close = false
	panel.box(function()
		panel.row(function()
			if alone then
				close = panel.button("Back", { icon = "back" })
			else
				close = panel.button("Close", { icon = "close", compact = true })
			end
			panel.column(function() end)
			local page = opened.asset.page
			if page and page ~= "" then
				panel.link("Open page", page, { icon = "link" })
			end
		end)
		panel.scroll(function()
			drawOpened(place)
		end, { id = `asset {opened.asset.id}` })
		drawNextStep(place)
	end, { width = if alone then nil else 300 })
	if close then
		opened = nil
	end
end

-- ---- The window -----------------------------------------------------------------

local function drawResults(library: any)
	if #assets == 0 then
		panel.notice(status, nil, if searching then "cloud" else "search")
		return
	end
	local tiles = {}
	for index, asset in assets do
		local place = editor.installedAsset(library.id, kind, asset.id)
		local running = downloads[place.folder]
		tiles[index] = {
			id = asset.id,
			name = asset.name,
			image = asset.preview,
			icon = iconOf(kind),
			badge = asset.license,
			badgeColor = if asset.license then editor.licenseTerms(asset.license).color else nil,
			check = place.installed,
			progress = if running then editor.job(running.job).part or 0 else nil,
		}
	end
	local clicked = panel.grid("assets", tiles, {
		-- Each search starts at its top.
		id = `assets {searched}`,
		selected = opened and opened.asset.id,
		more = more and not searching,
	})
	if clicked then
		for _, asset in assets do
			if asset.id == clicked then
				open(library, asset)
			end
		end
	end
	if panel.wantsMore(`assets {searched}`) and more and not searching then
		search(library)
	end
end

local function drawSearch(sites: { any }): any
	local tabs = {}
	for index, library in sites do
		tabs[index] = { id = library.id, name = library.title, tooltip = library.website }
	end
	local known = false
	for _, library in sites do
		known = known or library.id == site
	end
	if not known then
		site = sites[1].id
	end
	site = panel.tabs("site", site, tabs)
	panel.row(function()
		words = panel.search("search", words, { hint = "Search, then press Enter" })
		license = panel.dropdown("", license, LICENSES, { id = "license", width = 170 })
	end)
	for _, library in sites do
		if library.id == site then
			return library
		end
	end
	return sites[1]
end

local function drawAll(kinds: { any }, libraries: { any })
	local sites = {}
	for _, library in libraries do
		if has(library.types, kind) then
			table.insert(sites, library)
		end
	end
	local library = drawSearch(sites)

	local wanted = `{kind} {library.id} {license} {words}`
	if wanted ~= searched then
		if searching then
			editor.stop(searching)
		end
		if opened and (opened.library ~= library.id or opened.kind ~= kind) then
			opened = nil
		end
		searched, assets, given, more = wanted, {}, 0, false
		search(library)
	end
	takeResults(library)

	local wide = panel.width() >= 760
	if opened and not wide then
		drawAsset(true)
	else
		panel.row(function()
			panel.column(function()
				drawResults(library)
			end)
			if opened then
				drawAsset(false)
			end
		end)
	end
	if #assets > 0 then
		panel.text(status, { size = "small", color = "dim", lines = 1 })
	elseif not searching and panel.button("Search again", { icon = "refresh" }) then
		searched = ""
	end
end

local function draw()
	local libraries = editor.libraries()
	takeDetails()
	takeDownloads()

	-- The window that chooses a material opens this one for more of them.
	if editor.place() ~= lastPlace then
		lastPlace = editor.place()
		if lastPlace == "materials" then
			kind = "material"
		end
	end

	local kinds = {}
	for _, type in TYPES do
		for _, library in libraries do
			if has(library.types, type.id) then
				table.insert(kinds, type)
				break
			end
		end
	end
	if panel.width() >= 640 then
		panel.row(function()
			panel.column(function()
				kind = panel.tabs("kind", kind, kinds, { vertical = true })
			end, { width = 130 })
			panel.column(function()
				drawAll(kinds, libraries)
			end)
		end)
	else
		kind = panel.tabs("kind", kind, kinds, { compact = true })
		drawAll(kinds, libraries)
	end
end

return { draw = draw }
