use super::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy)]
struct Weather {
    delay: f64,
    jitter: f64,
    loss: u64,
}
const FINE: Weather = Weather {
    delay: 0.02,
    jitter: 0.0,
    loss: 0,
};
const BAD: Weather = Weather {
    delay: 0.05,
    jitter: 0.03,
    loss: 15,
};

struct Air {
    weather: Weather,
    packets: Vec<(f64, u32, u32, Vec<u8>)>,
    seed: u64,
    bytes: usize,
}
impl Air {
    fn random(&mut self) -> u64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.seed >> 33
    }
}
struct Plug {
    air: Rc<RefCell<Air>>,
    here: u32,
}
impl Wire for Plug {
    fn receive(&mut self, now: f64) -> Option<(Address, Vec<u8>)> {
        let mut air = self.air.borrow_mut();
        let index = air
            .packets
            .iter()
            .position(|(at, _, to, _)| *to == self.here && *at <= now)?;
        let (_, from, _, bytes) = air.packets.remove(index);
        Some((Address::Test(from), bytes))
    }
    fn send(&mut self, to: Address, bytes: &[u8], now: f64) {
        let Address::Test(to) = to else {
            panic!("not a test address")
        };
        assert!(bytes.len() <= crate::link::MTU, "{} bytes", bytes.len());
        let mut air = self.air.borrow_mut();
        air.bytes += bytes.len();
        let weather = air.weather;
        if air.random() % 100 < weather.loss {
            return;
        }
        let late = weather.jitter * (air.random() % 1000) as f64 / 1000.0;
        air.packets
            .push((now + weather.delay + late, self.here, to, bytes.to_vec()));
    }
}

struct Side {
    session: Session,
    plug: Plug,
    seen: Vec<Happening>,
}
struct Game {
    air: Rc<RefCell<Air>>,
    now: f64,
    sides: Vec<Side>,
}

fn settings() -> Settings {
    Settings {
        game: "test".into(),
        code: "ABCDEF".into(),
        ..Settings::default()
    }
}

impl Game {
    fn new(weather: Weather) -> Self {
        Self::with(weather, settings())
    }
    fn with(weather: Weather, settings: Settings) -> Self {
        let air = Air {
            weather,
            packets: Vec::new(),
            seed: 9,
            bytes: 0,
        };
        let mut game = Self {
            air: Rc::new(RefCell::new(air)),
            now: 100.0,
            sides: Vec::new(),
        };
        let session = Session::host(settings, 0, game.now);
        game.add(session);
        game
    }
    fn add(&mut self, session: Session) -> usize {
        let plug = Plug {
            air: self.air.clone(),
            here: self.sides.len() as u32,
        };
        self.sides.push(Side {
            session,
            plug,
            seen: Vec::new(),
        });
        self.sides.len() - 1
    }
    fn guest(&mut self) -> usize {
        let session = Session::join(settings(), Address::Test(0), self.now);
        let index = self.add(session);
        self.until(|game| game.sides[index].session.is_ready());
        index
    }
    fn step(&mut self, mut play: impl FnMut(usize, &mut Session)) {
        self.now += 1.0 / RATE;
        for (index, side) in self.sides.iter_mut().enumerate() {
            let session = &mut side.session;
            session.receive(&mut side.plug, self.now);
            session.advance(1.0 / RATE);
            let due = session.tick_at(self.now);
            if due > session.tick && !session.is_stopped() {
                session.tick = due;
                play(index, session);
                if session.sends_now() {
                    session.send(&mut side.plug, self.now);
                }
            }
            let joined = session.happened.iter().filter_map(|h| match h {
                Happening::Joined(player) => Some(*player),
                _ => None,
            });
            for player in joined.collect::<Vec<_>>() {
                session.welcome(player);
            }
            side.seen.extend(session.happened.drain(..));
            let left: Vec<u8> = side
                .seen
                .iter()
                .filter_map(|h| {
                    if let Happening::Left { player, .. } = h {
                        Some(*player)
                    } else {
                        None
                    }
                })
                .collect();
            for player in left {
                session.forget_player(player);
            }
        }
    }
    fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds * RATE) as u32 {
            self.step(|_, _| ());
        }
    }
    fn until(&mut self, done: impl Fn(&Game) -> bool) {
        for _ in 0..1200 {
            if done(self) {
                return;
            }
            self.step(|_, _| ());
        }
        panic!(
            "it did not happen: {:?}",
            self.sides.last().map(|side| &side.seen)
        );
    }
    fn host(&mut self) -> &mut Session {
        &mut self.sides[0].session
    }
    fn session(&mut self, index: usize) -> &mut Session {
        &mut self.sides[index].session
    }
}

fn x(value: f64) -> Pose {
    [value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
}
fn object(session: &mut Session, owner: u8, mode: Mode) -> Id {
    let id = session.new_id();
    let mut object = Object::new(id, "ship", false, owner, mode);
    object.add_field("health", false, false);
    object.add_field("name", false, false);
    session.spawn(object);
    id
}
fn put(session: &mut Session, id: Id, pose: Pose, now: f64) {
    let (tick, every, precision) = (
        session.tick,
        session.settings.every,
        session.settings.precision,
    );
    let time = f64::from(tick) / RATE;
    let _ = now;
    if session.sends_now() {
        session
            .objects
            .get_mut(&id)
            .unwrap()
            .place(&pose, tick, every, time, precision);
    }
}

#[test]
fn guests_join_and_get_everything() {
    let mut game = Game::new(BAD);
    game.host().set_state("round", Val::Int(3));
    game.host().set_data(1, "score", Val::Int(9));
    game.host().set_scene("scenes/town.neoscene");
    let id = object(game.host(), 0, Mode::Host);
    game.host().set_field(id, 0, Val::Int(77));
    let a = game.guest();
    let b = game.guest();
    let session = game.session(a);
    assert_eq!(session.me, 2);
    assert_eq!(session.state["round"], Val::Int(3));
    assert_eq!(session.players[&1].data["score"], Val::Int(9));
    assert_eq!(session.objects[&id].fields[0].value, Val::Int(77));
    assert_eq!(session.scene.as_deref(), Some("scenes/town.neoscene"));
    assert_eq!(game.session(b).me, 3);
    game.run(1.0);
    for index in 0..3 {
        assert_eq!(game.session(index).players.len(), 3);
    }
    // The scene comes before the entities, and "started" after them.
    let seen = &game.sides[a].seen;
    let at = |wanted: &dyn Fn(&Happening) -> bool| seen.iter().position(wanted).unwrap();
    let scene = at(&|h| matches!(h, Happening::Scene(_)));
    let spawned = at(&|h| matches!(h, Happening::Spawned(_)));
    let started = at(&|h| matches!(h, Happening::Started));
    assert!(scene < spawned && spawned < started);
}

#[test]
fn who_may_not_join_hears_why() {
    let refusal = |host: Settings, guest: Settings, before: usize| {
        let mut game = Game::with(FINE, host);
        for _ in 0..before {
            game.guest();
        }
        let session = Session::join(guest, Address::Test(0), game.now);
        let index = game.add(session);
        game.run(2.0);
        game.sides[index].seen.pop()
    };
    let stopped = |reason: &str| Some(Happening::Stopped(reason.into()));
    let locked = Settings {
        password: "please".into(),
        ..settings()
    };
    assert_eq!(
        refusal(locked.clone(), settings(), 0),
        stopped("this game needs a password")
    );
    let wrong = Settings {
        password: "pleas".into(),
        ..settings()
    };
    assert_eq!(refusal(locked.clone(), wrong, 0), stopped("wrong password"));
    assert_eq!(refusal(locked.clone(), locked, 0), Some(Happening::Started));
    let full = Settings {
        most_players: 2,
        ..settings()
    };
    assert_eq!(refusal(full, settings(), 1), stopped("the game is full"));
    let old = Settings {
        version: "0.9".into(),
        ..settings()
    };
    assert_eq!(
        refusal(settings(), old, 0),
        stopped("the host has another version of the game")
    );
}

#[test]
fn nobody_answering_ends_the_attempt() {
    let mut game = Game::new(Weather { loss: 100, ..FINE });
    let session = Session::join(settings(), Address::Test(0), game.now);
    let index = game.add(session);
    game.run(13.0);
    assert_eq!(
        game.sides[index].seen.last(),
        Some(&Happening::Stopped("the host does not answer".into()))
    );
}

/// Moves something back and forth, and compares what others see at a moment
/// with where it was at that moment.
fn watch(weather: Weather, by_guest: bool, tolerance: f64) {
    let mut game = Game::new(weather);
    let (a, b) = (game.guest(), game.guest());
    let owner = if by_guest { 2 } else { 0 };
    let id = object(
        game.host(),
        owner,
        if by_guest { Mode::Owner } else { Mode::Host },
    );
    game.run(1.0);
    let path = |time: f64| (time * 2.0).sin() * 300.0;
    let (mut worst, mut sum) = (0.0f64, 0.0);
    let mut guesses = 0;
    for step in 0..900 {
        let now = game.now;
        let mover = if by_guest { a } else { 0 };
        game.step(|index, session| {
            if index == mover {
                let time = f64::from(session.tick) / RATE;
                put(session, id, x(path(time)), now);
            }
        });
        if step > 240 {
            let now = game.now;
            let mut watchers = vec![b];
            watchers.push(if by_guest { 0 } else { a });
            for watcher in watchers {
                let session = game.session(watcher);
                let object = &session.objects[&id];
                let view = session.view(object.author(), now);
                let (mut pose, guess) = object.track.at(view).unwrap();
                object.glide.apply(&mut pose);
                guesses += usize::from(guess);
                // The mover's clock may differ a little from the host's.
                let wrong = (-10..=10)
                    .map(|shift| (pose[0] - path(view + f64::from(shift) * 0.002)).abs())
                    .fold(f64::INFINITY, f64::min);
                worst = worst.max(wrong);
                sum += wrong;
                assert!((0.02..0.6).contains(&(session.time(now) - view)));
            }
        }
    }
    println!("worst {worst:.2} px, {guesses} guesses of {}", 2 * 659);
    assert!(worst < tolerance, "{worst}");
    assert!(sum / 1318.0 < tolerance / 20.0, "{}", sum / 1318.0);
}

#[test]
fn others_see_smooth_and_right_movement() {
    watch(FINE, false, 0.7);
    watch(FINE, true, 0.7);
}
#[test]
fn others_see_right_movement_on_a_bad_network() {
    watch(BAD, false, 12.0);
    watch(BAD, true, 45.0);
}

#[test]
fn the_last_state_always_arrives() {
    let mut game = Game::new(Weather {
        delay: 0.08,
        jitter: 0.05,
        loss: 40,
    });
    let guest = game.guest();
    let mine = object(game.host(), 0, Mode::Host);
    let theirs = object(game.host(), 2, Mode::Owner);
    game.until(|game| game.sides[guest].session.objects.len() == 2);
    for round in 0..15 {
        for step in 0..20 {
            let now = game.now;
            game.step(|index, session| {
                let id = if index == 0 { mine } else { theirs };
                let value = f64::from(round * 100 + step);
                put(
                    session,
                    id,
                    [value, -value, 0.0, value / 50.0, 0.0, value % 360.0, 0.0],
                    now,
                );
                session.set_field(id, 0, Val::Int(i64::from(round * step)));
                session.set_field(id, 1, Val::Text("x".repeat((round * 40) as usize)));
            });
        }
        // Nothing moves any more, so nothing says it again.
        let now = game.now;
        for _ in 0..240 {
            game.step(|index, session| {
                let id = if index == 0 { mine } else { theirs };
                let pose = from_grid(&session.objects[&id].grid, session.settings.precision);
                put(session, id, pose, now);
            });
        }
        for id in [mine, theirs] {
            let (a, b) = (
                &game.sides[0].session.objects[&id],
                &game.sides[guest].session.objects[&id],
            );
            assert_eq!(a.grid, b.grid, "round {round}, object {id}");
            assert!(!a.moving && !b.moving);
            assert_eq!(a.fields[0].value, b.fields[0].value);
            assert_eq!(a.fields[1].value, b.fields[1].value);
        }
    }
}

#[test]
fn messages_come_once_and_in_order() {
    let mut game = Game::new(BAD);
    let guest = game.guest();
    for number in 0..100 {
        game.host()
            .message("count", &Val::Int(number), None, None, false);
        game.session(guest)
            .message("back", &Val::Int(number), None, None, false);
        game.run(0.03);
    }
    let asked = game
        .session(guest)
        .ask("sum", Val::List(vec![Val::Int(1), Val::Int(2)]));
    game.run(2.0);
    let numbers = |side: &Side, host: bool| -> Vec<i64> {
        side.seen
            .iter()
            .filter_map(|happening| match happening {
                Happening::Message {
                    value: Val::Int(number),
                    to_host,
                    ..
                } if *to_host == host => Some(*number),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        numbers(&game.sides[guest], false),
        (0..100).collect::<Vec<_>>()
    );
    assert_eq!(numbers(&game.sides[0], true), (0..100).collect::<Vec<_>>());
    assert!(game.sides[0]
        .seen
        .iter()
        .any(|h| matches!(h, Happening::Asked { from: 2, number, .. } if *number == asked)));
    game.host().answer(2, asked, true, &Val::Int(3));
    game.run(1.0);
    assert!(game.sides[guest].seen.contains(&Happening::Answered {
        number: asked,
        good: true,
        value: Val::Int(3)
    }));
}

#[test]
fn owners_can_change() {
    let mut game = Game::new(BAD);
    let (a, b) = (game.guest(), game.guest());
    let id = object(game.host(), 2, Mode::Owner);
    game.run(0.5);
    let mut expected = 0.0;
    for (turn, owner) in [2u8, 3, 1, 2, 3].into_iter().enumerate() {
        game.host().set_owner(id, owner);
        game.run(0.6);
        expected = (turn + 1) as f64 * 100.0;
        let now = game.now;
        for _ in 0..60 {
            game.step(|_, session| {
                if session
                    .objects
                    .get(&id)
                    .is_some_and(|o| o.author() == session.me)
                {
                    put(session, id, x(expected), now);
                    session.set_field(id, 0, Val::Int(expected as i64));
                }
            });
        }
        game.run(0.6);
        for index in [0, a, b] {
            let session = game.session(index);
            let object = &session.objects[&id];
            assert_eq!(object.owner, owner);
            let place = from_grid(&object.grid, session.settings.precision)[0];
            assert_eq!(place, expected, "turn {turn} at {index}");
            assert_eq!(
                object.fields[0].value,
                Val::Int(expected as i64),
                "turn {turn} at {index}"
            );
        }
    }
    let _ = expected;
}

#[test]
fn only_owners_move_their_things() {
    let mut game = Game::new(FINE);
    let guest = game.guest();
    let id = object(game.host(), 0, Mode::Host);
    game.run(0.5);
    // A guest whose program was changed to believe that this is its own.
    let session = game.session(guest);
    session.objects.get_mut(&id).unwrap().mode = Mode::Owner;
    session.objects.get_mut(&id).unwrap().owner = 2;
    session.follow(id);
    let now = game.now;
    for step in 0..60 {
        game.step(|index, session| {
            if index == guest {
                put(session, id, x(f64::from(step) * 50.0), now);
                session.set_field(id, 0, Val::Int(1_000_000));
                session.set_field(id, 1, Val::Text("y".repeat(400)));
            }
        });
    }
    assert_eq!(game.host().objects[&id].grid, [0; 7]);
    assert_eq!(game.host().objects[&id].fields[0].value, Val::Nil);
    assert_eq!(game.host().objects[&id].fields[1].value, Val::Nil);
}

#[test]
fn the_host_can_move_what_a_guest_owns() {
    let mut game = Game::new(BAD);
    let guest = game.guest();
    let id = object(game.host(), 2, Mode::Owner);
    game.run(0.5);
    let mut at = 0.0;
    for step in 0..200 {
        let now = game.now;
        if step == 100 {
            game.host().place(id, &x(-5000.0));
        }
        game.step(|index, session| {
            if index == guest {
                for happening in &session.happened {
                    if let Happening::Placed { pose, .. } = happening {
                        at = pose[0];
                    }
                }
                put(session, id, x(at), now);
            }
        });
        if step > 100 {
            let session = game.host();
            let place = from_grid(&session.objects[&id].grid, session.settings.precision)[0];
            assert!(
                place < -4000.0,
                "the old place came back in step {step}: {place}"
            );
        }
        at += 1.0;
    }
    assert!((-5000.0..-4800.0).contains(&at), "{at}");
}

/// A guest predicts its own movement; the host moves it somewhere else once.
#[test]
fn prediction_is_exact_until_the_host_disagrees() {
    for weather in [FINE, BAD] {
        let mut game = Game::new(weather);
        let guest = game.guest();
        let id = object(game.host(), 2, Mode::Predicted);
        game.run(1.0);
        let step_of = |at: f64, input: &Val| at + input.as_f64().unwrap() * 0.5;
        let (mut host_at, mut guest_at, mut number) = (0.0, 0.0, 0u32);
        let mut past: VecDeque<(u32, f64)> = VecDeque::new();
        let (mut corrections, mut checks) = (0, 0);
        for step in 0..900 {
            let now = game.now;
            if step == 450 {
                host_at -= 64.0;
            }
            let still = step > 780;
            game.step(|index, session| {
                if index == 0 {
                    for (_, input) in session.next_inputs(id) {
                        host_at = step_of(host_at, &input);
                    }
                    put(session, id, x(host_at), now);
                } else if !still {
                    let input = Val::Int(if step / 50 % 2 == 0 { 3 } else { -2 });
                    number += 1;
                    guest_at = step_of(guest_at, &input);
                    past.push_back((number, guest_at));
                    session
                        .objects
                        .get_mut(&id)
                        .unwrap()
                        .inputs
                        .push_back((number, input));
                }
            });
            let seen = std::mem::take(&mut game.sides[guest].seen);
            for happening in seen {
                let Happening::Checked { done, pose, .. } = happening else {
                    continue;
                };
                checks += 1;
                while past.front().is_some_and(|(number, _)| *number < done) {
                    past.pop_front();
                }
                let Some((_, was)) = past.front().filter(|(number, _)| *number == done) else {
                    continue;
                };
                if (was - pose[0]).abs() > 0.01 {
                    corrections += 1;
                    guest_at = pose[0];
                    past.clear();
                    past.push_back((done, guest_at));
                    let inputs = game.session(guest).objects[&id].inputs.clone();
                    for (number, input) in inputs {
                        guest_at = step_of(guest_at, &input);
                        past.push_back((number, guest_at));
                    }
                }
            }
        }
        assert!(checks > 300, "{checks}");
        if weather.loss == 0 {
            assert_eq!(corrections, 1);
        }
        assert!((guest_at - host_at).abs() < 0.01, "{guest_at} {host_at}");
        assert!(game.sides[guest].session.objects[&id].inputs.is_empty());
    }
}

#[test]
fn far_things_disappear_and_come_back() {
    let mut game = Game::new(FINE);
    let guest = game.guest();
    let id = game.host().new_id();
    let mut far = Object::new(id, "tree", false, 0, Mode::Host);
    far.range = 100.0;
    far.grid[0] = 5000 * 512;
    game.host().spawn(far);
    let me = object(game.host(), 2, Mode::Owner);
    game.host().set_character(2, Some(me));
    game.run(0.6);
    assert!(!game.sides[guest].session.objects.contains_key(&id));
    game.host().set_focus(2, Some([5000.0, 0.0, 0.0]));
    game.run(1.0);
    assert!(game.sides[guest].session.objects.contains_key(&id));
    game.host().set_focus(2, Some([0.0, 0.0, 0.0]));
    game.run(1.0);
    assert!(!game.sides[guest].session.objects.contains_key(&id));
    assert!(game.sides[guest]
        .seen
        .contains(&Happening::Despawned { id, hidden: true }));
}

#[test]
fn leaving_kicking_and_crashing() {
    let mut game = Game::new(FINE);
    let (a, b, c) = (game.guest(), game.guest(), game.guest());
    let now = game.now;
    let side = &mut game.sides[a];
    side.session.leave(&mut side.plug, now);
    game.run(0.5);
    assert!(game.sides[0].seen.contains(&Happening::Left {
        player: 2,
        reason: "left".into()
    }));
    let now = game.now;
    let side = &mut game.sides[0];
    side.session.kick(&mut side.plug, 3, "be nice", true, now);
    game.run(0.5);
    assert!(game.sides[b]
        .seen
        .contains(&Happening::Stopped("be nice".into())));
    assert!(game.sides[c].seen.contains(&Happening::Left {
        player: 3,
        reason: "be nice".into()
    }));
    // The banned computer comes back.
    game.sides[b].session = Session::join(settings(), Address::Test(0), game.now);
    game.run(0.5);
    assert!(game.sides[b]
        .seen
        .contains(&Happening::Stopped("you can't join this game".into())));
    // The plug is pulled.
    game.air.borrow_mut().weather.loss = 100;
    game.run(11.0);
    assert_eq!(game.host().players.len(), 1);
    assert!(game.sides[c].session.is_stopped());
}

#[test]
fn a_flood_of_messages_is_stopped() {
    let mut game = Game::new(FINE);
    let guest = game.guest();
    for _ in 0..400 {
        game.step(|index, session| {
            if index == guest {
                for _ in 0..40 {
                    session.message("spam", &Val::Nil, None, None, false);
                }
            }
        });
    }
    let count = game.sides[0]
        .seen
        .iter()
        .filter(|happening| matches!(happening, Happening::Message { .. }))
        .count();
    assert!(count < 1500, "{count}");
    assert!(game.sides[0]
        .seen
        .iter()
        .any(|h| matches!(h, Happening::Left { .. })));
}

#[test]
fn a_big_world_needs_little() {
    let mut game = Game::new(FINE);
    let _ = game.guest();
    let ids: Vec<Id> = (0..100)
        .map(|_| object(game.host(), 0, Mode::Host))
        .collect();
    game.run(2.0);
    game.air.borrow_mut().bytes = 0;
    game.run(5.0);
    let idle = game.air.borrow().bytes as f64 / 5.0;
    game.air.borrow_mut().bytes = 0;
    for step in 0..300 {
        let now = game.now;
        game.step(|index, session| {
            if index == 0 {
                for (nth, id) in ids.iter().enumerate() {
                    let turn = f64::from(step) * 0.05 + nth as f64;
                    put(
                        session,
                        *id,
                        [
                            turn.cos() * 200.0,
                            turn.sin() * 200.0,
                            0.0,
                            turn,
                            0.0,
                            0.0,
                            0.0,
                        ],
                        now,
                    );
                }
            }
        });
    }
    let busy = game.air.borrow().bytes as f64 / 5.0;
    println!(
        "idle {idle:.0} B/s, 100 moving {busy:.0} B/s, {:.1} bytes each",
        busy / 3000.0
    );
    assert!(idle < 3500.0, "{idle}");
    assert!(busy < 45_000.0, "{busy}");
}

#[test]
fn nonsense_does_no_harm() {
    let mut game = Game::new(FINE);
    let guest = game.guest();
    let id = object(game.host(), 2, Mode::Owner);
    game.run(0.5);
    let tag = game.sides[guest].session.links()[0].1.tag;
    let mut plug = Plug {
        air: game.air.clone(),
        here: guest as u32,
    };
    for round in 0..30_000u32 {
        let mut bytes: Vec<u8> = {
            let mut air = game.air.borrow_mut();
            (0..air.random() % 120)
                .map(|_| air.random() as u8)
                .collect()
        };
        let mut start = if round % 3 == 0 {
            MAGIC.to_vec()
        } else {
            vec![DATA]
        };
        if round % 3 == 1 {
            start.extend(tag.to_le_bytes());
            start.extend((round as u16).to_le_bytes());
            start.extend([0; 16]);
        }
        start.append(&mut bytes);
        plug.send(Address::Test(0), &start, game.now);
        if round % 100 == 0 {
            game.step(|_, _| ());
        }
        if game.host().players.len() < 2 {
            // It was thrown out, as it should be.
            break;
        }
    }
    game.run(1.0);
    assert!(!game.host().is_stopped());
    assert!(game.host().objects.contains_key(&id));
}

#[test]
fn the_host_has_the_last_word_about_fields() {
    let mut game = Game::new(BAD);
    let (a, b) = (game.guest(), game.guest());
    let id = object(game.host(), 2, Mode::Owner);
    game.run(0.5);
    game.session(a).set_field(id, 0, Val::Int(100));
    game.run(0.6);
    assert_eq!(game.host().objects[&id].fields[0].value, Val::Int(100));
    for round in 1..20 {
        // Both at the same time.
        game.session(a).set_field(id, 0, Val::Int(1000 + round));
        game.host().set_field(id, 0, Val::Int(100 - round));
        game.run(0.8);
        for index in [0, a, b] {
            let value = &game.session(index).objects[&id].fields[0].value;
            assert_eq!(value, &Val::Int(100 - round), "at {index}");
        }
    }
    game.session(a).set_field(id, 0, Val::Int(5));
    game.run(0.8);
    assert_eq!(game.session(b).objects[&id].fields[0].value, Val::Int(5));
}

#[test]
fn nobody_is_faster_than_allowed() {
    for (speed, allowed) in [(4.0, true), (30.0, false)] {
        let mut game = Game::new(BAD);
        let guest = game.guest();
        let id = object(game.host(), 2, Mode::Owner);
        game.host().objects.get_mut(&id).unwrap().fastest = 300.0;
        game.run(0.5);
        let mut at = 0.0;
        let mut put_back = 0;
        let now = game.now;
        for _ in 0..300 {
            game.step(|index, session| {
                if index == guest {
                    for happening in &session.happened {
                        if let Happening::Placed { pose, .. } = happening {
                            at = pose[0];
                            put_back += 1;
                        }
                    }
                    at += speed;
                    put(session, id, x(at), now);
                }
            });
        }
        assert_eq!(put_back == 0, allowed, "{put_back}");
        let place = from_grid(&game.host().objects[&id].grid, 1.0 / 512.0)[0];
        assert!(place < 300.0 * 5.0 * 1.3, "{place}");
    }
}
