//! Packets over the local network or the internet, and a bad network to test with.
use crate::session::{look_message, read_found, Address, Found, Settings, Wire};
use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};

pub const PORT: u16 = 27780;
/// Hosts on one computer take the next free port, and searches try them all.
const PORTS: u16 = 8;

pub struct Udp {
    socket: UdpSocket,
    pub port: u16,
    buffer: Vec<u8>,
}

impl Udp {
    pub fn host(port: u16) -> Result<Self, String> {
        let mut last = String::new();
        for port in port..=port.saturating_add(PORTS - 1) {
            match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port)) {
                Ok(socket) => return Self::new(socket),
                Err(error) => last = error.to_string(),
            }
        }
        Err(format!("can't open UDP port {port}: {last}"))
    }
    pub fn guest() -> Result<Self, String> {
        UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
            .map_err(|error| format!("can't use the network: {error}"))
            .and_then(Self::new)
    }
    fn new(socket: UdpSocket) -> Result<Self, String> {
        let ready = || -> std::io::Result<u16> {
            socket.set_nonblocking(true)?;
            // Without it only games on this computer are found.
            let _ = socket.set_broadcast(true);
            Ok(socket.local_addr()?.port())
        };
        let port = ready().map_err(|error| format!("can't use the network: {error}"))?;
        Ok(Self {
            socket,
            port,
            buffer: vec![0; 2048],
        })
    }
    /// Asks the whole local network, and this computer, for games.
    pub fn look(&self, settings: &Settings, code: &str, port: u16) {
        let message = look_message(settings, code);
        for ip in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
            for port in port..=port.saturating_add(PORTS - 1) {
                let _ = self.socket.send_to(&message, (ip, port));
            }
        }
    }
    pub fn found(&mut self) -> Option<Found> {
        while let Some((address, bytes)) = self.receive(0.0) {
            if let Some(found) = read_found(address, &bytes) {
                return Some(found);
            }
        }
        None
    }
}

impl Wire for Udp {
    fn receive(&mut self, _now: f64) -> Option<(Address, Vec<u8>)> {
        // Windows reports here that an earlier packet reached nobody.
        for _ in 0..64 {
            match self.socket.recv_from(&mut self.buffer) {
                Ok((length, from)) => {
                    return Some((Address::Net(from), self.buffer[..length].to_vec()));
                }
                Err(error) if error.kind() == ErrorKind::WouldBlock => return None,
                Err(_) => {}
            }
        }
        None
    }
    fn send(&mut self, to: Address, bytes: &[u8], _now: f64) {
        if let Address::Net(to) = to {
            // A packet that can't go now is as good as lost, and that is fine.
            let _ = self.socket.send_to(bytes, to);
        }
    }
}

/// Nobody else.
pub struct Alone;
impl Wire for Alone {
    fn receive(&mut self, _now: f64) -> Option<(Address, Vec<u8>)> {
        None
    }
    fn send(&mut self, _to: Address, _bytes: &[u8], _now: f64) {}
}

/// `1.2.3.4`, `1.2.3.4:5000` or `play.example.com`. Codes are none of these.
pub fn parse_address(text: &str, port: u16) -> Option<Result<SocketAddr, String>> {
    let text = text.trim();
    if let Ok(address) = text.parse::<SocketAddr>() {
        return Some(Ok(address));
    }
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Some(Ok(SocketAddr::new(ip, port)));
    }
    if !text.contains(['.', ':']) && text != "localhost" {
        return None;
    }
    let (host, port) = match text.rsplit_once(':') {
        Some((host, number)) => (host, number.parse().ok()?),
        None => (text, port),
    };
    let found = (host, port)
        .to_socket_addrs()
        .ok()
        .and_then(|mut all| all.find(|a| a.is_ipv4()));
    Some(found.ok_or_else(|| format!("there is no computer named '{host}'")))
}

/// The address of this computer in its network. Sends nothing.
pub fn local_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(10, 255, 255, 255), 1)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

/// What a test network does to packets: times in seconds, shares from 0 to 1.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Weather {
    pub ping: f64,
    pub jitter: f64,
    pub loss: f64,
    pub duplicate: f64,
}
impl Weather {
    fn is_fine(&self) -> bool {
        *self == Self::default()
    }
}

struct Waiting {
    at: f64,
    address: Address,
    bytes: Vec<u8>,
}

/// Any wire, but worse. Half of the ping goes to each direction.
pub struct Rough {
    pub wire: Box<dyn Wire>,
    pub weather: Weather,
    coming: VecDeque<Waiting>,
    going: VecDeque<Waiting>,
    seed: u64,
}

impl Rough {
    pub fn new(wire: Box<dyn Wire>, weather: Weather) -> Self {
        Self {
            wire,
            weather,
            coming: VecDeque::new(),
            going: VecDeque::new(),
            seed: 0x9e37,
        }
    }
    fn random(&mut self) -> f64 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.seed >> 40) as f64 / (1u64 << 24) as f64
    }
    /// The times when copies of a packet arrive: none, one or two.
    fn fate(&mut self, now: f64) -> Vec<f64> {
        // Both directions together lose the share that was asked for.
        let lost = 1.0 - (1.0 - self.weather.loss.clamp(0.0, 1.0)).sqrt();
        let copies = u32::from(self.random() >= lost);
        let copies = copies + u32::from(copies > 0 && self.random() < self.weather.duplicate);
        (0..copies)
            .map(|_| now + (self.weather.ping + self.random() * self.weather.jitter) / 2.0)
            .collect()
    }
    /// Sends what has waited long enough.
    pub fn flush(&mut self, now: f64) {
        while let Some(index) = self.going.iter().position(|waiting| waiting.at <= now) {
            if let Some(waiting) = self.going.remove(index) {
                self.wire.send(waiting.address, &waiting.bytes, now);
            }
        }
    }
}

impl Wire for Rough {
    fn receive(&mut self, now: f64) -> Option<(Address, Vec<u8>)> {
        self.flush(now);
        if self.weather.is_fine() && self.coming.is_empty() {
            return self.wire.receive(now);
        }
        for _ in 0..1024 {
            let Some((address, bytes)) = self.wire.receive(now) else {
                break;
            };
            for at in self.fate(now) {
                self.coming.push_back(Waiting {
                    at,
                    address,
                    bytes: bytes.clone(),
                });
            }
        }
        let index = self.coming.iter().position(|waiting| waiting.at <= now)?;
        self.coming
            .remove(index)
            .map(|waiting| (waiting.address, waiting.bytes))
    }
    fn send(&mut self, to: Address, bytes: &[u8], now: f64) {
        if self.weather.is_fine() {
            self.wire.send(to, bytes, now);
            return;
        }
        for at in self.fate(now) {
            self.going.push_back(Waiting {
                at,
                address: to,
                bytes: bytes.to_vec(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::Session;
    use std::time::Duration;

    #[test]
    fn games_are_found_and_joined_over_sockets() {
        let settings = Settings {
            game: "sockets".into(),
            title: "Ann's game".into(),
            code: "QWERTY".into(),
            ..Settings::default()
        };
        let mut wire = Udp::host(39_400).unwrap();
        let mut host = Session::host(settings.clone(), 0, 0.0);
        let mut other = Udp::guest().unwrap();
        for code in ["", "QWERTY"] {
            other.look(&settings, code, 39_400);
            std::thread::sleep(Duration::from_millis(30));
            host.receive(&mut wire, 0.0);
            std::thread::sleep(Duration::from_millis(30));
            let found = other.found().expect("the game was not found");
            assert_eq!((found.title.as_str(), found.players), ("Ann's game", 1));
            while other.found().is_some() {}
        }
        other.look(&settings, "WRONG", 39_400);
        std::thread::sleep(Duration::from_millis(30));
        host.receive(&mut wire, 0.0);
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(other.found(), None);

        let address = Address::Net(([127, 0, 0, 1], wire.port).into());
        let mut rough = Rough::new(
            Box::new(other),
            Weather {
                ping: 0.04,
                jitter: 0.02,
                loss: 0.2,
                duplicate: 0.2,
            },
        );
        let mut guest = Session::join(settings, address, 0.0);
        for step in 1..600 {
            let now = f64::from(step) / 60.0;
            for (session, wire) in [
                (&mut host, &mut wire as &mut dyn Wire),
                (&mut guest, &mut rough),
            ] {
                session.receive(wire, now);
                session.welcome(2);
                session.tick = session.tick_at(now);
                if session.sends_now() {
                    session.send(wire, now);
                }
            }
            std::thread::sleep(Duration::from_micros(100));
        }
        assert!(guest.is_ready());
        assert_eq!(host.players.len(), 2);
    }

    #[test]
    fn addresses_and_codes_are_told_apart() {
        assert_eq!(parse_address("ABCDEF", 5), None);
        assert_eq!(
            parse_address("10.0.0.2", 5),
            Some(Ok(([10, 0, 0, 2], 5).into()))
        );
        assert_eq!(
            parse_address("10.0.0.2:77", 5),
            Some(Ok(([10, 0, 0, 2], 77).into()))
        );
        assert_eq!(
            parse_address("localhost", 5),
            Some(Ok(([127, 0, 0, 1], 5).into()))
        );
    }
}
