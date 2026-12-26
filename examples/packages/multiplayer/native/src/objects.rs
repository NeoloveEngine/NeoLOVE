//! Networked entities, and how their changes are written into packets.
//!
//! The sender remembers for every receiver what is known to have arrived. A
//! record holds only what differs from that, so a lost packet needs no repair:
//! the next record contains what it said.
use crate::bits::{Reader, Writer};
use crate::link::{Link, Packet, OBJECTS};
use crate::motion::{from_grid, to_grid, Glide, Grid, Pose, Sample, Track, CHANNELS};
use crate::value::Val;
use std::collections::{BTreeMap, HashMap, VecDeque};

pub type Id = u32;
/// Ticks in a second, on every computer.
pub const RATE: f64 = 60.0;
/// Baselines older than this many ticks are not used.
const REACH: u32 = 120;
/// How many records of an object a receiver can look back at.
const MEMORY: usize = 128;
pub const MOST_FIELDS: usize = 32;
/// Bits of a value that still goes into records. Even with all fields of this
/// size, a record fits a packet.
const LONG: usize = 200;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Whoever owns it moves it, and everyone else sees that.
    Owner,
    /// Only the host moves it.
    Host,
    /// The owner sends what it wants, both do it, and the host is right.
    Predicted,
}

pub struct Field {
    pub name: String,
    pub value: Val,
    pub changed: u32,
    /// The tick at its author that the value is from.
    pub heard: u32,
    /// Too long for every packet, so it goes as a message.
    pub long: bool,
    /// Numbers that glide between two values.
    pub smooth: bool,
    /// Only the owner of a predicted entity needs it.
    pub private: bool,
    /// The host changed it, and waits until its owner knows (the message).
    pub waiting: Option<u16>,
    pub from: Option<(f64, f64)>,
}

pub struct Object {
    pub id: Id,
    /// The prefab, or the name of an entity that all scenes have.
    pub kind: String,
    pub shared: bool,
    pub owner: u8,
    pub mode: Mode,
    pub range: f64,
    pub only: Option<Vec<u8>>,
    pub extra: Val,
    pub fields: Vec<Field>,
    pub grid: Grid,
    pub jump: u8,
    pub moving: bool,
    /// The tick after which it began to move.
    pub since: u32,
    pub touched: u32,
    /// The time that its place belongs to.
    pub at: f64,
    pub track: Track,
    pub glide: Glide,
    pub guessing: bool,
    /// Records from the other side, to work out later ones.
    known: VecDeque<(u32, Grid, u8)>,
    pub heard: u32,
    /// Inputs of the owner: at the host those to do, at the owner those that
    /// the host may not have.
    pub inputs: VecDeque<(u32, Val)>,
    /// The last input that the host has done.
    pub done: u32,
    pub credit: f64,
    /// The host stops its owner from being faster. 0 is no limit.
    pub fastest: f64,
    pub hungry: bool,
    pub last_input: Val,
    /// The host moved it, and waits for its owner to notice.
    pub placing: bool,
}

impl Object {
    pub fn new(id: Id, kind: &str, shared: bool, owner: u8, mode: Mode) -> Self {
        Self {
            id,
            kind: kind.to_owned(),
            shared,
            owner,
            mode,
            range: 0.0,
            only: None,
            extra: Val::Nil,
            fields: Vec::new(),
            grid: [0; CHANNELS],
            jump: 0,
            moving: false,
            since: 0,
            touched: 0,
            at: 0.0,
            track: Track::default(),
            glide: Glide::default(),
            guessing: false,
            known: VecDeque::new(),
            heard: 0,
            inputs: VecDeque::new(),
            done: 0,
            credit: 0.0,
            fastest: 0.0,
            hungry: true,
            last_input: Val::Nil,
            placing: false,
        }
    }
    /// Whose computer decides where it is. 0 is the host.
    pub fn author(&self) -> u8 {
        if self.mode == Mode::Owner {
            self.owner
        } else {
            0
        }
    }
    pub fn add_field(&mut self, name: &str, smooth: bool, private: bool) {
        if self.fields.len() < MOST_FIELDS && !self.fields.iter().any(|field| field.name == name) {
            self.fields.push(Field {
                name: name.to_owned(),
                value: Val::Nil,
                changed: 0,
                heard: 0,
                long: false,
                smooth,
                private,
                waiting: None,
                from: None,
            });
        }
    }
    /// This computer says where it is now. `every` is the ticks between sends.
    pub fn place(&mut self, pose: &Pose, tick: u32, every: u32, time: f64, precision: f64) {
        let grid = to_grid(pose, precision);
        let moved = grid != self.grid;
        if moved && !self.moving {
            self.since = tick.saturating_sub(every);
        }
        if moved || self.moving {
            self.touched = tick;
            let since = (moved && !self.moving).then(|| time - (tick - self.since) as f64 / RATE);
            self.track.push(
                Sample {
                    at: time,
                    pose: *pose,
                    jump: self.jump,
                    moving: moved,
                },
                since,
            );
        } else if self.track.is_empty() {
            self.track.push(
                Sample {
                    at: time,
                    pose: *pose,
                    jump: self.jump,
                    moving: false,
                },
                None,
            );
        }
        self.grid = grid;
        self.moving = moved;
        self.at = time;
    }
    pub fn set_field(&mut self, index: usize, value: Val, tick: u32) -> bool {
        let field = &mut self.fields[index];
        if field.value == value {
            return false;
        }
        field.long = match &value {
            Val::Text(_) | Val::Bytes(_) | Val::List(_) | Val::Map(_) => {
                let mut out = Writer::new();
                value.write(&mut out);
                out.bit_len() > LONG
            }
            _ => false,
        };
        field.value = value;
        field.changed = tick;
        true
    }

    pub fn write_spawn(&self, out: &mut Writer) {
        out.uint(u64::from(self.id));
        out.text(&self.kind);
        out.bit(self.shared);
        out.bits(u64::from(self.owner), 8);
        out.bits(self.mode as u64, 2);
        self.extra.write(out);
        out.uint(self.fields.len() as u64);
        for field in &self.fields {
            out.text(&field.name);
            out.bit(field.smooth);
            out.bit(field.private);
            field.value.write(out);
        }
        for part in self.grid {
            out.int(part);
        }
        out.bits(u64::from(self.jump), 8);
        out.uint(u64::from(self.done));
    }
    pub fn read_spawn(from: &mut Reader, precision: f64, time: f64) -> Option<Self> {
        let id = Id::try_from(from.uint()?).ok()?;
        let kind = from.text()?;
        let shared = from.bit()?;
        let owner = from.bits(8)? as u8;
        let mode = match from.bits(2)? {
            0 => Mode::Owner,
            1 => Mode::Host,
            2 => Mode::Predicted,
            _ => return None,
        };
        let mut object = Self::new(id, &kind, shared, owner, mode);
        object.extra = Val::read(from)?;
        let count = from.uint()? as usize;
        if count > MOST_FIELDS {
            return None;
        }
        for _ in 0..count {
            let name = from.text()?;
            let (smooth, private) = (from.bit()?, from.bit()?);
            object.add_field(&name, smooth, private);
            object.fields.last_mut()?.value = Val::read(from)?;
        }
        if object.fields.len() != count {
            return None;
        }
        for part in &mut object.grid {
            *part = from.int()?;
        }
        object.jump = from.bits(8)? as u8;
        object.done = u32::try_from(from.uint()?).ok()?;
        object.at = time;
        let pose = from_grid(&object.grid, precision);
        object.track.push(
            Sample {
                at: time,
                pose,
                jump: object.jump,
                moving: false,
            },
            None,
        );
        Some(object)
    }
    fn remember(&mut self, tick: u32, grid: Grid, jump: u8) {
        self.known.push_back((tick, grid, jump));
        if self.known.len() > MEMORY {
            self.known.pop_front();
        }
    }
    /// Everything about the other side starts anew, as when the owner changes.
    pub fn forget(&mut self) {
        self.known.clear();
        self.heard = 0;
        for field in &mut self.fields {
            field.heard = 0;
            field.waiting = None;
        }
        self.inputs.clear();
        self.hungry = true;
        self.placing = false;
    }
}

/// How long before the end of a tick something was, in quarters of a millisecond.
fn age(tick: u32, at: f64) -> u64 {
    ((end_of(tick) - at) * 4000.0).round().clamp(0.0, 8000.0) as u64
}
/// The time when a tick is over. What is sent in it happened before.
pub fn end_of(tick: u32) -> f64 {
    (f64::from(tick) + 1.0) / RATE
}

/// What a receiver has of an object.
pub struct Seen {
    /// The message that creates it, until that has arrived.
    pub creating: Option<u16>,
    sent: u32,
    arrived: u32,
    base: Option<(u32, Grid, u8)>,
    weight: f64,
}

struct Carried {
    id: Id,
    tick: u32,
    before: u32,
    grid: Grid,
    jump: u8,
    counts: bool,
}

/// What a receiver has of the whole world.
#[derive(Default)]
pub struct Reach {
    pub seen: HashMap<Id, Seen>,
    packets: HashMap<u64, Vec<Carried>>,
    next: u64,
}

impl Reach {
    pub fn add(&mut self, id: Id, tick: u32, creating: Option<u16>) {
        self.seen.insert(
            id,
            Seen {
                creating,
                sent: tick,
                arrived: tick,
                base: None,
                weight: 1.0,
            },
        );
    }
    /// Forgets what the receiver has, but not that it has the object.
    pub fn renew(&mut self, id: Id) {
        if let Some(seen) = self.seen.get_mut(&id) {
            *seen = Seen {
                creating: seen.creating,
                sent: 0,
                arrived: 0,
                base: None,
                weight: 1.0,
            };
        }
    }
    pub fn remove(&mut self, id: Id) {
        self.seen.remove(&id);
    }
    /// Learns which packets arrived.
    pub fn settle(&mut self, link: &mut Link) {
        for (token, arrived) in std::mem::take(&mut link.fates) {
            for carried in self.packets.remove(&token).unwrap_or_default() {
                let Some(seen) = self.seen.get_mut(&carried.id) else {
                    continue;
                };
                // What came before the object itself was of no use.
                if !arrived || !carried.counts {
                    seen.sent = seen.sent.min(carried.before);
                } else if carried.tick >= seen.arrived {
                    seen.arrived = carried.tick;
                    if seen.base.is_none_or(|(tick, ..)| tick < carried.tick) {
                        seen.base = Some((carried.tick, carried.grid, carried.jump));
                    }
                }
            }
        }
        for seen in self.seen.values_mut() {
            if seen
                .creating
                .is_some_and(|message| link.is_through(message))
            {
                seen.creating = None;
            }
        }
    }

    /// The objects with news, the most urgent first. `importance` is None for
    /// those that this side doesn't tell about.
    pub fn urgent(
        &mut self,
        objects: &BTreeMap<Id, Object>,
        importance: impl Fn(&Object) -> Option<f64>,
        owner: u8,
    ) -> Vec<Id> {
        let mut list = Vec::new();
        for (id, seen) in &mut self.seen {
            let Some(object) = objects.get(id) else {
                continue;
            };
            let Some(importance) = importance(object) else {
                continue;
            };
            let news = object.touched > seen.sent
                || object.fields.iter().any(|field| {
                    field.changed > seen.sent
                        && !field.long
                        && (!field.private || object.owner == owner)
                });
            if news {
                seen.weight += importance;
                list.push((seen.weight, *id));
            }
        }
        list.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        list.into_iter().map(|(_, id)| id).collect()
    }

    /// Puts as many records into a packet as fit, and removes them from the list.
    pub fn write(
        &mut self,
        packet: &mut Packet,
        objects: &BTreeMap<Id, Object>,
        list: &mut VecDeque<Id>,
        tick: u32,
        owner: u8,
    ) -> u64 {
        self.next += 1;
        let token = self.next;
        if list.is_empty() || packet.room() < 200 {
            return token;
        }
        let mut carried = Vec::new();
        let mut last = 0i64;
        let mut started = false;
        let mut usual = 0;
        let mut record = Writer::new();
        let mut kept = VecDeque::new();
        while let Some(id) = list.pop_front() {
            let (Some(object), Some(seen)) = (objects.get(&id), self.seen.get_mut(&id)) else {
                continue;
            };
            if !started {
                usual = age(tick, object.at);
            }
            record.clear();
            record.int(i64::from(id) - last);
            write_record(&mut record, object, seen, tick, usual, owner);
            let start = if started { 0 } else { 3 + 34 + 18 };
            if packet.room() < record.bit_len() + start + 2 {
                kept.push_back(id);
                // Something smaller may still fit, but don't look forever.
                if kept.len() > 4 {
                    break;
                }
                continue;
            }
            if !started {
                started = true;
                packet.section(OBJECTS);
                packet.out.uint(u64::from(tick));
                packet.out.uint(usual);
            }
            packet.out.bit(true);
            packet.out.append(&record);
            last = i64::from(id);
            carried.push(Carried {
                id,
                tick,
                before: seen.sent,
                grid: object.grid,
                jump: object.jump,
                counts: seen.creating.is_none(),
            });
            seen.sent = tick;
            seen.weight = 0.0;
        }
        if started {
            packet.out.bit(false);
        }
        kept.extend(list.drain(..));
        *list = kept;
        self.packets.insert(token, carried);
        token
    }
}

fn write_record(out: &mut Writer, object: &Object, seen: &Seen, tick: u32, usual: u64, owner: u8) {
    // Movements of other players' entities are passed on with their own time.
    let age = age(tick, object.at);
    out.bit(age != usual);
    if age != usual {
        out.uint(age);
    }
    let base = seen
        .base
        .filter(|(at, ..)| seen.creating.is_none() && tick - at <= REACH);
    out.bit(base.is_some());
    if let Some((at, ..)) = base {
        out.bits(u64::from(tick - at), 7);
    }
    let (_, grid, jump) = base.unwrap_or((0, [0; CHANNELS], 0));
    let mask = (0..CHANNELS).fold(0, |mask, i| {
        mask | u64::from(object.grid[i] != grid[i]) << i
    });
    out.bits(mask, CHANNELS as u32);
    for i in 0..CHANNELS {
        if mask >> i & 1 == 1 {
            out.int(object.grid[i].wrapping_sub(grid[i]));
        }
    }
    out.bit(object.jump != jump);
    if object.jump != jump {
        out.bits(u64::from(object.jump), 8);
    }
    out.bit(object.moving);
    if object.moving {
        let began = tick.saturating_sub(object.since);
        out.bit(began < 16);
        if began < 16 {
            out.bits(u64::from(began), 4);
        }
    }
    let inputs = object.mode == Mode::Predicted && object.owner == owner;
    out.bit(inputs);
    if inputs {
        out.uint(u64::from(object.done));
    }
    let fields = object
        .fields
        .iter()
        .enumerate()
        .fold(0u64, |mask, (i, field)| {
            let wanted = field.changed > seen.arrived
                && !field.long
                && (!field.private || object.owner == owner);
            mask | u64::from(wanted) << i
        });
    out.bit(fields != 0);
    if fields != 0 {
        out.uint(fields);
        for (i, field) in object.fields.iter().enumerate() {
            if fields >> i & 1 == 1 {
                field.value.write(out);
            }
        }
    }
}

/// A record as it arrives.
pub struct Record {
    pub id: Id,
    pub age: f64,
    base: Option<u32>,
    parts: [i64; CHANNELS],
    jump: Option<u8>,
    pub moving: bool,
    pub began: Option<u32>,
    pub done: Option<u32>,
    pub fields: Vec<(usize, Val)>,
}

/// Reads all records of a section. None if they are damaged.
pub fn read_records(from: &mut Reader) -> Option<(u32, Vec<Record>)> {
    let tick = u32::try_from(from.uint()?).ok()?;
    let usual = from.uint()?;
    let mut records = Vec::new();
    let mut last = 0i64;
    while from.bit()? {
        last = last.checked_add(from.int()?)?;
        let id = Id::try_from(last).ok()?;
        let age = if from.bit()? { from.uint()? } else { usual }.min(8000) as f64 / 4000.0;
        let base = if from.bit()? {
            Some(from.bits(7)? as u32)
        } else {
            None
        };
        let mask = from.bits(CHANNELS as u32)?;
        let mut parts = [0; CHANNELS];
        for (i, part) in parts.iter_mut().enumerate() {
            if mask >> i & 1 == 1 {
                *part = from.int()?;
            }
        }
        let jump = if from.bit()? {
            Some(from.bits(8)? as u8)
        } else {
            None
        };
        let moving = from.bit()?;
        let began = if moving && from.bit()? {
            Some(tick.saturating_sub(from.bits(4)? as u32))
        } else {
            None
        };
        let done = if from.bit()? {
            Some(u32::try_from(from.uint()?).ok()?)
        } else {
            None
        };
        let mut fields = Vec::new();
        if from.bit()? {
            let mask = from.uint()?;
            for i in 0..MOST_FIELDS {
                if mask >> i & 1 == 1 {
                    fields.push((i, Val::read(from)?));
                }
            }
        }
        records.push(Record {
            id,
            age,
            base,
            parts,
            jump,
            moving,
            began,
            done,
            fields,
        });
    }
    Some((tick, records))
}

impl Object {
    /// The place that a record tells. None if what it builds on is not here,
    /// which only happens for records that are very late.
    pub fn resolve(&mut self, record: &Record, tick: u32) -> Option<(Grid, u8)> {
        let (grid, jump) = match record.base {
            None => ([0; CHANNELS], 0),
            Some(back) => {
                let at = tick.checked_sub(back)?;
                let (_, grid, jump) = self.known.iter().rev().find(|(known, ..)| *known == at)?;
                (*grid, *jump)
            }
        };
        let grid = std::array::from_fn(|i| grid[i].wrapping_add(record.parts[i]));
        let jump = record.jump.unwrap_or(jump);
        self.remember(tick, grid, jump);
        Some((grid, jump))
    }
}
