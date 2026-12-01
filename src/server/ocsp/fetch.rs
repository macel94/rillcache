//! Bounded OCSP response fetch over plain HTTP (readiness S5 follow-up, #869).
//!
//! The responder is operator-configured and never derived from a certificate or
//! redirect. One request is one bounded `POST` to exactly that endpoint:
//!
//! * `http://` only; an `https://` responder is refused with an actionable error
//!   instead of being silently downgraded or half-supported,
//! * no userinfo, fragment, query rewriting or redirect following,
//! * connect/read/write timeouts on every attempt and a hard response cap,
//! * at most a handful of attempts with bounded exponential backoff.
//!
//! Response bytes are returned as-is for the existing staple validator; this
//! module never decides whether a staple is acceptable.

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

/// Hard cap on the HTTP response, matching the 1 MiB staple file bound.
pub(super) const MAX_RESPONSE_BYTES: usize = 1024 * 1024;
const MAX_URL_BYTES: usize = 2048;
const MAX_STATUS_LINE_BYTES: usize = 256;
const MAX_HEADER_BYTES: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Endpoint {
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) path: String,
}

impl Endpoint {
    fn authority(&self) -> String {
        if self.port == 80 {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    pub(crate) timeout: Duration,
    pub(crate) attempts: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            timeout: Duration::from_millis(2000),
            attempts: 3,
        }
    }
}

/// Parse the operator-configured responder URL into a connectable endpoint.
pub(super) fn parse_endpoint(url: &str) -> Result<Endpoint, String> {
    if url.len() > MAX_URL_BYTES {
        return Err(format!(
            "OCSP responder URL is longer than {MAX_URL_BYTES} bytes"
        ));
    }
    let rest = match url.strip_prefix("http://") {
        Some(rest) => rest,
        None if url.starts_with("https://") => {
            return Err(
                "OCSP responders over https:// are not supported by the native fetch path; \
                 use an http:// responder on a trusted network or an independently operated \
                 OCSP terminator that refreshes staples for this server"
                    .into(),
            );
        }
        None => return Err("OCSP responder URL must start with http://".into()),
    };
    if rest.is_empty() {
        return Err("OCSP responder URL has no host".into());
    }
    if rest.contains('@') {
        return Err("OCSP responder URL must not carry userinfo".into());
    }
    if rest.contains('#') {
        return Err("OCSP responder URL must not carry a fragment".into());
    }
    if rest.contains('?') {
        return Err("OCSP responder URL must not carry a query string".into());
    }
    let (authority, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err("OCSP responder URL has no host".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|digit| digit.is_ascii_digit()) => {
            if host.is_empty() {
                return Err("OCSP responder URL has no host".into());
            }
            let port: u16 = port
                .parse()
                .map_err(|_| "OCSP responder URL port is out of range".to_string())?;
            if port == 0 {
                return Err("OCSP responder URL port must not be zero".into());
            }
            (host, port)
        }
        Some(_) => return Err("OCSP responder URL port is not numeric".into()),
        None => (authority, 80),
    };
    if host.starts_with('[') || host.ends_with(']') {
        return Err(
            "OCSP responder URL must use a name or IPv4 address, not a bracketed literal".into(),
        );
    }
    if !host
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':'))
    {
        return Err("OCSP responder host contains unsupported characters".into());
    }
    Ok(Endpoint {
        host: host.to_string(),
        port,
        path: path.to_string(),
    })
}

/// Fetch one OCSP response for `request` from `endpoint`.
///
/// Attempts are sequential with bounded backoff. Any transport, framing or status
/// failure is returned as an error; the caller decides how to record it and the
/// previously cached staple keeps its own freshness window.
pub(crate) fn fetch(
    endpoint: &Endpoint,
    request: &[u8],
    limits: Limits,
) -> Result<Vec<u8>, String> {
    if request.is_empty() {
        return Err("OCSP request is empty".into());
    }
    let attempts = limits.attempts.max(1);
    let mut last = String::new();
    for attempt in 0..attempts {
        if attempt > 0 {
            let backoff = Duration::from_millis(100 * (1 << (attempt - 1)).min(8));
            std::thread::sleep(backoff);
        }
        match attempt_once(endpoint, request, limits.timeout) {
            Ok(body) => return Ok(body),
            Err(error) => last = error,
        }
    }
    Err(format!(
        "OCSP responder {} after {attempts} attempt(s): {last}",
        endpoint.authority()
    ))
}

fn attempt_once(endpoint: &Endpoint, request: &[u8], timeout: Duration) -> Result<Vec<u8>, String> {
    let started = Instant::now();
    let address = resolve(endpoint, timeout)?;
    let mut stream = TcpStream::connect_timeout(&address, timeout)
        .map_err(|error| format!("connect failed: {error}"))?;
    let remaining = timeout
        .saturating_sub(started.elapsed())
        .max(Duration::from_millis(1));
    stream
        .set_read_timeout(Some(remaining))
        .and_then(|()| stream.set_write_timeout(Some(remaining)))
        .map_err(|error| format!("socket timeout configuration failed: {error}"))?;

    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: application/ocsp-request\r\n\
         Accept: application/ocsp-response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        endpoint.path,
        endpoint.authority(),
        request.len()
    )
    .into_bytes();
    head.extend_from_slice(request);
    stream
        .write_all(&head)
        .map_err(|error| format!("request write failed: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("request flush failed: {error}"))?;

    let mut response = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => {
                response.extend_from_slice(&chunk[..read]);
                if response.len() > MAX_RESPONSE_BYTES + MAX_HEADER_BYTES + MAX_STATUS_LINE_BYTES {
                    return Err(format!(
                        "OCSP response exceeded the {MAX_RESPONSE_BYTES}-byte bound"
                    ));
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Err("OCSP responder timed out while sending the response".into());
            }
            Err(error) => return Err(format!("OCSP response read failed: {error}")),
        }
    }
    if response.is_empty() {
        return Err("OCSP responder closed the connection without a response".into());
    }
    parse_response(&response)
}

fn resolve(endpoint: &Endpoint, timeout: Duration) -> Result<std::net::SocketAddr, String> {
    let started = Instant::now();
    let addresses = (endpoint.host.as_str(), endpoint.port)
        .to_socket_addrs()
        .map_err(|error| format!("cannot resolve the responder host: {error}"))?;
    let mut first = None;
    for address in addresses {
        if first.is_none() {
            first = Some(address);
        }
        // Prefer IPv4 when the name resolves to both families.
        if address.is_ipv4() {
            first = Some(address);
            break;
        }
        if started.elapsed() > timeout {
            return Err("resolving the responder host exceeded the timeout".into());
        }
    }
    first.ok_or_else(|| "the responder host resolved to no address".to_string())
}

fn parse_response(response: &[u8]) -> Result<Vec<u8>, String> {
    let split = response
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "OCSP response has no HTTP header terminator".to_string())?;
    if split > MAX_HEADER_BYTES {
        return Err("OCSP response headers exceeded the header bound".into());
    }
    let mut lines = response[..split].split(|byte| *byte == b'\n');
    let status_line = lines
        .next()
        .ok_or_else(|| "OCSP response has no status line".to_string())?;
    if status_line.len() > MAX_STATUS_LINE_BYTES {
        return Err("OCSP response status line exceeded the bound".into());
    }
    let status_line = std::str::from_utf8(status_line)
        .map_err(|_| "OCSP response status line is not ASCII".to_string())?
        .trim_end_matches('\r');
    let mut parts = status_line.split_whitespace();
    let version = parts.next().unwrap_or_default();
    let status = parts.next().unwrap_or_default();
    if !version.starts_with("HTTP/1.") {
        return Err(format!("unexpected OCSP response protocol {version:?}"));
    }
    if status != "200" {
        return Err(format!(
            "OCSP responder answered HTTP status {status} instead of 200"
        ));
    }
    let mut chunked = false;
    let mut content_length = None;
    for line in lines {
        let line = std::str::from_utf8(line)
            .map_err(|_| "OCSP response header is not ASCII".to_string())?
            .trim_end_matches('\r');
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if value.eq_ignore_ascii_case("chunked") {
                chunked = true;
            } else {
                return Err(format!("unsupported OCSP transfer encoding {value:?}"));
            }
        } else if name.eq_ignore_ascii_case("content-length") {
            let length: usize = value
                .parse()
                .map_err(|_| format!("invalid OCSP Content-Length {value:?}"))?;
            if length > MAX_RESPONSE_BYTES {
                return Err(format!(
                    "OCSP Content-Length {length} exceeds the {MAX_RESPONSE_BYTES}-byte bound"
                ));
            }
            content_length = Some(length);
        }
    }
    let body = &response[split + 4..];
    let body = if chunked {
        decode_chunked(body)?
    } else {
        match content_length {
            Some(length) => {
                if body.len() < length {
                    return Err(format!(
                        "OCSP response body is truncated: {} of {length} bytes",
                        body.len()
                    ));
                }
                body[..length].to_vec()
            }
            None => {
                return Err(
                    "OCSP response carries neither Content-Length nor chunked encoding".into(),
                );
            }
        }
    };
    if body.is_empty() {
        return Err("OCSP response body is empty".into());
    }
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(format!(
            "OCSP response body exceeded the {MAX_RESPONSE_BYTES}-byte bound"
        ));
    }
    Ok(body)
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| "chunked OCSP response ended inside a size line".to_string())?;
        let size_line = std::str::from_utf8(&body[..line_end])
            .map_err(|_| "chunked OCSP response size is not ASCII".to_string())?;
        let size_text = size_line.split(';').next().unwrap_or_default().trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("invalid chunked OCSP response size {size_text:?}"))?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if out.len() + size > MAX_RESPONSE_BYTES {
            return Err(format!(
                "chunked OCSP response exceeded the {MAX_RESPONSE_BYTES}-byte bound"
            ));
        }
        if body.len() < size + 2 {
            return Err("chunked OCSP response is truncated".into());
        }
        out.extend_from_slice(&body[..size]);
        if &body[size..size + 2] != b"\r\n" {
            return Err("chunked OCSP response is missing its chunk terminator".into());
        }
        body = &body[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufRead;
    use std::net::TcpListener;
    use std::thread;

    fn endpoint() -> Endpoint {
        Endpoint {
            host: "127.0.0.1".into(),
            port: 1,
            path: "/ocsp".into(),
        }
    }

    fn serve_once(
        reply: impl FnOnce(&mut TcpStream, &[u8]) + Send + 'static,
    ) -> (Endpoint, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = std::io::BufReader::new(stream.try_clone().expect("clone"));
            let mut request = Vec::new();
            let mut content_length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read header");
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    content_length = value.trim().parse().expect("content length");
                }
                if line == "\r\n" {
                    break;
                }
            }
            let mut body = vec![0u8; content_length];
            reader.read_exact(&mut body).expect("read body");
            request.extend_from_slice(&body);
            reply(&mut stream, &request);
        });
        (
            Endpoint {
                host: "127.0.0.1".into(),
                port,
                path: "/ocsp".into(),
            },
            handle,
        )
    }

    fn limits() -> Limits {
        Limits {
            timeout: Duration::from_millis(500),
            attempts: 1,
        }
    }

    #[test]
    fn parses_the_operator_endpoint() {
        assert_eq!(
            parse_endpoint("http://127.0.0.1:8888/ocsp").expect("valid"),
            Endpoint {
                host: "127.0.0.1".into(),
                port: 8888,
                path: "/ocsp".into()
            }
        );
        assert_eq!(
            parse_endpoint("http://responder.example").expect("defaults"),
            Endpoint {
                host: "responder.example".into(),
                port: 80,
                path: "/".into()
            }
        );
    }

    #[test]
    fn refuses_urls_outside_the_declared_policy() {
        for (url, needle) in [
            ("https://responder.example/ocsp", "https://"),
            ("ftp://responder.example/ocsp", "http://"),
            ("http://user:pass@responder.example/ocsp", "userinfo"),
            ("http://responder.example/ocsp?nonce=1", "query"),
            ("http://responder.example/ocsp#fragment", "fragment"),
            ("http://:80/ocsp", "no host"),
            ("http://responder.example:/ocsp", "port"),
            ("http://responder.example:abc/ocsp", "not numeric"),
        ] {
            let error = parse_endpoint(url).expect_err(url);
            assert!(error.contains(needle), "{url}: unexpected error {error}");
        }
    }

    #[test]
    fn posts_the_request_and_returns_the_content_length_body() {
        let (endpoint, handle) = serve_once(|stream, request| {
            assert_eq!(request, b"request-der");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbody")
                .expect("reply");
        });
        let body = fetch(&endpoint, b"request-der", limits()).expect("fetch");
        handle.join().expect("server thread");
        assert_eq!(body, b"body");
    }

    #[test]
    fn decodes_a_chunked_body() {
        let (endpoint, handle) = serve_once(|stream, _| {
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                      3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
                )
                .expect("reply");
        });
        let body = fetch(&endpoint, b"request", limits()).expect("fetch");
        handle.join().expect("server thread");
        assert_eq!(body, b"abcde");
    }

    #[test]
    fn rejects_non_200_and_missing_length() {
        let (endpoint, handle) = serve_once(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n")
                .expect("reply");
        });
        let error = fetch(&endpoint, b"request", limits()).expect_err("status");
        handle.join().expect("server thread");
        assert!(error.contains("503"), "unexpected error: {error}");

        let (endpoint, handle) = serve_once(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nbody")
                .expect("reply");
        });
        let error = fetch(&endpoint, b"request", limits()).expect_err("length");
        handle.join().expect("server thread");
        assert!(
            error.contains("Content-Length"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_truncated_and_oversized_bodies() {
        let (endpoint, handle) = serve_once(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nshort")
                .expect("reply");
        });
        let error = fetch(&endpoint, b"request", limits()).expect_err("truncated");
        handle.join().expect("server thread");
        assert!(error.contains("truncated"), "unexpected error: {error}");

        let (endpoint, handle) = serve_once(|stream, _| {
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1048577\r\n\r\n")
                .expect("reply");
        });
        let error = fetch(&endpoint, b"request", limits()).expect_err("oversized");
        handle.join().expect("server thread");
        assert!(error.contains("bound"), "unexpected error: {error}");
    }

    #[test]
    fn times_out_a_silent_responder() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let handle = thread::spawn(move || {
            let (_stream, _) = listener.accept().expect("accept");
            thread::sleep(Duration::from_millis(600));
        });
        let endpoint = Endpoint {
            host: "127.0.0.1".into(),
            port,
            path: "/".into(),
        };
        let error = fetch(
            &endpoint,
            b"request",
            Limits {
                timeout: Duration::from_millis(100),
                attempts: 1,
            },
        )
        .expect_err("timeout");
        assert!(error.contains("timed out"), "unexpected error: {error}");
        handle.join().expect("server thread");
    }

    #[test]
    fn unreachable_responder_reports_after_every_attempt() {
        let error = fetch(
            &Endpoint {
                host: "127.0.0.1".into(),
                port: 1,
                path: "/".into(),
            },
            b"request",
            Limits {
                timeout: Duration::from_millis(100),
                attempts: 2,
            },
        )
        .expect_err("refused");
        assert!(error.contains("2 attempt"), "unexpected error: {error}");
        assert!(endpoint().authority().contains(":1"));
    }
}
