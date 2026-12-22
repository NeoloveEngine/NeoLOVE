import math
import random
from neolove import ecs, window
from components.enemy import Behaviour as Enemy

t = phase = 0.0
spawning = cancelSpawning = False
enemyHolder = ecs.newEntity("enemyHolder", ecs.root, 0, 0)
enemyHolder.size_x = enemyHolder.size_y = 0

def update(system, dt):
    global t, phase, spawning
    t += dt
    text = ecs.findFirstChild(ecs.root, "label").textRenderer
    if cancelSpawning:
        return
    if t > 40:
        diff = t - 40
        phase += dt * (1 + diff * 0.1)
        enemyHolder.x = min(window.x / 2, diff * 10) * (1 - math.cos(phase))
    else:
        enemyHolder.x = 0
    if not spawning and t > 5:
        spawning = True
    elif not spawning:
        text.text = f"Incoming in {math.floor(5 - t)}"
    if spawning:
        if dt > 0 and window.x > 0:
            bound = max(1, math.floor(5 / dt / t / (window.x / 600)))
            if random.randint(1, bound) == 1:
                enemy = ecs.newEntity("enemy", enemyHolder, 50, 50)
                enemy.size_x = enemy.size_y = 30
                component = ecs.addComponent(enemy, Enemy)
                component.t = t
        text.text = f"Score: {math.floor(t - 5)}"

system = {"update": update}
