app.bg = Color4(24, 20, 34)

local heart = { " # # ", "#####", "#####", " ### ", "  #  " }

for row, line in heart do
    for column = 1, #line do
        if line:sub(column, column) == "#" then
            local x, y = 152 + column * 48, 12 + row * 48
            local block = ecs.newEntity("block", ecs.root, x, y)
            block.size_x, block.size_y = 44, 44
            block:AddComponent(core.Rect2D).color = Color4(255, 70, 160)

            local time = column * 0.2
            block:AddComponent({
                update = function(entity, self, dt)
                    time += dt
                    entity.y = y + math.sin(time * math.pi) * 14
                end,
            })
        end
    end
end
