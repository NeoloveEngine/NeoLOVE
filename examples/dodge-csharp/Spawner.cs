using System;
using NeoLOVE;
public class Spawner : GameSystem {
    private double time, phase;
    private bool spawning;
    private readonly DodgeSession session;

    public Spawner(GameContext game, DodgeSession session) : base(game) {
        this.session = session;
    }
    public override void update(dynamic system, double dt) {
        time += dt;
        dynamic text = Game.ecs.findFirstChild(Game.ecs.root, "label").textRenderer;
        if (session.SpawningStopped) return;
        if (time > 40) {
            double diff = time - 40;
            phase += dt * (1 + diff * 0.1);
            session.EnemyHolder.x = Math.Min((double)Game.window.x / 2, diff * 10) * (1 - Math.Cos(phase));
        } else session.EnemyHolder.x = 0;
        if (!spawning && time > 5) spawning = true;
        else if (!spawning) text.text = $"Incoming in {Math.Floor(5 - time)}";
        if (spawning) {
            if (dt > 0 && Game.window.x > 0) {
                int bound = (int)Math.Clamp(Math.Floor(5 / dt / time / ((double)Game.window.x / 600)), 1, int.MaxValue - 1);
                if (session.Random.Next(1, bound + 1) == 1) {
                    dynamic enemy = Game.ecs.newEntity("enemy", session.EnemyHolder, 50, 50);
                    enemy.size_x = enemy.size_y = 30;
                    dynamic component = Game.ecs.addComponent(enemy, new Enemy(Game, session));
                    component.t = time;
                }
            }
            text.text = $"Score: {Math.Floor(time - 5)}";
        }
    }
}
