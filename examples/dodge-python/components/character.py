from neolove import ecs, window, mouse, Color4, die
import spawner

singleton = None

def awake(entity, self):
    global singleton
    singleton = self
    self.health = 255
    self.follow = True

def update(entity, self, dt):
    if self.follow:
        entity.x += (mouse.x - entity.x) * dt * 15
        entity.y = window.y - 100
    if self.health <= 0 and self.follow:
        ecs.deleteEntity(spawner.enemyHolder)
        self.follow = False
        spawner.cancelSpawning = True
    if not self.follow:
        entity.size_x -= dt * 8
        entity.size_y -= dt * 8
        entity.x += dt * 4
        entity.y += dt * 4
        if entity.size_x <= 0.5:
            ecs.deleteEntity(entity)
            die("player died after health depletion")
        else:
            entity.hp.color = Color4(0, 0, 0, 0)
    else:
        offset = (255 - self.health) / 255 * 205
        entity.hp.color = Color4(50 + offset, 50, 255 - offset, 255)

Behaviour = {"awake": awake, "update": update}
