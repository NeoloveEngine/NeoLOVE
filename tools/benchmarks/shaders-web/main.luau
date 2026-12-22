app.setMaxFps(nil)
app.setShowFps(false)
app.bg = Color4(13, 21, 31)

local image = assets.newImage(48, 45)
for y = 0, 44 do
    for x = 0, 47 do
        image:setPixel(x, y, Color4(x * 5, y * 5, (x + y) % 4 * 64, 255))
    end
end

local controller = ecs.newEntity("Benchmark controller", ecs.root, 0, 0)
local function addTile(i, shader, distinct)
    local tile = ecs.newEntity("Shader tile " .. i, ecs.root, ((i - 1) % 10) * 96, math.floor((i - 1) / 10) * 90)
    tile.size_x, tile.size_y = 96, 90
    local drawable = tile:AddComponent(if distinct then core.Rect2D else core.Sprite2D)
    drawable.shader = shader
    drawable.color = Color4(i * 17 % 256, i * 71 % 256, i * 31 % 256)
    if not distinct then drawable.image = image end
end

controller:AddComponent({
    update = function()
        if not input.isKeyPressed("1") and not input.isKeyPressed("2") then return end
        local distinct = input.isKeyPressed("2")
        local materials = {}
        local start = os.clock()
        for i = 1, 60 do
            local shader
            if distinct then
                shader = shaders.fromFragmentSource(
                    [[
                    uniform float strength;
                    void main() {
                        vec3 v = vec3(uv, 1.0);
                        for (int n = 0; n < 12; n++) {
                            v = sin(v.zyx * 1.11 + float(n) * 0.92 + ]] .. tostring(i * 0.0125) .. [[);
                        }
                        gl_FragColor = vec4(v * strength + 0.65, 1.0) * color;
                    }
                    ]],
                    { webHalfResolution = true })
                shader:setUniform1f("strength", 0.3)
            else
                shader = shaders.loadFragment("upscale.frag", { webHalfResolution = true })
                shader:setUniform1f("sharpness", i / 100)
                shader:setUniform2f("texel", 1 / 48, 1 / 45)
            end
            materials[i] = shader
        end
        print("SHADER LOAD " .. string.format("%.4f", (os.clock() - start) * 1000))
        for i, shader in materials do addTile(i, shader, distinct) end
    end,
})
