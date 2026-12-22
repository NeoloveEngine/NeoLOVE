app.setMaxFps(nil)
app.setShowFps(false)
app.bg = Color4(13, 21, 31)

local workloads = {
    { count = 250, shape = "triangle", width = 72, height = 53, alpha = 190 },
    { count = 230, shape = "rect", width = 96, height = 81, alpha = 150 },
    { count = 1000, shape = "rect", width = 17, height = 17, alpha = 255 },
    { count = 250, shape = "circle", width = 72, height = 72, alpha = 190 },
}

local shapes = {}
local function setMode(mode)
    for _, entity in shapes do
        entity:Delete()
    end
    table.clear(shapes)
    app.setAntiAliasing(if mode == 3 then "high" else "off")
    local workload = workloads[mode]
    if workload then
        for i = 1, workload.count do
            local x, y = i * 131 % 1060 - 50, i * 179 % 600 - 30
            local entity = ecs.newEntity("Shape " .. i, ecs.root, x, y)
            entity.size_x, entity.size_y = workload.width, workload.height
            local shape = workload.shape
            local component = entity:AddComponent(if shape == "rect" then core.Rect2D else core.Shape2D)
            if shape ~= "rect" then
                component.shape = shape
                component.size_x, component.size_y = workload.width, workload.height
            end
            component.color = Color4(i * 17 % 256, i * 71 % 256, i * 31 % 256, workload.alpha)
            shapes[i] = entity
        end
    end
    print("BENCH MODE " .. mode)
end

local controller = ecs.newEntity("Benchmark controller", ecs.root, 0, 0)
controller:AddComponent({
    update = function()
        for i = 0, 4 do
            if input.isKeyPressed(tostring(i)) then
                setMode(i)
            end
        end
        if input.isKeyPressed("a") then print("BENCH PRESS " .. tostring(input.isKeyDown("a"))) end
        if input.isKeyReleased("a") then print("BENCH RELEASE " .. tostring(input.isKeyDown("a"))) end
    end,
})
