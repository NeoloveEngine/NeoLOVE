module.exports = neolove.component({
    speed: Inspector(100),
    tint: Inspector(Color4(255, 255, 255)),

    awake() {},

    update(dt) {
        // this.entity.x += this.speed * dt;
    }
});
