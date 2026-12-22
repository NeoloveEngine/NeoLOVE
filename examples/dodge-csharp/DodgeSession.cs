using System;
using NeoLOVE;

// One session belongs to one Game instance. Components receive it explicitly.
public sealed class DodgeSession
{
    public Random Random { get; } = new Random();
    public dynamic EnemyHolder { get; }
    public dynamic PlayerState { get; set; }
    public bool SpawningStopped { get; private set; }
    private readonly GameContext game;

    public DodgeSession(GameContext game)
    {
        this.game = game;
        EnemyHolder = game.ecs.newEntity("enemyHolder", game.ecs.root, 0, 0);
        EnemyHolder.size_x = EnemyHolder.size_y = 0;
    }

    public void StopSpawning()
    {
        if (SpawningStopped) return;
        SpawningStopped = true;
        game.ecs.deleteEntity(EnemyHolder);
    }
}
