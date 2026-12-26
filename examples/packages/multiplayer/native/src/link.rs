//! A connection over packets that can be lost, late, doubled or out of order.
//!
//! Every packet says which packets of the other side have arrived. From that come
//! the round trip time, the loss, how fast to send, and what to send again.
//! Messages that must arrive are cut into pieces, which arrive in order.
use crate::bits::{Reader, Writer};
use std::collections::{HashMap, VecDeque};

/// The most bytes in a packet. Steam and most networks take this in one piece.
pub const MTU: usize = 1150;
const HEADER_BITS: usize = 8 + 32 + 16 + 1 + 16 + 64 + 8 + 32;
const PIECE: usize = 900;
/// How many pieces may be on their way at once.
const WINDOW: u16 = 256;
/// The longest message.
pub const LONGEST: usize = 4 * 1024 * 1024;
const SLOWEST: f64 = 12_000.0;

pub const END: u64 = 0;
pub const RELIABLE: u64 = 1;
pub const FAST: u64 = 2;
pub const OBJECTS: u64 = 3;
pub const INPUTS: u64 = 4;
pub const VIEW: u64 = 5;

fn newer(a: u16, b: u16) -> bool {
    a != b && a.wrapping_sub(b) < 0x8000
}

struct Sent {
    seq: u16,
    at: f64,
    pieces: Vec<u16>,
    token: u64,
}

#[derive(PartialEq, Clone, Copy)]
enum Piece {
    Waiting,
    Sent,
    Arrived,
}

struct Outgoing {
    bytes: Vec<u8>,
    last: bool,
    state: Piece,
}

/// A packet that is being filled.
pub struct Packet {
    pub out: Writer,
    pieces: Vec<u16>,
    empty: bool,
}

impl Packet {
    pub fn room(&self) -> usize {
        // One section mark and the end mark stay free.
        (MTU * 8).saturating_sub(self.out.bit_len() + 6)
    }
    pub fn section(&mut self, kind: u64) {
        self.out.bits(kind, 3);
        self.empty = false;
    }
}

/// What a data packet starts with.
pub struct Header {
    pub time: f64,
    seq: u16,
    ack: Option<(u16, u64, f64)>,
}

pub struct Link {
    pub tag: u32,
    seq: u16,
    got: Option<u16>,
    got_bits: u64,
    got_at: f64,
    ack_due: bool,
    sent: VecDeque<Sent>,
    newest_ack: Option<u16>,
    queue: VecDeque<Outgoing>,
    first: u16,
    waiting: HashMap<u16, (bool, Vec<u8>)>,
    next: u16,
    partial: Vec<u8>,
    /// Packets that arrived (true) or got lost (false), by their token.
    pub fates: Vec<(u64, bool)>,
    pub rtt: f64,
    rtt_spread: f64,
    best_rtt: f64,
    pub loss: f64,
    rate: f64,
    fastest: f64,
    allowance: f64,
    refilled: f64,
    rate_at: f64,
    pub heard: f64,
    spoke: f64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub packets_in: u64,
    pub packets_out: u64,
}

impl Link {
    pub fn new(tag: u32, now: f64, fastest: f64) -> Self {
        Self {
            tag,
            seq: 0,
            got: None,
            got_bits: 0,
            got_at: now,
            ack_due: false,
            sent: VecDeque::new(),
            newest_ack: None,
            queue: VecDeque::new(),
            first: 0,
            waiting: HashMap::new(),
            next: 0,
            partial: Vec::new(),
            fates: Vec::new(),
            rtt: 0.1,
            rtt_spread: 0.05,
            best_rtt: f64::INFINITY,
            loss: 0.0,
            rate: (fastest / 2.0).max(SLOWEST),
            fastest: fastest.max(SLOWEST),
            allowance: 8.0 * MTU as f64,
            refilled: now,
            rate_at: now,
            heard: now,
            spoke: f64::NEG_INFINITY,
            bytes_in: 0,
            bytes_out: 0,
            packets_in: 0,
            packets_out: 0,
        }
    }

    /// Queues a message that arrives for sure, after all earlier ones. The number
    /// tells with `is_through` whether it did.
    pub fn send(&mut self, message: &[u8]) -> u16 {
        let count = message.len().div_ceil(PIECE).max(1);
        for index in 0..count {
            let part = &message[index * PIECE..message.len().min((index + 1) * PIECE)];
            self.queue.push_back(Outgoing {
                bytes: part.to_vec(),
                last: index + 1 == count,
                state: Piece::Waiting,
            });
        }
        self.first
            .wrapping_add(self.queue.len() as u16)
            .wrapping_sub(1)
    }
    pub fn is_through(&self, message: u16) -> bool {
        self.first.wrapping_sub(message.wrapping_add(1)) < 0x8000
    }
    /// How many bytes still wait for the other side.
    pub fn backlog(&self) -> usize {
        self.queue.iter().map(|piece| piece.bytes.len()).sum()
    }

    /// Whether another packet fits the speed of this connection.
    pub fn may_send(&mut self, now: f64) -> bool {
        let passed = (now - self.refilled).max(0.0);
        self.refilled = now;
        let most = (self.rate * 0.1).max(4.0 * MTU as f64);
        self.allowance = (self.allowance + passed * self.rate).min(most);
        self.allowance > 0.0
    }
    /// Whether the other side should hear something even if nothing is new.
    pub fn must_speak(&self, now: f64) -> bool {
        self.ack_due || self.has_waiting() || now - self.spoke > 0.1
    }
    fn has_waiting(&self) -> bool {
        self.queue
            .iter()
            .take(WINDOW as usize)
            .any(|piece| piece.state == Piece::Waiting)
    }

    pub fn start(&mut self, kind: u8, now: f64, time: f64) -> Packet {
        let mut out = Writer::new();
        out.bits(u64::from(kind), 8);
        out.bits(u64::from(self.tag), 32);
        out.bits(u64::from(self.seq), 16);
        out.bit(self.got.is_some());
        out.bits(u64::from(self.got.unwrap_or(0)), 16);
        out.bits(self.got_bits, 64);
        out.bits(((now - self.got_at) * 1000.0).clamp(0.0, 255.0) as u64, 8);
        out.bits(u64::from((time.max(0.0) * 4000.0) as u64 as u32), 32);
        debug_assert_eq!(out.bit_len(), HEADER_BITS);
        Packet {
            out,
            pieces: Vec::new(),
            empty: true,
        }
    }
    /// Adds pieces of messages that wait, as many as fit.
    pub fn add_pieces(&mut self, packet: &mut Packet) {
        for (index, piece) in self.queue.iter_mut().take(WINDOW as usize).enumerate() {
            if piece.state != Piece::Waiting {
                continue;
            }
            let size = 3 + 16 + 1 + 18 + piece.bytes.len() * 8;
            if packet.room() < size {
                break;
            }
            let id = self.first.wrapping_add(index as u16);
            packet.section(RELIABLE);
            packet.out.bits(u64::from(id), 16);
            packet.out.bit(piece.last);
            packet.out.bytes(&piece.bytes);
            packet.pieces.push(id);
            piece.state = Piece::Sent;
        }
    }
    pub fn finish(&mut self, mut packet: Packet, now: f64, token: u64) -> Vec<u8> {
        packet.out.bits(END, 3);
        let bytes = packet.out.finish();
        self.sent.push_back(Sent {
            seq: self.seq,
            at: now,
            pieces: packet.pieces,
            token,
        });
        self.seq = self.seq.wrapping_add(1);
        self.allowance -= bytes.len() as f64;
        self.bytes_out += bytes.len() as u64;
        self.packets_out += 1;
        self.spoke = now;
        self.ack_due = false;
        bytes
    }

    /// Reads a packet's start, after its kind and tag. None if the packet is
    /// damaged, too old or a copy.
    pub fn open(&mut self, from: &mut Reader, now: f64, size: usize) -> Option<Header> {
        let seq = from.bits(16)? as u16;
        let has_ack = from.bit()?;
        let ack = from.bits(16)? as u16;
        let bits = from.bits(64)?;
        let delay = from.bits(8)? as f64 / 1000.0;
        let time = from.bits(32)? as f64 / 4000.0;
        match self.got {
            None => {
                self.got = Some(seq);
                self.got_bits = 0;
                self.got_at = now;
            }
            Some(got) if newer(seq, got) => {
                let step = u32::from(seq.wrapping_sub(got));
                self.got_bits = match step {
                    65.. => 0,
                    64 => 1 << 63,
                    _ => self.got_bits << step | 1 << (step - 1),
                };
                self.got = Some(seq);
                self.got_at = now;
            }
            Some(got) => {
                let step = u32::from(got.wrapping_sub(seq));
                if step == 0 || step > 64 || self.got_bits >> (step - 1) & 1 == 1 {
                    return None;
                }
                self.got_bits |= 1 << (step - 1);
            }
        }
        self.heard = now;
        self.ack_due = true;
        self.bytes_in += size as u64;
        self.packets_in += 1;
        Some(Header {
            time,
            seq,
            ack: has_ack.then_some((ack, bits, delay)),
        })
    }

    /// Learns from what a packet says about ours.
    pub fn acknowledge(&mut self, header: &Header, now: f64) {
        let _ = header.seq;
        let Some((ack, bits, delay)) = header.ack else {
            return;
        };
        // Nobody can have a packet that was not sent.
        if !newer(self.seq, ack) {
            return;
        }
        if self.newest_ack.is_none_or(|newest| newer(ack, newest)) {
            self.newest_ack = Some(ack);
            if let Some(sent) = self.sent.iter().find(|sent| sent.seq == ack) {
                let sample = (now - sent.at - delay).clamp(0.0005, 3.0);
                if self.best_rtt.is_infinite() {
                    self.rtt = sample;
                    self.rtt_spread = sample / 2.0;
                } else {
                    self.rtt_spread += ((sample - self.rtt).abs() - self.rtt_spread) * 0.2;
                    self.rtt += (sample - self.rtt) * 0.1;
                }
                // Slowly forgets, as routes change.
                self.best_rtt = (self.best_rtt * 1.0005).min(sample);
            }
        }
        let mut arrived = Vec::new();
        let mut index = 0;
        while index < self.sent.len() {
            let step = ack.wrapping_sub(self.sent[index].seq);
            let here = step == 0 || ((1..=64).contains(&step) && bits >> (step - 1) & 1 == 1);
            if here {
                arrived.extend(self.sent.remove(index));
            } else {
                index += 1;
            }
        }
        for sent in arrived {
            self.loss *= 0.98;
            self.fates.push((sent.token, true));
            for id in sent.pieces {
                self.piece(id, Piece::Arrived);
            }
        }
        while self
            .queue
            .front()
            .is_some_and(|piece| piece.state == Piece::Arrived)
        {
            self.queue.pop_front();
            self.first = self.first.wrapping_add(1);
        }
    }
    fn piece(&mut self, id: u16, state: Piece) {
        let index = usize::from(id.wrapping_sub(self.first));
        if index < self.queue.len().min(usize::from(WINDOW)) {
            let piece = &mut self.queue[index];
            if piece.state != Piece::Arrived {
                piece.state = state;
            }
        }
    }

    /// Finds lost packets and adjusts the speed. Call it regularly.
    pub fn maintain(&mut self, now: f64) {
        let patience = (self.rtt + 4.0 * self.rtt_spread).max(0.1) + 0.05;
        let quick = self.rtt * 1.15 + 0.01;
        let mut index = 0;
        while index < self.sent.len() {
            let sent = &self.sent[index];
            let age = now - sent.at;
            let behind = self.newest_ack.map_or(0, |ack| {
                if newer(ack, sent.seq) {
                    ack.wrapping_sub(sent.seq)
                } else {
                    0
                }
            });
            if age > patience || behind > 64 || (behind >= 4 && age > quick) {
                let sent = self.sent.remove(index).expect("the index is in range");
                self.loss = self.loss * 0.98 + 0.02;
                self.fates.push((sent.token, false));
                for id in sent.pieces {
                    self.piece(id, Piece::Waiting);
                }
            } else {
                index += 1;
            }
        }
        if now - self.rate_at > 0.25 {
            self.rate_at = now;
            let crowded = self.best_rtt.is_finite() && self.rtt > self.best_rtt * 1.5 + 0.15;
            if self.loss > 0.15 || crowded {
                self.rate = (self.rate * 0.8).max(SLOWEST);
            } else {
                self.rate = (self.rate * 1.05 + 1000.0).min(self.fastest);
            }
        }
    }

    /// Takes a piece of a message, and returns the messages that are complete now.
    pub fn take_piece(&mut self, from: &mut Reader) -> Option<Vec<Vec<u8>>> {
        let id = from.bits(16)? as u16;
        let last = from.bit()?;
        let bytes = from.bytes()?;
        let mut done = Vec::new();
        if id.wrapping_sub(self.next) >= WINDOW {
            return Some(done); // A copy of one that is here already.
        }
        self.waiting.insert(id, (last, bytes));
        while let Some((last, bytes)) = self.waiting.remove(&self.next) {
            self.next = self.next.wrapping_add(1);
            self.partial.extend_from_slice(&bytes);
            if self.partial.len() > LONGEST + PIECE {
                return None;
            }
            if last {
                done.push(std::mem::take(&mut self.partial));
            }
        }
        Some(done)
    }
    pub fn is_empty(packet: &Packet) -> bool {
        packet.empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs two links against each other over a bad network.
    fn exchange(loss: u64, count: usize) -> (Vec<Vec<u8>>, usize, Link) {
        let (mut a, mut b) = (Link::new(1, 0.0, 400_000.0), Link::new(1, 0.0, 400_000.0));
        let messages: Vec<Vec<u8>> = (0..count)
            .map(|i| (0..(i * 397) % 9000).map(|j| (i * 7 + j) as u8).collect())
            .collect();
        for message in &messages {
            a.send(message);
        }
        let mut seed = 42u64;
        let mut random = move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed >> 33
        };
        let mut air: Vec<(f64, bool, Vec<u8>)> = Vec::new();
        let mut got = Vec::new();
        let mut steps = 0;
        while got.len() < count && steps < 40_000 {
            steps += 1;
            let now = steps as f64 / 60.0;
            for (from_a, link) in [(true, &mut a), (false, &mut b)] {
                link.maintain(now);
                while link.may_send(now) && link.must_speak(now) {
                    let mut packet = link.start(4, now, now);
                    link.add_pieces(&mut packet);
                    let bytes = link.finish(packet, now, 0);
                    assert!(bytes.len() <= MTU, "{}", bytes.len());
                    for _ in 0..1 + usize::from(random() % 20 == 0) {
                        if random() % 100 >= loss {
                            air.push((
                                now + 0.03 + (random() % 40) as f64 / 1000.0,
                                from_a,
                                bytes.clone(),
                            ));
                        }
                    }
                }
            }
            let (due, rest): (Vec<_>, Vec<_>) = air.into_iter().partition(|(at, ..)| *at <= now);
            air = rest;
            for (_, from_a, bytes) in due {
                let link = if from_a { &mut b } else { &mut a };
                let mut from = Reader::new(&bytes);
                from.bits(40).unwrap();
                let Some(header) = link.open(&mut from, now, bytes.len()) else {
                    continue;
                };
                link.acknowledge(&header, now);
                while let Some(RELIABLE) = from.bits(3) {
                    got.extend(link.take_piece(&mut from).unwrap());
                }
            }
        }
        assert!(got == messages, "messages arrive whole and in order");
        (got, steps, a)
    }

    #[test]
    fn messages_arrive_in_order() {
        let (_, _, link) = exchange(0, 300);
        assert!((0.05..0.16).contains(&link.rtt), "{}", link.rtt);
        assert!(link.loss < 0.1, "{}", link.loss);
    }

    #[test]
    fn messages_survive_heavy_loss() {
        exchange(35, 120);
    }

    #[test]
    fn copies_and_old_packets_are_refused() {
        let (mut a, mut b) = (Link::new(1, 0.0, 1e5), Link::new(1, 0.0, 1e5));
        let first = a.start(4, 0.0, 0.0);
        let first = a.finish(first, 0.0, 0);
        let read = |link: &mut Link, bytes: &[u8]| {
            let mut from = Reader::new(bytes);
            from.bits(40).unwrap();
            link.open(&mut from, 0.0, bytes.len()).is_some()
        };
        assert!(read(&mut b, &first));
        assert!(!read(&mut b, &first));
        for _ in 0..70 {
            let packet = a.start(4, 0.0, 0.0);
            let bytes = a.finish(packet, 0.0, 0);
            assert!(read(&mut b, &bytes));
        }
        assert!(!read(&mut b, &first));
    }
}
