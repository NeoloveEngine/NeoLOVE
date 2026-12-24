export default neolove.component({
    speed: Inspector(100),
    tint: Inspector(Color4(255, 255, 255)),

    awake() {},

    update(dt: number) {
        // this.entity.x += this.speed * dt;
    }
});
