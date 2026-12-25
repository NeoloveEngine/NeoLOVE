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
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, OnceLock};
    use std::time::Duration;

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

    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    fn decode_chunked_body(input: &[u8]) -> Result<Vec<u8>, String> {
        let mut out = Vec::new();
        let mut index = 0usize;

        loop {
            let line_end_rel = find_bytes(&input[index..], b"\r\n")
                .ok_or_else(|| "invalid chunked body: missing chunk size delimiter".to_string())?;
            let line_end = index + line_end_rel;
            let size_line = std::str::from_utf8(&input[index..line_end])
                .map_err(|_| "invalid chunked body: non-utf8 chunk size".to_string())?;
            let size_hex = size_line
                .split(';')
                .next()
                .map(str::trim)
                .unwrap_or_default();
            let size = usize::from_str_radix(size_hex, 16)
                .map_err(|_| format!("invalid chunk size: {size_hex}"))?;
            index = line_end + 2;

            if size == 0 {
                break;
            }
            if index + size > input.len() {
                return Err("invalid chunked body: truncated chunk data".to_string());
            }
            out.extend_from_slice(&input[index..index + size]);
            index += size;

            if input.get(index..index + 2) != Some(b"\r\n") {
                return Err("invalid chunked body: missing chunk terminator".to_string());
            }
            index += 2;
        }

        Ok(out)
    }

    fn parse_http_response(bytes: &[u8]) -> Result<(u16, Vec<(String, String)>, Vec<u8>), String> {
        let header_end = find_bytes(bytes, b"\r\n\r\n")
            .ok_or_else(|| "invalid HTTP response: header/body separator not found".to_string())?;
        let headers_raw = &bytes[..header_end];
        let body_raw = &bytes[header_end + 4..];

        let headers_text = String::from_utf8_lossy(headers_raw);
        let mut lines = headers_text.split("\r\n");
        let status_line = lines
            .next()
            .ok_or_else(|| "invalid HTTP response: missing status line".to_string())?;
        let mut status_parts = status_line.split_whitespace();
        let _http_version = status_parts
            .next()
            .ok_or_else(|| "invalid HTTP response: missing protocol".to_string())?;
        let status = status_parts
            .next()
            .ok_or_else(|| "invalid HTTP response: missing status code".to_string())?
            .parse::<u16>()
            .map_err(|_| "invalid HTTP response: bad status code".to_string())?;

        let mut headers = Vec::new();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_string(), value.trim().to_string()));
            }
        }

        let is_chunked = headers.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("transfer-encoding")
                && value
                    .to_ascii_lowercase()
                    .split(',')
                    .any(|part| part.trim() == "chunked")
        });

        let body = if is_chunked {
            decode_chunked_body(body_raw)?
        } else {
            body_raw.to_vec()
        };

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

        parse_http_response(&read_response(stream, request.method == "HEAD", progress)?)
    }

    /// Reads until the server is done. Not every server closes a connection
    /// properly, so the length it announced counts, too.
    fn read_response(
        stream: &mut impl Read,
        head_only: bool,
        progress: Progress,
    ) -> Result<Vec<u8>, String> {
        let mut raw = Vec::new();
        let mut buffer = vec![0; 64 * 1024];
        // Where the body starts, and its length if that is known.
        let mut body: Option<(usize, Option<usize>)> = None;
        loop {
            let size = match stream.read(&mut buffer) {
                Ok(size) => size,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(format!("failed to read response: {error}")),
            };
            let searched = raw.len().saturating_sub(3);
            raw.extend_from_slice(&buffer[..size]);
            if body.is_none()
                && let Some(end) = find_bytes(&raw[searched..], b"\r\n\r\n")
            {
                let head = String::from_utf8_lossy(&raw[..searched + end]).to_ascii_lowercase();
                let length = head
                    .split("\r\n")
                    .filter_map(|line| line.strip_prefix("content-length:"))
                    .find_map(|length| length.trim().parse().ok())
                    .filter(|_| !head.contains("\r\ntransfer-encoding:"));
                // These announce the length of a body that they do not have.
                let empty = head_only
                    || head
                        .split(' ')
                        .nth(1)
                        .is_some_and(|status| matches!(status, "204" | "304"));
                let length = if empty { Some(0) } else { length };
                body = Some((searched + end + 4, length));
            }
            if let Some((start, length)) = body {
                let received = raw.len() - start;
                if !progress(received as u64, length.map(|length| length as u64)) {
                    return Err("the download was stopped".into());
                }
                match length {
                    Some(length) if received >= length => {
                        raw.truncate(start + length);
                        return Ok(raw);
                    }
                    Some(_) if size == 0 => return Err("the connection was cut off".into()),
                    _ => {}
                }
            }
            if size == 0 {
                return Ok(raw);
            }
        }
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
        use std::io::BufRead;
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
        fn a_response_ends_with_its_announced_length_and_reports_progress() {
            /// Gives one byte at a time, then fails like a connection that was
            /// not closed properly.
            struct Slow(&'static [u8]);
            impl Read for Slow {
                fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                    let Some((first, rest)) = self.0.split_first() else {
                        return Err(std::io::ErrorKind::UnexpectedEof.into());
                    };
                    buffer[0] = *first;
                    self.0 = rest;
                    Ok(1)
                }
            }
            let mut seen = Vec::new();
            let raw = read_response(
                &mut Slow(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabc"),
                false,
                &mut |received, total| {
                    seen.push((received, total));
                    true
                },
            )
            .expect("a response");
            assert_eq!(parse_http_response(&raw).expect("parsed").2, b"abc");
            assert_eq!(seen, [0, 1, 2, 3].map(|received| (received, Some(3))));

            let mut cut: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nabc";
            let error = read_response(&mut cut, false, &mut |_, _| true).expect_err("cut off");
            assert!(error.contains("cut off"), "{error}");
            let mut open: &[u8] = b"HTTP/1.1 200 OK\r\n\r\nabc";
            assert!(read_response(&mut open, false, &mut |_, _| true).is_ok());
            let mut head: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\n";
            assert!(read_response(&mut head, true, &mut |_, _| true).is_ok());
            let mut stopped: &[u8] = b"HTTP/1.1 200 OK\r\n\r\nabc";
            assert!(read_response(&mut stopped, false, &mut |_, _| false).is_err());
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
