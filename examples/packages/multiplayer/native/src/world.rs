//! Networked entities in the engine: making them, moving them, and what
//! happens in a frame.
use crate::engine::{self, object_id, Field};
use crate::game::*;
use crate::motion::{blend, from_grid, to_grid, Pose, CHANNELS};
use crate::objects::{Id, Mode, Object, RATE};
use crate::session::{Happening, Name};
use crate::value::Val;
use neolove::{Error, Result, Value};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

/// The state that lists what the host removed from the scene.
const GONE: &str = "\u{1}gone";
/// An owner asks the host to remove its entity.
pub const DESPAWN: &str = "\u{1}despawn";
/// Physics that would move an entity against what the network says.
const HELD: [(&str, &str, bool); 3] = [
    ("Rigidbody2D", "is_kinematic", true),
    ("Rigidbody3D", "is_kinematic", true),
    ("CharacterController3D", "enabled", false),
];
/// More steps than this in one frame are skipped, as after a pause.
const MOST_STEPS: u32 = 12;

fn channels_of(pose: &Pose) -> u8 {
    (0..CHANNELS).fold(0b11, |mask, i| mask | u8::from(pose[i] != 0.0) << i)
}
pub fn read_pose(raw: u64) -> Result<Pose> {
    let mut pose = [0.0; CHANNELS];
    engine::read_fields(&[raw], &POSE, |_, column, field| {
        if let Field::Number(number) = field {
            pose[column] = number;
        }
    })?;
    Ok(pose)
}
pub fn write_pose(raw: u64, pose: &Pose, channels: u8) -> Result<()> {
    write_poses(&[(raw, *pose, channels)])
}
/// Entities that use the same channels are written together.
fn write_poses(poses: &[(u64, Pose, u8)]) -> Result<()> {
    let mut masks: Vec<u8> = poses.iter().map(|(_, _, mask)| *mask).collect();
    masks.sort_unstable();
    masks.dedup();
    for mask in masks {
        let used: Vec<usize> = (0..CHANNELS).filter(|i| mask >> i & 1 == 1).collect();
        let names: Vec<&str> = used.iter().map(|i| POSE[*i]).collect();
        let (mut ids, mut values) = (Vec::new(), Vec::new());
        for (raw, pose, _) in poses.iter().filter(|(_, _, other)| *other == mask) {
            ids.push(*raw);
            values.extend(used.iter().map(|i| pose[*i]));
        }
        engine::write_numbers(&ids, &names, &values)?;
    }
    Ok(())
}

// ---- fields -------------------------------------------------------------------

fn field_ref(name: &str) -> FieldRef {
    match name.split_once('.') {
        Some((component, name)) => FieldRef {
            name: name.to_owned(),
            component: Some(component.to_owned()),
            found: None,
        },
        None => FieldRef {
            name: name.to_owned(),
            component: None,
            found: None,
        },
    }
}
/// The entity or component that has a field.
fn holder(object: &Value, field: &FieldRef) -> Result<Option<Value>> {
    let Some(component) = &field.component else {
        return Ok(Some(object.clone()));
    };
    if let Some(found) = &field.found {
        return Ok(Some(found.clone()));
    }
    let found = object.invoke("getComponent", (component.as_str(),))?;
    Ok((!found.is_nil()).then_some(found))
}
fn read_field(object: &Value, field: &FieldRef) -> Result<Val> {
    match holder(object, field)? {
        Some(holder) => to_val(&holder.get(&field.name)?).map_err(|error| {
            Error(format!(
                "the field '{}' can't be shared: {error}",
                field.name
            ))
        }),
        None => Ok(Val::Nil),
    }
}
fn write_field(id: Id, index: usize, value: &Val) -> Result<()> {
    let Some((object, fields)) = playing(|play| {
        play.entities
            .get(&id)
            .map(|e| (e.object.clone(), e.fields.clone()))
    })
    .flatten() else {
        return Ok(());
    };
    let Some(field) = fields.get(index) else {
        return Ok(());
    };
    if let Some(holder) = holder(&object, field)? {
        holder.set(&field.name, from_val(value))?;
    }
    Ok(())
}

// ---- making and removing ------------------------------------------------------

fn build(kind: &Kind, fields: &Value) -> Result<Value> {
    if let Some(build) = &kind.build {
        if is_function(build) {
            let object = build.call((fields.clone(),))?;
            if object_id(&object).is_none() {
                return fail(format!(
                    "the build function of '{}' returned no entity",
                    kind.name
                ));
            }
            return Ok(object);
        }
    }
    let path = kind
        .build
        .as_ref()
        .and_then(text)
        .unwrap_or_else(|| kind.name.clone());
    let template = match with(|game| game.templates.get(&path).cloned()) {
        Some(template) => template,
        None => {
            let file = if path.ends_with(".neoprefab") {
                path.clone()
            } else {
                format!("{path}.neoprefab")
            };
            let template = neolove::global("prefabs")?
                .invoke("load", (file.as_str(),))
                .map_err(|error| {
                    let why = error.0.lines().next().unwrap_or_default();
                    Error(format!(
                        "'{path}' is neither defined with net.define nor a prefab: {why}"
                    ))
                })?;
            with(|game| game.templates.insert(path, template.clone()));
            template
        }
    };
    let root = neolove::global("ecs")?.get("root")?;
    neolove::global("prefabs")?.invoke("instantiate", (template, root))
}
pub fn kind_of(name: &str) -> Rc<Kind> {
    with(|game| game.kinds.get(name).cloned()).unwrap_or_else(|| Rc::new(Kind::plain(name)))
}

/// Makes the package notice when an entity is deleted, by whomever.
fn watch_deletion(object: &Value) -> Result<()> {
    let hook = match with(|game| game.cleanup.clone()) {
        Some(hook) => hook,
        None => {
            let destroy = engine::callback(|args| {
                if let Some(raw) = args.first().and_then(object_id) {
                    deleted(raw);
                }
                Ok(Value::Nil)
            });
            // It has nothing to do in a frame, so the engine passes over it.
            let hook = engine::table([
                ("name", "Networked entity".into()),
                ("destroy", destroy),
                ("enabled", false.into()),
            ])?;
            with(|game| game.cleanup = Some(hook.clone()));
            hook
        }
    };
    object.invoke("addComponent", (hook,)).map(drop)
}

/// Connects an object of the session with an entity of the engine.
fn bind(id: Id, object: Value, kind: Rc<Kind>, shared: bool) -> Result<()> {
    let Some(raw) = object_id(&object) else {
        return fail("expected an entity");
    };
    let names: Vec<String> = playing(|play| {
        let object = play.session.objects.get(&id);
        object.map(|o| o.fields.iter().map(|field| field.name.clone()).collect())
    })
    .flatten()
    .unwrap_or_default();
    let mut fields: Vec<FieldRef> = names.iter().map(|name| field_ref(name)).collect();
    for field in fields.iter_mut().filter(|field| field.component.is_some()) {
        field.found = holder(&object, field)?;
    }
    watch_deletion(&object)?;
    playing(|play| {
        let entity = Entity {
            object,
            raw,
            kind,
            shared,
            fields: Rc::new(fields),
            channels: 0b11,
            last: None,
            mine: None,
            sim: None,
            held: Vec::new(),
            watchers: Vec::new(),
        };
        play.entities.insert(id, entity);
        play.by_raw.insert(raw, id);
    });
    Ok(())
}

/// Adds the session's object for an entity that exists at the host.
fn enlist(
    name: &str,
    object: Value,
    kind: Rc<Kind>,
    owner: u8,
    more: &[String],
    shared: bool,
) -> Result<Id> {
    let raw = object_id(&object).ok_or_else(|| Error("expected an entity".into()))?;
    let pose = read_pose(raw)?;
    let mode = if kind.step.is_some() {
        Mode::Predicted
    } else {
        kind.mode
    };
    let Some(id) = playing(|play| play.session.new_id()) else {
        return fail("no game is running; call net.host, net.play or net.join first");
    };
    let mut entry = Object::new(id, name, shared, owner, mode);
    entry.range = if shared { 0.0 } else { kind.range };
    entry.fastest = kind.fastest;
    if kind.owner_only {
        entry.only = Some(vec![owner]);
    }
    let named = |list: &[String], field: &String| list.contains(field);
    for name in kind.sync.iter().chain(more) {
        entry.add_field(name, named(&kind.smooth, name), false);
    }
    for name in &kind.smooth {
        entry.add_field(name, true, false);
    }
    for name in &kind.state {
        entry.add_field(name, false, true);
    }
    for index in 0..entry.fields.len() {
        let value = read_field(&object, &field_ref(&entry.fields[index].name))?;
        entry.set_field(index, value, 0);
    }
    playing(|play| {
        entry.grid = to_grid(&pose, play.session.settings.precision);
        entry.at = play.session.time(play_time(play));
        play.session.objects.insert(id, entry);
    });
    bind(id, object, kind, shared)?;
    playing(|play| {
        if let Some(entity) = play.entities.get_mut(&id) {
            entity.channels = channels_of(&pose);
        }
        play.session.update_object_range(id);
    });
    control(id)?;
    Ok(id)
}
fn play_time(play: &Play) -> f64 {
    play.clock
}

/// `net.spawn`: the host makes something that everyone sees.
pub fn spawn(name: &str, options: &Value) -> Result<Value> {
    match playing(|play| play.session.is_host()) {
        None => return fail("no game is running; call net.host, net.play or net.join first"),
        Some(false) => {
            return fail(
                "only the host can spawn; ask it with net.toServer, and spawn in net.onServer",
            )
        }
        Some(true) => {}
    }
    compare_tables()?;
    let kind = kind_of(name);
    let owner = match option(options, "owner")? {
        Some(owner) => player_id(&owner)?,
        None => 0,
    };
    let mut pose = [None; CHANNELS];
    let mut fields = Vec::new();
    if matches!(options, Value::Object(_) | Value::Record(_)) {
        for key in options.keys()? {
            let Some(key) = key.as_str() else {
                return fail("net.spawn expects a table like { x = 10, y = 20, owner = player }");
            };
            let value = options.get(key)?;
            let channel = POSE.iter().position(|name| *name == key);
            match key {
                "owner" => {}
                "z" => pose[2] = Some(value.as_f64()),
                _ if channel.is_some() => pose[channel.unwrap_or(0)] = Some(value.as_f64()),
                _ => fields.push((key.to_owned(), value)),
            }
        }
    }
    let given = Value::Record(
        fields
            .iter()
            .map(|(k, v)| (Value::from(k), v.clone()))
            .collect(),
    );
    let object = build(&kind, &engine_table(given)?)?;
    let raw = object_id(&object).ok_or_else(|| Error("expected an entity".into()))?;
    let mut whole = read_pose(raw)?;
    for (index, value) in pose.iter().enumerate() {
        if let Some(value) = value {
            whole[index] = *value;
        }
    }
    let given = pose
        .iter()
        .enumerate()
        .fold(0, |m, (i, v)| m | u8::from(v.is_some()) << i);
    if given != 0 {
        write_pose(raw, &whole, given)?;
    }
    for (name, value) in &fields {
        let field = field_ref(name);
        if let Some(holder) = holder(&object, &field)? {
            holder.set(&field.name, value.clone())?;
        }
    }
    let more: Vec<String> = fields.into_iter().map(|(name, _)| name).collect();
    enlist(name, object.clone(), kind, owner, &more, false)?;
    emit("spawn", &[object.clone(), Value::from(name)]);
    Ok(object)
}
fn engine_table(record: Value) -> Result<Value> {
    neolove::global("table")?.invoke("clone", (record,))
}

/// An object of the host arrived: makes its entity, or finds it in the scene.
fn appear(id: Id) -> Result<()> {
    let Some((name, shared, fields, pose)) = playing(|play| {
        let object = play.session.objects.get(&id)?;
        let fields: Vec<(String, Val)> = object
            .fields
            .iter()
            .map(|f| (f.name.clone(), f.value.clone()))
            .collect();
        let pose = from_grid(&object.grid, play.session.settings.precision);
        Some((object.kind.clone(), object.shared, fields, pose))
    })
    .flatten() else {
        return Ok(());
    };
    let (object, kind) = if shared {
        // It comes later if the scene isn't there yet.
        let share = with(|game| {
            game.shares
                .get(&name)
                .map(|s| (s.object.clone(), s.kind.clone()))
        });
        let Some(share) = share else { return Ok(()) };
        share
    } else {
        let kind = kind_of(&name);
        let given = fields
            .iter()
            .filter(|(name, _)| !kind.state.contains(name))
            .map(|(name, value)| (Value::from(name), from_val(value)))
            .collect();
        (build(&kind, &engine_table(Value::Record(given))?)?, kind)
    };
    bind(id, object.clone(), kind, shared)?;
    let Some(raw) = object_id(&object) else {
        return Ok(());
    };
    let before = read_pose(raw)?;
    let used = channels_of(&pose) | channels_of(&before);
    write_pose(raw, &pose, used)?;
    for (index, (_, value)) in fields.iter().enumerate() {
        write_field(id, index, value)?;
    }
    let holders: Vec<u8> = playing(|play| {
        if let Some(entity) = play.entities.get_mut(&id) {
            entity.channels = used;
            entity.last = Some(pose);
        }
        let players = play.session.players.values();
        players
            .filter(|p| p.character == Some(id))
            .map(|p| p.id)
            .collect()
    })
    .unwrap_or_default();
    for player in holders {
        player_table(player).set("character", object.clone())?;
    }
    control(id)?;
    if !shared {
        emit("spawn", &[object, Value::from(name)]);
    }
    Ok(())
}

/// Forgets an entity. Gives back the engine's one.
fn unbind(id: Id) -> Option<Entity> {
    playing(|play| {
        let entity = play.entities.remove(&id)?;
        play.by_raw.remove(&entity.raw);
        Some(entity)
    })
    .flatten()
}
fn clear_character(id: Id) {
    let holders: Vec<Value> = playing(|play| {
        let players = play
            .session
            .players
            .values()
            .filter(|p| p.character == Some(id));
        players
            .filter_map(|player| play.players.get(&player.id).cloned())
            .collect()
    })
    .unwrap_or_default();
    for player in holders {
        trouble(player.set("character", Value::Nil));
    }
}

/// The game, the engine or a new scene deletes an entity.
fn deleted(raw: u64) {
    with(|game| game.shares.retain(|_, share| share.raw != raw));
    let Some(id) = playing(|play| play.by_raw.get(&raw).copied()).flatten() else {
        return;
    };
    clear_character(id);
    let Some(entity) = unbind(id) else { return };
    emit(
        "despawn",
        &[
            entity.object.clone(),
            Value::from(entity.kind.name.as_str()),
        ],
    );
    playing(|play| {
        if play.session.is_stopped() {
            return;
        }
        if play.session.is_host() {
            let name = play
                .session
                .objects
                .get(&id)
                .map(|object| object.kind.clone());
            play.session.despawn(id);
            if let Some(name) = name.filter(|_| entity.shared && !play.loading) {
                let mut gone = match play.session.state.get(GONE) {
                    Some(Val::List(gone)) => gone.clone(),
                    _ => Vec::new(),
                };
                gone.push(Val::Text(name));
                play.session.set_state(GONE, Val::List(gone));
            }
        } else if entity.mine == Some(true) && !play.loading {
            play.session
                .message(DESPAWN, &Val::Int(i64::from(id)), None, None, false);
        }
    });
}
/// Deletes an entity because the session says so.
fn vanish(id: Id) -> Result<()> {
    clear_character(id);
    let Some(entity) = unbind(id) else {
        return Ok(());
    };
    emit(
        "despawn",
        &[
            entity.object.clone(),
            Value::from(entity.kind.name.as_str()),
        ],
    );
    with(|game| game.shares.retain(|_, share| share.raw != entity.raw));
    entity.object.invoke("delete", ()).map(drop)
}
pub fn despawn(object: &Value) -> Result<()> {
    let id = networked(object)?;
    let (host, mine) = playing(|play| {
        (
            play.session.is_host(),
            play.entities.get(&id).and_then(|e| e.mine) == Some(true),
        )
    })
    .unwrap_or_default();
    if !host && !mine {
        return fail("only the host and the owner can despawn an entity");
    }
    object.invoke("delete", ()).map(drop)
}

// ---- entities of the scene ----------------------------------------------------

/// A name for an entity of a scene that is the same on every computer.
fn scene_key(object: &Value) -> Result<String> {
    let mut parts = Vec::new();
    let mut at = object.clone();
    for _ in 0..64 {
        let parent = at.get("parent")?;
        if parent.is_nil() {
            break;
        }
        let name = text(&at.get("name")?).unwrap_or_default();
        let mut same = 0;
        for child in parent.get("children")?.values()? {
            if object_id(&child) == object_id(&at) {
                break;
            }
            same += u32::from(text(&child.get("name")?).as_deref() == Some(name.as_str()));
        }
        parts.push(if same == 0 {
            name
        } else {
            format!("{name}#{}", same + 1)
        });
        at = parent;
    }
    parts.reverse();
    Ok(parts.join("/"))
}
/// `net.share`: an entity that every computer has made itself, such as one of the scene.
pub fn share(object: &Value, key: Option<String>, mut kind: Kind) -> Result<()> {
    let Some(raw) = object_id(object) else {
        return fail("net.share expects an entity");
    };
    if entity_id(object).is_some() || with(|game| game.shares.values().any(|s| s.raw == raw)) {
        return Ok(());
    }
    let key = match key {
        Some(key) => key,
        None => scene_key(object)?,
    };
    if with(|game| game.shares.contains_key(&key)) {
        return fail(format!(
            "two entities are shared as '{key}'; give one of them another key"
        ));
    }
    kind.name.clone_from(&key);
    watch_deletion(object)?;
    let share = Share {
        object: object.clone(),
        raw,
        kind: Rc::new(kind),
    };
    with(|game| game.shares.insert(key.clone(), share));
    connect_share(&key)
}
fn connect_share(key: &str) -> Result<()> {
    let Some((object, kind)) = with(|game| {
        game.shares
            .get(key)
            .map(|share| (share.object.clone(), share.kind.clone()))
    }) else {
        return Ok(());
    };
    let Some((host, id, gone)) = playing(|play| {
        let id = play
            .session
            .objects
            .values()
            .find(|o| o.shared && o.kind == key)
            .map(|o| o.id);
        (play.session.is_host(), id, is_gone(play, key))
    }) else {
        return Ok(());
    };
    if gone {
        return object.invoke("delete", ()).map(drop);
    }
    if host {
        enlist(key, object, kind, 0, &[], true).map(drop)
    } else if let Some(id) = id {
        appear(id)
    } else {
        Ok(())
    }
}
fn is_gone(play: &Play, key: &str) -> bool {
    matches!(play.session.state.get(GONE), Some(Val::List(gone))
        if gone.iter().any(|name| matches!(name, Val::Text(name) if name == key)))
}
fn connect_shares() -> Result<()> {
    let keys: Vec<String> = with(|game| game.shares.keys().cloned().collect());
    for key in keys {
        connect_share(&key)?;
    }
    Ok(())
}

pub fn load_scene(path: &str) -> Result<()> {
    let host = playing(|play| play.session.is_host());
    if host == Some(false) {
        return fail("only the host can load a scene for everyone");
    }
    if host == Some(true) {
        let ids: Vec<Id> =
            playing(|play| play.entities.keys().copied().collect()).unwrap_or_default();
        playing(|play| play.loading = true);
        for id in ids {
            let object = playing(|play| play.entities.get(&id).map(|e| e.object.clone())).flatten();
            if let Some(object) = object {
                trouble(object.invoke("delete", ()).map(drop));
            }
        }
        playing(|play| {
            play.loading = false;
            play.session.set_state(GONE, Val::Nil);
            play.session.set_scene(path);
        });
    }
    neolove::global("ecs")?.invoke("loadScene", (path,))?;
    emit("scene", &[Value::from(path)]);
    if host == Some(true) {
        let players: Vec<u8> =
            playing(|play| play.session.players.keys().copied().collect()).unwrap_or_default();
        for player in players {
            give_character(player)?;
        }
    }
    Ok(())
}

// ---- characters ---------------------------------------------------------------

/// Gives a player the entity that `net.setCharacter` chose, in place of an old one.
pub fn give_character(player: u8) -> Result<Value> {
    if playing(|play| play.session.is_host()) != Some(true) {
        return Ok(Value::Nil);
    }
    let Some((name, options)) = with(|game| game.character.clone()) else {
        return Ok(Value::Nil);
    };
    let old = playing(|play| {
        let id = play.session.players.get(&player)?.character?;
        play.entities.get(&id).map(|entity| entity.object.clone())
    });
    if let Some(old) = old.flatten() {
        old.invoke("delete", ())?;
    }
    let table = player_table(player);
    let options = if is_function(&options) {
        options.call((table.clone(),))?
    } else {
        options.clone()
    };
    let mut fields = Vec::new();
    if matches!(options, Value::Object(_) | Value::Record(_)) {
        for key in options.keys()? {
            if let Some(name) = key.as_str() {
                fields.push((key.clone(), options.get(name)?));
            }
        }
    }
    fields.retain(|(key, _)| key.as_str() != Some("owner"));
    fields.push(("owner".into(), table.clone()));
    let object = spawn(&name, &Value::Record(fields))?;
    let id = entity_id(&object);
    playing(|play| play.session.set_character(player, id));
    table.set("character", object.clone())?;
    Ok(object)
}

// ---- who moves what -----------------------------------------------------------

/// Sets an entity up for being moved here, or from afar.
fn control(id: Id) -> Result<()> {
    let Some((object, mine, before, predicted, held)) = playing(|play| {
        let session = &play.session;
        let entry = session.objects.get(&id)?;
        // Predicted entities are moved by steps, here and at their owner.
        let predicted = entry.mode == Mode::Predicted;
        let host = session.is_host();
        let mine = if entry.owner == 0 {
            host
        } else {
            entry.owner == session.me && entry.mode != Mode::Host
        } || (entry.mode == Mode::Host && host);
        let entity = play.entities.get_mut(&id)?;
        let before = entity.mine.replace(mine);
        let held = std::mem::take(&mut entity.held);
        Some((
            entity.object.clone(),
            mine,
            before,
            predicted && (mine || host),
            held,
        ))
    })
    .flatten() else {
        return Ok(());
    };
    let kind = playing(|play| play.entities.get(&id).map(|entity| entity.kind.clone())).flatten();
    let steps = kind.is_some_and(|kind| kind.step.is_some());
    for (component, field, old) in held {
        component.set(field, old)?;
    }
    if !mine || steps {
        let mut held = Vec::new();
        for (component, field, value) in HELD {
            let found = object.invoke("getComponentsInChildren", (component,))?;
            for part in found.values().unwrap_or_default() {
                let old = part.get(field)?;
                part.set(field, value)?;
                held.push((part, field, old));
            }
        }
        playing(|play| {
            if let Some(entity) = play.entities.get_mut(&id) {
                entity.held = held;
            }
        });
    } else if before == Some(false) {
        // It goes on as fast as it was seen here.
        let speed = playing(|play| {
            let object = play.session.objects.get(&id)?;
            let view = play.session.view(object.author(), play.clock);
            Some(object.track.speed_at(view))
        });
        if let Some(speed) = speed.flatten() {
            for component in ["Rigidbody2D", "Rigidbody3D"] {
                let found = object.invoke("getComponent", (component,))?;
                if !found.is_nil() {
                    for (name, speed) in ["velocity_x", "velocity_y", "velocity_z"]
                        .iter()
                        .zip(speed)
                        .take(if component == "Rigidbody2D" { 2 } else { 3 })
                    {
                        found.set(name, speed)?;
                    }
                }
            }
        }
    }
    let raw = object_id(&object).unwrap_or(0);
    let pose = if predicted && steps {
        Some(read_pose(raw)?)
    } else {
        None
    };
    playing(|play| {
        let tick = play.session.tick;
        if let Some(entity) = play.entities.get_mut(&id) {
            entity.sim = pose.map(|pose| Sim {
                pose,
                before: pose,
                shown: None,
                history: Default::default(),
                number: tick,
            });
            if let Some(pose) = pose {
                entity.channels |= channels_of(&pose);
            }
        }
    });
    Ok(())
}

pub fn set_owner(object: &Value, owner: u8) -> Result<()> {
    let id = networked(object)?;
    if playing(|play| play.session.is_host()) != Some(true) {
        return fail("only the host can change the owner of an entity");
    }
    playing(|play| play.session.set_owner(id, owner));
    control(id)
}

/// Puts an entity somewhere without a movement in between.
pub fn teleport(object: &Value, to: &[Option<f64>; CHANNELS]) -> Result<()> {
    let id = networked(object)?;
    let raw = object_id(object).unwrap_or(0);
    let Some((host, mine, predicted, sim)) = playing(|play| {
        let entity = play.entities.get(&id)?;
        let entry = play.session.objects.get(&id)?;
        Some((
            play.session.is_host(),
            entity.mine == Some(true),
            entry.mode == Mode::Predicted,
            entity.sim.as_ref().map(|sim| sim.pose),
        ))
    })
    .flatten() else {
        return Ok(());
    };
    if !host && (!mine || predicted) {
        return fail("only the host can teleport this entity");
    }
    let mut pose = match sim {
        Some(pose) => pose,
        None => read_pose(raw)?,
    };
    for (value, new) in pose.iter_mut().zip(to) {
        if let Some(new) = new {
            *value = *new;
        }
    }
    let used = playing(|play| {
        play.session.place(id, &pose);
        let entity = play.entities.get_mut(&id)?;
        entity.channels |= channels_of(&pose);
        entity.last = Some(pose);
        if let Some(sim) = &mut entity.sim {
            (sim.pose, sim.before, sim.shown) = (pose, pose, Some(pose));
        }
        Some(entity.channels)
    });
    write_pose(raw, &pose, used.flatten().unwrap_or(0b11))
}

// ---- what happened ------------------------------------------------------------

/// Tells the game everything that the session noticed.
pub fn deliver() -> Result<()> {
    for _ in 0..100_000 {
        let Some(happening) = playing(|play| play.session.happened.pop_front()).flatten() else {
            break;
        };
        trouble(handle(happening));
        if playing(|_| ()).is_none() {
            break;
        }
    }
    Ok(())
}
fn handle(happening: Happening) -> Result<()> {
    match happening {
        Happening::Started => {
            playing(|play| play.started = true);
            connect_shares()?;
            // What the host removed from the scene before.
            forget_gone()?;
            if playing(|play| play.session.is_host()) == Some(true) {
                compare_tables()?;
            }
            emit("start", &[]);
            if let Some(joined) = playing(|play| play.joined.take()).flatten() {
                run(&joined, vec![Value::Bool(true)]);
            }
        }
        Happening::Stopped(reason) => crate::opening::stop(&reason)?,
        Happening::Joined(id) => {
            add_player(id)?;
            emit("join", &[player_table(id)]);
            let has = playing(|play| play.session.players.get(&id).and_then(|p| p.character));
            if has.flatten().is_none() {
                trouble(give_character(id).map(drop));
            }
            playing(|play| play.session.welcome(id));
        }
        Happening::Left { player, reason } => {
            emit("leave", &[player_table(player), Value::from(reason)]);
            let owned: Vec<(Id, bool)> = playing(|play| {
                let objects = play.session.objects.values().filter(|o| o.owner == player);
                objects.map(|object| (object.id, object.shared)).collect()
            })
            .unwrap_or_default();
            if playing(|play| play.session.is_host()) == Some(true) {
                for (id, shared) in owned {
                    if shared {
                        playing(|play| play.session.set_owner(id, 0));
                        control(id)?;
                    } else {
                        vanish(id)?;
                        playing(|play| play.session.despawn(id));
                    }
                }
            }
            playing(|play| {
                play.session.forget_player(player);
                if let Some(table) = play.players.remove(&player) {
                    if let Some(raw) = object_id(&table) {
                        play.player_raw.remove(&raw);
                    }
                }
            });
        }
        Happening::Spawned(id) => appear(id)?,
        Happening::Despawned { id, hidden } => {
            let shared = playing(|play| play.entities.get(&id).is_some_and(|e| e.shared));
            if hidden && shared == Some(true) {
                unbind(id);
            } else {
                vanish(id)?;
            }
        }
        Happening::Owned { id, .. } => {
            control(id)?;
            let object = playing(|play| play.entities.get(&id).map(|e| e.object.clone())).flatten();
            let owner = playing(|play| play.session.objects.get(&id).map(|o| o.owner)).flatten();
            if let (Some(object), Some(owner)) = (object, owner) {
                emit("owner", &[object, player_table(owner)]);
            }
        }
        Happening::Field {
            id,
            index,
            before,
            here,
        } => field_changed(id, index, &before, here)?,
        Happening::State { key, before } => {
            if key == GONE {
                return forget_gone();
            }
            if key.starts_with(OWN) {
                return Ok(());
            }
            let value = playing(|play| {
                (
                    play.session.state.get(&key).cloned().unwrap_or_default(),
                    play.session.is_host(),
                )
            });
            let Some((value, host)) = value else {
                return Ok(());
            };
            let value = from_val(&value);
            if !host {
                if let Some(table) = with(|game| game.state_table.clone()) {
                    table.set(&key, value.clone())?;
                }
            }
            let handlers = with(|game| game.changes.get(&key).cloned()).unwrap_or_default();
            for handler in handlers {
                run(&handler.code, vec![value.clone(), from_val(&before)]);
            }
        }
        Happening::Data {
            player,
            key,
            before,
        } => {
            let value = playing(|play| {
                let data = &play.session.players.get(&player)?.data;
                Some((
                    data.get(&key).cloned().unwrap_or_default(),
                    play.session.is_host(),
                ))
            });
            let Some(Some((value, host))) = value else {
                return Ok(());
            };
            let (table, value) = (player_table(player), from_val(&value));
            if !host && !table.is_nil() {
                table.get("data")?.set(&key, value.clone())?;
            }
            let handlers = with(|game| game.data_changes.get(&key).cloned()).unwrap_or_default();
            for handler in handlers {
                run(
                    &handler.code,
                    vec![table.clone(), value.clone(), from_val(&before)],
                );
            }
        }
        Happening::Message {
            name,
            from,
            to_host,
            value,
            time,
        } => {
            let name = match name {
                Name::Text(name) => Some(name),
                Name::Hash(hash) => with(|game| game.hashes.get(&hash).cloned()),
            };
            let Some(name) = name else { return Ok(()) };
            if name == DESPAWN {
                let id = value.as_f64().unwrap_or(0.0) as Id;
                let owned = playing(|play| {
                    to_host
                        && play
                            .session
                            .objects
                            .get(&id)
                            .is_some_and(|o| o.owner == from)
                });
                if owned == Some(true) {
                    let entity = playing(|play| play.entities.get(&id).map(|e| e.object.clone()));
                    if let Some(object) = entity.flatten() {
                        object.invoke("delete", ())?;
                    }
                }
                return Ok(());
            }
            playing(|play| play.session.acting = Some((from, time)));
            deliver_message(to_host, name, from, value);
            playing(|play| play.session.acting = None);
        }
        Happening::Asked {
            from,
            number,
            name,
            value,
            time,
        } => {
            playing(|play| play.session.acting = Some((from, time)));
            let answer = with(|game| game.answers.get(&name).cloned());
            let result = match answer {
                Some(answer) => {
                    let mut args = vec![player_table(from)];
                    args.extend(arguments(&value));
                    answer.call(args).and_then(|value| match value {
                        Value::Array(items) => to_val(&Value::Array(items)),
                        value => Ok(Val::List(vec![to_val(&value)?])),
                    })
                }
                None => {
                    playing(|play| play.session.acting = None);
                    let text = Val::Text(format!("the host has no net.answer for '{name}'"));
                    playing(|play| play.session.answer(from, number, false, &text));
                    return Ok(());
                }
            };
            playing(|play| play.session.acting = None);
            compare_tables()?;
            match result {
                Ok(value) => {
                    playing(|play| play.session.answer(from, number, true, &value));
                }
                Err(error) => {
                    let text = Val::Text("something went wrong at the host".into());
                    playing(|play| play.session.answer(from, number, false, &text));
                    return Err(error);
                }
            }
        }
        Happening::Answered {
            number,
            good,
            value,
        } => {
            if let Some(code) = playing(|play| play.asked.remove(&number)).flatten() {
                if good {
                    run(&code, arguments(&value));
                } else {
                    run(&code, vec![Value::Nil, from_val(&value)]);
                }
            }
        }
        Happening::Scene(path) => {
            playing(|play| play.loading = true);
            let loaded = neolove::global("ecs")?.invoke("loadScene", (path.as_str(),));
            playing(|play| play.loading = false);
            loaded?;
            emit("scene", &[Value::from(path)]);
        }
        Happening::Placed { id, pose } => placed(id, &pose)?,
        Happening::Checked { id, done, pose } => checked(id, done, &pose)?,
        Happening::Character { player } => {
            let character = playing(|play| {
                let id = play.session.players.get(&player)?.character?;
                play.entities.get(&id).map(|entity| entity.object.clone())
            });
            let table = player_table(player);
            if !table.is_nil() {
                let character = character.flatten().unwrap_or_default();
                table.set("character", character.clone())?;
                if !character.is_nil() {
                    emit("character", &[table, character]);
                }
            }
        }
        Happening::Warning(text) => warn(&text),
    }
    Ok(())
}
fn forget_gone() -> Result<()> {
    let gone: Vec<Value> = with(|game| {
        let Some(play) = &game.play else {
            return Vec::new();
        };
        if play.session.is_host() {
            return Vec::new();
        }
        let shares = game.shares.iter().filter(|(key, _)| is_gone(play, key));
        shares.map(|(_, share)| share.object.clone()).collect()
    });
    for object in gone {
        object.invoke("delete", ())?;
    }
    Ok(())
}

fn field_changed(id: Id, index: usize, before: &Val, here: bool) -> Result<()> {
    let Some((value, state, smooth, watchers)) = playing(|play| {
        let entity = play.entities.get(&id)?;
        let mine = entity.mine == Some(true);
        let stepped = entity.sim.is_some();
        let field = play.session.objects.get_mut(&id)?.fields.get_mut(index)?;
        if mine || !field.smooth {
            field.from = None;
        }
        // The steps of a predicted entity use these, and get them in `checked`.
        let state = stepped && entity.kind.state.contains(&field.name);
        let watchers: Vec<Value> = entity
            .watchers
            .iter()
            .filter(|(name, ..)| *name == field.name)
            .map(|(_, code, _)| code.clone())
            .collect();
        Some((field.value.clone(), state, field.from.is_some(), watchers))
    })
    .flatten() else {
        return Ok(());
    };
    if !here && !state && !smooth {
        write_field(id, index, &value)?;
    }
    for code in watchers {
        run(&code, vec![from_val(&value), from_val(before)]);
    }
    Ok(())
}

// ---- prediction ---------------------------------------------------------------

/// Where the state fields of a stepped entity are in its list of fields.
fn state_fields(id: Id) -> Vec<usize> {
    playing(|play| {
        let entity = play.entities.get(&id)?;
        let object = play.session.objects.get(&id)?;
        let fields = object.fields.iter().enumerate();
        Some(
            fields
                .filter(|(_, field)| entity.kind.state.contains(&field.name))
                .map(|(index, _)| index)
                .collect(),
        )
    })
    .flatten()
    .unwrap_or_default()
}
fn read_state(id: Id, fields: &[usize]) -> Result<Vec<Val>> {
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let Some((object, refs)) = playing(|play| {
        play.entities
            .get(&id)
            .map(|e| (e.object.clone(), e.fields.clone()))
    })
    .flatten() else {
        return Ok(Vec::new());
    };
    fields
        .iter()
        .filter_map(|index| refs.get(*index))
        .map(|f| read_field(&object, f))
        .collect()
}

/// Does one step, and remembers where it led. False if the entity is gone.
fn step(id: Id, input: &Val) -> Result<bool> {
    let Some((object, kind, raw, controllers)) = playing(|play| {
        let entity = play.entities.get(&id)?;
        let held = entity
            .held
            .iter()
            .filter(|(_, field, _)| *field == "enabled");
        let controllers: Vec<Value> = held.map(|(component, ..)| component.clone()).collect();
        Some((
            entity.object.clone(),
            entity.kind.clone(),
            entity.raw,
            controllers,
        ))
    })
    .flatten() else {
        return Ok(false);
    };
    let Some(code) = &kind.step else {
        return Ok(false);
    };
    // Character controllers move only when a step says so.
    for controller in &controllers {
        controller.set("enabled", true)?;
    }
    let result = code.call((object, from_val(input), 1.0 / RATE));
    for controller in &controllers {
        controller.set("enabled", false)?;
    }
    result?;
    let pose = read_pose(raw)?;
    Ok(playing(|play| {
        let sim = play.entities.get_mut(&id)?.sim.as_mut()?;
        sim.before = std::mem::replace(&mut sim.pose, pose);
        Some(())
    })
    .flatten()
    .is_some())
}

/// All steps of a tick: those of this computer's entities, and at the host
/// those that guests asked for.
fn steps(ids: &[Id]) -> Result<()> {
    for id in ids {
        let id = *id;
        let Some((mine, host, kind, object)) = playing(|play| {
            let entity = play.entities.get(&id)?;
            let mine = entity.mine == Some(true);
            Some((
                mine,
                play.session.is_host(),
                entity.kind.clone(),
                entity.object.clone(),
            ))
        })
        .flatten() else {
            continue;
        };
        if !mine {
            let inputs = playing(|play| play.session.next_inputs(id)).unwrap_or_default();
            for (_, input) in inputs {
                if !step(id, &input)? {
                    break;
                }
            }
            continue;
        }
        let input = match &kind.input {
            Some(code) => to_val(&code.call((object,))?)
                .map_err(|error| Error(format!("the input of '{}': {error}", kind.name)))?,
            None => Val::Nil,
        };
        if !step(id, &input)? || host {
            continue;
        }
        let state = read_state(id, &state_fields(id))?;
        playing(|play| {
            let sim = play.entities.get_mut(&id)?.sim.as_mut()?;
            sim.number += 1;
            sim.history.push_back((sim.number, sim.pose, state));
            let inputs = &mut play.session.objects.get_mut(&id)?.inputs;
            inputs.push_back((sim.number, input));
            // The host doesn't answer; it won't do these any more.
            if inputs.len() > 150 {
                inputs.pop_front();
                sim.history.pop_front();
            }
            Some(())
        });
    }
    Ok(())
}

fn alike(a: &Val, b: &Val) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() <= 1.0e-3 + a.abs() * 1.0e-6,
        _ => a == b,
    }
}
/// The host says where an entity of ours was after an input. If that isn't
/// where it was here, everything since then happens again from there.
fn checked(id: Id, done: u32, pose: &Pose) -> Result<()> {
    let fields = state_fields(id);
    let right = playing(|play| {
        // Newer news in the same frame says it better, and the fields are from there.
        if play.session.happened.iter().any(
            |h| matches!(h, Happening::Checked { id: other, .. } | Happening::Placed { id: other, .. } if *other == id),
        ) {
            return true;
        }
        let precision = play.session.settings.precision;
        let Some(object) = play.session.objects.get(&id) else {
            return true;
        };
        let Some(sim) = play
            .entities
            .get_mut(&id)
            .and_then(|entity| entity.sim.as_mut())
        else {
            return true;
        };
        while sim
            .history
            .front()
            .is_some_and(|(number, ..)| *number < done)
        {
            sim.history.pop_front();
        }
        let Some((_, was, state)) = sim.history.front().filter(|(number, ..)| *number == done)
        else {
            // An answer to something so old that it can't be compared.
            return !sim.history.is_empty()
                || object.inputs.is_empty() && near(&sim.pose, pose, precision);
        };
        near(was, pose, precision)
            && fields
                .iter()
                .zip(state)
                .all(|(i, was)| alike(was, &object.fields[*i].value))
    });
    if right == Some(false) {
        rewrite(id, pose, true)?;
    }
    Ok(())
}
fn near(a: &Pose, b: &Pose, precision: f64) -> bool {
    let turn = |i: usize| if i == 3 { 0.002 } else { 0.1 };
    (0..CHANNELS).all(|i| {
        let way = (a[i] - b[i]).abs();
        if i < 3 {
            return way <= precision * 1.6;
        }
        let whole = if i == 3 { std::f64::consts::TAU } else { 360.0 };
        let way = way % whole;
        way.min(whole - way) <= turn(i)
    })
}
fn placed(id: Id, pose: &Pose) -> Result<()> {
    let sim = playing(|play| play.entities.get(&id).is_some_and(|e| e.sim.is_some()));
    if sim == Some(true) {
        return rewrite(id, pose, false);
    }
    let raw = playing(|play| {
        let entity = play.entities.get_mut(&id)?;
        entity.channels |= channels_of(pose);
        Some((entity.raw, entity.channels))
    });
    if let Some(Some((raw, channels))) = raw {
        write_pose(raw, pose, channels)?;
    }
    Ok(())
}
/// Starts from what the host says, and does all later inputs again.
fn rewrite(id: Id, pose: &Pose, smoothly: bool) -> Result<()> {
    let fields = state_fields(id);
    let Some((raw, channels, inputs, state, shown)) = playing(|play| {
        let now = play.clock;
        let time = play.session.time(now) * RATE - f64::from(play.session.tick);
        let object = play.session.objects.get(&id)?;
        let entity = play.entities.get_mut(&id)?;
        entity.channels |= channels_of(pose);
        let sim = entity.sim.as_mut()?;
        let mut shown = blend(&sim.before, &sim.pose, time.clamp(0.0, 1.0));
        object.glide.apply(&mut shown);
        (sim.pose, sim.before) = (*pose, *pose);
        sim.history.clear();
        let state: Vec<(usize, Val)> = fields
            .iter()
            .map(|i| (*i, object.fields[*i].value.clone()))
            .collect();
        Some((
            entity.raw,
            entity.channels,
            object.inputs.clone(),
            state,
            shown,
        ))
    })
    .flatten() else {
        return Ok(());
    };
    write_pose(raw, pose, channels)?;
    for (index, value) in &state {
        write_field(id, *index, value)?;
    }
    with(|game| game.replaying = true);
    let replay = || -> Result<()> {
        for (number, input) in &inputs {
            if !step(id, input)? {
                break;
            }
            let state = read_state(id, &fields)?;
            playing(|play| {
                let sim = play.entities.get_mut(&id)?.sim.as_mut()?;
                sim.history.push_back((*number, sim.pose, state));
                Some(())
            });
        }
        Ok(())
    };
    let result = replay();
    with(|game| game.replaying = false);
    playing(|play| {
        let now = play.clock;
        let time = play.session.time(now) * RATE - f64::from(play.session.tick);
        let farthest = play.session.settings.precision * 512.0 * 400.0;
        let entity = play.entities.get_mut(&id)?;
        let sim = entity.sim.as_mut()?;
        sim.shown = Some(sim.pose);
        let object = play.session.objects.get_mut(&id)?;
        if smoothly {
            let new = blend(&sim.before, &sim.pose, time.clamp(0.0, 1.0));
            object.glide.add(&shown, &new, farthest);
        } else {
            object.glide.clear();
        }
        Some(())
    });
    result
}

// ---- a frame ------------------------------------------------------------------

/// Everything of a frame, before the game's own code of it.
pub fn frame(dt: f64) -> Result<()> {
    let dt = if dt.is_finite() {
        dt.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let before = with(|game| {
        let real = game
            .clock
            .get_or_insert_with(Instant::now)
            .elapsed()
            .as_secs_f64();
        let before = game.now;
        // Movement looks even if it follows the time that the game's own code
        // gets, which isn't always the real one. So real time only pulls gently.
        let behind = real - (before + dt);
        let step = if behind.abs() > 0.15 {
            behind
        } else {
            behind * 0.05
        };
        game.now = (before + dt + step).max(before);
        game.frames = game.frames.wrapping_add(1);
        if let Some(play) = &mut game.play {
            play.clock = game.now;
        }
        before
    });
    trouble(crate::opening::advance());
    playing(|play| {
        play.session.receive(&mut play.wire, play.clock);
        play.session.advance(dt);
    });
    trouble(deliver());
    if playing(|play| play.session.is_ready() && !play.session.is_stopped()) == Some(true) {
        trouble(ticks(before));
        trouble(show(dt));
        trouble(deliver());
    } else {
        playing(|play| play.session.send(&mut play.wire, play.clock));
    }
    match with(|game| game.trouble.take()) {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

/// `before` is the time of the last frame, when the game's code moved things last.
fn ticks(before: f64) -> Result<()> {
    let Some((first, last)) = playing(|play| {
        let due = play.session.tick_at(play.clock);
        (
            play.session.tick.max(due.saturating_sub(MOST_STEPS)) + 1,
            due,
        )
    }) else {
        return Ok(());
    };
    if first > last {
        return Ok(());
    }
    let stepped: Vec<Id> = playing(|play| {
        let entities = play
            .entities
            .iter()
            .filter(|(_, entity)| entity.sim.is_some());
        entities.map(|(id, _)| *id).collect()
    })
    .unwrap_or_default();
    prepare(&stepped)?;
    let mut sends = false;
    for tick in first..=last {
        playing(|play| play.session.tick = tick);
        sends |= playing(|play| play.session.sends_now()) == Some(true);
        trouble(steps(&stepped));
    }
    if sends {
        compare_tables()?;
        capture(before)?;
    }
    playing(|play| {
        if sends {
            play.session.send(&mut play.wire, play.clock);
        }
    });
    Ok(())
}

/// Puts stepped entities from where they are shown to where they really are.
fn prepare(ids: &[Id]) -> Result<()> {
    let list: Vec<(Id, u64)> = playing(|play| {
        ids.iter()
            .filter_map(|id| Some((*id, play.entities.get(id)?.raw)))
            .collect()
    })
    .unwrap_or_default();
    let raws: Vec<u64> = list.iter().map(|(_, raw)| *raw).collect();
    let mut poses = vec![[0.0; CHANNELS]; raws.len()];
    engine::read_fields(&raws, &POSE, |row, column, field| {
        if let Field::Number(number) = field {
            poses[row][column] = number;
        }
    })?;
    let writes: Vec<(u64, Pose, u8)> = playing(|play| {
        let host = play.session.is_host();
        let mut writes = Vec::new();
        for ((id, raw), now) in list.iter().zip(&poses) {
            let Some(entity) = play.entities.get_mut(id) else {
                continue;
            };
            let channels = entity.channels;
            let Some(sim) = &mut entity.sim else { continue };
            // The host's own code may move it, by as much as it changed.
            if let Some(shown) = sim.shown.filter(|_| host) {
                for i in 0..CHANNELS {
                    if (now[i] - shown[i]).abs() > 1.0e-6 {
                        sim.pose[i] += now[i] - shown[i];
                    }
                }
            }
            entity.channels |= channels_of(&sim.pose);
            writes.push((*raw, sim.pose, channels | entity.channels));
        }
        writes
    })
    .unwrap_or_default();
    write_poses(&writes)
}

/// Reads what is decided on this computer, to send it.
fn capture(before: f64) -> Result<()> {
    // Entities with the same fields are read together.
    let mut groups: HashMap<Vec<String>, Vec<(Id, u64)>> = HashMap::new();
    let mut slow: Vec<(Id, usize)> = Vec::new();
    playing(|play| {
        let host = play.session.is_host();
        let me = play.session.me;
        let settings = (play.session.settings.every, play.session.settings.precision);
        let tick = play.session.tick;
        for (id, entity) in &play.entities {
            let Some(object) = play.session.objects.get_mut(id) else {
                continue;
            };
            let author = object.author();
            let moves = if author == 0 { host } else { author == me };
            if moves {
                if let Some(sim) = &entity.sim {
                    let time = f64::from(tick) / RATE;
                    object.place(&sim.pose, tick, settings.0, time, settings.1);
                }
            }
            // The host may change the fields of everything.
            if !moves && !host {
                continue;
            }
            for (index, field) in entity.fields.iter().enumerate() {
                if field.component.is_some() {
                    slow.push((*id, index));
                }
            }
            let names = entity.fields.iter().filter(|f| f.component.is_none());
            groups
                .entry(names.map(|f| f.name.clone()).collect())
                .or_default()
                .push((*id, entity.raw));
        }
    });
    let mut changes: Vec<(Id, usize, Val)> = Vec::new();
    for (names, members) in &groups {
        let all: Vec<&str> = POSE
            .iter()
            .copied()
            .chain(names.iter().map(String::as_str))
            .collect();
        let raws: Vec<u64> = members.iter().map(|(_, raw)| *raw).collect();
        let mut poses = vec![[0.0; CHANNELS]; raws.len()];
        let mut values: Vec<(usize, usize, Option<Val>)> = Vec::new();
        engine::read_fields(&raws, &all, |row, column, field| {
            let value = match field {
                Field::Nil => Some(Val::Nil),
                Field::Bool(flag) => Some(Val::Bool(flag)),
                Field::Number(number) if number.is_nan() => Some(Val::Int(0)),
                Field::Number(number) => {
                    if column < CHANNELS {
                        poses[row][column] = number;
                    }
                    Some(Val::number(number))
                }
                Field::Text(text) => Some(Val::Text(text)),
                Field::Other => None,
            };
            if column >= CHANNELS {
                values.push((row, column - CHANNELS, value));
            }
        })?;
        playing(|play| {
            let time = play.session.time(before);
            let (every, precision) = (play.session.settings.every, play.session.settings.precision);
            let tick = play.session.tick;
            for ((id, _), pose) in members.iter().zip(&poses) {
                let Some(entity) = play.entities.get_mut(id) else {
                    continue;
                };
                let Some(object) = play.session.objects.get(id) else {
                    continue;
                };
                if entity.sim.is_none() && play.session.is_mine(object) {
                    entity.channels |= channels_of(pose);
                    if let Some(object) = play.session.objects.get_mut(id) {
                        object.place(pose, tick, every, time.max(object.at), precision);
                    }
                }
            }
            for (row, column, value) in values {
                let id = members[row].0;
                let Some(entity) = play.entities.get(&id) else {
                    continue;
                };
                let simple = entity
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(_, f)| f.component.is_none());
                let Some((index, _)) = simple.map(|(i, f)| (i, f)).nth(column) else {
                    continue;
                };
                match value {
                    Some(value) => changes.push((id, index, value)),
                    None => slow.push((id, index)),
                }
            }
        });
    }
    for (id, index) in slow {
        let found = playing(|play| {
            let entity = play.entities.get(&id)?;
            Some((entity.object.clone(), entity.fields.clone()))
        });
        let Some((object, fields)) = found.flatten() else {
            continue;
        };
        match read_field(&object, &fields[index]) {
            Ok(value) => changes.push((id, index, value)),
            Err(error) => warn(&error.0),
        }
    }
    playing(|play| {
        for (id, index, value) in changes {
            let Some(object) = play.session.objects.get(&id) else {
                continue;
            };
            let field = &object.fields[index];
            // While a number glides, the entity doesn't have the value itself.
            if field.from.is_none() && field.value != value {
                play.session.set_field(id, index, value);
            }
        }
    });
    Ok(())
}

/// Moves what others decide to where it should be seen now.
/// Character controllers that don't move by themselves here.
fn controllers(entity: &Entity) -> Vec<Value> {
    let held = entity
        .held
        .iter()
        .filter(|(_, field, _)| *field == "enabled");
    held.map(|(component, ..)| component.clone()).collect()
}
/// Moves the colliders of character controllers to where these are: the engine
/// does it only when they walk. Returns whether that may have moved them.
fn place_controllers(controllers: &[Value]) -> Result<bool> {
    for controller in controllers {
        controller.set("enabled", true)?;
        let result = controller.invoke("move", (0.0, 0.0, 0.0));
        controller.set("enabled", false)?;
        result?;
    }
    Ok(!controllers.is_empty())
}
/// Moves the 3D colliders of entities to where they are now. The engine does it
/// only once per frame.
fn place_colliders(poses: &[(u64, Pose, u8)]) -> Result<()> {
    let entities: Vec<(Value, Vec<Value>)> = playing(|play| {
        let ids = poses.iter().filter_map(|(raw, ..)| play.by_raw.get(raw));
        let entities = ids.filter_map(|id| play.entities.get(id));
        entities
            .map(|entity| (entity.object.clone(), controllers(entity)))
            .collect()
    })
    .unwrap_or_default();
    let mut moved = false;
    for (object, controllers) in entities {
        moved |= place_controllers(&controllers)?;
        for collider in object
            .invoke("getComponentsInChildren", ("Collider3D",))?
            .values()?
        {
            let entity = collider.get("entity")?;
            let entity = if entity.is_nil() {
                object.clone()
            } else {
                entity
            };
            collider.get("update")?.call((entity, &collider, 0.0))?;
        }
    }
    if moved {
        write_poses(poses)?;
    }
    Ok(())
}

fn show(dt: f64) -> Result<()> {
    let mut numbers: Vec<(Id, usize, Val)> = Vec::new();
    let writes: Vec<(u64, Pose, u8)> = playing(|play| {
        let now = play.clock;
        let session = &mut play.session;
        session.clock = session.time(now);
        let part = (session.time(now) * RATE - f64::from(session.tick)).clamp(0.0, 1.0);
        let wait = f64::from(session.settings.every + 1) / RATE;
        let (time, me, host) = (session.time(now), session.me, session.is_host());
        let views: HashMap<u8, f64> = session
            .players
            .keys()
            .copied()
            .chain([0])
            .map(|author| (author, session.view(author, now)))
            .collect();
        let mut writes = Vec::new();
        for (id, entity) in &mut play.entities {
            let Some(object) = session.objects.get_mut(id) else {
                continue;
            };
            let author = object.author();
            let decides = if author == 0 { host } else { author == me };
            if !decides {
                for (index, field) in object.fields.iter_mut().enumerate() {
                    let (Some((shown, _)), Some(wanted)) = (field.from, field.value.as_f64())
                    else {
                        field.from = None;
                        continue;
                    };
                    let next = shown + (wanted - shown) * (1.0 - (-dt * 18.0).exp());
                    let there = (wanted - next).abs() <= wanted.abs() * 1.0e-4 + 1.0e-4;
                    field.from = (!there).then_some((next, 0.0));
                    let value = if there {
                        field.value.clone()
                    } else {
                        Val::Num(next)
                    };
                    numbers.push((*id, index, value));
                }
            }
            let mut pose = match &entity.sim {
                // Between the last two steps, one step behind.
                Some(sim) if entity.mine == Some(true) => blend(&sim.before, &sim.pose, part),
                // Steps of guests come unevenly, but not their places.
                Some(sim) => object
                    .track
                    .at(time - wait)
                    .map_or(sim.pose, |(pose, _)| pose),
                None if decides => continue,
                None => {
                    let view = views.get(&author).copied().unwrap_or(time - 0.1);
                    let Some((pose, guess)) = object.track.at(view) else {
                        continue;
                    };
                    object.guessing = guess;
                    pose
                }
            };
            object.glide.apply(&mut pose);
            if let Some(sim) = &mut entity.sim {
                sim.shown = Some(pose);
            } else if entity.last == Some(pose) {
                continue;
            }
            entity.last = Some(pose);
            entity.channels |= channels_of(&pose);
            writes.push((entity.raw, pose, entity.channels));
        }
        writes
    })
    .unwrap_or_default();
    write_poses(&writes)?;
    // Steps place their own colliders.
    let moved: Vec<Value> = playing(|play| {
        let moved = writes.iter().filter_map(|(raw, ..)| {
            play.entities
                .get(play.by_raw.get(raw)?)
                .filter(|entity| entity.sim.is_none())
        });
        moved.flat_map(controllers).collect()
    })
    .unwrap_or_default();
    if place_controllers(&moved)? {
        write_poses(&writes)?;
    }
    for (id, index, value) in numbers {
        write_field(id, index, &value)?;
    }
    // Pings for the scoreboard, now and then.
    if with(|game| game.frames) % 30 == 0 {
        let pings: Vec<(Value, f64)> = playing(|play| {
            let players = play.session.players.values();
            players
                .filter_map(|p| Some((play.players.get(&p.id)?.clone(), (p.ping * 1000.0).round())))
                .collect()
        })
        .unwrap_or_default();
        for (player, ping) in pings {
            player.set("ping", ping)?;
        }
    }
    Ok(())
}

// ---- lag compensation ---------------------------------------------------------

/// Runs a function while everything is where a player saw it when it acted.
pub fn rewind(player: u8, code: &Value) -> Result<Value> {
    if playing(|play| play.session.is_host()) != Some(true) {
        return fail("net.rewind is for the host, for example in net.onServer");
    }
    let past: Vec<(u64, Pose, u8)> = playing(|play| {
        let session = &play.session;
        let mut past = Vec::new();
        for (id, entity) in &play.entities {
            let Some(object) = session.objects.get(id) else {
                continue;
            };
            if object.owner == player && player != 0 {
                continue;
            }
            let Some(time) = session.seen_by(player, object.author(), play.clock) else {
                continue;
            };
            if let Some((pose, _)) = object.track.at(time) {
                past.push((entity.raw, pose, entity.channels));
            }
        }
        past
    })
    .unwrap_or_default();
    let raws: Vec<u64> = past.iter().map(|(raw, ..)| *raw).collect();
    let mut now: Vec<(u64, Pose, u8)> = past.clone();
    engine::read_fields(&raws, &POSE, |row, column, field| {
        if let Field::Number(number) = field {
            now[row].1[column] = number;
        }
    })?;
    let in_3d = playing(|play| play.session.settings.precision < 0.002) == Some(true);
    let place = |poses: &[(u64, Pose, u8)]| {
        write_poses(poses)?;
        if in_3d {
            place_colliders(poses)
        } else {
            Ok(())
        }
    };
    let result = place(&past).and_then(|()| crate::rewind::run(&past, &now, code));
    place(&now)?;
    result
}
