app.setMaxFps(nil)
app.setShowFps(false)
app.bg = Color4(13, 21, 31)

local sheet = assets.loadImage("assets/sheet.png")

-- Everything moves with this counter, so that a frame looks the same in every run.
local frame = 0
local entities = {}
local animate = nil

local function add(name, x, y, width, height)
    local entity = ecs.newEntity(name, ecs.root, x, y)
    entity.size_x, entity.size_y = width, height
    table.insert(entities, entity)
    return entity
end

local function place(i)
    return i * 131 % 1060 - 50, i * 179 % 600 - 30
end

local function shapes(count, shape, width, height, alpha)
    for i = 1, count do
        local x, y = place(i)
        local entity = add("Shape " .. i, x, y, width, height)
        local component = entity:AddComponent(if shape == "rect" then core.Rect2D else core.Shape2D)
        if shape ~= "rect" then
            component.shape = shape
            component.size_x, component.size_y = width, height
        end
        component.color = Color4(i * 17 % 256, i * 71 % 256, i * 31 % 256, alpha)
    end
end

local function sprite(name, x, y, size, tile)
    local entity = add(name, x, y, size, size)
    local component = entity:AddComponent(core.Sprite2D)
    component.image = sheet
    component.source_x, component.source_y = tile * 32, 0
    component.source_w, component.source_h = 32, 32
    return entity, component
end

local function label(i, x, y, width, text)
    local entity = add("Label " .. i, x, y, width, 22)
    local component = entity:AddComponent(core.TextLabel)
    component.text = text
    component.scale = 14
    component.color = Color4(230, 235, 245)
    return entity, component
end

-- A small platform game: a tilemap, sprites, particles, health bars and text.
local function game()
    local tiles = {}
    for row = 0, 16 do
        for column = 0, 29 do
            local solid = row >= 14 or (row % 4 == 2 and column % 9 > 3)
            table.insert(tiles, if solid then (row + column) % 2 else -1)
        end
    end
    local map = add("Map", 0, 0, 960, 544):AddComponent(core.Tilemap2D)
    map.image = sheet
    map.map_width, map.map_height = 30, 17
    map.tiles = tiles

    local actors, bars, dots = {}, {}, {}
    for i = 1, 60 do
        local x, y = place(i)
        actors[i] = sprite("Actor " .. i, x, y, 32, 2 + i % 2)
        bars[i] = add("Health " .. i, x, y - 8, 32, 4)
        bars[i]:AddComponent(core.Rect2D).color = Color4(90, 220, 120)
    end
    for i = 1, 100 do
        dots[i] = add("Particle " .. i, 0, 0, 6, 6)
        local dot = dots[i]:AddComponent(core.Shape2D)
        dot.shape = "circle"
        dot.size_x, dot.size_y = 6, 6
        dot.color = Color4(255, 190, 80, 160)
    end
    local _, score = label(1, 12, 8, 200, "")
    for i = 2, 12 do
        label(i, 12 + (i - 2) * 80, 510, 78, "Item " .. i)
    end
    animate = function()
        for i = 1, 60 do
            local x, y = place(i)
            x = (x + frame * (1 + i % 3)) % 960
            actors[i].x, bars[i].x = x, x
            actors[i].y = y + frame * i % 5
        end
        for i = 1, 100 do
            local age = (frame + i * 7) % 60
            dots[i].x, dots[i].y = 480 + (i % 11 - 5) * age, 300 - age * 3 + age * age * 0.05
        end
        score.text = "Score " .. frame * 25
    end
end

local modes = {
    ["0"] = function() end,
    ["1"] = function() shapes(250, "triangle", 72, 53, 190) end,
    ["2"] = function() shapes(230, "rect", 96, 81, 150) end,
    ["3"] = function() shapes(1000, "rect", 17, 17, 255) end,
    ["4"] = function() shapes(250, "circle", 72, 72, 190) end,
    ["5"] = function()
        local list = {}
        for i = 1, 1000 do
            local x, y = place(i)
            list[i] = sprite("Sprite " .. i, x, y, 32, i % 4)
        end
        animate = function()
            for i, entity in list do
                entity.x = i * 131 % 1060 - 50 + frame % 90
                if i % 4 == 0 then
                    entity.rotation = (frame + i) * 0.05
                end
            end
        end
    end,
    ["6"] = function()
        local list, texts = {}, {}
        for i = 1, 150 do
            local x, y = place(i)
            list[i], texts[i] = label(i, x, y, 160, "Label number " .. i)
        end
        animate = function()
            for i, entity in list do
                entity.y = i * 179 % 600 - 30 + frame % 40
            end
            for i = 1, 15 do
                texts[i].text = "Score " .. frame * i
            end
        end
    end,
    ["7"] = function()
        shapes(1000, "rect", 17, 17, 200)
        local list = table.clone(entities)
        animate = function()
            for i, entity in list do
                entity.x = i * 131 % 1060 - 50 + frame % 70 * 0.5
            end
        end
    end,
    ["8"] = game,
    ["9"] = game,
    ["l"] = function()
        game()
        lighting.setEnabled(true)
        lighting.setAmbient(Color4(20, 24, 40), 0.35)
        for i = 1, 4 do
            local lamp = add("Lamp " .. i, i * 200 - 40, 260, 1, 1):AddComponent(core.Light2D)
            lamp.radius = 220
            lamp.color = Color4(255, 200, 150)
        end
    end,
}
local antialiased = { ["3"] = true, ["5"] = true, ["6"] = true, ["7"] = true, ["8"] = true, ["l"] = true }

local function setMode(mode)
    for _, entity in entities do
        entity:Delete()
    end
    table.clear(entities)
    animate = nil
    frame = 0
    lighting.setEnabled(false)
    app.setAntiAliasing(if antialiased[mode] then "high" else "off")
    modes[mode]()
    print("BENCH MODE " .. mode)
end

local controller = ecs.newEntity("Benchmark controller", ecs.root, 0, 0)
controller:AddComponent({
    update = function()
        for mode in modes do
            if input.isKeyPressed(mode) then
                setMode(mode)
            end
        end
        if animate then
            frame += 1
            animate()
        end
        if input.isKeyPressed("a") then print("BENCH PRESS " .. tostring(input.isKeyDown("a"))) end
        if input.isKeyReleased("a") then print("BENCH RELEASE " .. tostring(input.isKeyDown("a"))) end
    end,
})
