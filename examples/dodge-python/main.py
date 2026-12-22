from neolove import app, Color4, ecs, core
from components.character import Behaviour
import spawner

app.bg = Color4(255, 255, 255, 255)
player = ecs.newEntity("player", ecs.root, 50, 50)
player.size_x = player.size_y = 30
healthbox = ecs.newEntity("healthbox", player, 5, 5)
healthbox.size_x = healthbox.size_y = 20
healthbox.renderer = ecs.addComponent(healthbox, core.Rect2D)
player.hp = healthbox.renderer
renderer = ecs.addComponent(player, core.Rect2D)
renderer.color = Color4(50, 50, 255)
healthbox.z = 2
label = ecs.newEntity("label", ecs.root, 50, 50)
label.textRenderer = ecs.addComponent(label, core.TextBox)
label.textRenderer.color = Color4(0, 0, 0)
label.z = 1
ecs.addComponent(player, Behaviour)
ecs.addSystem(spawner.system)
