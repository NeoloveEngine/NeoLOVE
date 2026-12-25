//! `websocket` Luau module: client WebSockets for desktop (RFC 6455 over TCP or
//! rustls) and the browser (the page's own `WebSocket`).
//!
//! ```luau
//! local socket = websocket.connect("wss://example.com/room", function(event)
//!     -- event.type is "open", "message" or "close".
//!     -- Messages carry event.data (a string of bytes) and event.binary.
//!     -- Close events carry event.reason ("" for a clean close).
//! end)
//! socket:send(bytes)      -- binary frame; a string or buffer
//! socket:sendText(text)   -- text frame
//! socket:close()
//! ```
//! Callbacks run on the main thread between frames, in arrival order.

use mlua::{Function, Lua, RegistryKey, Table, Value};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Largest message either side accepts.
const MAX_MESSAGE: usize = 16 * 1024 * 1024;

enum SocketEvent {
    Open,
    Message { data: Vec<u8>, binary: bool },
    Close { reason: String },
}

struct SocketEntry {
    callback: RegistryKey,
    backend: native::Connection,
    open: bool,
}

struct SocketState {
    next_id: u64,
    sockets: HashMap<u64, SocketEntry>,
}

fn bytes_argument(value: Value) -> mlua::Result<Vec<u8>> {
    match value {
        Value::String(text) => Ok(text.as_bytes().to_vec()),
        Value::Buffer(buffer) => Ok(buffer.to_vec()),
        other => Err(mlua::Error::external(format!(
            "websocket data must be a string or buffer, got {}",
            other.type_name()
        ))),
    }
}

pub(crate) fn add_websocket_module(lua: &Lua) -> mlua::Result<()> {
    let state = Rc::new(RefCell::new(SocketState {
        next_id: 1,
        sockets: HashMap::new(),
    }));
    let module = lua.create_table()?;

    let connect_state = state.clone();
    module.set(
        "connect",
        lua.create_function(move |lua, (url, callback): (String, Function)| {
            if !(url.starts_with("ws://") || url.starts_with("wss://")) {
                return Err(mlua::Error::external(
                    "websocket.connect needs a ws:// or wss:// URL",
                ));
            }
            let id = {
                let mut state = connect_state.borrow_mut();
                let id = state.next_id;
                state.next_id += 1;
                let backend = native::Connection::start(id, &url);
                state.sockets.insert(
                    id,
                    SocketEntry {
                        callback: lua.create_registry_value(callback)?,
                        backend,
                        open: false,
                    },
                );
                id
            };

            let handle = lua.create_table()?;
            let send_state = connect_state.clone();
            handle.set(
                "send",
                lua.create_function(move |_, (_this, data): (Value, Value)| {
                    let data = bytes_argument(data)?;
                    if data.len() > MAX_MESSAGE {
                        return Err(mlua::Error::external("websocket message is too large"));
                    }
                    let state = send_state.borrow();
                    Ok(match state.sockets.get(&id) {
                        Some(entry) if entry.open => entry.backend.send(data, true),
                        _ => false,
                    })
                })?,
            )?;
            let text_state = connect_state.clone();
            handle.set(
                "sendText",
                lua.create_function(move |_, (_this, text): (Value, String)| {
                    if text.len() > MAX_MESSAGE {
                        return Err(mlua::Error::external("websocket message is too large"));
                    }
                    let state = text_state.borrow();
                    Ok(match state.sockets.get(&id) {
                        Some(entry) if entry.open => entry.backend.send(text.into_bytes(), false),
                        _ => false,
                    })
                })?,
            )?;
            let open_state = connect_state.clone();
            handle.set(
                "isOpen",
                lua.create_function(move |_, _this: Value| {
                    let state = open_state.borrow();
                    Ok(state.sockets.get(&id).is_some_and(|entry| entry.open))
                })?,
            )?;
            let close_state = connect_state.clone();
            handle.set(
                "close",
                lua.create_function(move |lua, _this: Value| {
                    // Closing by hand fires no callback: the script already knows.
                    let entry = close_state.borrow_mut().sockets.remove(&id);
                    if let Some(entry) = entry {
                        entry.backend.close();
                        lua.remove_registry_value(entry.callback)?;
                    }
                    Ok(())
                })?,
            )?;
            Ok(handle)
        })?,
    )?;

    let poll_state = state;
    module.set(
        "_poll",
        lua.create_function(move |lua, ()| {
            let mut events = Vec::new();
            {
                let mut state = poll_state.borrow_mut();
                for (id, entry) in state.sockets.iter_mut() {
                    while let Some(event) = entry.backend.next_event() {
                        if matches!(event, SocketEvent::Open) {
                            entry.open = true;
                        }
                        let closing = matches!(event, SocketEvent::Close { .. });
                        events.push((*id, event));
                        if closing {
                            entry.open = false;
                            break;
                        }
                    }
                }
            }
            for (id, event) in events {
                let (callback, closing) = {
                    let state = poll_state.borrow();
                    let Some(entry) = state.sockets.get(&id) else {
                        continue;
                    };
                    (
                        lua.registry_value::<Function>(&entry.callback)?,
                        matches!(event, SocketEvent::Close { .. }),
                    )
                };
                if closing && let Some(entry) = poll_state.borrow_mut().sockets.remove(&id) {
                    lua.remove_registry_value(entry.callback)?;
                }
                let payload: Table = lua.create_table()?;
                match event {
                    SocketEvent::Open => payload.set("type", "open")?,
                    SocketEvent::Message { data, binary } => {
                        payload.set("type", "message")?;
                        payload.set("data", lua.create_string(&data)?)?;
                        payload.set("binary", binary)?;
                    }
                    SocketEvent::Close { reason } => {
                        payload.set("type", "close")?;
                        payload.set("reason", reason)?;
                    }
                }
                let result =
                    crate::lua_error::protect_lua_call("running websocket callback", || {
                        callback.call::<()>(payload)
                    });
                if let Err(error) = result {
                    eprintln!(
                        "\x1b[31mLua Error in websocket callback:\x1b[0m\n{}",
                        crate::lua_error::describe_lua_error(&error)
                    );
                }
            }
            Ok(())
        })?,
    )?;

    lua.globals().set("websocket", module)?;
    Ok(())
}

/// For games exported without networking: every socket closes and says why.
#[cfg(all(not(target_os = "emscripten"), not(feature = "net")))]
mod native {
    use super::SocketEvent;

    pub(super) struct Connection {
        reported: std::cell::Cell<bool>,
    }

    impl Connection {
        pub(super) fn start(_id: u64, _url: &str) -> Self {
            Self {
                reported: std::cell::Cell::new(false),
            }
        }

        pub(super) fn send(&self, _data: Vec<u8>, _binary: bool) -> bool {
            false
        }

        pub(super) fn close(&self) {}

        pub(super) fn next_event(&self) -> Option<SocketEvent> {
            (!self.reported.replace(true)).then(|| SocketEvent::Close {
                reason: crate::platform::left_out("networking", "net"),
            })
        }
    }
}

#[cfg(all(not(target_os = "emscripten"), feature = "net"))]
mod native {
    use super::{MAX_MESSAGE, SocketEvent};
    use base64::Engine;
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
    use std::io::{ErrorKind, Read, Write};
    use std::net::{TcpStream, ToSocketAddrs};
    use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
    use std::sync::{Arc, OnceLock};
    use std::time::{Duration, Instant};

    enum Outgoing {
        Frame { data: Vec<u8>, binary: bool },
        Close,
    }

    pub(super) struct Connection {
        outgoing: Sender<Outgoing>,
        events: Receiver<SocketEvent>,
    }

    impl Connection {
        pub(super) fn start(_id: u64, url: &str) -> Self {
            let (outgoing, outgoing_receiver) = mpsc::channel();
            let (event_sender, events) = mpsc::channel();
            let url = url.to_string();
            std::thread::spawn(move || {
                let reason = match run(&url, &outgoing_receiver, &event_sender) {
                    Ok(reason) => reason,
                    Err(error) => error,
                };
                let _ = event_sender.send(SocketEvent::Close { reason });
            });
            Self { outgoing, events }
        }

        pub(super) fn send(&self, data: Vec<u8>, binary: bool) -> bool {
            self.outgoing.send(Outgoing::Frame { data, binary }).is_ok()
        }

        pub(super) fn close(&self) {
            let _ = self.outgoing.send(Outgoing::Close);
        }

        pub(super) fn next_event(&self) -> Option<SocketEvent> {
            self.events.try_recv().ok()
        }
    }

    trait Transport: Read + Write {}
    impl<T: Read + Write> Transport for T {}

    struct Target {
        secure: bool,
        host: String,
        port: u16,
        host_header: String,
        path: String,
    }

    fn parse(url: &str) -> Result<Target, String> {
        let (secure, rest) = if let Some(rest) = url.strip_prefix("wss://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("ws://") {
            (false, rest)
        } else {
            return Err("websocket URLs start with ws:// or wss://".into());
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(index) if rest[index..].starts_with('/') => {
                (&rest[..index], rest[index..].to_string())
            }
            Some(index) => (&rest[..index], format!("/{}", &rest[index..])),
            None => (rest, "/".to_string()),
        };
        let default_port = if secure { 443 } else { 80 };
        // An IPv6 address is in brackets, which only the Host header keeps.
        let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
            let (host, rest) = rest
                .split_once(']')
                .ok_or("websocket URL is missing a closing ]")?;
            match rest.strip_prefix(':') {
                Some(port) => (host, Some(port)),
                None if rest.is_empty() => (host, None),
                None => return Err("websocket URL has text after its host".into()),
            }
        } else {
            match authority.rsplit_once(':') {
                Some((host, _)) if host.contains(':') => {
                    return Err("an IPv6 address in a websocket URL needs [ ] around it".into());
                }
                Some((host, port)) => (host, Some(port)),
                None => (authority, None),
            }
        };
        let port = match port {
            Some(port) => port
                .parse::<u16>()
                .map_err(|_| format!("invalid port {port}"))?,
            None => default_port,
        };
        if host.is_empty() {
            return Err("websocket URL is missing its host".into());
        }
        let host = host.to_string();
        let mut host_header = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.clone()
        };
        if port != default_port {
            host_header.push_str(&format!(":{port}"));
        }
        Ok(Target {
            secure,
            host,
            port,
            host_header,
            path,
        })
    }

    fn tls_config() -> &'static Arc<ClientConfig> {
        static CONFIG: OnceLock<Arc<ClientConfig>> = OnceLock::new();
        CONFIG.get_or_init(|| {
            let mut roots = RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            Arc::new(
                ClientConfig::builder()
                    .with_root_certificates(roots)
                    .with_no_client_auth(),
            )
        })
    }

    fn connect(target: &Target) -> Result<(Box<dyn Transport + Send>, TcpStream), String> {
        let address = (target.host.as_str(), target.port)
            .to_socket_addrs()
            .map_err(|error| format!("could not resolve {}: {error}", target.host))?
            .next()
            .ok_or_else(|| format!("could not resolve {}", target.host))?;
        let tcp = TcpStream::connect_timeout(&address, Duration::from_secs(10))
            .map_err(|error| format!("could not connect: {error}"))?;
        tcp.set_nodelay(true).ok();
        tcp.set_read_timeout(Some(Duration::from_secs(10))).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(10))).ok();
        let control = tcp
            .try_clone()
            .map_err(|error| format!("socket error: {error}"))?;
        if target.secure {
            let name = ServerName::try_from(target.host.clone())
                .map_err(|_| format!("invalid TLS server name {}", target.host))?;
            let session = ClientConnection::new(tls_config().clone(), name)
                .map_err(|error| format!("TLS error: {error}"))?;
            Ok((Box::new(StreamOwned::new(session, tcp)), control))
        } else {
            Ok((Box::new(tcp), control))
        }
    }

    fn handshake(stream: &mut dyn Transport, target: &Target) -> Result<Vec<u8>, String> {
        let key = base64::engine::general_purpose::STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
        let request = format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: NeoLOVE\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            target.path, target.host_header
        );
        stream
            .write_all(request.as_bytes())
            .and_then(|_| stream.flush())
            .map_err(|error| format!("could not send the handshake: {error}"))?;
        let mut response = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let read = stream
                .read(&mut chunk)
                .map_err(|error| format!("handshake failed: {error}"))?;
            if read == 0 {
                return Err("the server closed the connection during the handshake".into());
            }
            response.extend_from_slice(&chunk[..read]);
            if let Some(end) = response.windows(4).position(|window| window == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&response[..end]).to_string();
                let status = head.split_whitespace().nth(1).unwrap_or_default();
                if status != "101" {
                    let line = head.lines().next().unwrap_or_default().to_string();
                    let body = String::from_utf8_lossy(&response[end + 4..])
                        .trim()
                        .to_string();
                    return Err(if body.is_empty() {
                        format!("server refused: {line}")
                    } else {
                        body
                    });
                }
                return Ok(response[end + 4..].to_vec());
            }
            if response.len() > 64 * 1024 {
                return Err("handshake response is too large".into());
            }
        }
    }

    fn write_frame(stream: &mut dyn Transport, opcode: u8, payload: &[u8]) -> std::io::Result<()> {
        let mut frame = Vec::with_capacity(payload.len() + 14);
        frame.push(0x80 | opcode);
        let length = payload.len();
        if length < 126 {
            frame.push(0x80 | length as u8);
        } else if length <= u16::MAX as usize {
            frame.push(0x80 | 126);
            frame.extend_from_slice(&(length as u16).to_be_bytes());
        } else {
            frame.push(0x80 | 127);
            frame.extend_from_slice(&(length as u64).to_be_bytes());
        }
        let [a, b, c, d, ..] = uuid::Uuid::new_v4().into_bytes();
        let mask = [a, b, c, d];
        frame.extend_from_slice(&mask);
        frame.extend(
            payload
                .iter()
                .enumerate()
                .map(|(index, byte)| byte ^ mask[index % 4]),
        );
        stream.write_all(&frame)?;
        stream.flush()
    }

    /// One whole frame from the front of `buffer`, if it has arrived.
    fn take_frame(buffer: &mut Vec<u8>) -> Result<Option<(bool, u8, Vec<u8>)>, String> {
        if buffer.len() < 2 {
            return Ok(None);
        }
        let fin = buffer[0] & 0x80 != 0;
        let opcode = buffer[0] & 0x0f;
        let masked = buffer[1] & 0x80 != 0;
        let mut length = (buffer[1] & 0x7f) as usize;
        let mut offset = 2;
        if length == 126 {
            if buffer.len() < 4 {
                return Ok(None);
            }
            length = u16::from_be_bytes([buffer[2], buffer[3]]) as usize;
            offset = 4;
        } else if length == 127 {
            if buffer.len() < 10 {
                return Ok(None);
            }
            let wide = buffer[2..10]
                .iter()
                .fold(0u64, |wide, byte| wide << 8 | u64::from(*byte));
            if wide > MAX_MESSAGE as u64 {
                return Err("the server sent a message that is too large".into());
            }
            length = wide as usize;
            offset = 10;
        }
        if length > MAX_MESSAGE {
            return Err("the server sent a message that is too large".into());
        }
        let mask_at = offset;
        if masked {
            offset += 4;
        }
        if buffer.len() < offset + length {
            return Ok(None);
        }
        let mut payload = buffer[offset..offset + length].to_vec();
        if masked {
            let mask = [
                buffer[mask_at],
                buffer[mask_at + 1],
                buffer[mask_at + 2],
                buffer[mask_at + 3],
            ];
            for (index, byte) in payload.iter_mut().enumerate() {
                *byte ^= mask[index % 4];
            }
        }
        buffer.drain(..offset + length);
        Ok(Some((fin, opcode, payload)))
    }

    fn close_reason(payload: &[u8]) -> String {
        if payload.len() <= 2 {
            return String::new();
        }
        String::from_utf8_lossy(&payload[2..]).to_string()
    }

    fn run(
        url: &str,
        outgoing: &Receiver<Outgoing>,
        events: &Sender<SocketEvent>,
    ) -> Result<String, String> {
        let target = parse(url)?;
        let (mut stream, control) = connect(&target)?;
        let mut buffer = handshake(stream.as_mut(), &target)?;
        // Short reads let one thread both send and receive.
        control
            .set_read_timeout(Some(Duration::from_millis(5)))
            .ok();
        if events.send(SocketEvent::Open).is_err() {
            return Ok(String::new());
        }

        let mut message: Option<(bool, Vec<u8>)> = None;
        let mut chunk = vec![0u8; 64 * 1024];
        let mut last_heard = Instant::now();
        let mut pinged = false;
        loop {
            loop {
                match outgoing.try_recv() {
                    Ok(Outgoing::Frame { data, binary }) => {
                        write_frame(stream.as_mut(), if binary { 2 } else { 1 }, &data)
                            .map_err(|error| format!("connection lost: {error}"))?;
                    }
                    Ok(Outgoing::Close) | Err(TryRecvError::Disconnected) => {
                        let _ = write_frame(stream.as_mut(), 8, &1000u16.to_be_bytes());
                        return Ok(String::new());
                    }
                    Err(TryRecvError::Empty) => break,
                }
            }

            match stream.read(&mut chunk) {
                Ok(0) => return Err("connection closed".into()),
                Ok(read) => {
                    buffer.extend_from_slice(&chunk[..read]);
                    last_heard = Instant::now();
                    pinged = false;
                }
                Err(error)
                    if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(format!("connection lost: {error}")),
            }

            while let Some((fin, opcode, payload)) = take_frame(&mut buffer)? {
                match opcode {
                    0 => {
                        let Some((_, data)) = message.as_mut() else {
                            return Err("the server sent a stray continuation frame".into());
                        };
                        data.extend_from_slice(&payload);
                        if data.len() > MAX_MESSAGE {
                            return Err("the server sent a message that is too large".into());
                        }
                    }
                    1 | 2 => message = Some((opcode == 2, payload)),
                    8 => {
                        let _ = write_frame(stream.as_mut(), 8, &payload[..payload.len().min(2)]);
                        return Ok(close_reason(&payload));
                    }
                    9 => write_frame(stream.as_mut(), 10, &payload)
                        .map_err(|error| format!("connection lost: {error}"))?,
                    _ => {}
                }
                if fin
                    && matches!(opcode, 0..=2)
                    && let Some((binary, data)) = message.take()
                    && events.send(SocketEvent::Message { data, binary }).is_err()
                {
                    return Ok(String::new());
                }
            }

            // Keep quiet connections alive through routers, and notice dead ones.
            let silent = last_heard.elapsed();
            if silent > Duration::from_secs(45) {
                return Err("connection timed out".into());
            }
            if silent > Duration::from_secs(20) && !pinged {
                write_frame(stream.as_mut(), 9, b"")
                    .map_err(|error| format!("connection lost: {error}"))?;
                pinged = true;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_urls() {
            let target = parse("wss://example.com/v1/lobby?x=1").unwrap();
            assert!(target.secure);
            assert_eq!(target.port, 443);
            assert_eq!(target.path, "/v1/lobby?x=1");
            let target = parse("ws://127.0.0.1:8787").unwrap();
            assert_eq!(target.host_header, "127.0.0.1:8787");
            assert_eq!(target.path, "/");
        }

        #[test]
        fn parses_ipv6_urls() {
            for (url, port, header) in [
                ("ws://[::1]:9000/room", 9000, "[::1]:9000"),
                ("wss://[::1]", 443, "[::1]"),
            ] {
                let target = parse(url).unwrap();
                assert_eq!(target.host, "::1");
                assert_eq!(target.port, port);
                assert_eq!(target.host_header, header);
            }
            assert!(parse("ws://[::1").is_err());
            assert!(parse("ws://[::1]9000").is_err());
        }

        #[test]
        fn reads_frames_in_pieces() {
            let mut buffer = vec![0x82, 3, 1, 2];
            assert!(take_frame(&mut buffer).unwrap().is_none());
            buffer.push(3);
            buffer.extend_from_slice(&[0x81, 2, b'h']);
            let (fin, opcode, payload) = take_frame(&mut buffer).unwrap().unwrap();
            assert!(fin);
            assert_eq!(opcode, 2);
            assert_eq!(payload, vec![1, 2, 3]);
            assert!(take_frame(&mut buffer).unwrap().is_none());
        }
    }
}

#[cfg(target_os = "emscripten")]
mod native {
    use super::SocketEvent;
    use std::ffi::{CString, c_char};

    unsafe extern "C" {
        fn neolove_web_ws_open(id: i32, url: *const c_char) -> i32;
        fn neolove_web_ws_send(id: i32, data: *const u8, length: i32, binary: i32) -> i32;
        fn neolove_web_ws_close(id: i32);
        fn neolove_web_ws_poll(id: i32, kind: *mut i32, binary: *mut i32) -> i32;
        fn neolove_web_ws_copy(buffer: *mut u8, capacity: i32) -> i32;
    }

    pub(super) struct Connection {
        id: i32,
        failed: std::cell::Cell<bool>,
    }

    impl Connection {
        pub(super) fn start(id: u64, url: &str) -> Self {
            let started = CString::new(url)
                .map(|url| unsafe { neolove_web_ws_open(id as i32, url.as_ptr()) } != 0)
                .unwrap_or(false);
            Self {
                id: id as i32,
                failed: std::cell::Cell::new(!started),
            }
        }

        pub(super) fn send(&self, data: Vec<u8>, binary: bool) -> bool {
            unsafe {
                neolove_web_ws_send(self.id, data.as_ptr(), data.len() as i32, binary as i32) != 0
            }
        }

        pub(super) fn close(&self) {
            unsafe { neolove_web_ws_close(self.id) }
        }

        pub(super) fn next_event(&self) -> Option<SocketEvent> {
            if self.failed.replace(false) {
                return Some(SocketEvent::Close {
                    reason: "could not open the websocket".into(),
                });
            }
            let mut kind = 0i32;
            let mut binary = 0i32;
            let length = unsafe { neolove_web_ws_poll(self.id, &mut kind, &mut binary) };
            if length < 0 {
                return None;
            }
            let mut data = vec![0u8; length as usize];
            if length > 0 {
                unsafe { neolove_web_ws_copy(data.as_mut_ptr(), length) };
            }
            Some(match kind {
                1 => SocketEvent::Open,
                2 => SocketEvent::Message {
                    data,
                    binary: binary != 0,
                },
                _ => SocketEvent::Close {
                    reason: String::from_utf8_lossy(&data).to_string(),
                },
            })
        }
    }
}
