using System;
using NeoLOVE;
public class Enemy : Component {
    private readonly DodgeSession session;
    public Enemy(GameContext game, DodgeSession session) : base(game) {
        this.session = session;
    }
    public override void awake(dynamic entity, dynamic self) {
        entity.x = session.Random.Next(0, (int)Game.window.x + 1);
        entity.y = -30;
        dynamic renderer = Game.ecs.addComponent(entity, Game.core.Rect2D);
        renderer.color = Game.Color4(255, 50, 50);
    }
    public override void update(dynamic entity, dynamic self, double dt) {
        entity.y += self.t * dt * 20;
        if (entity.y - 80 > Game.window.y) { Game.ecs.deleteEntity(entity); return; }
        if (Game.transform.doTheyOverlap(new object[] {entity, session.PlayerState.entity})) {
            session.PlayerState.health -= self.t;
            Game.ecs.deleteEntity(entity);
        }
    }
}
