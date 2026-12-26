//! The functions that games call, as they are written in the README.
use crate::engine::{self, export};
use crate::game::*;
use crate::motion::CHANNELS;
use crate::net::Weather;
use crate::objects::Mode;
use crate::opening;
use crate::session::hash_name;
use crate::value::Val;
use crate::world;
use neolove::{Error, Native, Result, Value};
use std::rc::Rc;

fn arg(args: &[Value], index: usize) -> Value {
    args.get(index).cloned().unwrap_or_default()
}
fn name(args: &[Value], index: usize, what: &str) -> Result<String> {
    match args.get(index) {
        Some(Value::String(name)) if name.starts_with(OWN) => fail("this name is reserved"),
        Some(Value::String(name)) => Ok(name.clone()),
        _ => fail(format!("expected {what}")),
    }
}
fn names(table: &Value, key: &str) -> Result<Vec<String>> {
    let Some(value) = option(table, key)? else {
        return Ok(Vec::new());
    };
    let list: Vec<String> = match &value {
        Value::String(text) => text.split([',', ' ']).map(str::to_owned).collect(),
        Value::Object(_) | Value::Array(_) => value.values()?.iter().filter_map(text).collect(),
        _ => {
            return fail(format!(
                "{key} is a list of names, like {{ \"health\", \"ammo\" }}"
            ))
        }
    };
    let list: Vec<String> = list.into_iter().filter(|name| !name.is_empty()).collect();
    if let Some(name) = list.iter().find(|name| POSE.contains(&name.as_str())) {
        return fail(format!(
            "{key} has '{name}', but places and rotations are always shared"
        ));
    }
    Ok(list)
}
/// A result that the game can check: true, or false and why not.
fn outcome(result: std::result::Result<(), String>) -> Value {
    match result {
        Ok(()) => Value::Bool(true),
        Err(reason) => {
            warn(&reason);
            Value::Multi(vec![Value::Bool(false), Value::from(reason)])
        }
    }
}
fn options(table: &Value) -> Result<Options> {
    let mut options = with(|game| game.options.clone());
    options.read(table)?;
    Ok(options)
}
/// An optional table and an optional function at the end, in this order.
fn table_and_code(args: &[Value]) -> (Value, Option<Value>) {
    let mut table = Value::Nil;
    let mut code = None;
    for arg in args {
        if is_function(arg) {
            code = Some(arg.clone());
        } else if !arg.is_nil() {
            table = arg.clone();
        }
    }
    (table, code)
}
fn kind(name: &str, table: &Value) -> Result<Kind> {
    let mut kind = Kind::plain(name);
    kind.build = option(table, "build")?.or(option(table, "prefab")?);
    kind.sync = names(table, "sync")?;
    kind.smooth = names(table, "smooth")?;
    kind.state = names(table, "state")?;
    kind.range = option(table, "range")?.map_or(0.0, |value| value.as_f64());
    kind.fastest = option(table, "maxSpeed")?.map_or(0.0, |value| value.as_f64());
    kind.owner_only = option(table, "ownerOnly")?.is_some_and(|value| value.as_bool());
    kind.input = option(table, "input")?;
    kind.step = option(table, "step")?;
    kind.mode = match option(table, "movedBy")?.as_ref().and_then(Value::as_str) {
        None | Some("owner") => Mode::Owner,
        Some("host") => Mode::Host,
        Some(_) => return fail("movedBy is \"owner\" or \"host\""),
    };
    for (key, code) in [("input", &kind.input), ("step", &kind.step)] {
        if code.as_ref().is_some_and(|code| !is_function(code)) {
            return fail(format!("{key} of '{name}' must be a function"));
        }
    }
    if kind.input.is_some() && kind.step.is_none() {
        return fail(format!("'{name}' has an input but no step that uses it"));
    }
    if kind.step.is_none() && !kind.state.is_empty() {
        return fail(format!("'{name}' has a state but no step that uses it"));
    }
    Ok(kind)
}

/// Sends a message, or delivers it here if this is where it goes.
fn send(target: Target, args: &[Value]) -> Result<Value> {
    let (first, name) = (usize::from(target.has_player()), "the name of a message");
    let name = self::name(args, first, name)?;
    let Some((host, dedicated)) =
        playing(|play| (play.session.is_host(), play.session.settings.dedicated))
    else {
        return fail("no game is running; call net.host, net.play or net.join first");
    };
    if !host && target != Target::Host {
        return fail("only the host can send to players; others use net.toServer");
    }
    let player = if target.has_player() {
        player_id(&arg(args, 0))?
    } else {
        0
    };
    let value = Val::List(
        args[first + 1..]
            .iter()
            .map(to_val)
            .collect::<Result<_>>()?,
    );
    let fast = with(|game| game.fast.contains(&name));
    if host && !fast {
        // What was changed before is there before.
        world_first()?;
    }
    playing(|play| {
        let me = play.session.me;
        let here = |to_host| crate::session::Happening::Message {
            name: crate::session::Name::Text(name.clone()),
            from: me,
            to_host,
            value: value.clone(),
            time: 0.0,
        };
        match target {
            Target::Host if host => play.session.happened.push_back(here(true)),
            Target::Host => play.session.message(&name, &value, None, None, fast),
            Target::Player if player == me => play.session.happened.push_back(here(false)),
            Target::Player => play
                .session
                .message(&name, &value, Some(player), None, fast),
            Target::All | Target::Others => {
                let except = (target == Target::Others).then_some(player);
                play.session.message(&name, &value, None, except, fast);
                if !dedicated && except != Some(me) {
                    play.session.happened.push_back(here(false));
                }
            }
        }
    });
    Ok(Value::Nil)
}
fn world_first() -> Result<()> {
    compare_tables()
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Host,
    Player,
    All,
    Others,
}
impl Target {
    fn has_player(self) -> bool {
        matches!(self, Target::Player | Target::Others)
    }
}

fn status() -> &'static str {
    with(|game| match (&game.play, &game.opening) {
        (Some(play), _) if play.session.is_host() => "hosting",
        (Some(play), _) if play.started => "playing",
        (Some(_), _) => "joining",
        (None, Some(_)) => "searching",
        _ => "offline",
    })
}

pub fn exports(native: &mut Native) {
    // ---- games ----------------------------------------------------------------
    export(native, "config", |args| {
        let new = options(&arg(args, 0))?;
        with(|game| game.options = new);
        opening::start_early();
        Ok(Value::Nil)
    });
    export(native, "host", |args| {
        Ok(outcome(opening::host(options(&arg(args, 0))?)))
    });
    export(native, "join", |args| {
        let (table, code) = table_and_code(args.get(1..).unwrap_or_default());
        Ok(outcome(opening::join(
            &arg(args, 0),
            options(&table)?,
            code,
        )))
    });
    export(native, "play", |args| {
        let (table, code) = table_and_code(args);
        Ok(outcome(opening::play(options(&table)?, code)))
    });
    export(native, "list", |args| {
        let (table, code) = table_and_code(args);
        let Some(code) = code else {
            return fail("net.list needs a function, like net.list(function(games) ... end)");
        };
        Ok(outcome(opening::list(options(&table)?, code)))
    });
    export(native, "leave", |_| {
        opening::cancel();
        opening::leave();
        Ok(Value::Nil)
    });
    export(native, "invite", |args| {
        let friend = args.first().and_then(text).and_then(|id| id.parse().ok());
        let (steam, lobby) = with(|game| {
            (
                game.steam.clone(),
                game.play.as_ref().and_then(|play| play.lobby),
            )
        });
        Ok(Value::Bool(match (steam, lobby, friend) {
            (Some(steam), Some(lobby), Some(friend)) => steam.invite_friend(lobby, friend),
            (Some(steam), Some(lobby), None) => steam.invite(lobby),
            _ => false,
        }))
    });
    for (name, ban) in [("kick", false), ("ban", true)] {
        export(native, name, move |args| {
            let player = player_id(&arg(args, 0))?;
            let reason = args.get(1).and_then(text).unwrap_or_default();
            match playing(|play| (play.session.is_host(), play.session.me == player)) {
                Some((true, false)) => {}
                Some((true, true)) => return fail("the host can't remove itself; use net.leave"),
                _ => return fail("only the host can remove players"),
            }
            playing(|play| {
                let now = play.clock;
                play.session.kick(&mut play.wire, player, &reason, ban, now);
            });
            Ok(Value::Nil)
        });
    }
    export(native, "status", |_| Ok(Value::from(status())));
    export(native, "isOnline", |_| {
        Ok(Value::Bool(
            playing(|play| play.started && play.session.is_ready()) == Some(true),
        ))
    });
    export(native, "isHost", |_| {
        // Without a game, this computer decides everything.
        Ok(Value::Bool(
            playing(|play| play.session.is_host()) != Some(false),
        ))
    });
    export(native, "code", |_| {
        let code = playing(|play| play.session.settings.code.clone()).unwrap_or_default();
        Ok(if code.is_empty() {
            Value::Nil
        } else {
            Value::from(code)
        })
    });
    export(native, "address", |_| {
        Ok(Value::from(playing(|play| play.address.clone()).flatten()))
    });

    // ---- players --------------------------------------------------------------
    export(native, "me", |_| {
        Ok(playing(|play| play.session.me)
            .map(player_table)
            .unwrap_or_default())
    });
    export(native, "players", |_| {
        Ok(Value::Array(
            playing(|play| play.players.values().cloned().collect()).unwrap_or_default(),
        ))
    });
    export(native, "player", |args| {
        let id = arg(args, 0);
        if !is_number(&id) {
            return fail("net.player expects the number of a player");
        }
        Ok(u8::try_from(id.as_i64())
            .map(player_table)
            .unwrap_or_default())
    });
    export(native, "setCharacter", |args| {
        let name = name(args, 0, "the name of what players control")?;
        let options = arg(args, 1);
        with(|game| game.character = Some((name, options)));
        let players: Vec<u8> = playing(|play| {
            let players = play
                .session
                .players
                .values()
                .filter(|p| p.character.is_none());
            let known = players.filter(|player| play.players.contains_key(&player.id));
            known.map(|player| player.id).collect()
        })
        .unwrap_or_default();
        for player in players {
            world::give_character(player)?;
        }
        Ok(Value::Nil)
    });
    export(native, "respawn", |args| {
        if playing(|play| play.session.is_host()) != Some(true) {
            return fail("only the host can respawn players");
        }
        world::give_character(player_id(&arg(args, 0))?)
    });
    export(native, "setFocus", |args| {
        let player = player_id(&arg(args, 0))?;
        let number = |index| args.get(index).map_or(0.0, Value::as_f64);
        let at = (!arg(args, 1).is_nil()).then(|| [number(1), number(2), number(3)]);
        playing(|play| play.session.set_focus(player, at));
        Ok(Value::Nil)
    });

    // ---- events ---------------------------------------------------------------
    for (name, event) in [
        ("onStart", "start"),
        ("onStop", "stop"),
        ("onCode", "code"),
        ("onJoin", "join"),
        ("onLeave", "leave"),
        ("onSpawn", "spawn"),
        ("onDespawn", "despawn"),
        ("onCharacter", "character"),
        ("onOwner", "owner"),
        ("onScene", "scene"),
    ] {
        export(native, name, move |args| {
            subscribe(arg(args, 0), move |game| {
                Some(game.events.entry(event).or_default())
            })
        });
    }

    // ---- messages -------------------------------------------------------------
    export(native, "onServer", |args| {
        add_message(true, &name(args, 0, "the name of a message")?, arg(args, 1))
    });
    export(native, "onClient", |args| {
        add_message(
            false,
            &name(args, 0, "the name of a message")?,
            arg(args, 1),
        )
    });
    for (name, target) in [
        ("toServer", Target::Host),
        ("toPlayer", Target::Player),
        ("toAll", Target::All),
        ("toOthers", Target::Others),
    ] {
        export(native, name, move |args| send(target, args));
    }
    export(native, "fast", |args| {
        for index in 0..args.len() {
            let name = name(args, index, "the name of a message")?;
            with(|game| {
                game.hashes.insert(hash_name(&name), name.clone());
                if !game.fast.contains(&name) {
                    game.fast.push(name);
                }
            });
        }
        Ok(Value::Nil)
    });
    export(native, "ask", |args| {
        let name = name(args, 0, "the name of a question")?;
        let Some(code) = args.last().filter(|code| is_function(code)).cloned() else {
            return fail("net.ask needs a function for the answer at the end");
        };
        let values = &args[1..args.len().saturating_sub(1).max(1)];
        let value = Val::List(values.iter().map(to_val).collect::<Result<_>>()?);
        let asked = playing(|play| {
            let number = play.session.ask(&name, value);
            play.asked.insert(number, code);
        });
        asked
            .map(|()| Value::Nil)
            .ok_or_else(|| Error("no game is running".into()))
    });
    export(native, "answer", |args| {
        let (name, code) = (name(args, 0, "the name of a question")?, arg(args, 1));
        if !is_function(&code) {
            return fail("net.answer needs a function that returns the answer");
        }
        with(|game| game.answers.insert(name, code));
        Ok(Value::Nil)
    });

    // ---- state ----------------------------------------------------------------
    export(native, "onChange", |args| {
        if let Value::Object(_) = arg(args, 0) {
            let (entity, field) = (arg(args, 0), name(args, 1, "the name of a field")?);
            let code = arg(args, 2);
            if !is_function(&code) {
                return fail("net.onChange needs a function");
            }
            let id = networked(&entity)?;
            let value = playing(|play| {
                let fields = &play.session.objects.get(&id)?.fields;
                fields
                    .iter()
                    .find(|other| other.name == field)
                    .map(|field| field.value.clone())
            });
            let Some(value) = value.flatten() else {
                return fail(format!(
                    "the entity has no shared field '{field}'; name it in `sync` of net.define, \
                     or give it a value in net.spawn"
                ));
            };
            let token = with(|game| {
                game.token += 1;
                game.token
            });
            playing(|play| {
                if let Some(entity) = play.entities.get_mut(&id) {
                    entity.watchers.push((field, code.clone(), token));
                }
            });
            code.call((from_val(&value), Value::Nil))?;
            return Ok(neolove::function(move |_| {
                playing(|play| {
                    if let Some(entity) = play.entities.get_mut(&id) {
                        entity.watchers.retain(|(_, _, other)| *other != token);
                    }
                });
                Ok(Value::Nil)
            }));
        }
        let (key, code) = (name(args, 0, "a name in net.state")?, arg(args, 1));
        let list = key.clone();
        let stop = subscribe(code.clone(), move |game| {
            Some(game.changes.entry(list.clone()).or_default())
        })?;
        let value = playing(|play| play.session.state.get(&key).cloned()).flatten();
        if let Some(value) = value {
            code.call((from_val(&value), Value::Nil))?;
        }
        Ok(stop)
    });
    export(native, "onData", |args| {
        let (key, code) = (name(args, 0, "a name in player.data")?, arg(args, 1));
        let list = key.clone();
        let stop = subscribe(code.clone(), move |game| {
            Some(game.data_changes.entry(list.clone()).or_default())
        })?;
        let values: Vec<(u8, Val)> = playing(|play| {
            let players = play.session.players.values();
            players
                .filter_map(|p| Some((p.id, p.data.get(&key)?.clone())))
                .collect()
        })
        .unwrap_or_default();
        for (player, value) in values {
            code.call((player_table(player), from_val(&value), Value::Nil))?;
        }
        Ok(stop)
    });

    // ---- entities -------------------------------------------------------------
    export(native, "define", |args| {
        let name = name(args, 0, "a name for the entities")?;
        let kind = kind(&name, &arg(args, 1))?;
        with(|game| game.kinds.insert(name, Rc::new(kind)));
        Ok(Value::Nil)
    });
    export(native, "spawn", |args| {
        world::spawn(
            &name(args, 0, "the name of a prefab or of net.define")?,
            &arg(args, 1),
        )
    });
    export(native, "despawn", |args| {
        world::despawn(&arg(args, 0)).map(|()| Value::Nil)
    });
    export(native, "share", |args| {
        let (mut key, mut table) = (None, Value::Nil);
        for value in args.iter().skip(1) {
            match value {
                Value::String(name) => key = Some(name.clone()),
                Value::Nil => {}
                other => table = other.clone(),
            }
        }
        let kind = kind(key.as_deref().unwrap_or("shared entity"), &table)?;
        world::share(&arg(args, 0), key, kind).map(|()| Value::Nil)
    });
    export(native, "isMine", |args| {
        let entity = arg(args, 0);
        if !matches!(entity, Value::Object(_)) {
            return fail("net.isMine expects an entity");
        }
        // A part of a networked entity belongs to whom that does.
        let mut at = entity;
        for _ in 0..32 {
            if let Some(id) = entity_id(&at) {
                let mine = playing(|play| play.entities.get(&id).and_then(|e| e.mine)).flatten();
                return Ok(Value::Bool(mine == Some(true)));
            }
            let parent = if playing(|_| ()).is_some() {
                at.get("parent")?
            } else {
                Value::Nil
            };
            if parent.is_nil() {
                break;
            }
            at = parent;
        }
        Ok(Value::Bool(true))
    });
    export(native, "owner", |args| {
        let id = networked(&arg(args, 0))?;
        let owner = playing(|play| play.session.objects.get(&id).map(|o| o.owner)).flatten();
        Ok(player_table(owner.unwrap_or(0)))
    });
    export(native, "setOwner", |args| {
        let player = arg(args, 1);
        let player = if player.is_nil() {
            0
        } else {
            player_id(&player)?
        };
        world::set_owner(&arg(args, 0), player).map(|()| Value::Nil)
    });
    export(native, "teleport", |args| {
        let mut to = [None; CHANNELS];
        if let Value::Object(_) | Value::Record(_) = arg(args, 1) {
            let table = arg(args, 1);
            for (value, name) in to.iter_mut().zip(POSE) {
                *value = option(&table, name)?.map(|value| value.as_f64());
            }
            if let Some(z) = option(&table, "z")? {
                to[2] = Some(z.as_f64());
            }
        } else {
            for (index, value) in to.iter_mut().take(4).enumerate() {
                let given = arg(args, index + 1);
                *value = (!given.is_nil()).then(|| given.as_f64());
            }
        }
        world::teleport(&arg(args, 0), &to).map(|()| Value::Nil)
    });
    export(native, "show", |args| {
        let id = networked(&arg(args, 0))?;
        let only = match arg(args, 1) {
            Value::Nil => None,
            list if player_id(&list).is_ok() => Some(vec![player_id(&list)?]),
            list => Some(
                list.values()?
                    .iter()
                    .map(player_id)
                    .collect::<Result<Vec<u8>>>()?,
            ),
        };
        playing(|play| {
            if let Some(object) = play.session.objects.get_mut(&id) {
                object.only = only;
            }
            play.session.update_object_range(id);
        });
        Ok(Value::Nil)
    });
    export(native, "entities", |args| {
        let wanted = args.first().and_then(text);
        Ok(Value::Array(
            playing(|play| {
                let entities = play.entities.values();
                entities
                    .filter(|e| wanted.as_ref().is_none_or(|name| *name == e.kind.name))
                    .map(|entity| entity.object.clone())
                    .collect()
            })
            .unwrap_or_default(),
        ))
    });
    export(native, "loadScene", |args| {
        world::load_scene(&name(args, 0, "the path of a scene")?).map(|()| Value::Nil)
    });
    export(native, "isReplaying", |_| {
        Ok(Value::Bool(with(|game| game.replaying)))
    });
    export(native, "rewind", |args| {
        if !is_function(&arg(args, 1)) {
            return fail("net.rewind expects a player and a function");
        }
        world::rewind(player_id(&arg(args, 0))?, &arg(args, 1))
    });

    // ---- numbers --------------------------------------------------------------
    export(native, "time", |_| {
        Ok(Value::from(
            playing(|play| play.session.time(play.clock)).unwrap_or(0.0),
        ))
    });
    export(native, "ping", |args| {
        let ping = match args.first().filter(|player| !player.is_nil()) {
            Some(player) => {
                let id = player_id(player)?;
                playing(|play| play.session.players.get(&id).map(|player| player.ping)).flatten()
            }
            None => playing(|play| {
                let guest = !play.session.is_host();
                play.session
                    .links()
                    .first()
                    .filter(|_| guest)
                    .map(|(_, link)| link.rtt)
            })
            .flatten(),
        };
        Ok(Value::from((ping.unwrap_or(0.0) * 1000.0).round()))
    });
    export(native, "simulate", |args| {
        let table = arg(args, 0);
        let share = |key: &str| -> Result<f64> {
            Ok(option(&table, key)?.map_or(0.0, |value| value.as_f64().max(0.0)))
        };
        // Times in milliseconds and shares in percent, as everyone says them.
        let weather = Weather {
            ping: share("ping")? / 1000.0,
            jitter: share("jitter")? / 1000.0,
            loss: (share("loss")? / 100.0).min(1.0),
            duplicate: (share("duplicate")? / 100.0).min(1.0),
        };
        with(|game| {
            game.weather = weather;
            if let Some(play) = &mut game.play {
                play.wire.weather = weather;
            }
        });
        Ok(Value::Nil)
    });
    export(native, "stats", |_| {
        let transport = with(|game| {
            let play = game.play.as_ref()?;
            Some(if play.steam {
                "steam"
            } else if play.address.is_some() || !play.session.is_host() {
                "lan"
            } else {
                "offline"
            })
        });
        let numbers = playing(|play| {
            let links = play.session.links();
            let total = |get: &dyn Fn(&crate::link::Link) -> f64| -> f64 {
                links.iter().map(|(_, link)| get(link)).sum()
            };
            let worst = |get: &dyn Fn(&crate::link::Link) -> f64| -> f64 {
                links.iter().map(|(_, link)| get(link)).fold(0.0, f64::max)
            };
            let delay = play.session.time(play.clock) - play.session.view(0, play.clock);
            [
                ("ping", (worst(&|link| link.rtt) * 1000.0).round()),
                ("loss", (worst(&|link| link.loss) * 1000.0).round() / 10.0),
                ("sentBytes", total(&|link| link.bytes_out as f64)),
                ("receivedBytes", total(&|link| link.bytes_in as f64)),
                ("sentPackets", total(&|link| link.packets_out as f64)),
                ("receivedPackets", total(&|link| link.packets_in as f64)),
                ("entities", play.entities.len() as f64),
                ("players", play.session.players.len() as f64),
                ("tick", f64::from(play.session.tick)),
                ("delay", (delay * 1000.0).round()),
            ]
        });
        let mut fields = vec![("transport", Value::from(transport.unwrap_or("none")))];
        fields.extend(
            numbers
                .into_iter()
                .flatten()
                .map(|(name, value)| (name, value.into())),
        );
        Ok(neolove::record(fields))
    });
}

/// The first `packages.require`: from now on, every frame counts.
pub fn start() -> Result<()> {
    let update = engine::callback(|args| {
        // Engines give a system itself first.
        let dt = args
            .iter()
            .rev()
            .find(|arg| is_number(arg))
            .map_or(1.0 / 60.0, Value::as_f64);
        world::frame(dt).map(|()| Value::Nil)
    });
    let system = engine::table([("name", Value::from("Multiplayer")), ("update", update)])?;
    neolove::global("ecs")?.invoke("addSystem", (system,))?;
    opening::start_early();
    Ok(())
}
