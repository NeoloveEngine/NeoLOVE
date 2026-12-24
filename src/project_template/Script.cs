using NeoLOVE;

public class Script : ScriptComponent
{
    public Script(GameContext game) : base(game) { }

    [Inspector] public double Speed => Field(100.0);
    [Inspector] public Color4Value Tint => Field(new Color4Value(255, 255, 255, 255));

    protected override void OnUpdate(double dt)
    {
        // Entity.X += Speed * dt;
    }
}
