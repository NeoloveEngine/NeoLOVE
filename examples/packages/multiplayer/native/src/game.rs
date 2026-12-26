//! What this computer knows about the game: settings, functions of the game
//! that wait for something, and the session with its entities.
//!
//! The state is never borrowed while the engine or the game's own code runs,
//! as both may call back.
use crate::engine::{self, object_id};
use crate::motion::Pose;
use crate::net::{Rough, Weather};
use crate::objects::{Id, Mode};
use crate::session::{hash_name, Happening, Player, Session};
use crate::steam::Steam;
use crate::value::Val;
use neolove::{Error, Result, Value};
use std::cell::{RefCell, UnsafeCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

pub const POSE: [&str; 7] = [
    "x",
    "y",
    "position_z",
    "rotation",
    "rotation_x",
    "rotation_y",
    "rotation_z",
];
/// Messages kept for a function that isn't there yet.
const MOST_WAITING: usize = 256;
/// Names of the package's own messages and state begin with this.
pub const OWN: char = '\u{1}';

/// Settings of `net.host`, `net.join` and `net.config`.
#[derive(Clone, Debug)]
pub struct Options {
    pub transport: Transport,
    pub game: String,
    pub version: String,
    pub title: String,
    pub name: String,
    pub password: String,
    pub most_players: usize,
    pub send_rate: f64,
    pub messages: f64,
    pub hidden: bool,
    pub friends_only: bool,
    pub dedicated: bool,
    pub port: u16,
    pub app_id: Option<u32>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transport {
    Auto,
    Steam,
    Lan,
    Offline,
}

/// How entities of a name behave, from `net.define`.
pub struct Kind {
    pub name: String,
    pub build: Option<Value>,
    pub sync: Vec<String>,
    pub smooth: Vec<String>,
    pub state: Vec<String>,
    pub mode: Mode,
    pub range: f64,
    pub fastest: f64,
    pub owner_only: bool,
    pub input: Option<Value>,
    pub step: Option<Value>,
}
impl Kind {
    pub fn plain(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            build: None,
            sync: Vec::new(),
            smooth: Vec::new(),
            state: Vec::new(),
            mode: Mode::Owner,
            range: 0.0,
            fastest: 0.0,
            owner_only: false,
            input: None,
            step: None,
        }
    }
}

/// A field of an entity, or of one of its components.
pub struct FieldRef {
    pub name: String,
    pub component: Option<String>,
    pub found: Option<Value>,
}

/// An entity whose steps are done here, sixty times a second, and shown in between.
pub struct Sim {
    pub pose: Pose,
    pub before: Pose,
    /// What was given to the engine, to notice changes by others.
    pub shown: Option<Pose>,
    pub history: VecDeque<(u32, Pose, Vec<Val>)>,
    pub number: u32,
}

pub struct Entity {
    pub object: Value,
    pub raw: u64,
    pub kind: Rc<Kind>,
    pub shared: bool,
    pub fields: Rc<Vec<FieldRef>>,
    /// Which channels of the pose are in use.
    pub channels: u8,
    pub last: Option<Pose>,
    pub mine: Option<bool>,
    pub sim: Option<Sim>,
    /// Fields of physics components that were changed, with their old values.
    pub held: Vec<(Value, &'static str, Value)>,
    pub watchers: Vec<(String, Value, u64)>,
}

/// An entity of a scene, which is on every computer already.
pub struct Share {
    pub object: Value,
    pub raw: u64,
    pub kind: Rc<Kind>,
}

pub struct Play {
    pub session: Session,
    pub wire: Rough,
    pub entities: BTreeMap<Id, Entity>,
    pub by_raw: HashMap<u64, Id>,
    pub players: BTreeMap<u8, Value>,
    pub player_raw: HashMap<u64, u8>,
    pub lobby: Option<u64>,
    pub greeted: Vec<u64>,
    pub address: Option<String>,
    pub steam: bool,
    /// Told whether joining worked.
    pub joined: Option<Value>,
    pub asked: HashMap<u32, Value>,
    pub started: bool,
    pub seen_lobby: f64,
    /// The time of this frame.
    pub clock: f64,
    /// A new scene removes everything, and that isn't news.
    pub loading: bool,
}

#[derive(Clone)]
pub struct Handler {
    pub code: Value,
    pub token: u64,
}

#[derive(Default)]
pub struct Game {
    pub rewound: crate::rewind::Rewound,
    pub options: Options,
    pub play: Option<Play>,
    pub opening: Option<crate::opening::Opening>,
    pub steam: Option<Rc<Steam>>,
    pub calls: Vec<crate::steam::Call>,
    pub weather: Weather,
    pub kinds: HashMap<String, Rc<Kind>>,
    pub shares: BTreeMap<String, Share>,
    pub events: HashMap<&'static str, Vec<Handler>>,
    /// By name, and whether it runs at the host.
    pub messages: HashMap<(bool, String), Vec<Handler>>,
    pub waiting: HashMap<(bool, String), VecDeque<(u8, Val)>>,
    pub hashes: HashMap<u32, String>,
    pub fast: Vec<String>,
    pub answers: HashMap<String, Value>,
    pub changes: HashMap<String, Vec<Handler>>,
    pub data_changes: HashMap<String, Vec<Handler>>,
    pub character: Option<(String, Value)>,
    pub cleanup: Option<Value>,
    pub state_table: Option<Value>,
    pub templates: HashMap<String, Value>,
    pub now: f64,
    pub clock: Option<Instant>,
    pub token: u64,
    pub trouble: Option<Error>,
    pub replaying: bool,
    pub warned: Vec<String>,
    pub frames: u32,
}

struct Shared(UnsafeCell<Option<RefCell<Game>>>);
// SAFETY: the engine calls the library from one thread only.
unsafe impl Sync for Shared {}
static GAME: Shared = Shared(UnsafeCell::new(None));
fn cell() -> &'static RefCell<Game> {
    // SAFETY: created once on the engine's thread, and only shared afterwards.
    unsafe { &mut *GAME.0.get() }.get_or_insert_with(RefCell::default)
}
/// Short looks at the state. No calls of the engine inside!
pub fn with<R>(code: impl FnOnce(&mut Game) -> R) -> R {
    code(&mut cell().borrow_mut())
}
pub fn playing<R>(code: impl FnOnce(&mut Play) -> R) -> Option<R> {
    with(|game| game.play.as_mut().map(code))
}

pub fn fail<T>(text: impl Into<String>) -> Result<T> {
    Err(Error(text.into()))
}
/// Remembers an error of the game's code, so that the rest still happens.
pub fn trouble(result: Result<()>) {
    if let Err(error) = result {
        with(|game| {
            game.trouble.get_or_insert(error);
        });
    }
}
pub fn warn(text: &str) {
    if with(|game| {
        let new = !game.warned.iter().any(|old| old == text);
        if new {
            game.warned.push(text.to_owned());
        }
        new
    }) {
        neolove::print(format!("Multiplayer: {text}"));
    }
}

/// A field that may not be there. Functions and tables come as they are.
pub fn option(table: &Value, name: &str) -> Result<Option<Value>> {
    if !matches!(table, Value::Object(_) | Value::Record(_)) {
        return Ok(None);
    }
    Ok(Some(table.get(name)?).filter(|value| !value.is_nil()))
}
pub fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Int(_) | Value::Number(_) => Some(value.as_i64().to_string()),
        _ => None,
    }
}
pub fn is_number(value: &Value) -> bool {
    matches!(value, Value::Int(_) | Value::Number(_))
}
pub fn is_function(value: &Value) -> bool {
    match value {
        Value::Object(object) => object.is_function(),
        Value::Function(_) => true,
        _ => false,
    }
}

// ---- values -------------------------------------------------------------------

/// Turns what a game gives into what can be sent.
pub fn to_val(value: &Value) -> Result<Val> {
    to_val_in(value, 0)
}
fn to_val_in(value: &Value, depth: u32) -> Result<Val> {
    Ok(match value {
        Value::Nil => Val::Nil,
        Value::Bool(flag) => Val::Bool(*flag),
        Value::Int(number) => Val::Int(*number),
        Value::Number(number) if number.is_nan() => Val::Int(0),
        Value::Number(number) => Val::number(*number),
        Value::String(text) => Val::Text(text.clone()),
        Value::Bytes(bytes) => Val::Bytes(bytes.clone()),
        Value::Array(items) | Value::Multi(items) => Val::List(
            items
                .iter()
                .map(|item| to_val_in(item, depth + 1))
                .collect::<Result<_>>()?,
        ),
        Value::Record(pairs) => Val::Map(
            pairs
                .iter()
                .map(|(key, value)| Ok((to_val_in(key, depth + 1)?, to_val_in(value, depth + 1)?)))
                .collect::<Result<_>>()?,
        ),
        Value::Function(_) => return fail("a function can't be sent to other players"),
        Value::Object(object) => {
            if object.is_function() {
                return fail("a function can't be sent to other players");
            }
            if object.is_buffer() {
                return Ok(Val::Bytes(value.buffer()?));
            }
            if let Some(known) = object_id(value).and_then(known) {
                return Ok(known);
            }
            if depth > 16 {
                return fail("tables that contain themselves can't be sent to other players");
            }
            let keys = value.keys().map_err(|_| {
                Error("only numbers, texts, tables, players and entities can be sent".into())
            })?;
            let is = |name: &str| keys.iter().any(|key| key.as_str() == Some(name));
            if is("components") && is("children") {
                let name = value.get("name")?;
                return fail(format!(
                    "the entity '{}' isn't networked, so others don't know it; make it with \
                     net.spawn, or use net.share if it is in the scene",
                    name.as_str().unwrap_or("?")
                ));
            }
            if keys.is_empty() {
                return Ok(Val::Map(Vec::new()));
            }
            let items = value.values()?;
            if items.len() == keys.len() {
                return Ok(Val::List(
                    items
                        .iter()
                        .map(|item| to_val_in(item, depth + 1))
                        .collect::<Result<_>>()?,
                ));
            }
            let mut pairs = Vec::with_capacity(keys.len());
            for key in keys {
                let item = match &key {
                    Value::String(name) => value.get(name)?,
                    key if is_number(key) && key.as_f64().fract() == 0.0 => {
                        value.index(key.as_i64())?
                    }
                    _ => {
                        return fail(
                            "tables with other keys than texts and whole numbers can't be sent",
                        )
                    }
                };
                pairs.push((to_val_in(&key, depth + 1)?, to_val_in(&item, depth + 1)?));
            }
            // Tables have no order, so equal ones could look different.
            pairs.sort_by(|a, b| order(&a.0, &b.0));
            Val::Map(pairs)
        }
    })
}
fn order(a: &Val, b: &Val) -> std::cmp::Ordering {
    match (a, b) {
        (Val::Text(a), Val::Text(b)) => a.cmp(b),
        (Val::Text(_), _) => std::cmp::Ordering::Greater,
        (_, Val::Text(_)) => std::cmp::Ordering::Less,
        _ => a
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&b.as_f64().unwrap_or(0.0)),
    }
}
fn known(raw: u64) -> Option<Val> {
    playing(|play| {
        play.by_raw
            .get(&raw)
            .map(|id| Val::Entity(*id))
            .or_else(|| play.player_raw.get(&raw).map(|id| Val::Player(*id)))
    })?
}
pub fn from_val(value: &Val) -> Value {
    match value {
        Val::Nil => Value::Nil,
        Val::Bool(flag) => Value::Bool(*flag),
        Val::Int(number) => Value::Number(*number as f64),
        Val::Num(number) => Value::Number(*number),
        Val::Text(text) => Value::String(text.clone()),
        Val::Bytes(bytes) => Value::Bytes(bytes.clone()),
        Val::List(items) => Value::Array(items.iter().map(from_val).collect()),
        Val::Map(pairs) => Value::Record(
            pairs
                .iter()
                .map(|(k, v)| (from_val(k), from_val(v)))
                .collect(),
        ),
        Val::Entity(id) => {
            playing(|play| play.entities.get(id).map(|entity| entity.object.clone()))
                .flatten()
                .unwrap_or_default()
        }
        Val::Player(id) => player_table(*id),
    }
}
pub fn player_table(id: u8) -> Value {
    playing(|play| play.players.get(&id).cloned())
        .flatten()
        .unwrap_or_default()
}
/// A player as the game names one: its table or its number.
pub fn player_id(value: &Value) -> Result<u8> {
    let id = match value {
        Value::Object(_) => object_id(value)
            .and_then(|raw| playing(|play| play.player_raw.get(&raw).copied()).flatten()),
        value if is_number(value) => u8::try_from(value.as_i64()).ok(),
        _ => return fail("expected a player, such as net.me() or the one that onJoin gives"),
    };
    id.filter(|id| playing(|play| play.session.players.contains_key(id)) == Some(true))
        .ok_or_else(|| Error("this player isn't in the game (any more)".into()))
}
/// The number of a networked entity.
pub fn entity_id(value: &Value) -> Option<Id> {
    let raw = object_id(value)?;
    playing(|play| play.by_raw.get(&raw).copied()).flatten()
}
pub fn networked(value: &Value) -> Result<Id> {
    if !matches!(value, Value::Object(_)) {
        return fail("expected an entity");
    }
    entity_id(value).ok_or_else(|| {
        Error("this entity isn't networked; make it with net.spawn or net.share".into())
    })
}

// ---- functions of the game ----------------------------------------------------

pub fn run(code: &Value, args: Vec<Value>) {
    trouble(code.call(args).map(drop));
}
pub fn emit(event: &'static str, args: &[Value]) {
    let handlers = with(|game| game.events.get(event).cloned()).unwrap_or_default();
    for handler in handlers {
        run(&handler.code, args.to_vec());
    }
}
/// Adds a function to a list, and gives back one that removes it.
pub fn subscribe(
    code: Value,
    list: impl Fn(&mut Game) -> Option<&mut Vec<Handler>> + 'static,
) -> Result<Value> {
    if !is_function(&code) {
        return fail("expected a function");
    }
    let token = with(|game| {
        game.token += 1;
        let token = game.token;
        if let Some(list) = list(game) {
            list.push(Handler { code, token });
        }
        token
    });
    Ok(neolove::function(move |_| {
        with(|game| {
            if let Some(list) = list(game) {
                list.retain(|handler| handler.token != token);
            }
        });
        Ok(Value::Nil)
    }))
}

/// Runs what a message is for. Without a function for it yet, it waits.
pub fn deliver_message(at_host: bool, name: String, from: u8, value: Val) {
    let key = (at_host, name);
    let handlers = with(|game| game.messages.get(&key).cloned()).unwrap_or_default();
    if handlers.is_empty() {
        with(|game| {
            let waiting = game.waiting.entry(key).or_default();
            if waiting.len() < MOST_WAITING {
                waiting.push_back((from, value));
            }
        });
        return;
    }
    let mut args = if at_host {
        vec![player_table(from)]
    } else {
        Vec::new()
    };
    args.extend(arguments(&value));
    for handler in handlers {
        run(&handler.code, args.clone());
    }
}
pub fn arguments(value: &Val) -> Vec<Value> {
    match value {
        Val::List(items) => items.iter().map(from_val).collect(),
        Val::Nil => Vec::new(),
        other => vec![from_val(other)],
    }
}
pub fn add_message(at_host: bool, name: &str, code: Value) -> Result<Value> {
    let key = (at_host, name.to_owned());
    let list = key.clone();
    let stop = subscribe(code, move |game| {
        Some(game.messages.entry(list.clone()).or_default())
    })?;
    with(|game| {
        game.hashes.insert(hash_name(name), name.to_owned());
        let waiting = game.waiting.remove(&key).unwrap_or_default();
        if let Some(play) = &mut game.play {
            for (from, value) in waiting.into_iter().rev() {
                play.session.happened.push_front(Happening::Message {
                    name: crate::session::Name::Text(key.1.clone()),
                    from,
                    to_host: at_host,
                    value,
                    time: 0.0,
                });
            }
        }
    });
    Ok(stop)
}

// ---- tables that travel by themselves -----------------------------------------

fn read_table(table: &Value) -> Result<BTreeMap<String, Val>> {
    let mut out = BTreeMap::new();
    let keys = table.keys()?;
    let names: Vec<&str> = keys.iter().filter_map(Value::as_str).collect();
    if names.len() < keys.len() {
        warn("net.state and player.data only share fields with names, like net.state.round");
    }
    let Some(raw) = object_id(table) else {
        return Ok(out);
    };
    let mut others = Vec::new();
    engine::read_fields(&[raw], &names, |_, column, field| {
        let value = match field {
            engine::Field::Nil => return,
            engine::Field::Bool(flag) => Val::Bool(flag),
            engine::Field::Number(number) if number.is_nan() => Val::Int(0),
            engine::Field::Number(number) => Val::number(number),
            engine::Field::Text(text) => Val::Text(text),
            engine::Field::Other => {
                others.push(names[column]);
                return;
            }
        };
        out.insert(names[column].to_owned(), value);
    })?;
    for name in others {
        let value = to_val(&table.get(name)?)
            .map_err(|error| Error(format!("'{name}' can't be shared: {error}")))?;
        out.insert(name.to_owned(), value);
    }
    Ok(out)
}
/// What differs between a table and what others know of it.
fn differences(new: &BTreeMap<String, Val>, old: &BTreeMap<String, Val>) -> Vec<(String, Val)> {
    let gone = old
        .keys()
        .filter(|key| !new.contains_key(*key) && !key.starts_with(OWN))
        .map(|key| (key.clone(), Val::Nil));
    let changed = new
        .iter()
        .filter(|(key, value)| old.get(*key) != Some(value));
    gone.chain(changed.map(|(key, value)| (key.clone(), value.clone())))
        .collect()
}

/// Looks for changes in `net.state` and `player.data`. The host sends them; at a
/// guest they are undone, as nobody else would see them.
pub fn compare_tables() -> Result<()> {
    let Some((host, ready)) = playing(|play| (play.session.is_host(), play.session.is_ready()))
    else {
        return Ok(());
    };
    if !ready {
        return Ok(());
    }
    let state = with(|game| game.state_table.clone());
    if let Some(table) = state {
        let new = read_table(&table)?;
        let changes = playing(|play| differences(&new, &play.session.state)).unwrap_or_default();
        for (key, value) in changes {
            if host {
                playing(|play| play.session.set_state(&key, value));
            } else {
                warn("only the host can change net.state; send it a message with net.toServer");
                let right = playing(|play| play.session.state.get(&key).cloned()).flatten();
                table.set(&key, from_val(&right.unwrap_or_default()))?;
            }
        }
    }
    let players: Vec<(u8, Value)> = playing(|play| {
        play.players
            .iter()
            .map(|(id, table)| (*id, table.clone()))
            .collect()
    })
    .unwrap_or_default();
    for (id, table) in players {
        let data = table.get("data")?;
        if !matches!(data, Value::Object(_)) {
            continue;
        }
        let new = read_table(&data)?;
        let changes = playing(|play| {
            let old = play.session.players.get(&id).map(|player| &player.data);
            old.map(|old| differences(&new, old)).unwrap_or_default()
        });
        for (key, value) in changes.unwrap_or_default() {
            if host {
                playing(|play| play.session.set_data(id, &key, value));
            } else {
                warn("only the host can change player.data; send it a message with net.toServer");
                let right = playing(|play| play.session.players.get(&id)?.data.get(&key).cloned());
                data.set(&key, from_val(&right.flatten().unwrap_or_default()))?;
            }
        }
    }
    Ok(())
}

pub fn add_player(id: u8) -> Result<()> {
    let Some(fields) = playing(|play| {
        let me = play.session.me;
        play.session.players.get(&id).map(|player: &Player| {
            let steam = if player.steam == 0 {
                Value::Nil
            } else {
                Value::String(player.steam.to_string())
            };
            [
                ("id", Value::from(f64::from(id))),
                ("name", Value::from(player.name.as_str())),
                ("steamId", steam),
                ("isHost", Value::from(player.host)),
                ("isMe", Value::from(id == me)),
                ("ping", Value::from(0.0)),
            ]
        })
    })
    .flatten() else {
        return Ok(());
    };
    let table = engine::table(fields)?;
    table.set("data", engine::table([])?)?;
    let Some(raw) = object_id(&table) else {
        return Ok(());
    };
    playing(|play| {
        play.players.insert(id, table);
        play.player_raw.insert(raw, id);
    });
    Ok(())
}
