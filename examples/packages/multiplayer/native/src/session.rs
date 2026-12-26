//! A game that several computers play: who is in it, what is in it, and what
//! they tell each other. One is the host, which decides; the others are guests.
//!
//! Nothing here knows the engine. It gets packets and places, and says what
//! happened. So the tests below can play whole games over a bad network.
use crate::bits::{Reader, Writer};
use crate::link::{self, Link, Packet};
use crate::motion::{from_grid, Delay, Pose, Sample, PAST};
use crate::objects::{end_of, read_records, Id, Mode, Object, Reach, RATE};
use crate::value::Val;
use std::collections::hash_map::RandomState;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{BuildHasher, Hash, Hasher};
use std::net::SocketAddr;

/// Raise this when packets change.
const PROTOCOL: u32 = 1;
const MAGIC: &[u8] = b"NLMP";
const HELLO: u8 = 1;
const CHALLENGE: u8 = 2;
const ACCEPT: u8 = 3;
const REFUSE: u8 = 4;
const DATA: u8 = 5;
const BYE: u8 = 6;
const LOOK: u8 = 7;
const HERE: u8 = 8;

const SILENCE: f64 = 10.0;
const PATIENCE: f64 = 12.0;
/// What one guest may leave unread before it is dropped.
const MOST_BACKLOG: usize = 32 * 1024 * 1024;
/// Inputs that a guest repeats until the host has them.
const INPUTS_AHEAD: usize = 90;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Address {
    Net(SocketAddr),
    Steam(u64),
    #[cfg(test)]
    Test(u32),
}

pub trait Wire {
    fn receive(&mut self, now: f64) -> Option<(Address, Vec<u8>)>;
    fn send(&mut self, to: Address, bytes: &[u8], now: f64);
}

#[derive(Clone)]
pub struct Settings {
    /// Only the same game and version play together.
    pub game: String,
    pub version: String,
    pub name: String,
    pub password: String,
    pub most_players: usize,
    /// Ticks from one packet to the next.
    pub every: u32,
    pub precision: f64,
    pub fastest: f64,
    /// Messages that a guest may send in a second.
    pub messages: f64,
    /// The host doesn't play itself.
    pub dedicated: bool,
    pub code: String,
    pub title: String,
    pub hidden: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            game: String::new(),
            version: String::new(),
            name: "Player".into(),
            password: String::new(),
            most_players: 8,
            every: 2,
            precision: 1.0 / 512.0,
            fastest: 256_000.0,
            messages: 120.0,
            dedicated: false,
            code: String::new(),
            title: String::new(),
            hidden: false,
        }
    }
}

pub struct Player {
    pub id: u8,
    pub name: String,
    pub steam: u64,
    pub host: bool,
    pub ping: f64,
    pub data: BTreeMap<String, Val>,
    pub character: Option<Id>,
}

struct Guest {
    address: Address,
    salt: u64,
    player: u8,
    link: Link,
    reach: Reach,
    fast: Vec<Writer>,
    /// The time at this guest, as of its newest packet.
    time: f64,
    /// How long after they happened it sees things, by who tells them.
    delays: HashMap<u8, f64>,
    allowance: f64,
    refused: f64,
    warned: bool,
    focus: Option<[f64; 3]>,
}

struct Joining {
    address: Address,
    salt: u64,
    cookie: u64,
    since: f64,
    tried: f64,
}

struct Host {
    address: Address,
    link: Link,
    reach: Reach,
    fast: Vec<Writer>,
    ready: bool,
    /// Differences between the host's time and ours, less how long packets take.
    clocks: VecDeque<f64>,
    offset: Option<f64>,
}

enum Role {
    Host {
        guests: Vec<Guest>,
        banned: Vec<Address>,
        secret: RandomState,
    },
    Joining(Joining),
    Guest(Box<Host>),
}

/// What the game should know about.
#[derive(Debug, PartialEq)]
pub enum Happening {
    Started,
    Stopped(String),
    Joined(u8),
    Left {
        player: u8,
        reason: String,
    },
    Spawned(Id),
    /// The object is gone from the session, but the game still knows its entity.
    Despawned {
        id: Id,
        hidden: bool,
    },
    Owned {
        id: Id,
        before: u8,
    },
    /// `here` says that this computer changed it.
    Field {
        id: Id,
        index: usize,
        before: Val,
        here: bool,
    },
    State {
        key: String,
        before: Val,
    },
    Data {
        player: u8,
        key: String,
        before: Val,
    },
    /// `time` is when a guest sent it, on the clock of the game.
    Message {
        name: Name,
        from: u8,
        to_host: bool,
        value: Val,
        time: f64,
    },
    Asked {
        from: u8,
        number: u32,
        name: String,
        value: Val,
        time: f64,
    },
    Answered {
        number: u32,
        good: bool,
        value: Val,
    },
    Scene(String),
    /// The host put an entity of ours somewhere else.
    Placed {
        id: Id,
        pose: Pose,
    },
    /// Where a predicted entity of ours was after an input, says the host.
    Checked {
        id: Id,
        done: u32,
        pose: Pose,
    },
    Character {
        player: u8,
    },
    Warning(String),
}

/// Fast messages have only the hash of their name.
#[derive(Debug, PartialEq, Clone)]
pub enum Name {
    Text(String),
    Hash(u32),
}

pub fn hash_name(name: &str) -> u32 {
    name.bytes().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    })
}

/// An open game in the local network.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub address: Address,
    pub code: String,
    pub title: String,
    pub players: usize,
    pub most: usize,
    pub password: bool,
}

pub struct Session {
    pub settings: Settings,
    role: Role,
    pub me: u8,
    pub players: BTreeMap<u8, Player>,
    pub objects: BTreeMap<Id, Object>,
    pub state: BTreeMap<String, Val>,
    pub scene: Option<String>,
    pub tick: u32,
    pub delays: HashMap<u8, Delay>,
    /// The time of the game that is on the screen here.
    pub clock: f64,
    /// Whose message the game handles now, and when it was sent.
    pub acting: Option<(u8, f64)>,
    pub happened: VecDeque<Happening>,
    next_object: Id,
    began: f64,
    sends: u32,
    pub asking: u32,
    stopped: bool,
    pinged: f64,
    ranged: f64,
    maintained: f64,
}

mod message {
    pub const WELCOME: u64 = 0;
    pub const PLAYER: u64 = 1;
    pub const LEFT: u64 = 2;
    pub const STATE: u64 = 3;
    pub const SPAWN: u64 = 4;
    pub const DESPAWN: u64 = 5;
    pub const OWNER: u64 = 6;
    pub const EVENT: u64 = 7;
    pub const ANSWER: u64 = 8;
    pub const SCENE: u64 = 9;
    pub const DATA: u64 = 10;
    pub const READY: u64 = 11;
    pub const PINGS: u64 = 12;
    pub const CHARACTER: u64 = 13;
    pub const PLACE: u64 = 14;
    pub const ASK: u64 = 15;
    pub const FIELD: u64 = 16;
}

/// Milliseconds of the game's clock.
fn write_time(out: &mut Writer, time: f64) {
    out.uint((time.max(0.0) * 1000.0) as u64);
}
fn read_time(from: &mut Reader) -> Option<f64> {
    Some(from.uint()? as f64 / 1000.0)
}

fn say(kind: u64) -> Writer {
    let mut out = Writer::new();
    out.bits(kind, 5);
    out
}

fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// Proves that someone knows the password without telling it to everyone
/// who listens.
fn proof(password: &str, cookie: u64) -> u64 {
    #[allow(deprecated)]
    let mut hasher = std::hash::SipHasher::new_with_keys(cookie, 0x6e65_6f6c_6f76_6521);
    password.hash(&mut hasher);
    hasher.finish()
}

/// Four to six letters that nobody mistakes for others.
pub fn new_code() -> String {
    const LETTERS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut number = random();
    (0..6)
        .map(|_| {
            let letter = LETTERS[(number % 32) as usize] as char;
            number /= 32;
            letter
        })
        .collect()
}

impl Session {
    fn new(settings: Settings, role: Role, now: f64) -> Self {
        Self {
            settings,
            role,
            me: 0,
            players: BTreeMap::new(),
            objects: BTreeMap::new(),
            state: BTreeMap::new(),
            scene: None,
            tick: 0,
            delays: HashMap::new(),
            clock: 0.0,
            acting: None,
            happened: VecDeque::new(),
            next_object: 1,
            began: now,
            sends: 0,
            asking: 0,
            stopped: false,
            pinged: now,
            ranged: now,
            maintained: now,
        }
    }
    pub fn host(settings: Settings, steam: u64, now: f64) -> Self {
        let dedicated = settings.dedicated;
        let role = Role::Host {
            guests: Vec::new(),
            banned: Vec::new(),
            secret: RandomState::new(),
        };
        let mut session = Self::new(settings, role, now);
        session.happened.push_back(Happening::Started);
        if !dedicated {
            session.me = 1;
            let name = session.settings.name.clone();
            session.add_player(1, name, steam, true);
        }
        session
    }
    pub fn join(settings: Settings, address: Address, now: f64) -> Self {
        let joining = Joining {
            address,
            salt: random(),
            cookie: 0,
            since: now,
            tried: f64::NEG_INFINITY,
        };
        Self::new(settings, Role::Joining(joining), now)
    }
    fn add_player(&mut self, id: u8, name: String, steam: u64, host: bool) {
        let player = Player {
            id,
            name,
            steam,
            host,
            ping: 0.0,
            data: BTreeMap::new(),
            character: None,
        };
        self.players.insert(id, player);
        self.happened.push_back(Happening::Joined(id));
    }

    pub fn is_host(&self) -> bool {
        matches!(self.role, Role::Host { .. })
    }
    /// Whether everything that the host had is here.
    pub fn is_ready(&self) -> bool {
        match &self.role {
            Role::Host { .. } => true,
            Role::Joining(_) => false,
            Role::Guest(host) => host.ready,
        }
    }
    pub fn is_stopped(&self) -> bool {
        self.stopped
    }
    /// Seconds since the host began, the same on all computers.
    pub fn time(&self, now: f64) -> f64 {
        match &self.role {
            Role::Guest(host) => host.offset.map_or(0.0, |offset| now + offset),
            _ => now - self.began,
        }
    }
    /// The number that a tick has at this time.
    pub fn tick_at(&self, now: f64) -> u32 {
        (self.time(now).max(0.0) * RATE) as u32
    }
    /// The moment that is on the screen for things told by a player, or by the host (0).
    pub fn view(&self, author: u8, now: f64) -> f64 {
        self.time(now) - self.delays.get(&author).map_or(0.1, Delay::get)
    }
    /// Whether this computer decides where something is.
    pub fn is_mine(&self, object: &Object) -> bool {
        match object.author() {
            0 => self.is_host(),
            owner => owner == self.me,
        }
    }

    fn stop(&mut self, reason: &str) {
        if !self.stopped {
            self.stopped = true;
            self.happened
                .push_back(Happening::Stopped(reason.to_owned()));
        }
    }
    /// Says goodbye. The session is over then.
    pub fn leave(&mut self, wire: &mut dyn Wire, now: f64) {
        let goodbye = |tag: u32, reason: &str| {
            let mut out = Writer::new();
            out.raw(MAGIC);
            out.bits(u64::from(BYE), 8);
            out.bits(u64::from(tag), 32);
            out.text(reason);
            out.finish()
        };
        // Three times, as nobody can answer.
        for _ in 0..3 {
            match &self.role {
                Role::Host { guests, .. } => {
                    for guest in guests {
                        wire.send(
                            guest.address,
                            &goodbye(guest.link.tag, "the host left"),
                            now,
                        );
                    }
                }
                Role::Guest(host) => wire.send(host.address, &goodbye(host.link.tag, ""), now),
                Role::Joining(_) => {}
            }
        }
        self.stop("");
    }

    // ---- receiving ------------------------------------------------------------

    /// Takes everything that arrived.
    pub fn receive(&mut self, wire: &mut dyn Wire, now: f64) {
        // Not endless, in case someone sends faster than this can read.
        for _ in 0..4096 {
            if self.stopped {
                break;
            }
            let Some((address, bytes)) = wire.receive(now) else {
                break;
            };
            if bytes.first() == Some(&DATA) {
                self.data(wire, address, &bytes, now);
            } else if let Some(rest) = bytes.strip_prefix(MAGIC) {
                self.greeting(wire, address, rest, now);
            }
        }
        self.maintain(wire, now);
    }

    fn greeting(&mut self, wire: &mut dyn Wire, address: Address, bytes: &[u8], now: f64) {
        let mut from = Reader::new(bytes);
        let Some(kind) = from.bits(8) else { return };
        // Damaged packets are dropped here.
        let _ = match kind as u8 {
            HELLO => self.hello(wire, address, &mut from, now),
            CHALLENGE | ACCEPT | REFUSE => self.reply(wire, address, kind as u8, &mut from, now),
            BYE => self.bye(address, &mut from),
            LOOK => self.look(wire, address, &mut from, now),
            _ => None,
        };
    }

    fn hello(
        &mut self,
        wire: &mut dyn Wire,
        address: Address,
        from: &mut Reader,
        now: f64,
    ) -> Option<()> {
        let protocol = from.uint()?;
        let salt = from.bits(64)?;
        let cookie = from.bits(64)?;
        let game = from.text()?;
        let version = from.text()?;
        let name = from.text()?;
        let password = from.bits(64)?;
        let refuse = |wire: &mut dyn Wire, reason: &str| {
            let mut out = Writer::new();
            out.raw(MAGIC);
            out.bits(u64::from(REFUSE), 8);
            out.bits(salt, 64);
            out.text(reason);
            wire.send(address, &out.finish(), now);
        };
        let accept = |wire: &mut dyn Wire, tag: u32| {
            let mut out = Writer::new();
            out.raw(MAGIC);
            out.bits(u64::from(ACCEPT), 8);
            out.bits(salt, 64);
            out.bits(u64::from(tag), 32);
            wire.send(address, &out.finish(), now);
        };
        let Role::Host {
            guests,
            banned,
            secret,
        } = &mut self.role
        else {
            return None;
        };
        if let Some(index) = guests.iter().position(|guest| guest.address == address) {
            if guests[index].salt == salt {
                accept(wire, guests[index].link.tag);
                return None;
            }
            // The same computer again, after a crash.
            self.drop_guest(index, "connection lost");
            return None;
        }
        if banned.contains(&address) {
            refuse(wire, "you can't join this game");
            return None;
        }
        if protocol != u64::from(PROTOCOL) {
            refuse(
                wire,
                "the host has another version of the multiplayer package",
            );
            return None;
        }
        if game != self.settings.game {
            refuse(wire, "that is another game");
            return None;
        }
        if version != self.settings.version {
            refuse(wire, "the host has another version of the game");
            return None;
        }
        // Nothing is kept for an address until it has shown that it gets our answers.
        let right = secret.hash_one((address, salt)) | 1;
        if cookie != right {
            let mut out = Writer::new();
            out.raw(MAGIC);
            out.bits(u64::from(CHALLENGE), 8);
            out.bits(salt, 64);
            out.bits(right, 64);
            wire.send(address, &out.finish(), now);
            return None;
        }
        if password != proof(&self.settings.password, cookie) {
            let empty = password == proof("", cookie);
            refuse(
                wire,
                if empty {
                    "this game needs a password"
                } else {
                    "wrong password"
                },
            );
            return None;
        }
        if self.players.len() >= self.settings.most_players {
            refuse(wire, "the game is full");
            return None;
        }
        let id = (2..=u8::MAX).find(|id| !self.players.contains_key(id))?;
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = if name.trim().is_empty() {
            format!("Player {id}")
        } else {
            name
        };
        let steam = if let Address::Steam(steam) = address {
            steam
        } else {
            0
        };
        let tag = random() as u32;
        let mut link = Link::new(tag, now, self.settings.fastest);
        accept(wire, tag);

        // Everything that was before.
        let mut out = say(message::WELCOME);
        out.bits(u64::from(id), 8);
        out.uint(u64::from(self.settings.every));
        out.uint(self.settings.most_players as u64);
        out.f64(self.settings.precision);
        out.text(&self.settings.code);
        out.bit(self.scene.is_some());
        out.text(self.scene.as_deref().unwrap_or(""));
        link.send(&out.finish());
        for player in self.players.values() {
            link.send(&player_message(player));
            for (key, value) in &player.data {
                link.send(&data_message(player.id, key, value));
            }
        }
        for (key, value) in &self.state {
            link.send(&state_message(key, value));
        }
        guests.push(Guest {
            address,
            salt,
            player: id,
            link,
            reach: Reach::default(),
            fast: Vec::new(),
            time: 0.0,
            delays: HashMap::new(),
            allowance: self.settings.messages,
            refused: 0.0,
            warned: false,
            focus: None,
        });
        self.add_player(id, name, steam, false);
        self.tell(&player_message(&self.players[&id]), None);
        self.update_ranges();
        let characters: Vec<_> = self
            .players
            .values()
            .filter_map(|p| Some((p.id, p.character?)))
            .collect();
        let Role::Host { guests, .. } = &mut self.role else {
            return None;
        };
        let link = &mut guests.last_mut()?.link;
        for (player, character) in characters {
            link.send(&character_message(player, Some(character)));
        }
        Some(())
    }

    /// Tells a new guest that it has everything. Until then, the game may still
    /// make what belongs to it.
    pub fn welcome(&mut self, player: u8) {
        if player != self.me {
            self.tell(&say(message::READY).finish(), Some(player));
        }
    }

    fn reply(
        &mut self,
        wire: &mut dyn Wire,
        address: Address,
        kind: u8,
        from: &mut Reader,
        now: f64,
    ) -> Option<()> {
        let Role::Joining(joining) = &mut self.role else {
            return None;
        };
        if joining.address != address || from.bits(64)? != joining.salt {
            return None;
        }
        match kind {
            CHALLENGE => {
                joining.cookie = from.bits(64)?;
                joining.tried = now;
                self.greet(wire, now);
            }
            REFUSE => {
                let reason = from.text()?;
                self.stop(&reason);
            }
            _ => {
                let tag = from.bits(32)? as u32;
                self.role = Role::Guest(Box::new(Host {
                    address,
                    link: Link::new(tag, now, self.settings.fastest),
                    reach: Reach::default(),
                    fast: Vec::new(),
                    ready: false,
                    clocks: VecDeque::new(),
                    offset: None,
                }));
            }
        }
        Some(())
    }
    fn greet(&self, wire: &mut dyn Wire, now: f64) {
        let Role::Joining(joining) = &self.role else {
            return;
        };
        let mut out = Writer::new();
        out.raw(MAGIC);
        out.bits(u64::from(HELLO), 8);
        out.uint(u64::from(PROTOCOL));
        out.bits(joining.salt, 64);
        out.bits(joining.cookie, 64);
        out.text(&self.settings.game);
        out.text(&self.settings.version);
        out.text(&self.settings.name);
        out.bits(proof(&self.settings.password, joining.cookie), 64);
        wire.send(joining.address, &out.finish(), now);
    }
    fn bye(&mut self, address: Address, from: &mut Reader) -> Option<()> {
        let tag = from.bits(32)? as u32;
        let reason = from.text()?;
        match &self.role {
            Role::Host { guests, .. } => {
                let index = guests
                    .iter()
                    .position(|g| g.address == address && g.link.tag == tag)?;
                self.drop_guest(index, "left");
            }
            Role::Guest(host) if host.address == address && host.link.tag == tag => {
                self.stop(if reason.is_empty() {
                    "the host left"
                } else {
                    &reason
                });
            }
            _ => {}
        }
        Some(())
    }
    /// Someone looks for games in the network.
    fn look(
        &mut self,
        wire: &mut dyn Wire,
        address: Address,
        from: &mut Reader,
        now: f64,
    ) -> Option<()> {
        let game = from.text()?;
        let version = from.text()?;
        let code = from.text()?;
        let asked = !code.is_empty() && code == self.settings.code;
        let full = self.players.len() >= self.settings.most_players;
        if !self.is_host()
            || game != self.settings.game
            || version != self.settings.version
            || (!asked && (!code.is_empty() || self.settings.hidden || full))
        {
            return None;
        }
        let mut out = Writer::new();
        out.raw(MAGIC);
        out.bits(u64::from(HERE), 8);
        out.text(&self.settings.code);
        out.text(&self.settings.title);
        out.uint(self.players.len() as u64);
        out.uint(self.settings.most_players as u64);
        out.bit(!self.settings.password.is_empty());
        wire.send(address, &out.finish(), now);
        Some(())
    }

    fn data(&mut self, wire: &mut dyn Wire, address: Address, bytes: &[u8], now: f64) {
        let mut from = Reader::new(bytes);
        let _ = from.bits(8);
        let Some(tag) = from.bits(32) else { return };
        let time_now = self.time(now);
        match &mut self.role {
            Role::Host { guests, .. } => {
                let Some(index) = guests
                    .iter()
                    .position(|g| g.address == address && u64::from(g.link.tag) == tag)
                else {
                    return;
                };
                let guest = &mut guests[index];
                let Some(header) = guest.link.open(&mut from, now, bytes.len()) else {
                    return;
                };
                guest.link.acknowledge(&header, now);
                guest.reach.settle(&mut guest.link);
                let time = header.time.clamp(time_now - PAST, time_now + 0.05);
                guest.time = guest.time.max(time);
                if self.guest_sections(index, &mut from, time, now).is_none() {
                    self.kick_at(wire, index, "sent something that makes no sense", now);
                }
            }
            Role::Guest(host) if host.address == address && u64::from(host.link.tag) == tag => {
                let Some(header) = host.link.open(&mut from, now, bytes.len()) else {
                    return;
                };
                host.link.acknowledge(&header, now);
                host.reach.settle(&mut host.link);
                // The packet that took the shortest tells the time best.
                host.clocks.push_back(header.time - now);
                if host.clocks.len() > 64 {
                    host.clocks.pop_front();
                }
                let best = host
                    .clocks
                    .iter()
                    .copied()
                    .fold(f64::NEG_INFINITY, f64::max);
                let target = best + host.link.rtt / 2.0;
                host.offset = Some(match host.offset {
                    Some(offset) if (target - offset).abs() < 0.25 && host.ready => {
                        offset + (target - offset).clamp(-0.001, 0.001)
                    }
                    _ => target,
                });
                if !host.ready {
                    // The first guess may have been ahead.
                    self.tick = self.tick.min(self.tick_at(now));
                }
                if self.host_sections(&mut from, now).is_none() {
                    self.stop("the connection is damaged");
                }
            }
            _ => {}
        }
    }

    fn guest_sections(
        &mut self,
        index: usize,
        from: &mut Reader,
        time: f64,
        now: f64,
    ) -> Option<()> {
        let time_now = self.time(now);
        loop {
            let Role::Host { guests, .. } = &mut self.role else {
                return Some(());
            };
            let Some(guest) = guests.get_mut(index) else {
                return Some(());
            };
            let player = guest.player;
            match from.bits(3)? {
                link::END => return Some(()),
                link::RELIABLE => {
                    for bytes in guest.link.take_piece(from)? {
                        self.from_guest(index, &bytes)?;
                    }
                }
                link::FAST => {
                    let hash = from.bits(32)? as u32;
                    let time = read_time(from)?;
                    let value = without_strangers(Val::read(from)?);
                    if self.may_speak(index) {
                        self.happened.push_back(Happening::Message {
                            name: Name::Hash(hash),
                            from: player,
                            to_host: true,
                            value,
                            time,
                        });
                    }
                }
                link::VIEW => {
                    for _ in 0..from.uint()?.min(256) {
                        let author = from.bits(8)? as u8;
                        let delay = from.bits(12)? as f64 / 4000.0;
                        guest.delays.insert(author, delay);
                    }
                }
                link::INPUTS => self.take_inputs(player, from)?,
                link::OBJECTS => {
                    let (tick, records) = read_records(from)?;
                    for record in records {
                        let Role::Host { guests, .. } = &self.role else {
                            return Some(());
                        };
                        let link = &guests[index].link;
                        let Some(object) = self.objects.get_mut(&record.id) else {
                            continue;
                        };
                        if object.author() != player {
                            continue;
                        }
                        let Some((grid, jump)) = object.resolve(&record, tick) else {
                            continue;
                        };
                        for (field, value) in record.fields {
                            if !may_take(object, field, tick, link) {
                                continue;
                            }
                            take_field(
                                object,
                                field,
                                without_strangers(value),
                                tick,
                                self.tick + 1,
                                &mut self.happened,
                            );
                        }
                        if object.placing && jump != object.jump {
                            continue;
                        }
                        object.placing = false;
                        let at = (end_of(tick) - record.age).clamp(time - 2.0, time + 0.02);
                        let pose = from_grid(&grid, self.settings.precision);
                        if object.fastest > 0.0 && tick > object.heard {
                            let old = from_grid(&object.grid, self.settings.precision);
                            let way = (0..3)
                                .map(|i| (pose[i] - old[i]).powi(2))
                                .sum::<f64>()
                                .sqrt();
                            // A little more than allowed, for uneven frames.
                            let time = (at - object.at).max(0.0);
                            object.credit = (object.credit + time).min(0.5);
                            object.credit -= way / (object.fastest * 1.15);
                            if object.credit < -0.1 && jump == object.jump {
                                object.credit = 0.0;
                                object.heard = tick;
                                self.place(record.id, &old);
                                continue;
                            }
                        }
                        let since = record
                            .began
                            .map(|began| at - f64::from(tick.saturating_sub(began)) / RATE);
                        let shown = self.view_of(record.id, now);
                        let object = self.objects.get_mut(&record.id)?;
                        object.track.push(
                            Sample {
                                at,
                                pose,
                                jump,
                                moving: record.moving,
                            },
                            since,
                        );
                        self.delays
                            .entry(player)
                            .or_default()
                            .arrived(time_now - at, f64::from(self.settings.every) / RATE);
                        self.mend(record.id, shown, now);
                        let object = self.objects.get_mut(&record.id)?;
                        if tick > object.heard {
                            object.heard = tick;
                            if record.moving && !object.moving {
                                object.since = self.tick.saturating_sub(self.settings.every);
                            }
                            object.grid = grid;
                            object.jump = jump;
                            object.moving = record.moving;
                            object.at = at;
                            object.touched = self.tick + 1;
                        }
                    }
                }
                _ => return None,
            }
        }
    }

    /// Where something is on the screen now, if that is a guess that new
    /// information can prove wrong.
    fn view_of(&self, id: Id, now: f64) -> Option<Pose> {
        let object = self.objects.get(&id)?;
        let (mut pose, guess) = object.track.at(self.view(object.author(), now))?;
        object.glide.apply(&mut pose);
        (guess || object.glide.is_active()).then_some(pose)
    }
    fn mend(&mut self, id: Id, shown: Option<Pose>, now: f64) {
        let Some(shown) = shown else { return };
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let view = self.view(object.author(), now);
        let farthest = self.settings.precision * 512.0 * 400.0;
        if let Some(object) = self.objects.get_mut(&id) {
            if let Some((pose, _)) = object.track.at(view) {
                object.glide.add(&shown, &pose, farthest);
            }
        }
    }

    fn may_speak(&mut self, index: usize) -> bool {
        let Role::Host { guests, .. } = &mut self.role else {
            return false;
        };
        let guest = &mut guests[index];
        if guest.allowance >= 1.0 {
            guest.allowance -= 1.0;
            return true;
        }
        guest.refused += 1.0;
        if !guest.warned {
            guest.warned = true;
            let name = self
                .players
                .get(&guest.player)
                .map_or("", |player| &player.name);
            self.happened.push_back(Happening::Warning(format!(
                "{name} sends more than {} messages a second; the rest is dropped",
                self.settings.messages
            )));
        }
        false
    }

    fn take_inputs(&mut self, player: u8, from: &mut Reader) -> Option<()> {
        let id = Id::try_from(from.uint()?).ok()?;
        let first = u32::try_from(from.uint()?).ok()?;
        let count = from.uint()?;
        if count > INPUTS_AHEAD as u64 {
            return None;
        }
        let mut value = Val::Nil;
        let mut inputs = Vec::new();
        for step in 0..count as u32 {
            if !from.bit()? {
                value = without_strangers(Val::read(from)?);
            }
            inputs.push((first.checked_add(step)?, value.clone()));
        }
        let Some(object) = self.objects.get_mut(&id) else {
            return Some(());
        };
        if object.owner != player || object.mode != Mode::Predicted {
            return Some(());
        }
        for (number, value) in inputs {
            let newest = object
                .inputs
                .back()
                .map_or(object.done, |(number, _)| *number);
            if number > newest && object.inputs.len() < 2 * INPUTS_AHEAD {
                object.inputs.push_back((number, value));
            }
        }
        Some(())
    }

    /// The inputs of a guest that the host should do in this tick.
    pub fn next_inputs(&mut self, id: Id) -> Vec<(u32, Val)> {
        let Some(object) = self.objects.get_mut(&id) else {
            return Vec::new();
        };
        // Nobody moves faster than time goes by, but what was late may catch up.
        object.credit = (object.credit + 1.0).min(24.0);
        if object.hungry && object.inputs.len() < 2 {
            return Vec::new();
        }
        object.hungry = false;
        let wanted = match object.inputs.len() {
            0..=5 => 1,
            6..=12 => 2,
            _ => 4,
        };
        let mut inputs = Vec::new();
        while inputs.len() < wanted && object.credit >= 1.0 {
            let Some((number, value)) = object.inputs.pop_front() else {
                object.hungry = true;
                break;
            };
            object.credit -= 1.0;
            object.done = number;
            object.touched = self.tick;
            object.last_input = value.clone();
            inputs.push((number, value));
        }
        inputs
    }

    fn from_guest(&mut self, index: usize, bytes: &[u8]) -> Option<()> {
        let Role::Host { guests, .. } = &self.role else {
            return Some(());
        };
        let player = guests[index].player;
        let mut from = Reader::new(bytes);
        match from.bits(5)? {
            message::EVENT => {
                let name = from.text()?;
                let time = read_time(&mut from)?;
                let value = without_strangers(Val::read(&mut from)?);
                if self.may_speak(index) {
                    let name = Name::Text(name);
                    self.happened.push_back(Happening::Message {
                        name,
                        from: player,
                        to_host: true,
                        value,
                        time,
                    });
                }
            }
            message::ASK => {
                let number = u32::try_from(from.uint()?).ok()?;
                let name = from.text()?;
                let time = read_time(&mut from)?;
                let value = without_strangers(Val::read(&mut from)?);
                if self.may_speak(index) {
                    let from = player;
                    self.happened.push_back(Happening::Asked {
                        from,
                        number,
                        name,
                        value,
                        time,
                    });
                } else {
                    let slow = Val::Text("too many messages".into());
                    self.answer(player, number, false, &slow);
                }
            }
            message::FIELD => {
                let (id, field, tick, value) = read_field(&mut from)?;
                let mine = self.tick;
                let Some(object) = self.objects.get_mut(&id) else {
                    return Some(());
                };
                let Role::Host { guests, .. } = &self.role else {
                    return Some(());
                };
                if object.author() == player
                    && may_take(object, field, tick, &guests[index].link)
                    && take_field(
                        object,
                        field,
                        without_strangers(value),
                        tick,
                        mine + 1,
                        &mut self.happened,
                    )
                {
                    self.tell_field(id, field);
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn host_sections(&mut self, from: &mut Reader, now: f64) -> Option<()> {
        loop {
            let Role::Guest(host) = &mut self.role else {
                return Some(());
            };
            match from.bits(3)? {
                link::END => return Some(()),
                link::RELIABLE => {
                    for bytes in host.link.take_piece(from)? {
                        self.from_host(&bytes, now)?;
                    }
                }
                link::FAST => {
                    let hash = from.bits(32)? as u32;
                    let value = Val::read(from)?;
                    if self.is_ready() {
                        self.happened.push_back(Happening::Message {
                            name: Name::Hash(hash),
                            from: 0,
                            to_host: false,
                            value,
                            time: 0.0,
                        });
                    }
                }
                link::OBJECTS => {
                    let (tick, records) = read_records(from)?;
                    for record in records {
                        self.record(record, tick, now);
                    }
                }
                _ => return None,
            }
        }
    }

    fn record(&mut self, record: crate::objects::Record, tick: u32, now: f64) -> Option<()> {
        let every = f64::from(self.settings.every) / RATE;
        let id = record.id;
        let precision = self.settings.precision;
        let object = self.objects.get_mut(&id)?;
        let (grid, jump) = object.resolve(&record, tick)?;
        let newest = tick > object.heard;
        object.heard = object.heard.max(tick);
        for (field, value) in record.fields {
            take_field(object, field, value, tick, self.tick, &mut self.happened);
        }
        let author = object.author();
        if author != 0 && author == self.me {
            return Some(());
        }
        let pose = from_grid(&grid, precision);
        if object.mode == Mode::Predicted && object.owner == self.me {
            if let Some(done) = record.done.filter(|_| newest) {
                object.grid = grid;
                object.done = done;
                while object
                    .inputs
                    .front()
                    .is_some_and(|(number, _)| *number <= done)
                {
                    object.inputs.pop_front();
                }
                if object.jump != jump {
                    object.jump = jump;
                    self.happened.push_back(Happening::Placed { id, pose });
                } else {
                    self.happened
                        .push_back(Happening::Checked { id, done, pose });
                }
            }
            return Some(());
        }
        let at = end_of(tick) - record.age;
        let since = record
            .began
            .map(|began| at - f64::from(tick.saturating_sub(began)) / RATE);
        let shown = self.view_of(id, now);
        let late = self.time(now) - at;
        let object = self.objects.get_mut(&id)?;
        object.track.push(
            Sample {
                at,
                pose,
                jump,
                moving: record.moving,
            },
            since,
        );
        if newest {
            let jumped = object.jump != jump;
            object.grid = grid;
            object.jump = jump;
            object.moving = record.moving;
            if jumped {
                object.glide.clear();
            }
        }
        // Only movement comes regularly.
        if record.moving {
            self.delays.entry(author).or_default().arrived(late, every);
        }
        self.mend(id, shown, now);
        Some(())
    }

    fn from_host(&mut self, bytes: &[u8], now: f64) -> Option<()> {
        let mut from = Reader::new(bytes);
        let from = &mut from;
        match from.bits(5)? {
            message::WELCOME => {
                self.me = from.bits(8)? as u8;
                self.settings.every = u32::try_from(from.uint()?).ok()?.clamp(1, 60);
                self.settings.most_players = from.uint()? as usize;
                self.settings.precision = from.f64()?;
                if !(1.0e-9..1.0e9).contains(&self.settings.precision) {
                    return None;
                }
                self.settings.code = from.text()?;
                let has_scene = from.bit()?;
                let scene = from.text()?;
                if has_scene {
                    self.scene = Some(scene.clone());
                    self.happened.push_back(Happening::Scene(scene));
                }
            }
            message::PLAYER => {
                let id = from.bits(8)? as u8;
                let name = from.text()?;
                let steam = from.bits(64)?;
                let host = from.bit()?;
                if !self.players.contains_key(&id) {
                    self.add_player(id, name, steam, host);
                }
            }
            message::LEFT => {
                let player = from.bits(8)? as u8;
                let reason = from.text()?;
                self.happened.push_back(Happening::Left { player, reason });
            }
            message::STATE => {
                let key = from.text()?;
                let value = Val::read(from)?;
                let before = self.put_state(&key, value);
                self.happened.push_back(Happening::State { key, before });
            }
            message::DATA => {
                let player = from.bits(8)? as u8;
                let key = from.text()?;
                let value = Val::read(from)?;
                let entry = self.players.get_mut(&player)?;
                let before = if value == Val::Nil {
                    entry.data.remove(&key)
                } else {
                    entry.data.insert(key.clone(), value)
                };
                let before = before.unwrap_or_default();
                self.happened.push_back(Happening::Data {
                    player,
                    key,
                    before,
                });
            }
            message::SPAWN => {
                let time = self.time(now);
                let object = Object::read_spawn(from, self.settings.precision, time)?;
                let id = object.id;
                self.objects.insert(id, object);
                self.follow(id);
                self.happened.push_back(Happening::Spawned(id));
            }
            message::DESPAWN => {
                let id = Id::try_from(from.uint()?).ok()?;
                let hidden = from.bit()?;
                self.objects.remove(&id)?;
                if let Role::Guest(host) = &mut self.role {
                    host.reach.remove(id);
                }
                self.happened.push_back(Happening::Despawned { id, hidden });
            }
            message::OWNER => {
                let id = Id::try_from(from.uint()?).ok()?;
                let owner = from.bits(8)? as u8;
                let object = self.objects.get_mut(&id)?;
                let before = std::mem::replace(&mut object.owner, owner);
                object.inputs.clear();
                self.follow(id);
                self.happened.push_back(Happening::Owned { id, before });
            }
            message::EVENT => {
                let name = Name::Text(from.text()?);
                let value = Val::read(from)?;
                self.happened.push_back(Happening::Message {
                    name,
                    from: 0,
                    to_host: false,
                    value,
                    time: 0.0,
                });
            }
            message::ANSWER => {
                let number = u32::try_from(from.uint()?).ok()?;
                let good = from.bit()?;
                let value = Val::read(from)?;
                self.happened.push_back(Happening::Answered {
                    number,
                    good,
                    value,
                });
            }
            message::SCENE => {
                let scene = from.text()?;
                self.scene = Some(scene.clone());
                self.happened.push_back(Happening::Scene(scene));
            }
            message::READY => {
                if let Role::Guest(host) = &mut self.role {
                    host.ready = true;
                }
                self.happened.push_back(Happening::Started);
            }
            message::PINGS => {
                for _ in 0..from.uint()?.min(256) {
                    let id = from.bits(8)? as u8;
                    let ping = from.uint()? as f64 / 1000.0;
                    if let Some(player) = self.players.get_mut(&id) {
                        player.ping = ping;
                    }
                }
            }
            message::CHARACTER => {
                let player = from.bits(8)? as u8;
                let has = from.bit()?;
                let id = Id::try_from(from.uint()?).ok()?;
                self.players.get_mut(&player)?.character = has.then_some(id);
                self.happened.push_back(Happening::Character { player });
            }
            message::FIELD => {
                let (id, field, tick, value) = read_field(from)?;
                let mine = self.tick;
                let Some(object) = self.objects.get_mut(&id) else {
                    return Some(());
                };
                take_field(object, field, value, tick, mine, &mut self.happened);
                if object.author() == self.me {
                    // The host has it already.
                    object.fields.get_mut(field)?.changed = 0;
                }
            }
            message::PLACE => {
                let id = Id::try_from(from.uint()?).ok()?;
                let jump = from.bits(8)? as u8;
                let mut pose = [0.0; 7];
                for part in &mut pose {
                    *part = from.f64()?;
                }
                let Some(object) = self.objects.get_mut(&id) else {
                    return Some(());
                };
                object.jump = jump;
                object.touched = self.tick;
                self.happened.push_back(Happening::Placed { id, pose });
            }
            _ => return None,
        }
        Some(())
    }

    /// Has a guest tell the host about an entity, if it is the guest's.
    fn follow(&mut self, id: Id) {
        let me = self.me;
        let Role::Guest(host) = &mut self.role else {
            return;
        };
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        if object.author() == me {
            host.reach.add(id, 0, None);
        } else {
            host.reach.remove(id);
        }
    }

    // ---- regular work ---------------------------------------------------------

    fn maintain(&mut self, wire: &mut dyn Wire, now: f64) {
        if self.stopped {
            return;
        }
        let messages = self.settings.messages;
        let passed = messages * (now - std::mem::replace(&mut self.maintained, now)).max(0.0);
        match &mut self.role {
            Role::Joining(joining) => {
                if now - joining.since > PATIENCE {
                    self.stop("the host does not answer");
                } else if now - joining.tried > 0.3 {
                    joining.tried = now;
                    self.greet(wire, now);
                }
            }
            Role::Guest(host) => {
                host.link.maintain(now);
                host.reach.settle(&mut host.link);
                if now - host.link.heard > SILENCE {
                    self.stop("the connection to the host was lost");
                }
            }
            Role::Host { guests, .. } => {
                for guest in guests.iter_mut() {
                    guest.link.maintain(now);
                    guest.reach.settle(&mut guest.link);
                    guest.allowance = (guest.allowance + passed).min(messages * 2.0);
                    guest.refused = (guest.refused - passed).max(0.0);
                }
                let bad = guests.iter().position(|guest| {
                    now - guest.link.heard > SILENCE
                        || guest.link.backlog() > MOST_BACKLOG
                        || guest.refused > messages * 10.0
                });
                if let Some(index) = bad {
                    let silent = now - guests[index].link.heard > SILENCE;
                    if silent {
                        self.drop_guest(index, "connection lost");
                    } else {
                        self.kick_at(wire, index, "sent too much", now);
                    }
                }
                if now - self.pinged > 1.0 {
                    self.pinged = now;
                    self.tell_pings();
                }
                if now - self.ranged > 0.25 {
                    self.ranged = now;
                    self.update_ranges();
                }
            }
        }
    }
    fn tell_pings(&mut self) {
        let Role::Host { guests, .. } = &self.role else {
            return;
        };
        let pings: Vec<(u8, f64)> = guests.iter().map(|g| (g.player, g.link.rtt)).collect();
        if pings.is_empty() {
            return;
        }
        let mut out = say(message::PINGS);
        out.uint(pings.len() as u64);
        for (id, ping) in &pings {
            out.bits(u64::from(*id), 8);
            out.uint((ping * 1000.0) as u64);
            if let Some(player) = self.players.get_mut(id) {
                player.ping = *ping;
            }
        }
        self.tell(&out.finish(), None);
    }

    /// Moves the clocks of what is on the screen. Call it once a frame.
    pub fn advance(&mut self, dt: f64) {
        for delay in self.delays.values_mut() {
            delay.advance(dt);
        }
        for object in self.objects.values_mut() {
            object.glide.advance(dt);
        }
    }

    /// Whether packets go out in this tick.
    pub fn sends_now(&self) -> bool {
        self.tick % self.settings.every == 0
    }

    /// Sends what is new. Call it after a tick in which `sends_now` is true.
    pub fn send(&mut self, wire: &mut dyn Wire, now: f64) {
        self.sends += 1;
        let time = self.time(now);
        let tick = self.tick;
        match &mut self.role {
            Role::Joining(_) => {}
            Role::Host { guests, .. } => {
                for guest in guests {
                    let player = guest.player;
                    let focus = guest.focus.or_else(|| {
                        let character = self.players.get(&player)?.character?;
                        let object = self.objects.get(&character)?;
                        let pose = from_grid(&object.grid, self.settings.precision);
                        Some([pose[0], pose[1], pose[2]])
                    });
                    let importance = |object: &Object| {
                        if object.author() == player {
                            return None;
                        }
                        if object.owner == player {
                            return Some(100.0);
                        }
                        // Near things matter most.
                        let Some(focus) = focus else { return Some(1.0) };
                        let pose = from_grid(&object.grid, self.settings.precision);
                        let away = (0..3)
                            .map(|i| (pose[i] - focus[i]).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        let unit = self.settings.precision * 512.0 * 500.0;
                        Some(0.2 + 4.0 / (1.0 + away / unit))
                    };
                    let mut list: VecDeque<Id> =
                        guest.reach.urgent(&self.objects, importance, player).into();
                    while guest.link.may_send(now)
                        && (guest.link.must_speak(now)
                            || !list.is_empty()
                            || !guest.fast.is_empty())
                    {
                        let mut packet = guest.link.start(DATA, now, time);
                        guest.link.add_pieces(&mut packet);
                        add_fast(&mut packet, &mut guest.fast);
                        let before = list.len();
                        let token =
                            guest
                                .reach
                                .write(&mut packet, &self.objects, &mut list, tick, player);
                        let nothing = Link::is_empty(&packet) && before > 0;
                        let bytes = guest.link.finish(packet, now, token);
                        wire.send(guest.address, &bytes, now);
                        if nothing {
                            break; // A record that fits no packet.
                        }
                    }
                    guest.fast.clear();
                }
            }
            Role::Guest(host) => {
                let me = self.me;
                let importance = |object: &Object| (object.author() == me).then_some(1.0);
                let mut list: VecDeque<Id> =
                    host.reach.urgent(&self.objects, importance, me).into();
                let mut inputs: Vec<Id> = self
                    .objects
                    .values()
                    .filter(|object| {
                        object.mode == Mode::Predicted
                            && object.owner == me
                            && !object.inputs.is_empty()
                    })
                    .map(|object| object.id)
                    .collect();
                let mut views = self.sends % 8 == 0 && !self.delays.is_empty();
                while host.link.may_send(now)
                    && (host.link.must_speak(now)
                        || views
                        || !list.is_empty()
                        || !inputs.is_empty()
                        || !host.fast.is_empty())
                {
                    let mut packet = host.link.start(DATA, now, time);
                    for id in std::mem::take(&mut inputs) {
                        write_inputs(&mut packet, &self.objects[&id]);
                    }
                    if std::mem::take(&mut views) {
                        packet.section(link::VIEW);
                        packet.out.uint(self.delays.len() as u64);
                        for (author, delay) in &self.delays {
                            packet.out.bits(u64::from(*author), 8);
                            packet
                                .out
                                .bits((delay.get() * 4000.0).min(4095.0) as u64, 12);
                        }
                    }
                    add_fast(&mut packet, &mut host.fast);
                    host.link.add_pieces(&mut packet);
                    let before = list.len();
                    let token = host
                        .reach
                        .write(&mut packet, &self.objects, &mut list, tick, me);
                    let nothing = Link::is_empty(&packet) && before > 0;
                    let bytes = host.link.finish(packet, now, token);
                    wire.send(host.address, &bytes, now);
                    if nothing {
                        break;
                    }
                }
                host.fast.clear();
            }
        }
    }

    // ---- what the game does ---------------------------------------------------

    /// Sends a message to all guests, or to one player.
    fn tell(&mut self, bytes: &[u8], only: Option<u8>) {
        let Role::Host { guests, .. } = &mut self.role else {
            return;
        };
        for guest in guests {
            if only.is_none_or(|player| player == guest.player) {
                guest.link.send(bytes);
            }
        }
    }

    /// From the host to players (`to`, or everyone but `except`), or from a guest to the host.
    pub fn message(
        &mut self,
        name: &str,
        value: &Val,
        to: Option<u8>,
        except: Option<u8>,
        fast: bool,
    ) {
        let mut out = say(message::EVENT);
        out.text(name);
        let mut short = Writer::new();
        short.bits(u64::from(hash_name(name)), 32);
        if !self.is_host() {
            write_time(&mut out, self.clock);
            write_time(&mut short, self.clock);
        }
        value.write(&mut out);
        value.write(&mut short);
        // What doesn't fit a packet can't be fast.
        let fast = fast && short.bit_len() < 7000;
        let bytes = out.finish();
        match &mut self.role {
            Role::Joining(_) => {}
            Role::Guest(host) => {
                if fast {
                    host.fast.push(short);
                } else {
                    host.link.send(&bytes);
                }
            }
            Role::Host { guests, .. } => {
                for guest in guests {
                    if to.is_none_or(|to| to == guest.player) && except != Some(guest.player) {
                        if fast {
                            guest.fast.push(short.clone());
                        } else {
                            guest.link.send(&bytes);
                        }
                    }
                }
            }
        }
    }
    pub fn ask(&mut self, name: &str, value: Val) -> u32 {
        self.asking += 1;
        let number = self.asking;
        let me = self.me;
        match &mut self.role {
            Role::Guest(host) => {
                let mut out = say(message::ASK);
                out.uint(u64::from(number));
                out.text(name);
                write_time(&mut out, self.clock);
                value.write(&mut out);
                host.link.send(&out.finish());
            }
            _ => self.happened.push_back(Happening::Asked {
                from: me,
                number,
                name: name.to_owned(),
                value,
                time: 0.0,
            }),
        }
        number
    }
    pub fn answer(&mut self, player: u8, number: u32, good: bool, value: &Val) {
        if player == self.me {
            self.happened.push_back(Happening::Answered {
                number,
                good,
                value: value.clone(),
            });
            return;
        }
        let mut out = say(message::ANSWER);
        out.uint(u64::from(number));
        out.bit(good);
        value.write(&mut out);
        self.tell(&out.finish(), Some(player));
    }

    fn put_state(&mut self, key: &str, value: Val) -> Val {
        if value == Val::Nil {
            self.state.remove(key).unwrap_or_default()
        } else {
            self.state.insert(key.to_owned(), value).unwrap_or_default()
        }
    }
    pub fn set_state(&mut self, key: &str, value: Val) {
        if self.state.get(key).unwrap_or(&Val::Nil) == &value {
            return;
        }
        self.tell(&state_message(key, &value), None);
        let before = self.put_state(key, value);
        self.happened.push_back(Happening::State {
            key: key.to_owned(),
            before,
        });
    }
    pub fn set_data(&mut self, player: u8, key: &str, value: Val) {
        let Some(entry) = self.players.get_mut(&player) else {
            return;
        };
        if entry.data.get(key).unwrap_or(&Val::Nil) == &value {
            return;
        }
        let before = if value == Val::Nil {
            entry.data.remove(key)
        } else {
            entry.data.insert(key.to_owned(), value.clone())
        };
        self.tell(&data_message(player, key, &value), None);
        let before = before.unwrap_or_default();
        self.happened.push_back(Happening::Data {
            player,
            key: key.to_owned(),
            before,
        });
    }
    pub fn set_character(&mut self, player: u8, id: Option<Id>) {
        let Some(entry) = self.players.get_mut(&player) else {
            return;
        };
        entry.character = id;
        self.tell(&character_message(player, id), None);
        self.happened.push_back(Happening::Character { player });
    }
    pub fn set_scene(&mut self, path: &str) {
        self.scene = Some(path.to_owned());
        let mut out = say(message::SCENE);
        out.text(path);
        self.tell(&out.finish(), None);
    }
    /// What a player looks at, for `range`. None is its character.
    pub fn set_focus(&mut self, player: u8, at: Option<[f64; 3]>) {
        if let Role::Host { guests, .. } = &mut self.role {
            for guest in guests.iter_mut().filter(|guest| guest.player == player) {
                guest.focus = at;
            }
        }
    }

    pub fn new_id(&mut self) -> Id {
        self.next_object += 1;
        self.next_object - 1
    }
    /// Adds an object of the host. Everyone who should see it gets it.
    #[cfg(test)]
    pub fn spawn(&mut self, object: Object) {
        let id = object.id;
        self.objects.insert(id, object);
        self.update_object_range(id);
    }
    pub fn despawn(&mut self, id: Id) {
        if self.objects.remove(&id).is_none() {
            return;
        }
        let bytes = despawn_message(id, false);
        let Role::Host { guests, .. } = &mut self.role else {
            return;
        };
        for guest in guests {
            if guest.reach.seen.contains_key(&id) {
                guest.reach.remove(id);
                guest.link.send(&bytes);
            }
        }
        let holders: Vec<u8> = self
            .players
            .values()
            .filter(|player| player.character == Some(id))
            .map(|player| player.id)
            .collect();
        for player in holders {
            self.set_character(player, None);
        }
    }
    pub fn set_owner(&mut self, id: Id, owner: u8) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        if object.owner == owner {
            return;
        }
        let before = std::mem::replace(&mut object.owner, owner);
        object.forget();
        object.touched = self.tick + 1;
        let mut out = say(message::OWNER);
        out.uint(u64::from(id));
        out.bits(u64::from(owner), 8);
        let bytes = out.finish();
        let mut create = false;
        if let Role::Host { guests, .. } = &mut self.role {
            for guest in guests {
                if guest.reach.seen.contains_key(&id) {
                    guest.link.send(&bytes);
                    if guest.player == owner || guest.player == before {
                        guest.reach.renew(id);
                    }
                } else if guest.player == owner {
                    create = true;
                }
            }
        }
        if create {
            self.update_object_range(id);
        }
        self.happened.push_back(Happening::Owned { id, before });
    }
    /// Puts something somewhere at once. The host may do it with everything.
    pub fn place(&mut self, id: Id, pose: &Pose) {
        let precision = self.settings.precision;
        let tick = self.tick;
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        object.jump = object.jump.wrapping_add(1);
        object.glide.clear();
        let author = object.author();
        object.grid = crate::motion::to_grid(pose, precision);
        object.touched = tick + 1;
        object.track.clear();
        object.at = end_of(tick);
        object.moving = false;
        object.track.push(
            Sample {
                at: object.at,
                pose: *pose,
                jump: object.jump,
                moving: false,
            },
            None,
        );
        if author != 0 && author != self.me {
            object.placing = true;
            let mut out = say(message::PLACE);
            out.uint(u64::from(id));
            out.bits(u64::from(object.jump), 8);
            for part in pose {
                out.f64(*part);
            }
            self.tell(&out.finish(), Some(author));
        }
    }

    /// The author of an entity gives one of its fields another value, or the
    /// host does, which has the last word.
    pub fn set_field(&mut self, id: Id, field: usize, value: Val) {
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        let before = object.fields[field].value.clone();
        if !object.set_field(field, value, self.tick) {
            return;
        }
        self.happened.push_back(Happening::Field {
            id,
            index: field,
            before,
            here: true,
        });
        let author = object.author();
        if let Role::Host { guests, .. } = &mut self.role {
            if let Some(guest) = guests.iter_mut().find(|guest| guest.player == author) {
                let message = field_message(object, field, self.tick);
                object.fields[field].waiting = Some(guest.link.send(&message));
            }
        }
        if object.fields[field].long {
            self.tell_field(id, field);
        }
    }
    /// Sends the value of a field that is too long for records.
    fn tell_field(&mut self, id: Id, field: usize) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        if !object.fields[field].long {
            return;
        }
        let bytes = field_message(object, field, self.tick);
        let private = object.fields[field].private;
        match &mut self.role {
            Role::Joining(_) => {}
            Role::Guest(host) => {
                host.link.send(&bytes);
            }
            Role::Host { guests, .. } => {
                for guest in guests {
                    if guest.reach.seen.contains_key(&id)
                        && guest.player != object.author()
                        && (!private || guest.player == object.owner)
                    {
                        guest.link.send(&bytes);
                    }
                }
            }
        }
    }

    fn update_ranges(&mut self) {
        let ids: Vec<Id> = self.objects.keys().copied().collect();
        for id in ids {
            self.update_object_range(id);
        }
    }
    /// Creates or removes an object at guests, as it comes near or goes away.
    pub fn update_object_range(&mut self, id: Id) {
        let precision = self.settings.precision;
        let tick = self.tick;
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let pose = from_grid(&object.grid, precision);
        let Role::Host { guests, .. } = &mut self.role else {
            return;
        };
        let mut bytes = None;
        for guest in guests {
            let has = guest.reach.seen.contains_key(&id);
            let near = object.range <= 0.0
                || guest
                    .focus
                    .or_else(|| {
                        let character = self.players.get(&guest.player)?.character?;
                        let at = from_grid(&self.objects.get(&character)?.grid, precision);
                        Some([at[0], at[1], at[2]])
                    })
                    .is_none_or(|focus| {
                        let away = (0..3)
                            .map(|i| (pose[i] - focus[i]).powi(2))
                            .sum::<f64>()
                            .sqrt();
                        // Not in and out again at the edge.
                        away <= object.range * if has { 1.15 } else { 1.0 }
                    });
            let allowed = object
                .only
                .as_ref()
                .is_none_or(|only| only.contains(&guest.player));
            let wanted = object.owner == guest.player || (near && allowed);
            if wanted && !has {
                let bytes = bytes.get_or_insert_with(|| {
                    let mut out = say(message::SPAWN);
                    object.write_spawn(&mut out);
                    out.finish()
                });
                let creating = guest.link.send(bytes);
                guest.reach.add(id, tick, Some(creating));
            } else if !wanted && has {
                guest.reach.remove(id);
                guest.link.send(&despawn_message(id, true));
            }
        }
    }

    pub fn kick(&mut self, wire: &mut dyn Wire, player: u8, reason: &str, ban: bool, now: f64) {
        let Role::Host { guests, banned, .. } = &mut self.role else {
            return;
        };
        let Some(index) = guests.iter().position(|guest| guest.player == player) else {
            return;
        };
        if ban {
            // Another port is still the same computer, but localhost is everyone.
            banned.push(guests[index].address);
        }
        self.kick_at(wire, index, reason, now);
    }
    fn kick_at(&mut self, wire: &mut dyn Wire, index: usize, reason: &str, now: f64) {
        let Role::Host { guests, .. } = &self.role else {
            return;
        };
        let mut out = Writer::new();
        out.raw(MAGIC);
        out.bits(u64::from(BYE), 8);
        out.bits(u64::from(guests[index].link.tag), 32);
        out.text(if reason.is_empty() {
            "you were removed from the game"
        } else {
            reason
        });
        let bytes = out.finish();
        for _ in 0..3 {
            wire.send(guests[index].address, &bytes, now);
        }
        self.drop_guest(index, if reason.is_empty() { "removed" } else { reason });
    }
    fn drop_guest(&mut self, index: usize, reason: &str) {
        let Role::Host { guests, .. } = &mut self.role else {
            return;
        };
        let guest = guests.remove(index);
        let player = guest.player;
        let mut out = say(message::LEFT);
        out.bits(u64::from(player), 8);
        out.text(reason);
        self.tell(&out.finish(), None);
        self.happened.push_back(Happening::Left {
            player,
            reason: reason.to_owned(),
        });
    }
    /// The game knows that a player left; until then its data is still there.
    pub fn forget_player(&mut self, player: u8) {
        self.players.remove(&player);
        self.delays.remove(&player);
    }

    /// The moment that a player saw when it sent what the host handles now, or
    /// else its newest packet.
    pub fn seen_by(&self, player: u8, author: u8, now: f64) -> Option<f64> {
        let Role::Host { guests, .. } = &self.role else {
            return None;
        };
        let guest = guests.iter().find(|guest| guest.player == player)?;
        let newest = self.time(now);
        let time = match self.acting {
            Some((acting, time)) if acting == player => time.clamp(newest - PAST, newest),
            _ => guest.time,
        };
        Some(time - guest.delays.get(&author).copied().unwrap_or(0.1).min(PAST))
    }
    pub fn links(&self) -> Vec<(u8, &Link)> {
        match &self.role {
            Role::Host { guests, .. } => guests.iter().map(|g| (g.player, &g.link)).collect(),
            Role::Guest(host) => vec![(0, &host.link)],
            Role::Joining(_) => Vec::new(),
        }
    }
}

fn field_message(object: &Object, field: usize, tick: u32) -> Vec<u8> {
    let mut out = say(message::FIELD);
    out.uint(u64::from(object.id));
    out.uint(field as u64);
    out.uint(u64::from(tick));
    object.fields[field].value.write(&mut out);
    out.finish()
}
/// Whether the host takes a value from an owner. It doesn't while the owner may
/// not know yet that the host has changed it.
fn may_take(object: &mut Object, field: usize, tick: u32, link: &Link) -> bool {
    let Some(field) = object.fields.get_mut(field) else {
        return false;
    };
    if field
        .waiting
        .is_some_and(|message| !link.is_through(message))
    {
        field.heard = field.heard.max(tick);
        return false;
    }
    field.waiting = None;
    true
}
fn read_field(from: &mut Reader) -> Option<(Id, usize, u32, Val)> {
    Some((
        Id::try_from(from.uint()?).ok()?,
        from.uint()? as usize,
        u32::try_from(from.uint()?).ok()?,
        Val::read(from)?,
    ))
}
/// Takes a value from the author of an entity, unless a newer one is here.
fn take_field(
    object: &mut Object,
    index: usize,
    value: Val,
    from: u32,
    tick: u32,
    happened: &mut VecDeque<Happening>,
) -> bool {
    let id = object.id;
    let Some(field) = object.fields.get_mut(index) else {
        return false;
    };
    if from < field.heard {
        return false;
    }
    field.heard = from;
    let before = field.value.clone();
    if field.smooth {
        let shown = field.from.map(|(shown, _)| shown).or(before.as_f64());
        field.from = shown.map(|shown| (shown, 0.0));
    }
    if !object.set_field(index, value, tick) {
        return false;
    }
    happened.push_back(Happening::Field {
        id,
        index,
        before,
        here: false,
    });
    true
}

fn player_message(player: &Player) -> Vec<u8> {
    let mut out = say(message::PLAYER);
    out.bits(u64::from(player.id), 8);
    out.text(&player.name);
    out.bits(player.steam, 64);
    out.bit(player.host);
    out.finish()
}
fn data_message(player: u8, key: &str, value: &Val) -> Vec<u8> {
    let mut out = say(message::DATA);
    out.bits(u64::from(player), 8);
    out.text(key);
    value.write(&mut out);
    out.finish()
}
fn state_message(key: &str, value: &Val) -> Vec<u8> {
    let mut out = say(message::STATE);
    out.text(key);
    value.write(&mut out);
    out.finish()
}
fn despawn_message(id: Id, hidden: bool) -> Vec<u8> {
    let mut out = say(message::DESPAWN);
    out.uint(u64::from(id));
    out.bit(hidden);
    out.finish()
}
fn character_message(player: u8, id: Option<Id>) -> Vec<u8> {
    let mut out = say(message::CHARACTER);
    out.bits(u64::from(player), 8);
    out.bit(id.is_some());
    out.uint(u64::from(id.unwrap_or(0)));
    out.finish()
}

/// Numbers that are no numbers would spread through every calculation of the host.
fn without_strangers(value: Val) -> Val {
    match value {
        Val::Num(number) if !number.is_finite() => Val::Int(0),
        Val::List(items) => Val::List(items.into_iter().map(without_strangers).collect()),
        Val::Map(pairs) => Val::Map(
            pairs
                .into_iter()
                .map(|(key, value)| (key, without_strangers(value)))
                .collect(),
        ),
        other => other,
    }
}

fn add_fast(packet: &mut Packet, fast: &mut Vec<Writer>) {
    let mut kept = Vec::new();
    for message in fast.drain(..) {
        if packet.room() >= message.bit_len() + 3 {
            packet.section(link::FAST);
            packet.out.append(&message);
        } else {
            kept.push(message);
        }
    }
    *fast = kept;
}

fn write_inputs(packet: &mut Packet, object: &Object) {
    let mut count = object.inputs.len().min(INPUTS_AHEAD);
    loop {
        let start = object.inputs.len() - count;
        let mut out = Writer::new();
        out.uint(u64::from(object.id));
        out.uint(u64::from(object.inputs[start].0));
        out.uint(count as u64);
        let mut last: Option<&Val> = None;
        for (_, value) in object.inputs.iter().skip(start) {
            let same = last.unwrap_or(&Val::Nil) == value;
            out.bit(same);
            if !same {
                value.write(&mut out);
            }
            last = Some(value);
        }
        // Newer inputs matter more than old ones, which the host may have.
        if out.bit_len() + 3 <= packet.room().min(4000) || count == 1 {
            if out.bit_len() + 3 <= packet.room() {
                packet.section(link::INPUTS);
                packet.out.append(&out);
            }
            return;
        }
        count /= 2;
    }
}

/// The question that finds games in the local network.
pub fn look_message(settings: &Settings, code: &str) -> Vec<u8> {
    let mut out = Writer::new();
    out.raw(MAGIC);
    out.bits(u64::from(LOOK), 8);
    out.text(&settings.game);
    out.text(&settings.version);
    out.text(code);
    out.finish()
}
pub fn read_found(address: Address, bytes: &[u8]) -> Option<Found> {
    let mut from = Reader::new(bytes.strip_prefix(MAGIC)?);
    if from.bits(8)? != u64::from(HERE) {
        return None;
    }
    Some(Found {
        address,
        code: from.text()?,
        title: from.text()?,
        players: from.uint()? as usize,
        most: from.uint()? as usize,
        password: from.bit()?,
    })
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
