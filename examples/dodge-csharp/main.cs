using NeoLOVE;
public class Game : IGame {
    public void Start(GameContext game) {
        game.app.bg = game.Color4(255, 255, 255, 255);
        var session = new DodgeSession(game);
        dynamic player = game.ecs.newEntity("player", game.ecs.root, 50, 50);
        player.size_x = player.size_y = 30;
        dynamic healthbox = game.ecs.newEntity("healthbox", player, 5, 5);
        healthbox.size_x = healthbox.size_y = 20;
        healthbox.renderer = game.ecs.addComponent(healthbox, game.core.Rect2D);
        player.hp = healthbox.renderer;
        dynamic renderer = game.ecs.addComponent(player, game.core.Rect2D);
        renderer.color = game.Color4(50, 50, 255);
        healthbox.z = 2;
        dynamic label = game.ecs.newEntity("label", game.ecs.root, 50, 50);
        label.textRenderer = game.ecs.addComponent(label, game.core.TextBox);
        label.textRenderer.color = game.Color4(0, 0, 0);
        label.z = 1;
        game.ecs.addComponent(player, new Character(game, session));
        game.ecs.addSystem(new Spawner(game, session));
    }
}
