<!-- page: javascript-typescript-samples | JavaScript and TypeScript Samples -->
# JavaScript and TypeScript: a complete Dodge game

These two runnable projects implement the same small game. Move the mouse
horizontally to dodge falling red blocks. Surviving increases your score and the
difficulty. A collision freezes the game and shows your final score; stop and
relaunch to play again. No assets, scene files, or npm packages are required.

Both run on desktop using Node.js 22.18+ and V8, Chromium's JavaScript engine.
Launch through NeoLOVE so the engine globals are available.

::: tabs
== JavaScript
```sh
neolove run ~/Documents/apps/samples/dodge-javascript
neolove api ~/Documents/apps/samples/dodge-javascript
```

Project: `~/Documents/apps/samples/dodge-javascript`. The second command generates editor declarations.

== TypeScript
```sh
neolove run ~/Documents/apps/samples/dodge-typescript
neolove api ~/Documents/apps/samples/dodge-typescript
tsc --noEmit -p ~/Documents/apps/samples/dodge-typescript
```

Project: `~/Documents/apps/samples/dodge-typescript`. The last two commands are optional tooling:
install TypeScript 5.8+ to run `tsc`. Runtime type stripping does not type-check.
:::

Run these commands from any directory, or substitute the path to your
copied sample folder. Each project contains `neolove.toml`, its entry point, and
`tsconfig.json`. `neolove api` generates `types/neolove.d.ts` for completion and
checking. The configuration targets ESNext with no emit and erasable TypeScript
syntax, matching the Node worker.

## Project configuration

::: tabs
== JavaScript
```toml
[project]
kind = "2d"
language = "javascript"

[package]
name = "dodge-javascript"
version = "0.1.0"

[dependencies]
```

== TypeScript
```toml
[project]
kind = "2d"
language = "typescript"

[package]
name = "dodge-typescript"
version = "0.1.0"

[dependencies]
```

:::

## Complete entry points

Copy the entire selected block into the named file. Engine globals come from
NeoLOVE; they do not need imports. The TypeScript version uses `Entity`, `Color4Value`,
and `System` from the generated declarations, and a native `Enemy` record.

::: tabs
== JavaScript
`main.js`

```javascript
// Move the mouse horizontally to dodge falling blocks. Restart to play again.
app.bg = Color4(20, 24, 36);

function rectangle(name, x, y, size, color) {
    const entity = ecs.newEntity(name, ecs.root, x, y);
    entity.size_x = size;
    entity.size_y = size;
    entity.AddComponent(core.Rect2D).color = color;
    return entity;
}

const player = rectangle("Player", 100, 100, 30, Color4(80, 160, 255));
const label = ecs.newEntity("Score", ecs.root, 16, 16);
label.z = 10;
const text = label.AddComponent(core.TextBox);
text.color = Color4(240, 240, 255);
text.text = "Move the mouse to dodge!";

const enemies = [];
let elapsed = 0;
let spawnTimer = 0;
let displayedScore = -1;
let gameOver = false;

const system = {
    update(_system, dt) {
        if (gameOver) return;
        // Bound catch-up after a pause; all movement uses seconds.
        dt = Math.min(Math.max(dt, 0), 0.05);
        const width = window.x;
        const height = window.y;
        const playerX = Math.max(0, Math.min(width - 30, mouse.x - 15));
        const playerY = Math.max(0, height - 70);
        player.x = playerX;
        player.y = playerY;
        elapsed += dt;
        spawnTimer -= dt;

        if (spawnTimer <= 0) {
            const x = Math.random() * Math.max(0, width - 24);
            enemies.push({
                entity: rectangle("Enemy", x, -24, 24, Color4(255, 85, 100)),
                x, y: -24, speed: 150 + elapsed * 5,
            });
            spawnTimer = Math.max(0.15, 0.65 - elapsed * 0.01);
        }

        // Native state keeps collision math off the engine bridge.
        for (let i = enemies.length - 1; i >= 0; i--) {
            const enemy = enemies[i];
            enemy.y += enemy.speed * dt;
            if (enemy.y > height) {
                ecs.deleteEntity(enemy.entity);
                enemies.splice(i, 1);
                continue;
            }
            enemy.entity.y = enemy.y;
            if (enemy.x < playerX + 30 && enemy.x + 24 > playerX &&
                enemy.y < playerY + 30 && enemy.y + 24 > playerY) {
                gameOver = true;
                text.text = `Game over! Score: ${Math.floor(elapsed)}. Restart to play again.`;
                return;
            }
        }
        const score = Math.floor(elapsed);
        if (score !== displayedScore) {
            text.text = `Score: ${score} — move the mouse to dodge`;
            displayedScore = score;
        }
    },
};
ecs.addSystem(system);
```

== TypeScript
`main.ts`

```typescript
// Move the mouse horizontally to dodge falling blocks. Restart to play again.
app.bg = Color4(20, 24, 36);

function rectangle(name: string, x: number, y: number, size: number, color: Color4Value): Entity {
    const entity = ecs.newEntity(name, ecs.root, x, y);
    entity.size_x = size;
    entity.size_y = size;
    entity.AddComponent(core.Rect2D).color = color;
    return entity;
}

const player = rectangle("Player", 100, 100, 30, Color4(80, 160, 255));
const label = ecs.newEntity("Score", ecs.root, 16, 16);
label.z = 10;
const text = label.AddComponent(core.TextBox);
text.color = Color4(240, 240, 255);
text.text = "Move the mouse to dodge!";

type Enemy = { entity: Entity; x: number; y: number; speed: number };
const enemies: Enemy[] = [];
let elapsed = 0;
let spawnTimer = 0;
let displayedScore = -1;
let gameOver = false;

const system: System = {
    update(_system: System, dt: number) {
        if (gameOver) return;
        // Bound catch-up after a pause; all movement uses seconds.
        dt = Math.min(Math.max(dt, 0), 0.05);
        const width = window.x;
        const height = window.y;
        const playerX = Math.max(0, Math.min(width - 30, mouse.x - 15));
        const playerY = Math.max(0, height - 70);
        player.x = playerX;
        player.y = playerY;
        elapsed += dt;
        spawnTimer -= dt;

        if (spawnTimer <= 0) {
            const x = Math.random() * Math.max(0, width - 24);
            enemies.push({
                entity: rectangle("Enemy", x, -24, 24, Color4(255, 85, 100)),
                x, y: -24, speed: 150 + elapsed * 5,
            });
            spawnTimer = Math.max(0.15, 0.65 - elapsed * 0.01);
        }

        // Native state keeps collision math off the engine bridge.
        for (let i = enemies.length - 1; i >= 0; i--) {
            const enemy = enemies[i];
            enemy.y += enemy.speed * dt;
            if (enemy.y > height) {
                ecs.deleteEntity(enemy.entity);
                enemies.splice(i, 1);
                continue;
            }
            enemy.entity.y = enemy.y;
            if (enemy.x < playerX + 30 && enemy.x + 24 > playerX &&
                enemy.y < playerY + 30 && enemy.y + 24 > playerY) {
                gameOver = true;
                text.text = `Game over! Score: ${Math.floor(elapsed)}. Restart to play again.`;
                return;
            }
        }
        const score = Math.floor(elapsed);
        if (score !== displayedScore) {
            text.text = `Score: ${score} — move the mouse to dodge`;
            displayedScore = score;
        }
    },
};
ecs.addSystem(system);
```

:::

## How it works

`rectangle` creates an entity and attaches `core.Rect2D`. A `core.TextBox` displays
the score. `ecs.addSystem` registers one synchronous `update(system, dt)` callback;
NeoLOVE calls it each frame with elapsed seconds. The player follows the mouse,
clamped to the window, while a countdown spawns progressively faster enemies.

The native `enemies` array stores coordinates and speed. Collision checks compare
axis-aligned rectangles locally, avoiding engine property reads inside the loop.
Each live enemy needs one position write per frame. Offscreen enemies are deleted
and removed immediately; reverse iteration makes removal safe. The score text is
updated only when the displayed second changes. A collision ends the update loop
without touching deleted entities.

The delta clamp deliberately slows simulation during a long stall instead of
spawning a burst of enemies. This beginner sample uses discrete collision checks;
it is not a continuous physics simulation. Native arrays use zero-based indexing,
unlike live engine sequences, which retain the shared API's one-based indices.

See [programming languages](programming-languages.md) for modules, components,
Inspector fields, API conventions, and runtime requirements.
