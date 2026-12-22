using NeoLOVE;

public class Script : ScriptComponent
{
    public Script(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(100.0);

    protected override void OnUpdate(double dt)
    {
        // Entity.X += Speed * dt;
    }
}
