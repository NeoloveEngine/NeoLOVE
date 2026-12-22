import random
from neolove import ecs, core, Color4, window, transform

def awake(entity, self):
    entity.x = random.randint(0, int(window.x))
    entity.y = -30
    renderer = ecs.addComponent(entity, core.Rect2D)
    renderer.color = Color4(255, 50, 50)

def update(entity, self, dt):
    from components import character
    entity.y += self.t * dt * 20
    if entity.y - 80 > window.y:
        ecs.deleteEntity(entity)
        return
    if transform.doTheyOverlap([entity, character.singleton.entity]):
        character.singleton.health -= self.t
        ecs.deleteEntity(entity)

Behaviour = {"awake": awake, "update": update}
