use mlua::{Function, Lua, RegistryKey, Table, Value, Variadic};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

#[derive(Clone, Debug)]
struct ScriptHttpRequest {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct HttpResponseEvent {
    request_id: u64,
    url: String,
    status: Option<u16>,
    headers: Vec<(String, String)>,
    body: String,
    error: Option<String>,
}

struct HttpState {
    next_request_id: u64,
    callbacks: HashMap<u64, RegistryKey>,
    sender: Sender<HttpResponseEvent>,
    receiver: Receiver<HttpResponseEvent>,
}

fn validate_http_method(method: &str) -> Result<String, mlua::Error> {
    let method = method.trim().to_ascii_uppercase();
    if method.is_empty()
        || !method
            .bytes()
            .all(|b| matches!(b, b'A'..=b'Z' | b'0'..=b'9' | b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'/' | b':' | b';' | b'=' | b'?' | b'@' | b'_' | b'~'))
    {
        return Err(mlua::Error::external("invalid HTTP method"));
    }
    Ok(method)
}

fn validate_header(name: String, value: String) -> Result<(String, String), mlua::Error> {
    if name.is_empty()
        || name.contains(['\r', '\n'])
        || value.contains(['\r', '\n'])
        || !name.bytes().all(|b| {
            matches!(b, b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'!' | b'#' | b'$' | b'%' | b'&' | b'\'' | b'*' | b'+' | b'-' | b'.' | b'/' | b':' | b';' | b'=' | b'?' | b'@' | b'_' | b'~')
        })
    {
        return Err(mlua::Error::external("invalid HTTP header"));
    }
    Ok((name, value))
}

fn parse_headers_table(table: Table) -> mlua::Result<Vec<(String, String)>> {
    let mut headers = Vec::new();
    for pair in table.pairs::<String, String>() {
        let (name, value) = pair?;
        headers.push(validate_header(name, value)?);
    }
    Ok(headers)
}

fn parse_request_options(table: Table) -> mlua::Result<ScriptHttpRequest> {
    let url: String = table.get("url")?;
    let method = validate_http_method(
        table
            .get::<Option<String>>("method")?
            .as_deref()
            .unwrap_or("GET"),
    )?;
    let headers = match table.get::<Option<Table>>("headers")? {
        Some(headers) => parse_headers_table(headers)?,
        None => Vec::new(),
    };
    let body = match table.get::<Option<Value>>("body")? {
        Some(Value::String(body)) => body.as_bytes().to_vec(),
        Some(Value::Nil) | None => Vec::new(),
        Some(value) => {
            return Err(mlua::Error::external(format!(
                "HTTP request body must be a string, got {}",
                value.type_name()
            )));
        }
    };
    Ok(ScriptHttpRequest {
        url,
        method,
        headers,
        body,
    })
}

fn parse_request_args(args: Variadic<Value>) -> mlua::Result<(ScriptHttpRequest, Function)> {
    match args.as_slice() {
        [Value::String(url), Value::Function(callback)] => Ok((
            ScriptHttpRequest {
                url: url.to_str()?.to_string(),
                method: "GET".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
            },
            callback.clone(),
        )),
        [Value::Table(options), Value::Function(callback)] => {
            Ok((parse_request_options(options.clone())?, callback.clone()))
        }
        [
            Value::String(url),
            Value::Table(options),
            Value::Function(callback),
        ] => {
            let mut request = parse_request_options(options.clone())?;
            request.url = url.to_str()?.to_string();
            Ok((request, callback.clone()))
        }
        _ => Err(mlua::Error::external(
            "expected http.request(url, callback) or http.request(options, callback)",
        )),
    }
}

fn install_http_module(
    lua: &Lua,
    start_request: impl Fn(u64, ScriptHttpRequest, Sender<HttpResponseEvent>) + 'static,
    poll_extra: impl Fn(&Sender<HttpResponseEvent>) + 'static,
) -> mlua::Result<()> {
    let (sender, receiver) = mpsc::channel::<HttpResponseEvent>();
    let state = Rc::new(RefCell::new(HttpState {
        next_request_id: 1,
        callbacks: HashMap::new(),
        sender,
        receiver,
    }));

    let module = lua.create_table()?;

    let request_state = state.clone();
    let request = lua.create_function(move |lua, args: Variadic<Value>| {
        let (request, callback) = parse_request_args(args)?;
        let (request_id, sender) = {
            let mut state = request_state.borrow_mut();
            let request_id = state.next_request_id;
            state.next_request_id = state.next_request_id.saturating_add(1);
            let callback_key = lua.create_registry_value(callback)?;
            state.callbacks.insert(request_id, callback_key);
            (request_id, state.sender.clone())
        };
        start_request(request_id, request, sender);
        Ok(request_id)
    })?;

    let get = request.clone();
    module.set("request", request)?;
    module.set("get", get)?;

    let poll_state = state;
    let poll_sender = poll_state.borrow().sender.clone();
    module.set(
        "_poll",
        lua.create_function(move |lua, ()| {
            poll_extra(&poll_sender);
            loop {
                let next_event = {
                    let state = poll_state.borrow();
                    state.receiver.try_recv()
                };

                let event = match next_event {
                    Ok(event) => event,
                    Err(TryRecvError::Empty) | Err(TryRecvError::Disconnected) => break,
                };

                let callback_key = {
                    let mut state = poll_state.borrow_mut();
                    state.callbacks.remove(&event.request_id)
                };

                let Some(callback_key) = callback_key else {
                    continue;
                };

                let callback: Function = lua.registry_value(&callback_key)?;
                let payload = lua.create_table()?;
                payload.set("ok", event.error.is_none())?;
                payload.set("url", event.url)?;
                payload.set("status", event.status)?;
                payload.set("body", event.body)?;
                payload.set("error", event.error)?;

                let headers = lua.create_table()?;
                for (name, value) in event.headers {
                    headers.set(name, value)?;
                }
                payload.set("headers", headers)?;

                let call_result =
                    crate::lua_error::protect_lua_call("running http callback", || {
                        callback.call::<()>(payload)
                    });
                lua.remove_registry_value(callback_key)?;
                if let Err(error) = call_result {
                    eprintln!(
                        "\x1b[31mLua Error in http callback:\x1b[0m\n{}",
                        crate::lua_error::describe_lua_error(&error)
                    );
                }
            }
            Ok(())
        })?,
    )?;

    lua.globals().set("http", module)?;
    Ok(())
}

#[cfg(all(not(target_os = "emscripten"), feature = "net"))]
mod native {
    use super::*;
    use rustls::pki_types::ServerName;
    use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

    const MAX_HEADER_LINE: u64 = 64 * 1024;
    const MAX_HEADERS: usize = 1000;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum HttpScheme {
        Http,
        Https,
    }

    /// Is told how much of the body arrived, and its size if that is known.
    /// `false` stops the download.
    type Progress<'a> = &'a mut dyn FnMut(u64, Option<u64>) -> bool;

    struct ParsedHttpUrl {
        scheme: HttpScheme,
        host: String,
        host_header: String,
        port: u16,
        path: String,
    }

    fn parse_http_url(url: &str) -> Result<ParsedHttpUrl, String> {
        let (scheme, rest, default_port) = if let Some(rest) = url.strip_prefix("http://") {
            (HttpScheme::Http, rest, 80)
        } else if let Some(rest) = url.strip_prefix("https://") {
            (HttpScheme::Https, rest, 443)
        } else {
            return Err("only http:// and https:// URLs are supported".to_string());
        };

        let (host_port, path) = if let Some(idx) = rest.find(['/', '?', '#']) {
            let suffix = &rest[idx..];
            let path_and_query = if suffix.starts_with('/') {
                suffix.to_string()
            } else {
                format!("/{suffix}")
            };
            let path = path_and_query.split('#').next().unwrap_or("/").to_string();
            (&rest[..idx], path)
        } else {
            (rest, "/".to_string())
        };

        if host_port.is_empty() {
            return Err("URL is missing host".to_string());
        }

        let (host, port) = if let Some(stripped) = host_port.strip_prefix('[') {
            let bracket_end = stripped
                .find(']')
                .ok_or_else(|| "invalid URL host: missing closing ']'".to_string())?;
            let host = stripped[..bracket_end].to_string();
            let remainder = &stripped[bracket_end + 1..];
            let port = if remainder.is_empty() {
                default_port
            } else if let Some(port_str) = remainder.strip_prefix(':') {
                port_str
                    .parse::<u16>()
                    .map_err(|_| format!("invalid port in URL: {port_str}"))?
            } else {
                return Err("invalid URL host/port separator".to_string());
            };
            (host, port)
        } else if let Some((host, port_str)) = host_port.rsplit_once(':') {
            if host.contains(':') {
                return Err("IPv6 URLs must wrap the host in []".to_string());
            }
            let port = port_str
                .parse::<u16>()
                .map_err(|_| format!("invalid port in URL: {port_str}"))?;
            (host.to_string(), port)
        } else {
            (host_port.to_string(), default_port)
        };

        if host.is_empty() {
            return Err("URL host is empty".to_string());
        }

        let host_header = if host.contains(':') {
            if port == default_port {
                format!("[{host}]")
            } else {
                format!("[{host}]:{port}")
            }
        } else if port == default_port {
            host.clone()
        } else {
            format!("{host}:{port}")
        };

        Ok(ParsedHttpUrl {
            scheme,
            host,
            host_header,
            port,
            path,
        })
    }

    /// Reads a line and strips its line break. `None` at the end of the stream.
    fn read_header_line(reader: &mut impl BufRead) -> Result<Option<String>, String> {
        let mut line = Vec::new();
        reader
            .take(MAX_HEADER_LINE)
            .read_until(b'\n', &mut line)
            .map_err(|err| format!("failed to read response: {err}"))?;
        if line.is_empty() {
            return Ok(None);
        }
        if line.pop() != Some(b'\n') {
            return Err("invalid HTTP response: a line is too long or cut off".to_string());
        }
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        Ok(Some(String::from_utf8_lossy(&line).into_owned()))
    }

    fn read_exactly(reader: &mut impl BufRead, size: u64, out: &mut Vec<u8>) -> Result<(), String> {
        let read = reader
            .take(size)
            .read_to_end(out)
            .map_err(|err| format!("failed to read response: {err}"))?;
        if (read as u64) < size {
            return Err("invalid HTTP response: the body was cut off".to_string());
        }
        Ok(())
    }

    fn decode_chunked_body(reader: &mut impl BufRead) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        loop {
            let size_line = read_header_line(reader)?
                .ok_or_else(|| "invalid chunked body: missing chunk size".to_string())?;
            let size_hex = size_line.split(';').next().unwrap_or_default().trim();
            let size = u64::from_str_radix(size_hex, 16)
                .map_err(|_| format!("invalid chunk size: {size_hex}"))?;
            if size == 0 {
                break;
            }
            read_exactly(reader, size, &mut out)?;
            if read_header_line(reader)?.as_deref() != Some("") {
                return Err("invalid chunked body: missing chunk terminator".to_string());
            }
        }
        // Trailers.
        while read_header_line(reader)?.is_some_and(|line| !line.is_empty()) {}
        Ok(out)
    }

    /// Reports how much of a body was read, and can stop there.
    struct Watched<'a, R> {
        reader: &'a mut R,
        received: u64,
        size: Option<u64>,
        progress: Progress<'a>,
    }

    impl<R: BufRead> Read for Watched<'_, R> {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let mut read = self.fill_buf()?;
            let size = read.read(buffer)?;
            self.consume(size);
            Ok(size)
        }
    }

    impl<R: BufRead> BufRead for Watched<'_, R> {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            if !(self.progress)(self.received, self.size) {
                return Err(std::io::Error::other("the download was stopped"));
            }
            self.reader.fill_buf()
        }
        fn consume(&mut self, size: usize) {
            self.received += size as u64;
            self.reader.consume(size);
        }
    }

    /// Reads one response and no further: the server may keep the connection open.
    fn read_http_response(
        reader: &mut impl BufRead,
        method: &str,
        progress: Progress,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let (status, headers) = loop {
            let status_line = read_header_line(reader)?
                .ok_or_else(|| "invalid HTTP response: missing status line".to_string())?;
            let status = status_line
                .split_whitespace()
                .nth(1)
                .ok_or_else(|| "invalid HTTP response: missing status code".to_string())?
                .parse::<u16>()
                .map_err(|_| "invalid HTTP response: bad status code".to_string())?;
            let mut headers = Vec::new();
            loop {
                let line = read_header_line(reader)?.ok_or_else(|| {
                    "invalid HTTP response: header/body separator not found".to_string()
                })?;
                if line.is_empty() {
                    break;
                }
                if headers.len() == MAX_HEADERS {
                    return Err("invalid HTTP response: too many headers".to_string());
                }
                if let Some((name, value)) = line.split_once(':') {
                    headers.push((name.trim().to_string(), value.trim().to_string()));
                }
            }
            // Interim responses come before the real one.
            if !(100..200).contains(&status) || status == 101 {
                break (status, headers);
            }
        };

        let header = |wanted: &str| {
            headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
                .map(|(_, value)| value)
        };
        let is_chunked = headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("transfer-encoding")
                && value
                    .split(',')
                    .any(|part| part.trim().eq_ignore_ascii_case("chunked"))
        });
        let length = header("content-length").and_then(|value| value.parse().ok());
        let mut reader = Watched {
            reader,
            received: 0,
            size: length.filter(|_| !is_chunked),
            progress,
        };
        let reader = &mut reader;
        let mut body = Vec::new();
        if method == "HEAD" || matches!(status, 101 | 204 | 304) {
            // Never followed by a body, whatever the headers say.
        } else if is_chunked {
            body = decode_chunked_body(reader)?;
        } else if let Some(length) = length {
            read_exactly(reader, length, &mut body)?;
        } else {
            reader
                .read_to_end(&mut body)
                .map_err(|err| format!("failed to read response: {err}"))?;
        }
        Ok((status, headers, body))
    }

    fn tls_client_config() -> &'static Arc<ClientConfig> {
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

    fn configure_stream(stream: &TcpStream) -> Result<(), String> {
        stream
            .set_read_timeout(Some(Duration::from_secs(15)))
            .map_err(|err| format!("failed to set read timeout: {err}"))?;
        stream
            .set_write_timeout(Some(Duration::from_secs(15)))
            .map_err(|err| format!("failed to set write timeout: {err}"))
    }

    fn perform_http_request<T: Read + Write>(
        stream: &mut T,
        parsed: &ParsedHttpUrl,
        request: &ScriptHttpRequest,
        progress: Progress,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let mut wire = format!(
            "{} {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n",
            request.method, parsed.path, parsed.host_header
        );
        for (name, value) in [("User-Agent", "NeoLOVE"), ("Accept", "*/*")] {
            if !request
                .headers
                .iter()
                .any(|(own, _)| own.eq_ignore_ascii_case(name))
            {
                wire.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        let mut has_content_type = false;
        let mut has_content_length = false;
        for (name, value) in &request.headers {
            if name.eq_ignore_ascii_case("content-type") {
                has_content_type = true;
            }
            if name.eq_ignore_ascii_case("content-length") {
                has_content_length = true;
                continue;
            }
            wire.push_str(name);
            wire.push_str(": ");
            wire.push_str(value);
            wire.push_str("\r\n");
        }
        if !has_content_type && !request.body.is_empty() {
            wire.push_str("Content-Type: application/octet-stream\r\n");
        }
        if !has_content_length && (request.method != "GET" || !request.body.is_empty()) {
            wire.push_str(format!("Content-Length: {}\r\n", request.body.len()).as_str());
        }
        wire.push_str("\r\n");

        stream
            .write_all(wire.as_bytes())
            .map_err(|err| format!("failed to send request headers: {err}"))?;
        if !request.body.is_empty() {
            stream
                .write_all(&request.body)
                .map_err(|err| format!("failed to send request body: {err}"))?;
        }

        read_http_response(&mut BufReader::new(stream), &request.method, progress)
    }

    /// Downloads `url` as raw bytes on the calling thread, for engine services
    /// such as the packaged game updater.
    #[allow(dead_code)]
    pub(crate) fn fetch_bytes(url: &str) -> Result<(u16, Vec<u8>), String> {
        let request = ScriptHttpRequest {
            url: url.to_string(),
            method: "GET".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
        };
        perform_raw(&request).map(|(status, _, body)| (status, body))
    }

    /// Like [`fetch_bytes`], but follows up to eight HTTP redirects, for
    /// download services whose links point at a CDN.
    #[allow(dead_code)]
    pub(crate) fn fetch_bytes_following_redirects(url: &str) -> Result<(u16, Vec<u8>), String> {
        fetch(url, &[], &mut |_, _| true)
    }

    /// Gets `url`, following redirects. Another server than the one that was
    /// asked for does not get the headers.
    #[allow(dead_code)]
    pub(crate) fn fetch(
        url: &str,
        headers: &[(String, String)],
        progress: Progress,
    ) -> Result<(u16, Vec<u8>), String> {
        let first = parse_http_url(url)?.host;
        let mut current = url.to_string();
        for _ in 0..8 {
            let mut request = ScriptHttpRequest {
                url: current.clone(),
                method: "GET".to_string(),
                headers: Vec::new(),
                body: Vec::new(),
            };
            if parse_http_url(&current)?.host == first {
                for (name, value) in headers {
                    let header = validate_header(name.clone(), value.clone())
                        .map_err(|error| error.to_string())?;
                    request.headers.push(header);
                }
            }
            let (status, headers, body) = perform_with_progress(&request, progress)?;
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Ok((status, body));
            }
            let location = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, value)| value.trim().to_string())
                .ok_or_else(|| format!("HTTP {status} redirect without a Location header"))?;
            current = if location.starts_with("http://") || location.starts_with("https://") {
                location
            } else {
                let parsed = parse_http_url(&current)?;
                let scheme = match parsed.scheme {
                    HttpScheme::Http => "http",
                    HttpScheme::Https => "https",
                };
                if location.starts_with('/') {
                    format!("{scheme}://{}{location}", parsed.host_header)
                } else {
                    let base = parsed.path.rsplit_once('/').map_or("", |(base, _)| base);
                    format!("{scheme}://{}{base}/{location}", parsed.host_header)
                }
            };
        }
        Err(format!("too many redirects while fetching {url}"))
    }

    /// Hands the file at `url` to `sink` piece by piece, from byte `offset` on,
    /// following redirects. `sink` returns false to stop. Being cut off is an
    /// error, so the caller can continue from where it got to.
    #[allow(dead_code)]
    pub(crate) fn stream(
        url: &str,
        offset: u64,
        sink: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<(), String> {
        let mut current = url.to_string();
        for _ in 0..8 {
            let parsed = parse_http_url(&current)?;
            let tcp = TcpStream::connect((parsed.host.as_str(), parsed.port))
                .map_err(|error| format!("failed to connect: {error}"))?;
            configure_stream(&tcp)?;
            let location = match parsed.scheme {
                HttpScheme::Http => stream_body(tcp, &parsed, offset, sink)?,
                HttpScheme::Https => {
                    let name = ServerName::try_from(parsed.host.clone())
                        .map_err(|_| format!("invalid TLS server name: {}", parsed.host))?;
                    let connection = ClientConnection::new(tls_client_config().clone(), name)
                        .map_err(|error| format!("failed to start TLS: {error}"))?;
                    let stream = StreamOwned::new(connection, tcp);
                    stream_body(stream, &parsed, offset, sink)?
                }
            };
            match location {
                None => return Ok(()),
                // Never from an encrypted address to a plain one.
                Some(next)
                    if next.starts_with("https://")
                        || (next.starts_with("http://") && url.starts_with("http://")) =>
                {
                    current = next;
                }
                Some(next) => return Err(format!("unexpected redirect to {next}")),
            }
        }
        Err(format!("too many redirects while fetching {url}"))
    }

    /// Returns where a redirect leads, or `None` once the body is through.
    fn stream_body(
        mut stream: impl Read + Write,
        parsed: &ParsedHttpUrl,
        offset: u64,
        sink: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<Option<String>, String> {
        let range = if offset > 0 {
            format!("Range: bytes={offset}-\r\n")
        } else {
            String::new()
        };
        write!(
            stream,
            "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: NeoLOVE\r\nConnection: close\r\nAccept: */*\r\n{range}\r\n",
            parsed.path, parsed.host_header
        )
        .and_then(|()| stream.flush())
        .map_err(|error| format!("failed to send the request: {error}"))?;
        let failed = |error: std::io::Error| format!("failed to read the response: {error}");
        let mut reader = std::io::BufReader::with_capacity(64 * 1024, stream);
        let mut status = 0;
        let (mut length, mut location) = (None, None);
        for number in 0..200 {
            let mut line = String::new();
            (&mut reader)
                .take(16 * 1024)
                .read_line(&mut line)
                .map_err(failed)?;
            let line = line.trim_end();
            if number == 0 {
                status = line
                    .split(' ')
                    .nth(1)
                    .and_then(|code| code.parse().ok())
                    .unwrap_or(0);
            } else if line.is_empty() {
                break;
            } else if let Some((name, value)) = line.split_once(':') {
                match name.to_ascii_lowercase().as_str() {
                    "content-length" => length = value.trim().parse::<u64>().ok(),
                    "location" => location = Some(value.trim().to_string()),
                    _ => (),
                }
            }
        }
        match status {
            301 | 302 | 303 | 307 | 308 => {
                return location
                    .map(Some)
                    .ok_or_else(|| "a redirect leads nowhere".into());
            }
            200 if offset == 0 => (),
            206 if offset > 0 => (),
            _ => return Err(format!("the server answered HTTP {status}")),
        }
        let mut left = length.ok_or("the server did not say how large the file is")?;
        while left > 0 {
            let bytes = reader.fill_buf().map_err(failed)?;
            if bytes.is_empty() {
                return Err("the connection was cut off".into());
            }
            let count = bytes.len().min(left as usize);
            if !sink(&bytes[..count]) {
                return Ok(None);
            }
            reader.consume(count);
            left -= count as u64;
        }
        Ok(None)
    }

    fn perform_http_request_for_script(
        request: &ScriptHttpRequest,
    ) -> Result<(u16, Vec<(String, String)>, String), String> {
        perform_raw(request).map(|(status, headers, body)| {
            (status, headers, String::from_utf8_lossy(&body).to_string())
        })
    }

    fn perform_raw(
        request: &ScriptHttpRequest,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        perform_with_progress(request, &mut |_, _| true)
    }

    fn perform_with_progress(
        request: &ScriptHttpRequest,
        progress: Progress,
    ) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let parsed = parse_http_url(&request.url)?;
        let tcp_stream = TcpStream::connect((parsed.host.as_str(), parsed.port))
            .map_err(|err| format!("failed to connect: {err}"))?;
        configure_stream(&tcp_stream)?;

        match parsed.scheme {
            HttpScheme::Http => {
                let mut stream = tcp_stream;
                perform_http_request(&mut stream, &parsed, request, progress)
            }
            HttpScheme::Https => {
                let server_name = ServerName::try_from(parsed.host.clone())
                    .map_err(|_| format!("invalid TLS server name: {}", parsed.host))?;
                let connection = ClientConnection::new(tls_client_config().clone(), server_name)
                    .map_err(|err| format!("failed to start TLS session: {err}"))?;
                let mut stream = StreamOwned::new(connection, tcp_stream);
                perform_http_request(&mut stream, &parsed, request, progress)
            }
        }
    }

    pub(crate) fn add_http_module(lua: &Lua) -> mlua::Result<()> {
        install_http_module(
            lua,
            |request_id, request, sender| {
                std::thread::spawn(move || {
                    let event = match perform_http_request_for_script(&request) {
                        Ok((status, headers, body)) => HttpResponseEvent {
                            request_id,
                            url: request.url,
                            status: Some(status),
                            headers,
                            body,
                            error: None,
                        },
                        Err(error) => HttpResponseEvent {
                            request_id,
                            url: request.url,
                            status: None,
                            headers: Vec::new(),
                            body: String::new(),
                            error: Some(error),
                        },
                    };
                    let _ = sender.send(event);
                });
            },
            |_sender| {},
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Serves one response and keeps the connection open for a while.
        fn respond(response: &'static str, open: Duration) -> String {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            let address = listener.local_addr().expect("address");
            std::thread::spawn(move || {
                let (mut stream, _) = listener.accept().expect("accept");
                let mut request = [0u8; 4096];
                let _ = stream.read(&mut request);
                stream.write_all(response.as_bytes()).expect("respond");
                std::thread::sleep(open);
            });
            format!("http://{address}/")
        }

        #[test]
        fn a_response_ends_where_its_headers_say() {
            // The server ignores `Connection: close`.
            let open = Duration::from_secs(30);
            for (response, status, body) in [
                (
                    "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello",
                    200,
                    "hello",
                ),
                ("HTTP/1.1 204 No Content\r\n\r\n", 204, ""),
                (
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n\r\n",
                    200,
                    "abc",
                ),
                (
                    "HTTP/1.1 103 Early Hints\r\nLink: x\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok",
                    200,
                    "ok",
                ),
            ] {
                let start = std::time::Instant::now();
                let result = fetch_bytes(&respond(response, open));
                assert_eq!(result, Ok((status, body.as_bytes().to_vec())), "{response}");
                assert!(start.elapsed() < Duration::from_secs(5), "{response}");
            }
            let cut_off = "HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nhello";
            assert!(fetch_bytes(&respond(cut_off, Duration::ZERO)).is_err());
            let to_the_end = "HTTP/1.1 200 OK\r\n\r\nhello";
            assert_eq!(
                fetch_bytes(&respond(to_the_end, Duration::ZERO)),
                Ok((200, b"hello".to_vec()))
            );
        }

        #[test]
        fn an_impossible_chunk_size_is_an_error() {
            assert!(
                decode_chunked_body(&mut &b"ffffffffffffffff\r\nabc\r\n0\r\n\r\n"[..]).is_err()
            );
        }

        #[test]
        fn parse_http_url_supports_https_default_port() {
            let parsed = parse_http_url("https://example.com/path?q=1")
                .expect("https URL with default port should parse");
            assert_eq!(parsed.scheme, HttpScheme::Https);
            assert_eq!(parsed.host, "example.com");
            assert_eq!(parsed.host_header, "example.com");
            assert_eq!(parsed.port, 443);
            assert_eq!(parsed.path, "/path?q=1");
        }

        #[test]
        fn parse_http_url_supports_custom_port_and_ipv6_host_header() {
            let parsed = parse_http_url("https://[::1]:8443/hello")
                .expect("https URL with IPv6 host and custom port should parse");
            assert_eq!(parsed.host, "::1");
            assert_eq!(parsed.host_header, "[::1]:8443");
            assert_eq!(parsed.port, 8443);
            assert_eq!(parsed.path, "/hello");
        }

        #[test]
        fn a_download_reports_its_progress_and_can_be_stopped() {
            let response = b"HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabcdef";
            let mut seen = Vec::new();
            let mut slow = BufReader::with_capacity(2, &response[..]);
            let answer = read_http_response(&mut slow, "GET", &mut |received, size| {
                seen.push((received, size));
                true
            });
            assert_eq!(answer.expect("a response").2, b"abcdef");
            assert_eq!(seen.first(), Some(&(0, Some(6))));
            assert!(seen.len() > 2 && seen.is_sorted(), "{seen:?}");

            let mut slow = BufReader::with_capacity(2, &response[..]);
            let error = read_http_response(&mut slow, "GET", &mut |received, _| received < 3);
            assert!(error.expect_err("stopped").contains("stopped"));
        }
    }
}

#[cfg(target_os = "emscripten")]
mod native {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};

    unsafe extern "C" {
        fn neolove_web_http_start(
            request_id: i32,
            url: *const c_char,
            method: *const c_char,
            headers_json: *const c_char,
            body: *const u8,
            body_len: i32,
        ) -> i32;
        fn neolove_web_http_poll(request_id: *mut i32, status: *mut i32, ok: *mut i32) -> i32;
        fn neolove_web_http_copy_field(field: i32, buffer: *mut c_char, capacity: i32) -> i32;
    }

    fn cstring(value: &str) -> Result<CString, String> {
        CString::new(value).map_err(|_| "HTTP strings cannot contain NUL bytes".to_string())
    }

    fn copy_web_field(field: i32) -> Result<String, String> {
        let mut capacity = 1024i32;
        loop {
            let mut buffer = vec![0u8; capacity as usize];
            let written = unsafe {
                neolove_web_http_copy_field(field, buffer.as_mut_ptr() as *mut c_char, capacity)
            };
            if written >= 0 {
                let cstr = unsafe { CStr::from_ptr(buffer.as_ptr() as *const c_char) };
                return Ok(cstr.to_string_lossy().into_owned());
            }
            let required = -written;
            if required <= capacity {
                return Err("failed to copy web HTTP field".to_string());
            }
            capacity = required;
        }
    }

    pub(crate) fn add_http_module(lua: &Lua) -> mlua::Result<()> {
        install_http_module(
            lua,
            |request_id, request, sender| {
                let result = (|| -> Result<(), String> {
                    let url = cstring(&request.url)?;
                    let method = cstring(&request.method)?;
                    let headers_json =
                        serde_json::to_string(&request.headers.iter().cloned().collect::<HashMap<
                            String,
                            String,
                        >>(
                        ))
                        .map_err(|error| format!("failed to encode HTTP headers: {error}"))?;
                    let headers_json = cstring(&headers_json)?;
                    let body_ptr = if request.body.is_empty() {
                        std::ptr::null()
                    } else {
                        request.body.as_ptr()
                    };
                    let ok = unsafe {
                        neolove_web_http_start(
                            request_id as i32,
                            url.as_ptr(),
                            method.as_ptr(),
                            headers_json.as_ptr(),
                            body_ptr,
                            request.body.len() as i32,
                        )
                    };
                    if ok == 0 {
                        return Err("failed to start browser fetch".to_string());
                    }
                    Ok(())
                })();

                if let Err(error) = result {
                    let _ = sender.send(HttpResponseEvent {
                        request_id,
                        url: request.url,
                        status: None,
                        headers: Vec::new(),
                        body: String::new(),
                        error: Some(error),
                    });
                }
            },
            |sender| loop {
                let mut request_id = 0i32;
                let mut status = 0i32;
                let mut ok = 0i32;
                let has_event =
                    unsafe { neolove_web_http_poll(&mut request_id, &mut status, &mut ok) };
                if has_event == 0 {
                    break;
                }
                let url = copy_web_field(0).unwrap_or_default();
                let body = copy_web_field(1).unwrap_or_default();
                let error = copy_web_field(2).unwrap_or_default();
                let headers_json = copy_web_field(3).unwrap_or_else(|_| "{}".to_string());
                let headers_map: HashMap<String, String> =
                    serde_json::from_str(&headers_json).unwrap_or_default();
                let _ = sender.send(HttpResponseEvent {
                    request_id: request_id as u64,
                    url,
                    status: if status >= 0 {
                        Some(status as u16)
                    } else {
                        None
                    },
                    headers: headers_map.into_iter().collect(),
                    body,
                    error: if ok != 0 && error.is_empty() {
                        None
                    } else {
                        Some(error)
                    },
                });
            },
        )
    }

    #[allow(dead_code)]
    fn _unused(_: *mut c_void) {}
}

/// For games exported without networking: every request fails and says why.
#[cfg(all(not(target_os = "emscripten"), not(feature = "net")))]
mod native {
    use super::*;

    pub(crate) fn fetch_bytes(_url: &str) -> Result<(u16, Vec<u8>), String> {
        Err(crate::platform::left_out("networking", "net"))
    }

    pub(crate) fn add_http_module(lua: &Lua) -> mlua::Result<()> {
        install_http_module(
            lua,
            |request_id, request, sender| {
                let _ = sender.send(HttpResponseEvent {
                    request_id,
                    url: request.url,
                    status: None,
                    headers: Vec::new(),
                    body: String::new(),
                    error: Some(crate::platform::left_out("networking", "net")),
                });
            },
            |_sender| {},
        )
    }
}

pub(crate) use native::add_http_module;
#[cfg(not(target_os = "emscripten"))]
#[allow(unused_imports)]
pub(crate) use native::fetch_bytes;
#[cfg(all(
    not(any(target_arch = "wasm32", target_os = "android")),
    feature = "net"
))]
#[allow(unused_imports)]
pub(crate) use native::stream;
#[cfg(all(not(target_os = "emscripten"), feature = "net"))]
#[allow(unused_imports)]
pub(crate) use native::{fetch, fetch_bytes_following_redirects};
