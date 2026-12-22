from neolove import Color4, Entity, Inspector, component


@component
class Behaviour:
    entity: Entity  # supplied by NeoLOVE
    speed = Inspector(100.0)
    tint = Inspector(Color4(255, 255, 255))

    def awake(self) -> None:
        pass

    def update(self, dt: float) -> None:
        # self.entity.x += self.speed * dt
        pass
