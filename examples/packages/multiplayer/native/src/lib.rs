//! Multiplayer over Steam and local networks. The README says how to use it.
//!
//! From the bottom to the top: `bits` and `value` write and read packets,
//! `link` gets them to one other computer, `motion` and `objects` are the
//! things that move, and `session` is a whole game without an engine. `net` and
//! `steam` carry the packets. `engine`, `game`, `world` and `opening` connect
//! all that with NeoLOVE, and `api` is what games see.
mod api;
mod bits;
mod engine;
mod game;
mod link;
mod motion;
mod neolove_components;
mod net;
mod objects;
mod opening;
mod rewind;
mod session;
mod steam;
mod value;
mod world;

fn register(native: &mut neolove::Native) {
    api::exports(native);
    neolove_components::register(native);
    // Changes of this table travel by themselves.
    if let Ok(state) = engine::table([]) {
        game::with(|game| game.state_table = Some(state.clone()));
        native.component("", |module| {
            module.field("state", state);
        });
    }
    native.on_start(api::start);
}

/// The engine is about to go. Others shouldn't have to wait for a timeout.
fn close() {
    game::with(|game| {
        if let Some(play) = &mut game.play {
            let now = play.clock;
            play.session.leave(&mut play.wire, now);
            play.wire.flush(f64::INFINITY);
            if let (Some(steam), Some(lobby)) = (&game.steam, play.lobby) {
                steam.exit(lobby);
            }
        }
        *game = game::Game::default();
    });
}
