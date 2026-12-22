-- Attached to the camera. The meshes and all shader assignments live in the scene.
local Gallery = {}
local names = {"PBR", "Toon", "Rim", "Unlit", "Tide GLSL"}
local descriptions = {
    "Metallic highlights follow the camera.",
    "Four bands of light preserve the base color.",
    "Grazing angles pick up a bright edge.",
    "The surface keeps its color in shadow.",
    "A fragment shader draws waves from mesh UVs.",
}

local function label(name, x, y, width, size, text, color)
    local item = ecs.newEntity(name, ecs.root, x, y)
    item.size_x, item.size_y = width, size + 14
    local box = item:AddComponent(core.TextBox)
    box.size_mode, box.text_scale = "entity", "none"
    box.align_x, box.align_y = "center", "center"
    box.padding_x, box.padding_y = 0, 0
    box.text, box.scale, box.color = text, size, color
    return box
end

function Gallery.awake(camera, self)
    app.setShowFps(false)
    app.setMaxFps(60)
    self.tide = ecs.root:FindFirstChild("05 Tide").components[1].shader
    self.phase = 0
    self.exhibits, self.lights = {}, {}
    for i, name in {"PBR", "Toon", "Rim", "Unlit", "Tide"} do
        self.lights[i] = ecs.root:FindFirstChild(name .. " glow").components[1]
        self.exhibits[i] = {
            ecs.root:FindFirstChild("0" .. i .. " " .. name),
            ecs.root:FindFirstChild(name .. " plinth"),
            ecs.root:FindFirstChild(name .. " trim"),
        }
    end
    self.focus, self.paused, self.bloom = 0, false, true
    local white = Color4(245, 248, 255)
    local blue = Color4(183, 208, 238)
    self.title = label("Title", 0, 34, 1100, 32, "Shader Gallery", white)
    self.detail = label("Description", 0, 83, 1100, 17, "", blue)
    self.labels = {}
    for index, name in names do
        self.labels[index] = label(name, 450 + (index - 3) * 199, 452, 200, 19, "", white)
    end
    self.help = label("Controls", 0, 552, 1100, 16, "", blue)
end

function Gallery.update(camera, self, dt)
    for i = 0, 5 do
        if input.isKeyPressed(tostring(i)) then
            self.focus = i
            for index, exhibit in self.exhibits do
                for _, part in exhibit do
                    for _, component in part.components do
                        if component.__neolove_component == "MeshRenderer3D" then
                            component.visible = i == 0 or index == i
                        end
                    end
                end
            end
        end
    end
    if input.isKeyPressed("b") then
        self.bloom = not self.bloom
        postprocess.setPassEnabled(1, self.bloom)
    end
    if input.isKeyPressed("space") then self.paused = not self.paused end
    local i = self.focus
    local wide = i == 0
    local blend = 1 - math.exp(-9 * dt)
    local x = if wide then 0 else (i - 3) * 2.15
    local z = if wide then 8 else 4.65
    camera.x += (x - camera.x) * blend
    camera.position_z += (z - camera.position_z) * blend
    if math.abs(camera.x - x) < 0.0001 then camera.x = x end
    if math.abs(camera.position_z - z) < 0.0001 then camera.position_z = z end
    camera.y = 0.35 + camera.position_z * 0.17633
    for index, light in self.lights do
        light.visible = wide or index == i
    end
    if self.tide and not self.paused then
        self.phase = (self.phase + dt * math.rad(19)) % (2 * math.pi)
        self.tide:setUniform1f("phaseOffset", self.phase)
    end
    self.title.text = if wide then "Shader Gallery" else names[i]
    self.detail.text = if wide then "Four built-in surfaces and one custom fragment shader" else descriptions[i]
    for n, box in self.labels do
        box.text = if wide then tostring(n) .. "   " .. names[n] else ""
    end
    self.help.text = "1-5   Inspect       0   Gallery       B   Bloom       Space   " .. (if self.paused then "Resume waves" else "Pause waves")
end

return Gallery
