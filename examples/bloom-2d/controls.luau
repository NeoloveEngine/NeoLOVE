local Controls = {}

function Controls.awake(entity, self)
    self.glow, self.vignette = true, true
    local label = entity:AddComponent(core.TextBox)
    label.size_mode, label.text_scale = "entity", "none"
    label.align_x, label.align_y = "center", "center"
    label.color, label.scale = Color4(206, 220, 240), 17
    self.label = label
end

function Controls.update(_, self, dt)
    if input.isKeyPressed("b") then
        self.glow = not self.glow
        postprocess.setPassEnabled(1, self.glow)
    end
    if input.isKeyPressed("v") then
        self.vignette = not self.vignette
        postprocess.setPassEnabled(2, self.vignette)
    end
    self.label.text = "B    Bloom " .. (if self.glow then "on" else "off")
        .. "           V    Vignette " .. (if self.vignette then "on" else "off")
end

return Controls
