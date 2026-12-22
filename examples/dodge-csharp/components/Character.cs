using System;
using NeoLOVE;
public class Character : Component {
    private readonly DodgeSession session;
    public Character(GameContext game, DodgeSession session) : base(game) {
        this.session = session;
    }
    public override void awake(dynamic entity, dynamic self) {
        session.PlayerState = self;
        self.health = 255;
        self.follow = true;
    }
    public override void update(dynamic entity, dynamic self, double dt) {
        if (self.follow) {
            entity.x += (Game.mouse.x - entity.x) * dt * 15;
            entity.y = Game.window.y - 100;
        }
        if (self.health <= 0 && self.follow) {
            session.StopSpawning();
            self.follow = false;
        }
        if (!self.follow) {
            entity.size_x -= dt * 8;
            entity.size_y -= dt * 8;
            entity.x += dt * 4;
            entity.y += dt * 4;
            if (entity.size_x <= 0.5) {
                Game.ecs.deleteEntity(entity);
                Game.die("player died after health depletion");
            } else entity.hp.color = Game.Color4(0, 0, 0, 0);
        } else {
            double offset = (255.0 - self.health) / 255 * 205;
            entity.hp.color = Game.Color4(50 + offset, 50, 255 - offset, 255);
        }
    }
}
