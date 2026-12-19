//! `orx pull-logs`: download recordings from the device's HTTP API to a host
//! directory, with a manifest and SHA-256, skipping entries already pulled
//! unchanged. Per recording it fetches the raw QMDL (`/api/qmdl/{name}`) and the
//! analysis report (`/api/analysis-report/{name}`, NDJSON, best-effort). This
//! is a read-only pull. The device API is unauthenticated by default; when the
//! daemon's `[api_auth]` is configured, [`set_api_auth`] installs an HTTP Basic
//! `Authorization` header that every request below carries (T-OR-081).

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Optional `Authorization` header VALUE (e.g. "Basic dXNlcjpwdw==") sent with
/// every daemon API request. `None`/unset means no header (the daemon is
/// unauthenticated unless its `[api_auth]` is configured).
static API_AUTH: OnceLock<Option<String>> = OnceLock::new();

/// Install the API credential used by all subsequent HTTP requests. Idempotent:
/// the first call wins (orx is a one-shot CLI; `main` sets it once before
/// dispatch). A later call is ignored rather than overwriting.
pub fn set_api_auth(header_value: Option<String>) {
    let _ = API_AUTH.set(header_value);
}

/// Build an HTTP Basic `Authorization` header value from a username and
/// password, e.g. ("user","pass") -> "Basic dXNlcjpwYXNz".
pub fn basic_auth_value(username: &str, password: &str) -> String {
    format!(
        "Basic {}",
        base64_encode(format!("{username}:{password}").as_bytes())
    )
}

/// The `Authorization` request-header LINE to splice into a raw request to
/// `addr` ("Authorization: <value>\r\n"), or empty when no credential is
/// configured. Shared with other raw HTTP clients in this crate (e.g. `probe`).
///
/// Scoped to the Rayhunter daemon port: the credential is only ever sent to
/// `probe::RAYHUNTER_PORT`, so a caller that reuses this client against another
/// service (the stock GoAhead UI on `:80`, a stale `:8081` transfer listener)
/// cannot leak the Rayhunter password to it. orx always reaches the daemon on
/// that port.
pub(crate) fn auth_header_line(addr: SocketAddr) -> String {
    auth_header_line_for(addr, API_AUTH.get().and_then(|a| a.as_deref()))
}

/// Pure core of [`auth_header_line`]: the header line for `auth`, or empty when
/// there is no credential or `addr` is not the daemon port. Tests use this
/// instead of mutating the process-wide, write-once credential.
fn auth_header_line_for(addr: SocketAddr, auth: Option<&str>) -> String {
    match auth {
        Some(v) if addr.port() == crate::probe::RAYHUNTER_PORT => {
            format!("Authorization: {v}\r\n")
        }
        _ => String::new(),
    }
}

/// A request target is spliced verbatim into the request line, so it must be an
/// origin-form path of visible ASCII only: no space, CR, LF or other control
/// byte that could end the request line early or inject a header.
fn check_request_path(path: &str) -> Result<(), String> {
    if path.starts_with('/') && path.bytes().all(|b| b.is_ascii_graphic()) {
        Ok(())
    } else {
        Err(format!(
            "refusing unsafe HTTP request path {:?}",
            path.chars().take(80).collect::<String>()
        ))
    }
}

/// Parse an HTTP/1.x status line (`HTTP/1.1 200 OK`) into its code. Anything
/// that is not an HTTP/1 response is an error rather than a guessed status.
fn parse_status_line(head: &str) -> Result<u16, String> {
    let line = head.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    match (parts.next(), parts.next()) {
        (Some(v), Some(code))
            if (v == "HTTP/1.1" || v == "HTTP/1.0")
                && code.len() == 3
                && code.bytes().all(|b| b.is_ascii_digit()) =>
        {
            code.parse::<u16>()
                .map_err(|_| "malformed HTTP status line".to_string())
        }
        _ => Err("malformed HTTP status line".to_string()),
    }
}

/// A device-supplied token clipped for an error message (headers may be up to
/// 64 KiB; an error should name the value, not reproduce it).
pub(crate) fn clip(s: &str) -> String {
    s.chars().take(64).collect()
}

/// A decimal length field: digits only (`u64::from_str` would also take `+5`).
fn parse_decimal(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

/// Read once from `stream` with the time left before `deadline`, retrying an
/// interrupted read (EINTR is not a transfer failure).
fn read_until_deadline(
    stream: &mut TcpStream,
    buf: &mut [u8],
    deadline: Instant,
    what: &str,
) -> Result<usize, String> {
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("read: deadline exceeded in {what}"));
        }
        stream
            .set_read_timeout(Some(remaining))
            .map_err(|e| format!("set read timeout: {e}"))?;
        match stream.read(buf) {
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("read {what}: {e}")),
        }
    }
}

/// Write all of `data` before `deadline` (the write timeout is the time left,
/// not a fresh full timeout per call), retrying an interrupted write. Each
/// partial write re-arms SO_SNDTIMEO with only the time still left, so a peer
/// that drains slowly cannot stretch the transfer past `deadline` (`write_all`
/// would give every underlying `send` the full original timeout).
pub(crate) fn write_until_deadline(
    stream: &mut TcpStream,
    data: &[u8],
    deadline: Instant,
    what: &str,
) -> Result<(), String> {
    let mut off = 0;
    while off < data.len() {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(format!("write: deadline exceeded in {what}"));
        }
        stream
            .set_write_timeout(Some(remaining))
            .map_err(|e| format!("set write timeout: {e}"))?;
        match stream.write(&data[off..]) {
            Ok(0) => return Err(format!("write {what}: connection closed")),
            Ok(n) => off += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("write {what}: {e}")),
        }
    }
    Ok(())
}

/// Read the response header block. Returns (header bytes incl. the blank line,
/// any body bytes that arrived in the same reads).
fn read_head(stream: &mut TcpStream, deadline: Instant) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut head = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = read_until_deadline(stream, &mut buf, deadline, "headers")?;
        if n == 0 {
            return Err("connection closed before headers completed".into());
        }
        head.extend_from_slice(&buf[..n]);
        if let Some(pos) = find_sub(&head, b"\r\n\r\n") {
            let body = head.split_off(pos + 4);
            return Ok((head, body));
        }
        if head.len() > 64 * 1024 {
            return Err("HTTP headers too large".into());
        }
    }
}

/// Body framing from a response header block. Fails closed on a malformed or
/// conflicting `Content-Length`, an unsupported transfer/content coding, and on
/// a response that carries BOTH `Transfer-Encoding` and `Content-Length` (RFC
/// 9112 6.3: ambiguous framing is a smuggling vector, not something to guess).
fn body_framing(head_str: &str) -> Result<(bool, Option<u64>), String> {
    let mut content_length: Option<u64> = None;
    let mut chunked = false;
    for line in head_str.lines().skip(1) {
        let Some((k, val)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val = val.trim();
        match key.as_str() {
            // Exactly one `Transfer-Encoding: chunked`: an empty or repeated
            // header is ambiguous framing, not something to guess past.
            "transfer-encoding" if chunked => {
                return Err("repeated Transfer-Encoding header".into());
            }
            "transfer-encoding" if val.eq_ignore_ascii_case("chunked") => chunked = true,
            "transfer-encoding" => {
                return Err(format!("unsupported transfer-encoding: {:?}", clip(val)));
            }
            "content-encoding" if !val.is_empty() && !val.eq_ignore_ascii_case("identity") => {
                return Err(format!("unsupported content-encoding: {:?}", clip(val)));
            }
            "content-length" => {
                let len = parse_decimal(val)
                    .ok_or_else(|| format!("invalid Content-Length: {:?}", clip(val)))?;
                if content_length.is_some_and(|prev| prev != len) {
                    return Err("conflicting Content-Length headers".into());
                }
                content_length = Some(len);
            }
            _ => {}
        }
    }
    if chunked && content_length.is_some() {
        return Err("response has both Transfer-Encoding and Content-Length".into());
    }
    Ok((chunked, content_length))
}

/// Minimal standard-alphabet (RFC 4648) base64 encoder with padding. Encoding
/// only -- it never parses untrusted input -- so orx-cli stays dependency-free.
pub(crate) fn base64_encode(input: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((n >> 18) & 63) as usize] as char);
        out.push(ALPHABET[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Build the request-header block for a GET. `auth` is the (possibly empty)
/// `Authorization` line from [`auth_header_line`]. Factored out so the header
/// composition (incl. the optional auth line) is unit-testable.
fn get_request_head(path: &str, addr: SocketAddr, auth: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nAccept: */*\r\n{auth}\r\n")
}

/// Build the request-header block for a POST. `content_type` and `auth` are
/// each a full header line or empty. Factored out for the same reason as
/// [`get_request_head`].
fn post_request_head(
    path: &str,
    addr: SocketAddr,
    content_type: &str,
    auth: &str,
    body_len: usize,
) -> String {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n{content_type}{auth}Content-Length: {body_len}\r\n\r\n"
    )
}

/// Typed outcome of an HTTP GET, so a caller can distinguish a genuine 404 (the
/// resource is absent -- fine for a best-effort fetch) from a transport error,
/// a non-404 status, a truncated transfer, or a local I/O error (all of which
/// must fail closed rather than be treated as "absent").
#[derive(Debug)]
pub enum PullError {
    /// HTTP 404: the resource does not exist.
    NotFound,
    /// Any other non-200 status.
    Http(u16),
    /// Transport, truncation, encoding, or local I/O failure.
    Other(String),
}

impl std::fmt::Display for PullError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PullError::NotFound => write!(f, "HTTP 404 (not found)"),
            PullError::Http(401) => write!(
                f,
                "HTTP 401 (unauthorized: the daemon's [api_auth] is enabled -- set \
                 ORX_API_PASSWORD_FILE (and ORX_API_USER if not admin))"
            ),
            PullError::Http(s) => write!(f, "HTTP {s}"),
            PullError::Other(m) => write!(f, "{m}"),
        }
    }
}

impl From<String> for PullError {
    fn from(s: String) -> Self {
        PullError::Other(s)
    }
}

impl From<&str> for PullError {
    fn from(s: &str) -> Self {
        PullError::Other(s.to_string())
    }
}

/// POST `path` with an empty body and return the response status on a 2xx, else
/// `Err`. For the daemon's action endpoints (e.g. `/api/delete-recording/{name}`,
/// which replies `202 Accepted`). The (bounded) response body is read and
/// discarded. 404 maps to `PullError::NotFound`, like [`http_get_to`].
pub fn http_post(addr: SocketAddr, path: &str, timeout: Duration) -> Result<u16, PullError> {
    post_impl(addr, path, b"", None, timeout)
}

/// POST a JSON body and return the response status on a 2xx. Used for the
/// daemon's config write (`/api/config`). 404 maps to `PullError::NotFound`.
pub fn http_post_json(
    addr: SocketAddr,
    path: &str,
    body: &str,
    timeout: Duration,
) -> Result<u16, PullError> {
    post_impl(
        addr,
        path,
        body.as_bytes(),
        Some("application/json"),
        timeout,
    )
}

fn post_impl(
    addr: SocketAddr,
    path: &str,
    body: &[u8],
    content_type: Option<&str>,
    timeout: Duration,
) -> Result<u16, PullError> {
    const MAX_DRAIN: u64 = 64 * 1024;
    check_request_path(path)?;
    let deadline = Instant::now() + timeout;
    let mut stream =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("connect: {e}"))?;
    let ct = content_type
        .map(|c| format!("Content-Type: {c}\r\n"))
        .unwrap_or_default();
    let req = post_request_head(path, addr, &ct, &auth_header_line(addr), body.len());
    write_until_deadline(&mut stream, req.as_bytes(), deadline, "request")?;
    if !body.is_empty() {
        write_until_deadline(&mut stream, body, deadline, "body")?;
    }

    // Decode ONLY the header block as text: body bytes may share the same read()
    // and need not be UTF-8 (and a multi-byte char could straddle the boundary).
    let (head, early_body) = read_head(&mut stream, deadline)?;
    let head_str = std::str::from_utf8(&head).map_err(|_| "non-UTF-8 HTTP headers".to_string())?;
    let status = parse_status_line(head_str)?;
    if status == 404 {
        return Err(PullError::NotFound);
    }
    if !(200..300).contains(&status) {
        return Err(PullError::Http(status));
    }
    // Drain the (small) body so the peer closes cleanly; bounded and timed. A
    // Content-Length bounds the drain exactly, so a server that keeps the
    // connection open despite `Connection: close` does not stall us until the
    // deadline. Drain errors are not the action's failure: the status is final.
    // A 204 or 205 never has a body (RFC 9110 15.3.5/15.3.6), so there is
    // nothing to drain even without a Content-Length.
    let limit = if status == 204 || status == 205 {
        0
    } else {
        body_framing(head_str)
            .ok()
            .and_then(|(_, cl)| cl)
            .map_or(MAX_DRAIN, |cl| cl.min(MAX_DRAIN))
    };
    let mut drained = early_body.len() as u64;
    let mut buf = [0u8; 8192];
    while drained < limit {
        match read_until_deadline(&mut stream, &mut buf, deadline, "body") {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n as u64,
        }
    }
    Ok(status)
}

/// Recording names are device-supplied; only allow a safe, path- and URL-clean
/// token so a crafted manifest cannot traverse directories or inject a request.
/// A leading `.` (a hidden file) or `-` (read as an option by shell tools run
/// over the pulled directory) is refused too; device names are timestamps.
pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
        && name != "."
        && name != ".."
        && !name.contains("..")
}

/// GET `path` and return the body as a String, capped at `max` bytes (for small
/// JSON responses). A non-2xx status or exceeding the cap is an error.
pub fn http_get_string(
    addr: SocketAddr,
    path: &str,
    max: usize,
    timeout: Duration,
) -> Result<String, String> {
    let mut buf = Vec::new();
    let n = http_get_to(addr, path, &mut buf, max as u64, timeout).map_err(|e| e.to_string())?;
    buf.truncate(n as usize);
    String::from_utf8(buf).map_err(|_| "response is not UTF-8".to_string())
}

/// GET `path`, streaming the response body into `sink` (never buffering it all),
/// bounded by `max` bytes and `timeout`. Returns the number of body bytes
/// written. A non-2xx status is an error; exceeding `max` is an error.
pub fn http_get_to(
    addr: SocketAddr,
    path: &str,
    sink: &mut dyn Write,
    max: u64,
    timeout: Duration,
) -> Result<u64, PullError> {
    check_request_path(path)?;
    let deadline = Instant::now() + timeout;
    let mut stream =
        TcpStream::connect_timeout(&addr, timeout).map_err(|e| format!("connect: {e}"))?;
    // HTTP/1.1 so the daemon frames a streamed body with chunked encoding (an
    // explicit 0-chunk terminator we can use to detect truncation), rather than
    // HTTP/1.0 close-delimited, where a mid-transfer close looks like a clean EOF.
    let req = get_request_head(path, addr, &auth_header_line(addr));
    write_until_deadline(&mut stream, req.as_bytes(), deadline, "request")?;

    // Read until we have the full header block, then stream the body.
    let (head, body_start) = read_head(&mut stream, deadline)?;
    let head_str = std::str::from_utf8(&head).map_err(|_| "non-UTF-8 HTTP headers".to_string())?;
    let status = parse_status_line(head_str)?;
    // Require exactly 200: 204 (no content) and 206 (partial) would otherwise
    // save an empty/partial file and record it as a complete download. A genuine
    // 404 is reported as NotFound so a best-effort caller can treat it as absent.
    if status == 404 {
        return Err(PullError::NotFound);
    }
    if status != 200 {
        return Err(PullError::Http(status));
    }
    // Determine the body framing (fails closed on invalid/ambiguous framing or
    // a content-encoding we would write verbatim).
    let (chunked, content_length) = body_framing(head_str)?;

    if chunked {
        return read_chunked_body(&mut stream, body_start, sink, max, deadline)
            .map_err(PullError::Other);
    }
    // Not chunked: a Content-Length lets us verify completion; without one, an
    // HTTP/1.1 close-delimited body cannot be told apart from a truncated one, so
    // fail closed rather than record a possibly-partial file as complete.
    let Some(expected) = content_length else {
        return Err("response has neither Content-Length nor chunked encoding; \
                    cannot verify a complete transfer"
            .into());
    };
    // Refuse an oversized body up front rather than streaming `max` bytes of it.
    if expected > max {
        return Err(format!("response of {expected} bytes exceeds the {max}-byte cap").into());
    }
    let mut buf = [0u8; 8192];
    let mut written = 0u64;
    let mut emit = |data: &[u8], written: &mut u64| -> Result<(), String> {
        *written += data.len() as u64;
        if *written > max {
            return Err(format!("response exceeded {max} bytes"));
        }
        sink.write_all(data).map_err(|e| format!("write body: {e}"))
    };
    emit(&body_start, &mut written)?;
    while written < expected {
        match read_until_deadline(&mut stream, &mut buf, deadline, "body")? {
            0 => return Err(format!("truncated: got {written} of {expected} bytes").into()),
            n => emit(&buf[..n], &mut written)?,
        }
    }
    if written != expected {
        return Err(format!("overlong: got {written}, expected {expected} bytes").into());
    }
    Ok(written)
}

/// Decode an HTTP/1.1 chunked body, streaming chunk data to `sink`. Requires the
/// terminating zero-size chunk: a connection that closes before it is a
/// truncated transfer (error), not a clean EOF.
fn read_chunked_body(
    stream: &mut TcpStream,
    initial: Vec<u8>,
    sink: &mut dyn Write,
    max: u64,
    deadline: Instant,
) -> Result<u64, String> {
    let mut buf = initial;
    let mut rbuf = [0u8; 8192];
    let mut written = 0u64;
    // Read one more socket chunk into `buf`; Err if the peer closes early.
    let mut fill = |stream: &mut TcpStream, buf: &mut Vec<u8>| -> Result<(), String> {
        match read_until_deadline(stream, &mut rbuf, deadline, "chunked body")? {
            0 => Err("truncated: connection closed mid-chunk".to_string()),
            n => {
                buf.extend_from_slice(&rbuf[..n]);
                Ok(())
            }
        }
    };
    loop {
        // Parse the chunk-size line.
        let line_end = loop {
            if let Some(p) = find_sub(&buf, b"\r\n") {
                break p;
            }
            if buf.len() > 64 * 1024 {
                return Err("chunk size line too long".to_string());
            }
            fill(stream, &mut buf)?;
        };
        let size_field = &buf[..line_end];
        // A chunk-size line may carry `;ext`; take the hex before any ';'.
        let hex = size_field
            .split(|&b| b == b';')
            .next()
            .unwrap_or(size_field);
        let hex = std::str::from_utf8(hex)
            .map_err(|_| "bad chunk size".to_string())?
            .trim();
        // Hex digits only: `from_str_radix` would also accept a leading `+`.
        let size = Some(hex)
            .filter(|h| !h.is_empty() && h.len() <= 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|h| u64::from_str_radix(h, 16).ok())
            .ok_or_else(|| format!("bad chunk size {hex:?}"))?;
        buf.drain(..line_end + 2);
        if size == 0 {
            // Last chunk: consume the (normally empty) trailer section up to its
            // terminating blank line, so the message is complete, not just begun.
            // Bounded in TOTAL, not per line: endless short trailer lines must not
            // run until the deadline.
            const MAX_TRAILER: usize = 64 * 1024;
            let mut trailer = 0usize;
            loop {
                let end = loop {
                    if let Some(p) = find_sub(&buf, b"\r\n") {
                        break p;
                    }
                    if trailer + buf.len() > MAX_TRAILER {
                        return Err("chunked trailer too long".to_string());
                    }
                    fill(stream, &mut buf)?;
                };
                trailer += end + 2;
                if trailer > MAX_TRAILER {
                    return Err("chunked trailer too long".to_string());
                }
                buf.drain(..end + 2);
                if end == 0 {
                    return Ok(written); // blank line: message complete
                }
            }
        }
        // Stream `size` data bytes, reading more as needed.
        let mut need = size;
        while need > 0 {
            if buf.is_empty() {
                fill(stream, &mut buf)?;
            }
            let take = need.min(buf.len() as u64) as usize;
            written += take as u64;
            if written > max {
                return Err(format!("response exceeded {max} bytes"));
            }
            sink.write_all(&buf[..take])
                .map_err(|e| format!("write body: {e}"))?;
            buf.drain(..take);
            need -= take as u64;
        }
        // Consume the CRLF after the chunk data.
        while buf.len() < 2 {
            fill(stream, &mut buf)?;
        }
        if &buf[..2] != b"\r\n" {
            return Err("malformed chunk terminator".to_string());
        }
        buf.drain(..2);
    }
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    (0..=hay.len() - needle.len()).find(|&i| &hay[i..i + needle.len()] == needle)
}

/// One recording to pull, parsed from the manifest.
struct Recording {
    name: String,
    /// Manifest-reported (compressed, on-device) size; `None` if the field is
    /// absent -- then the recording is never treated as "unchanged" (no skip).
    qmdl_size: Option<u64>,
    completed: bool,
}

/// Parse `/api/qmdl-manifest` into the recordings to pull: the completed
/// `entries` plus the live `current_entry` if present.
fn parse_manifest(body: &str) -> Result<Vec<Recording>, String> {
    let v = crate::json::parse(body).map_err(|e| format!("manifest JSON: {e}"))?;
    // Fail closed: the manifest must be an object with an `entries` array. A bare
    // `{}` or an error object returned with 200 must not parse as "no recordings"
    // (which would then overwrite the local state as empty).
    let entries = v
        .get("entries")
        .and_then(|e| e.as_array())
        .ok_or_else(|| "manifest has no `entries` array (unexpected response?)".to_string())?;
    let mut out = Vec::new();
    // `completed` is determined by POSITION, not `stop_reason`: the daemon keeps
    // finished recordings in `entries` and the live one in `current_entry`, and
    // some daemon versions leave `stop_reason` null on finished entries too. A
    // recording in `entries` is final, so its `qmdl_size_bytes` is stable and the
    // skip-if-unchanged check is sound.
    let mut seen = std::collections::BTreeSet::new();
    let mut take = |entry: &crate::json::Json, completed: bool| -> Result<(), String> {
        let name = entry
            .get("name")
            .and_then(|n| n.as_str())
            .ok_or_else(|| "manifest entry missing name".to_string())?
            .to_string();
        if !safe_name(&name) {
            return Err(format!(
                "unsafe recording name in manifest: {:?}",
                clip(&name)
            ));
        }
        // Duplicate names would make two recordings share one `<name>.qmdl` and
        // corrupt PULL-MANIFEST.txt / .orx-pull-state -- fail closed.
        if !seen.insert(name.clone()) {
            return Err(format!("duplicate recording name in manifest: {name:?}"));
        }
        let qmdl_size = entry.get("qmdl_size_bytes").and_then(|s| s.as_u64());
        out.push(Recording {
            name,
            qmdl_size,
            completed,
        });
        Ok(())
    };
    for e in entries {
        take(e, true)?;
    }
    if let Some(cur) = v.get("current_entry").filter(|c| !c.is_null()) {
        take(cur, false)?;
    }
    Ok(out)
}

/// Download `path` to `dest` atomically: stream to a unique per-run temp beside
/// it ([`create_temp_beside`]: two concurrent `pull-logs` runs on one directory
/// never share or delete each other's temp), then rename on a complete
/// transfer; remove the temp on any failure (so a partial file is never left as
/// `dest`). Returns the number of bytes written.
fn download_to(
    addr: SocketAddr,
    path: &str,
    dest: &Path,
    max: u64,
    timeout: Duration,
) -> Result<u64, PullError> {
    // Captures hold subscriber identifiers (IMSI/IMEI): the temp is created
    // fresh, O_EXCL, mode 0600.
    let (tmp, mut f) = create_temp_beside(dest)?;
    let result = http_get_to(addr, path, &mut f, max, timeout).and_then(|n| {
        f.sync_all()
            .map_err(|e| PullError::Other(format!("sync {}: {e}", tmp.display())))?;
        drop(f);
        std::fs::rename(&tmp, dest)
            .map_err(|e| PullError::Other(format!("rename {}: {e}", tmp.display())))?;
        Ok(n)
    });
    if result.is_err() {
        // Never leave a partial capture behind, including after a failed rename.
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// sha256 of a local file, hashed incrementally in 64 KiB chunks (never loading
/// the whole capture into RAM).
pub fn file_sha256(path: &Path) -> Result<String, String> {
    let f = std::fs::File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    reader_sha256(f, path)
}

/// `O_NONBLOCK` for `open(2)` (orx-cli carries no `libc`): 0o4000 on Linux
/// (every architecture orx-cli is built for; MIPS differs and is not one),
/// 0x0004 on macOS and the BSDs. Used so a FIFO swapped in for a checked
/// regular file cannot block an open waiting for its other end.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) const O_NONBLOCK: i32 = 0o4000;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
pub(crate) const O_NONBLOCK: i32 = 0x0004;
// Anywhere the value is not known to be one of the above, refuse to build
// rather than pass a wrong flag to open(2).
#[cfg(any(
    all(
        any(target_os = "linux", target_os = "android"),
        any(
            target_arch = "mips",
            target_arch = "mips64",
            target_arch = "sparc",
            target_arch = "sparc64"
        )
    ),
    not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))
))]
compile_error!("orx-cli: O_NONBLOCK is not known for this target; add its value in pull.rs");

/// Open `path` for reading only if it is a regular file, never through a
/// symlink. Portable (no arch-specific `O_NOFOLLOW`): `lstat`, open, `fstat`,
/// then `lstat` again. The descriptor must be the `(dev, ino)` the path names
/// as a regular file BOTH before and after the open, so a file renamed away
/// and replaced by a symlink to it (same inode behind the link) is refused.
/// `Ok(None)` when the path does not exist, including when it disappears
/// during the check; an error for a symlink, a non-regular file, or a swap.
pub(crate) fn open_regular_nofollow(path: &Path) -> Result<Option<std::fs::File>, String> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let lstat_regular = |what: &str| -> Result<Option<std::fs::Metadata>, String> {
        match std::fs::symlink_metadata(path) {
            Ok(m) if !m.file_type().is_file() => {
                Err(format!("{} is not a regular file{what}", path.display()))
            }
            Ok(m) => Ok(Some(m)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("stat {}: {e}", path.display())),
        }
    };
    let Some(pre) = lstat_regular("")? else {
        return Ok(None);
    };
    // Non-blocking, so a FIFO swapped in after the lstat cannot hang the open
    // (it is then refused by the identity checks). O_NONBLOCK has no effect on
    // reads from a regular file.
    let f = match std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("read {}: {e}", path.display())),
    };
    let fd = f
        .metadata()
        .map_err(|e| format!("stat {}: {e}", path.display()))?;
    let Some(post) = lstat_regular(" (changed while being opened)")? else {
        return Ok(None);
    };
    let same = |m: &std::fs::Metadata| m.dev() == fd.dev() && m.ino() == fd.ino();
    if fd.is_file() && same(&pre) && same(&post) {
        Ok(Some(f))
    } else {
        Err(format!("{} changed while being opened", path.display()))
    }
}

/// SHA-256 of an open file, streamed.
pub(crate) fn reader_sha256(f: impl Read, what: &Path) -> Result<String, String> {
    reader_sha256_len(f, what).map(|(h, _)| h)
}

/// [`reader_sha256`] plus the number of bytes hashed, from the same pass, so a
/// size recorded beside the hash always describes exactly the hashed bytes
/// (a file still growing cannot give a size that disagrees with its hash).
pub(crate) fn reader_sha256_len(mut f: impl Read, what: &Path) -> Result<(String, u64), String> {
    let mut h = crate::sha256::Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut len = 0u64;
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("read {}: {e}", what.display()))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        len += n as u64;
    }
    Ok((crate::sha256::hex_of(h), len))
}

/// [`file_sha256`] of a regular file opened with [`open_regular_nofollow`]:
/// `Ok(None)` when absent, an error for a symlink or non-regular file.
pub(crate) fn regular_file_sha256(path: &Path) -> Result<Option<String>, String> {
    match open_regular_nofollow(path)? {
        Some(f) => reader_sha256(f, path).map(Some),
        None => Ok(None),
    }
}

pub struct PullOutcome {
    pub pulled: usize,
    pub skipped: usize,
    pub bytes: u64,
    /// Where this pull stored the daemon's log (T-OR-192); `None` when the
    /// daemon has no log route or the fetch failed (a warning says which).
    pub daemon_log: Option<PathBuf>,
}

/// The file-name prefix and extension of a daemon log `orx pull-logs` stores:
/// `rayhunter-log-<UTC YYYYMMDDTHHMMSSZ>.log` (T-OR-192).
pub const DAEMON_LOG_PREFIX: &str = "rayhunter-log-";
const DAEMON_LOG_EXT: &str = "log";
/// The largest daemon log fetched (the device rotates it at 10 MiB).
const MAX_DAEMON_LOG: u64 = 16 * 1024 * 1024;

/// Whether `name` is a daemon log stored by `orx pull-logs`: the prefix, a
/// stamp of digits, `T`, `Z` and `-` (a name collision adds `-<pid>-<n>`), and
/// `.log`. Nothing else in a pull directory has this shape, so no recording
/// consumer (index, reanalyze, purge, cells, bundle) ever reads one.
pub fn is_daemon_log_name(name: &str) -> bool {
    name.strip_prefix(DAEMON_LOG_PREFIX)
        .and_then(|r| r.strip_suffix(".log"))
        .is_some_and(|stamp| {
            stamp.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && stamp
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'T' | b'Z' | b'-'))
        })
}

/// Fetch the daemon's current log (`GET /api/log`, which serves
/// `/data/rayhunter/rayhunter.log`) into a new owner-only file named for the
/// pull time, so a later pull never overwrites it. `rayhunter.log.1` (the log of
/// the previous daemon run) has no API route; it is only reachable over the
/// `:24` shell, which pull-logs never opens. `Ok(None)` on a 404 (a daemon
/// without the route).
fn fetch_daemon_log(
    addr: SocketAddr,
    dir: &Path,
    timeout: Duration,
    now: i64,
) -> Result<Option<PathBuf>, String> {
    let mut body = Vec::new();
    match http_get_to(addr, "/api/log", &mut body, MAX_DAEMON_LOG, timeout) {
        Ok(_) => {}
        Err(PullError::NotFound) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    }
    let stamp: String = crate::subcmd::format_time(now)
        .chars()
        .filter(|c| !matches!(c, '-' | ':'))
        .collect();
    create_exclusive(
        dir,
        &format!("{DAEMON_LOG_PREFIX}{stamp}"),
        DAEMON_LOG_EXT,
        &body,
    )
    .map(Some)
}

/// Download all recordings to `dir`. `completed` recordings already present with
/// the manifest's size are skipped; the live recording is always re-pulled.
pub fn pull_logs(ip: &str, dir: &Path, timeout: Duration) -> Result<PullOutcome, String> {
    let addr = crate::probe::socket(ip, crate::probe::RAYHUNTER_PORT)?;
    pull_logs_at(addr, dir, timeout)
}

/// As [`pull_logs`] but against an explicit address (so tests can use a loopback
/// server on an arbitrary port).
/// Fetch a recording's GPS records (`GET /api/gps-records/{name}`, v2.4.3) into
/// `<name>-gps.ndjson`. A 404 is not an error: an older daemon has no such route,
/// and a recording made before the file existed has none. An empty file is kept:
/// the daemon creates one for every recording, so empty means no fixes (whether or
/// not GPS was on), never that GPS was enabled.
#[allow(clippy::too_many_arguments)]
fn fetch_gps(
    addr: SocketAddr,
    path: &str,
    to: &Path,
    max: u64,
    timeout: Duration,
    outcome: &mut PullOutcome,
    fresh: &mut std::collections::BTreeSet<String>,
    name: &str,
) -> Result<(), String> {
    match download_to(addr, path, to, max, timeout) {
        Ok(n) => {
            outcome.bytes += n;
            fresh.insert(format!("{name}-gps.ndjson"));
            Ok(())
        }
        Err(PullError::NotFound) => Ok(()),
        Err(e) => Err(format!("fetch {name}-gps.ndjson: {e}")),
    }
}

/// The device facts recorded with a pull (`pull-metadata.json`), picked field by
/// field from `/api/system-stats` and `/api/config` so no secret can reach it:
/// versions, OS, device type, capture profile and the detectors that are on. They
/// describe the device when it was pulled, not necessarily when each recording was
/// made. Best effort: a failure is reported and the pull goes on.
fn pull_metadata(stats: &str, config: &str, pulled_at: i64) -> Result<crate::json::Json, String> {
    use crate::json::Json;
    let stats = crate::json::parse(stats)?;
    let config = crate::json::parse(config)?;
    let meta = stats.get("runtime_metadata");
    // Device-supplied text, printed later by `orx cells recordings`: stored with
    // control and invisible characters stripped and the length bounded.
    let text = |v: Option<&Json>| {
        v.and_then(Json::as_str)
            .map(|s| Json::Str(crate::check::san(s)))
    };
    let mut out = Json::Obj(std::collections::BTreeMap::new());
    out.set("pulled_at", Json::Num(pulled_at as f64))?;
    for (key, value) in [
        (
            "release_version",
            text(meta.and_then(|m| m.get("release_version"))),
        ),
        (
            "rayhunter_version",
            text(meta.and_then(|m| m.get("rayhunter_version"))),
        ),
        ("system_os", text(meta.and_then(|m| m.get("system_os")))),
        ("device", text(config.get("device"))),
        ("capture_profile", text(config.get("capture_profile"))),
    ] {
        if let Some(value) = value {
            out.set(key, value)?;
        }
    }
    let detectors: Vec<Json> = match config.get("analyzers") {
        Some(Json::Obj(map)) => map
            .iter()
            .filter(|(_, v)| v.as_bool() == Some(true))
            .map(|(k, _)| Json::Str(crate::check::san(k)))
            .collect(),
        _ => Vec::new(),
    };
    out.set("detectors", Json::Arr(detectors))?;
    Ok(out)
}

/// Remove a previous pull's `pull-metadata.json` before this pull writes anything,
/// so no new recording can sit beside an earlier pull's facts, even if the pull
/// fails part-way or the new snapshot cannot be taken.
fn drop_pull_metadata(dir: &Path) -> Result<(), String> {
    let path = dir.join("pull-metadata.json");
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("remove the old {}: {e}", path.display())),
    }
}

fn write_pull_metadata(addr: SocketAddr, dir: &Path, timeout: Duration) {
    const MAX: usize = 256 * 1024;
    let path = dir.join("pull-metadata.json");
    let result = (|| -> Result<(), String> {
        let stats = http_get_string(addr, "/api/system-stats", MAX, timeout)
            .map_err(|e| format!("fetch system stats: {e}"))?;
        let config = http_get_string(addr, "/api/config", MAX, timeout)
            .map_err(|e| format!("fetch config: {e}"))?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let meta = pull_metadata(&stats, &config, now)?;
        write_atomic(&path, meta.to_json().as_bytes())
    })();
    if let Err(e) = result {
        eprintln!("warning: pull metadata not recorded: {e}");
    }
}

pub fn pull_logs_at(
    addr: SocketAddr,
    dir: &Path,
    timeout: Duration,
) -> Result<PullOutcome, String> {
    const MAX_MANIFEST: usize = 4 * 1024 * 1024;
    const MAX_QMDL: u64 = 512 * 1024 * 1024;
    const MAX_GPS: u64 = 16 * 1024 * 1024;
    // Any directory this creates is 0700: the captures inside hold subscriber
    // identifiers. (An existing directory keeps the permissions its owner chose.)
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(|e| format!("create {}: {e}", dir.display()))?;
    }

    let body = http_get_string(addr, "/api/qmdl-manifest", MAX_MANIFEST, timeout)
        .map_err(|e| format!("fetch manifest: {e}"))?;
    let recordings = parse_manifest(&body)?;

    // Prior pull state: recording name -> the manifest `qmdl_size_bytes` it was
    // last pulled at. The on-device size is COMPRESSED and differs from the
    // decompressed bytes we download, so we skip by "manifest size unchanged
    // since last pull", not by comparing file lengths.
    let state_path = dir.join(".orx-pull-state");
    let prior = read_pull_state(&state_path);

    let mut outcome = PullOutcome {
        pulled: 0,
        skipped: 0,
        bytes: 0,
        daemon_log: None,
    };
    let mut manifest_lines = Vec::new();
    let mut new_state: Vec<(String, u64)> = Vec::new();
    // Files written by THIS run; everything else in `dir` is re-checked against
    // the previous manifest below rather than blindly re-hashed into it.
    let mut fresh: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let manifest_path = dir.join("PULL-MANIFEST.txt");
    let prior_manifest = read_pull_manifest(&manifest_path)?;
    drop_pull_metadata(dir)?;
    for r in &recordings {
        let qmdl = dir.join(format!("{}.qmdl", r.name));
        let nd = dir.join(format!("{}.ndjson", r.name));
        let nd_path = format!("/api/analysis-report/{}", r.name);
        let gps = dir.join(format!("{}-gps.ndjson", r.name));
        let gps_path = format!("/api/gps-records/{}", r.name);
        // Skippable only when the recording is completed, its manifest size is
        // known and unchanged since the last pull, and its QMDL is on disk.
        let unchanged = r.completed
            && r.qmdl_size.is_some()
            && prior.get(r.name.as_str()).copied() == r.qmdl_size
            && is_regular_file(&qmdl);
        if unchanged {
            outcome.skipped += 1;
            // Re-fetch the analysis report only if it's missing (a prior transient
            // failure, or a live->completed transition left it absent/stale).
            if !is_regular_file(&nd) {
                // Re-fetch a missing report. A genuine 404 means it does not exist
                // yet (fine); any other failure (5xx, timeout, truncation, I/O)
                // must fail closed rather than be silently swallowed.
                match download_to(addr, &nd_path, &nd, MAX_QMDL, timeout) {
                    Ok(nb) => {
                        outcome.bytes += nb;
                        fresh.insert(format!("{}.ndjson", r.name));
                    }
                    Err(PullError::NotFound) => {}
                    Err(e) => return Err(format!("fetch {}.ndjson: {e}", r.name)),
                }
            }
            if !is_regular_file(&gps) {
                fetch_gps(
                    addr,
                    &gps_path,
                    &gps,
                    MAX_GPS,
                    timeout,
                    &mut outcome,
                    &mut fresh,
                    &r.name,
                )?;
            }
        } else {
            let nq = download_to(
                addr,
                &format!("/api/qmdl/{}", r.name),
                &qmdl,
                MAX_QMDL,
                timeout,
            )
            .map_err(|e| format!("download {}.qmdl: {e}", r.name))?;
            outcome.pulled += 1;
            outcome.bytes += nq;
            fresh.insert(format!("{}.qmdl", r.name));
            // Analysis report (NDJSON): a genuine 404 means it does not exist yet
            // (drop any stale local copy, not an error); any other failure must
            // fail closed so a transient error is never reported as success.
            match download_to(addr, &nd_path, &nd, MAX_QMDL, timeout) {
                Ok(nb) => {
                    outcome.bytes += nb;
                    fresh.insert(format!("{}.ndjson", r.name));
                }
                Err(PullError::NotFound) => {
                    let _ = std::fs::remove_file(&nd);
                }
                Err(e) => return Err(format!("fetch {}.ndjson: {e}", r.name)),
            }
            fetch_gps(
                addr,
                &gps_path,
                &gps,
                MAX_GPS,
                timeout,
                &mut outcome,
                &mut fresh,
                &r.name,
            )?;
        }
        // Record skippable state for a completed recording whose QMDL is present
        // at a known size, so the live recording is re-pulled next run. A missing
        // NDJSON does not force the (large) QMDL to be downloaded again: the skip
        // branch above re-tries just the report.
        if let (true, Some(sz)) = (r.completed && is_regular_file(&qmdl), r.qmdl_size) {
            new_state.push((r.name.clone(), sz));
        }
    }
    // The daemon's own log (T-OR-192). Best effort, like the metadata: a failure
    // is reported and the recordings already pulled are kept.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    match fetch_daemon_log(addr, dir, timeout, now) {
        Ok(Some(path)) => {
            if let Some(n) = path.file_name().and_then(|n| n.to_str()) {
                fresh.insert(n.to_string());
            }
            outcome.bytes += std::fs::metadata(&path).map_or(0, |m| m.len());
            outcome.daemon_log = Some(path);
        }
        Ok(None) => eprintln!("note: the daemon has no /api/log route; its log was not pulled"),
        Err(e) => eprintln!("warning: daemon log not pulled: {e}"),
    }
    write_pull_metadata(addr, dir, timeout);
    // Build the manifest from EVERY .qmdl/.ndjson and pulled daemon log present
    // in `dir`, not only this run's, so a previously pulled capture that has
    // since been purged off the device keeps its entry (its file is still here).
    // Written atomically.
    for entry in std::fs::read_dir(dir).map_err(|e| format!("read {}: {e}", dir.display()))? {
        let path = entry.map_err(|e| format!("read dir entry: {e}"))?.path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let capture_name =
            name.ends_with(".qmdl") || name.ends_with(".ndjson") || is_daemon_log_name(name);
        // Never hash THROUGH a symlink into the manifest `purge --pulled`
        // trusts: a capture-named symlink fails closed (as `orx verify` does).
        if capture_name
            && std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink())
        {
            return Err(format!(
                "{} is a symlink; refusing to record it in the pull manifest",
                path.display()
            ));
        }
        if capture_name && is_regular_file(&path) {
            let sha = file_sha256(&path)?;
            // A file this run did not download keeps its recorded hash only if it
            // still matches: a local copy that changed since it was pulled
            // (corruption, tampering) must not be re-blessed with a fresh hash,
            // since `orx purge --pulled` trusts this manifest before deleting
            // the device copy.
            if !fresh.contains(name)
                && let Some(prev) = prior_manifest.get(name)
                && !prev.eq_ignore_ascii_case(&sha)
            {
                return Err(format!(
                    "{name} no longer matches its PULL-MANIFEST.txt hash (changed since it \
                     was pulled); refusing to re-record it -- inspect or remove the file"
                ));
            }
            manifest_lines.push(format!("{sha}  {name}"));
        }
    }
    // By file name (each line is `<sha256>  <name>`), not by digest, so the
    // manifest reads in the same order as the directory.
    manifest_lines.sort_by(|a, b| {
        a.split_once("  ")
            .map(|x| x.1)
            .cmp(&b.split_once("  ").map(|x| x.1))
    });
    let mut manifest = format!(
        "# orx pull-logs manifest\n# {} file(s) held locally\n",
        manifest_lines.len()
    );
    for l in &manifest_lines {
        manifest.push_str(l);
        manifest.push('\n');
    }
    write_atomic(&manifest_path, manifest.as_bytes())?;
    let state_text: String = new_state
        .iter()
        .map(|(n, s)| format!("{n}\t{s}\n"))
        .collect();
    write_atomic(&state_path, state_text.as_bytes())?;
    Ok(outcome)
}

/// True only for a regular file reached WITHOUT following a final symlink
/// (`Path::is_file` follows one, so a planted link in a pull directory would
/// otherwise be hashed or trusted as the capture it points at).
pub(crate) fn is_regular_file(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file())
}

/// Create `<dir>/<stem>.<ext>` exclusively (`O_CREAT|O_EXCL`, mode 0600), write
/// `body` and fsync it. A record file is never overwritten -- an earlier one may be
/// the only copy of an older state -- so on a name collision a pid + attempt suffix
/// is added and the create retried. A failed write removes our own partial file
/// rather than leave a truncated record behind. Used for config snapshots and the
/// harden undo record.
pub(crate) fn create_exclusive(
    dir: &Path,
    stem: &str,
    ext: &str,
    body: &[u8],
) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    for attempt in 0u32..16 {
        let name = if attempt == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{}-{attempt}.{ext}", std::process::id())
        };
        let path = dir.join(name);
        let mut f = match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
        {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("cannot create {}: {e}", path.display())),
        };
        if let Err(e) = f.write_all(body).and_then(|()| f.sync_all()) {
            let _ = std::fs::remove_file(&path);
            return Err(format!("cannot write {}: {e}", path.display()));
        }
        return Ok(path);
    }
    Err(format!(
        "could not pick an unused name for {stem}.{ext} in {}",
        dir.display()
    ))
}

/// Create a fresh, unique temp file beside `path` for an atomic replace: pid +
/// a process-local counter + a clock nonce in the name, so repeated or
/// concurrent writers (two `pull-logs` runs on one directory) and a shared dir
/// never collide; created with O_EXCL (never follows or clobbers a planted
/// symlink, fails closed if the name is pre-created; a collision is retried
/// under a new name) and mode 0600 (the data may be sensitive -- captures hold
/// IMSI/IMEI, a config snapshot a private topic URL).
pub(crate) fn create_temp_beside(path: &Path) -> Result<(PathBuf, std::fs::File), String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    // Cap the embedded name (on a char boundary) so the temp filename stays well
    // under NAME_MAX (255 bytes) even for a long target name.
    let short: String = name.chars().take(48).collect();
    let mut last_err = None;
    for _ in 0..8 {
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let tmp = path.with_file_name(format!(".{short}.{}.{seq}.{nonce}.tmp", std::process::id()));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)
        {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last_err = Some(e),
            Err(e) => return Err(format!("create {}: {e}", tmp.display())),
        }
    }
    Err(format!(
        "create temp beside {}: {}",
        path.display(),
        last_err.map_or_else(|| "no attempt".to_string(), |e| e.to_string())
    ))
}

/// Write `data` to `path` atomically (temp in the same dir, then rename), so a
/// crash or ENOSPC never leaves a truncated manifest/state file.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let (tmp, mut f) = create_temp_beside(path)?;

    // Write + fsync (propagate flush/ENOSPC errors: renaming an incompletely
    // written file would defeat the crash-safety guarantee), then CLOSE the
    // handle before the rename so no open fd is held across rename/unlink.
    let written = f
        .write_all(data)
        .map_err(|e| format!("write {}: {e}", tmp.display()))
        .and_then(|()| {
            f.sync_all()
                .map_err(|e| format!("sync {}: {e}", tmp.display()))
        });
    drop(f);
    let result = written.and_then(|()| {
        std::fs::rename(&tmp, path).map_err(|e| format!("rename {}: {e}", tmp.display()))
    });
    // On any failure, remove the partial temp (it may hold sensitive data and
    // would otherwise block a retry with EEXIST).
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Largest pull-metadata file (`PULL-MANIFEST.txt`, `.orx-pull-state`) read.
const MAX_PULL_METADATA: u64 = 4 * 1024 * 1024;

/// Read a pull-metadata file: `Ok(None)` when it does not exist. These files are
/// the authority for verification and for `purge --pulled`'s irreversible delete,
/// so the read never trusts a symlink or a non-regular file (lstat pre-check, then
/// the OPEN handle must be the same regular file by dev/ino -- the portable form
/// `verify::read_manifest_text` uses, no arch-specific `O_NOFOLLOW`), and is capped.
pub(crate) fn read_pull_metadata(path: &Path) -> Result<Option<String>, String> {
    use std::io::Read;
    let Some(f) = open_regular_nofollow(path)? else {
        return Ok(None);
    };
    let mut buf = Vec::new();
    f.take(MAX_PULL_METADATA + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if buf.len() as u64 > MAX_PULL_METADATA {
        return Err(format!(
            "{} is larger than {MAX_PULL_METADATA} bytes",
            path.display()
        ));
    }
    String::from_utf8(buf)
        .map(Some)
        .map_err(|_| format!("{} is not UTF-8", path.display()))
}

/// After `orx reanalyze` replaced some reports in a pulled directory, record their new
/// hashes in its `PULL-MANIFEST.txt`, so the next `pull-logs` and `purge --pulled` verify
/// the current files instead of refusing a report that was deliberately rewritten. Only
/// names the manifest already lists are updated; every other line (comments included) is
/// kept byte for byte, and the file is rewritten atomically at mode 0600 (as pull-logs
/// writes it). No manifest: nothing to do.
/// Returns how many entries were updated.
pub fn refresh_pull_manifest(dir: &Path, names: &[String]) -> Result<usize, String> {
    let path = dir.join("PULL-MANIFEST.txt");
    let Some(text) = read_pull_metadata(&path)? else {
        return Ok(0);
    };
    // The existing manifest must be well formed (strict grammar, no duplicates)
    // before anything is rewritten: a corrupt line is an error, not copied through.
    parse_pull_manifest(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut updated = 0;
    let mut out = String::with_capacity(text.len());
    for line in text.lines() {
        // The same (trimmed) grammar the loaders use, so an indented entry is
        // recognised here exactly as `parse_pull_manifest` recognised it above.
        let trimmed = line.trim();
        if !trimmed.starts_with('#')
            && let Some((_, name)) = parse_manifest_line(trimmed)
            && names.iter().any(|n| n == name)
        {
            let file = dir.join(name);
            if !is_regular_file(&file) {
                return Err(format!(
                    "{} is not a regular file; not re-hashing it",
                    file.display()
                ));
            }
            let sha = file_sha256(&file)?;
            out.push_str(&format!("{sha}  {name}\n"));
            updated += 1;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if updated == 0 {
        return Ok(0);
    }
    // The same writer pull-logs uses for this file: a unique O_EXCL temp at mode
    // 0600, fsynced, then renamed into place.
    write_atomic(&path, out.as_bytes())?;
    Ok(updated)
}

/// Read a previous `PULL-MANIFEST.txt` (`<sha256>  <name>` lines) into a map. A
/// missing file is an empty map (first pull); an unreadable one is an error,
/// since the hashes are what the next run verifies untouched files against.
fn read_pull_manifest(path: &Path) -> Result<std::collections::BTreeMap<String, String>, String> {
    let Some(text) = read_pull_metadata(path)? else {
        return Ok(Default::default());
    };
    parse_pull_manifest(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Parse a whole `PULL-MANIFEST.txt` into `name -> sha256`. The ONE loader both
/// pull-logs and `orx purge --pulled` use, so they cannot disagree on a line:
/// each line is trimmed, blank and `#` lines are skipped, and anything else must
/// match [`parse_manifest_line`]. Fails closed on a malformed line or a
/// DUPLICATE name (last-wins would let a later line silently replace the hash
/// an earlier one pinned).
pub(crate) fn parse_pull_manifest(
    text: &str,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut map = std::collections::BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // A corrupted line must not silently exempt a file from the hash check.
        let Some((sha, name)) = parse_manifest_line(line) else {
            return Err(format!(
                "line {} is malformed (expected `<sha256>  <name>`): {:?}",
                i + 1,
                crate::check::san(&line.chars().take(80).collect::<String>())
            ));
        };
        if map.insert(name.to_string(), sha.to_string()).is_some() {
            return Err(format!(
                "line {} repeats the entry {:?}",
                i + 1,
                crate::check::san(name)
            ));
        }
    }
    Ok(map)
}

/// Parse a whole `.orx-pull-state` (`name<TAB>qmdl_size_bytes` lines) into a
/// map, with the same line trimming as [`parse_pull_manifest`]. Strict: a
/// malformed line or a duplicate name is an error (it is the authority for
/// `orx purge --pulled`'s irreversible delete).
pub(crate) fn parse_pull_state(
    text: &str,
) -> Result<std::collections::BTreeMap<String, u64>, String> {
    let mut map = std::collections::BTreeMap::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let parsed = line.split_once('\t').and_then(|(n, s)| {
            let (n, s) = (n.trim(), s.trim());
            (!n.is_empty() && !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .then(|| s.parse::<u64>().ok().map(|sz| (n, sz)))
                .flatten()
        });
        let Some((name, size)) = parsed else {
            return Err(format!("line {} is malformed", i + 1));
        };
        if map.insert(name.to_string(), size).is_some() {
            return Err(format!(
                "line {} repeats the entry {:?}",
                i + 1,
                crate::check::san(name)
            ));
        }
    }
    Ok(map)
}

/// One `PULL-MANIFEST.txt` entry, `<64 hex sha256>  <name>`, as `(sha, name)` with the
/// name trimmed; `None` for anything else. Shared by pull-logs and `purge --pulled`
/// so both enforce one grammar. Comment and blank lines are the caller's to skip.
pub fn parse_manifest_line(line: &str) -> Option<(&str, &str)> {
    let (sha, name) = line.split_once("  ")?;
    let name = name.trim();
    // A name is one plain file in the pull directory: no separator, no `.`/`..`,
    // no control or invisible characters (a crafted line must not make
    // `dir.join(name)` escape the directory or hash an absolute path).
    let plain = !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name
            .chars()
            .any(|c| c.is_control() || crate::check::is_invisible_format(c));
    (sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) && plain).then_some((sha, name))
}

/// Read the prior pull state for skip decisions. Missing, unreadable or invalid
/// (a malformed line or a duplicate name) -> empty: the safe direction here is
/// to re-download, never to skip on state that cannot be trusted.
fn read_pull_state(path: &Path) -> std::collections::BTreeMap<String, u64> {
    read_pull_metadata(path)
        .ok()
        .flatten()
        .and_then(|t| parse_pull_state(&t).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn base64_encode_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        // A byte that exercises the '+' and '/' alphabet slots.
        assert_eq!(base64_encode(&[0xfb, 0xff, 0xbf]), "+/+/");
    }

    #[test]
    fn basic_auth_value_encodes_user_colon_pass() {
        assert_eq!(basic_auth_value("user", "pass"), "Basic dXNlcjpwYXNz");
        // A password containing ':' is preserved (split is the daemon's job).
        assert_eq!(basic_auth_value("admin", "a:b"), "Basic YWRtaW46YTpi");
    }

    #[test]
    fn request_heads_include_auth_line_only_when_present() {
        let addr: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let g = get_request_head("/api/x", addr, "");
        assert!(!g.contains("Authorization"));
        assert!(g.starts_with("GET /api/x HTTP/1.1\r\n"));
        assert!(g.ends_with("\r\n\r\n"));

        let g = get_request_head("/api/x", addr, "Authorization: Basic dXNlcjpwYXNz\r\n");
        assert!(g.contains("Authorization: Basic dXNlcjpwYXNz\r\n"));
        assert!(g.ends_with("\r\n\r\n"), "header block must still terminate");

        let p = post_request_head("/api/y", addr, "", "", 0);
        assert!(!p.contains("Authorization"));
        assert!(p.contains("Content-Length: 0\r\n"));
        let p = post_request_head(
            "/api/y",
            addr,
            "Content-Type: application/json\r\n",
            "Authorization: Basic abc\r\n",
            7,
        );
        assert!(p.contains("Content-Type: application/json\r\n"));
        assert!(p.contains("Authorization: Basic abc\r\n"));
        assert!(p.contains("Content-Length: 7\r\n"));
    }

    #[test]
    fn auth_header_line_is_scoped_to_the_daemon_port() {
        // Exercises the pure core, so no test mutates the process-wide,
        // write-once credential (which would leak into every other test's
        // requests). The header must go only to the daemon port.
        let auth = Some("Basic dXNlcjpwYXNz");
        let daemon: SocketAddr = format!("127.0.0.1:{}", crate::probe::RAYHUNTER_PORT)
            .parse()
            .unwrap();
        let stock_ui: SocketAddr = "127.0.0.1:80".parse().unwrap();
        let transfer: SocketAddr = "127.0.0.1:8081".parse().unwrap();
        assert_eq!(
            auth_header_line_for(daemon, auth),
            "Authorization: Basic dXNlcjpwYXNz\r\n"
        );
        assert_eq!(
            auth_header_line_for(stock_ui, auth),
            "",
            "must never send the daemon credential to the stock UI port"
        );
        assert_eq!(auth_header_line_for(transfer, auth), "");
        assert_eq!(auth_header_line_for(daemon, None), "");
    }

    #[test]
    fn safe_name_rejects_traversal_and_junk() {
        assert!(safe_name("1795442375"));
        assert!(safe_name("rec-1_v2.qmdl"));
        assert!(!safe_name(""));
        assert!(!safe_name(".."));
        assert!(!safe_name("a/b"));
        assert!(!safe_name("../etc"));
        assert!(!safe_name("a b"));
        assert!(!safe_name(".hidden"));
        assert!(!safe_name("-rf"));
    }

    #[test]
    fn request_path_status_line_and_length_are_strict() {
        assert!(check_request_path("/api/qmdl/1795").is_ok());
        assert!(check_request_path("/api/x\r\nX-Evil: 1").is_err());
        assert!(check_request_path("/a b").is_err());
        assert!(check_request_path("api/x").is_err());
        assert_eq!(parse_status_line("HTTP/1.1 200 OK\r\n"), Ok(200));
        assert_eq!(parse_status_line("HTTP/1.0 404 Not Found"), Ok(404));
        assert!(parse_status_line("ICY 200 OK").is_err());
        assert!(parse_status_line("HTTP/1.1 2000 OK").is_err());
        assert!(parse_status_line("HTTP/1.1 +20 OK").is_err());
        // Only HTTP/1.0 and HTTP/1.1, with the version token exact.
        assert!(parse_status_line("HTTP/1.9 200 OK").is_err());
        assert!(parse_status_line("HTTP/1.1x 200 OK").is_err());
        assert!(parse_status_line("HTTP/1. 200 OK").is_err());
        assert_eq!(parse_status_line("HTTP/1.1 204"), Ok(204));
        assert_eq!(parse_decimal("42"), Some(42));
        assert_eq!(parse_decimal("+42"), None);
        assert_eq!(parse_decimal(""), None);
    }

    #[test]
    fn framing_rejects_ambiguous_and_signed_lengths() {
        assert!(body_framing("HTTP/1.1 200 OK\r\nContent-Length: +5\r\n").is_err());
        assert!(
            body_framing("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Length: 5\r\n")
                .is_err()
        );
        assert_eq!(
            body_framing("HTTP/1.1 200 OK\r\nContent-Length: 5\r\n"),
            Ok((false, Some(5)))
        );
        // An empty or repeated Transfer-Encoding is ambiguous framing too.
        assert!(body_framing("HTTP/1.1 200 OK\r\nTransfer-Encoding: \r\n").is_err());
        assert!(
            body_framing(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: chunked\r\n"
            )
            .is_err()
        );
        // A device-supplied token is clipped in the error, never echoed whole.
        let long = format!(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: {}\r\n",
            "x".repeat(5000)
        );
        let err = body_framing(&long).unwrap_err();
        assert!(err.len() < 200, "error not clipped: {} bytes", err.len());
    }

    #[test]
    fn http_get_to_refuses_oversized_content_length_up_front() {
        let addr = serve_raw("HTTP/1.1 200 OK\r\nContent-Length: 999999\r\n\r\nabc");
        let mut buf = Vec::new();
        let err = http_get_to(addr, "/x", &mut buf, 1024, Duration::from_secs(2))
            .unwrap_err()
            .to_string();
        assert!(err.contains("exceeds"), "got: {err}");
        assert!(buf.is_empty(), "nothing is written before the refusal");
    }

    #[test]
    fn http_get_to_rejects_signed_chunk_size_and_needs_the_final_crlf() {
        let addr = serve_raw(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n+3\r\nabc\r\n0\r\n\r\n",
        );
        let mut buf = Vec::new();
        assert!(http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2)).is_err());
        // A trailer header is consumed up to the blank line.
        let addr = serve_raw(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\nX-T: 1\r\n\r\n",
        );
        let mut buf = Vec::new();
        assert_eq!(
            http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2)).unwrap(),
            3
        );
        // The last chunk without its terminating blank line is incomplete.
        let addr =
            serve_raw("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n0\r\n");
        let mut buf = Vec::new();
        assert!(http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2)).is_err());
    }

    #[test]
    fn http_post_drains_by_content_length_without_waiting_for_close() {
        // The server answers but keeps the connection open; the drain must stop
        // at Content-Length instead of waiting out the (long) deadline.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req);
                let _ = s.write_all(b"HTTP/1.1 202 Accepted\r\nContent-Length: 2\r\n\r\nok");
                let _ = rx.recv(); // hold the socket open until the test ends
            }
        });
        let t0 = Instant::now();
        assert_eq!(
            http_post(addr, "/api/x", Duration::from_secs(20)).unwrap(),
            202
        );
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "drain waited for close"
        );
        let _ = tx.send(());
    }

    #[test]
    fn http_post_drains_nothing_after_a_204_without_content_length() {
        // A 204 has no body; with no Content-Length the drain must not wait for
        // the peer to close (it holds the socket open here).
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req);
                let _ = s.write_all(b"HTTP/1.1 204 No Content\r\n\r\n");
                let _ = rx.recv();
            }
        });
        let t0 = Instant::now();
        assert_eq!(
            http_post(addr, "/api/x", Duration::from_secs(20)).unwrap(),
            204
        );
        assert!(t0.elapsed() < Duration::from_secs(5), "drained a 204");
        let _ = tx.send(());
    }

    #[test]
    fn open_regular_nofollow_refuses_links_and_reports_absence() {
        let d = crate::testutil::TestDir::new("nofollow");
        let f = d.join("f");
        std::fs::write(&f, b"x").unwrap();
        assert!(open_regular_nofollow(&f).unwrap().is_some());
        assert!(open_regular_nofollow(&d.join("missing")).unwrap().is_none());
        // A symlink -- even to the very file just accepted -- is refused.
        let l = d.join("l");
        std::os::unix::fs::symlink(&f, &l).unwrap();
        assert!(open_regular_nofollow(&l).is_err());
        assert!(
            open_regular_nofollow(&d).is_err(),
            "a directory is not regular"
        );
        assert_eq!(
            regular_file_sha256(&f).unwrap(),
            Some(crate::sha256::hex(b"x"))
        );
    }

    #[test]
    fn a_401_explains_how_to_authenticate() {
        assert!(
            PullError::Http(401)
                .to_string()
                .contains("ORX_API_PASSWORD_FILE")
        );
        assert_eq!(PullError::Http(500).to_string(), "HTTP 500");
    }

    #[test]
    fn write_atomic_writes_mode_0600_and_leaves_no_temp() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tmp();
        let target = dir.join("secret-snapshot.json");
        write_atomic(&target, b"topic-secret").unwrap();
        // Restrictive perms (the data may be sensitive) and exact content.
        let meta = std::fs::metadata(&target).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read(&target).unwrap(), b"topic-secret");
        // No temp file is left behind on success.
        let leftover: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(leftover.is_empty(), "leftover temp files: {leftover:?}");
        // A second write (unique temp name) overwrites atomically, no EEXIST.
        write_atomic(&target, b"second").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"second");
    }

    #[test]
    fn write_atomic_removes_temp_on_failure() {
        let dir = tmp();
        // The final rename(file -> existing directory) fails (EISDIR), exercising
        // the error path; the partial temp must be cleaned up, not left behind.
        let target = dir.join("target-is-a-dir");
        std::fs::create_dir(&target).unwrap();
        assert!(
            write_atomic(&target, b"data").is_err(),
            "rename onto a directory should fail"
        );
        let leftover: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".tmp"))
            .collect();
        assert!(
            leftover.is_empty(),
            "temp not cleaned up on failure: {leftover:?}"
        );
    }

    #[test]
    fn parse_manifest_collects_entries_and_current() {
        let body = r#"{"entries":[{"name":"1795","qmdl_size_bytes":100,"stop_reason":"UserRequested"}],"current_entry":{"name":"1796","qmdl_size_bytes":200,"stop_reason":null}}"#;
        let r = parse_manifest(body).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].name, "1795");
        assert!(r[0].completed);
        assert_eq!(r[1].name, "1796");
        assert!(!r[1].completed);
    }

    #[test]
    fn parse_manifest_rejects_unsafe_name() {
        let body =
            r#"{"entries":[{"name":"../../etc/passwd","qmdl_size_bytes":1,"stop_reason":"x"}]}"#;
        assert!(parse_manifest(body).is_err());
    }

    #[test]
    fn parse_manifest_fails_closed_without_entries() {
        // A bare object or an error object returned with 200 must NOT parse as
        // "no recordings" (which would wipe local state).
        assert!(parse_manifest("{}").is_err());
        assert!(parse_manifest(r#"{"error":"nope"}"#).is_err());
        // An empty entries array is valid (no completed recordings yet).
        assert_eq!(parse_manifest(r#"{"entries":[]}"#).unwrap().len(), 0);
    }

    /// Serve one fully-custom raw HTTP response (headers + body) for one conn.
    fn serve_raw(resp: &'static str) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = l.accept() {
                let mut req = [0u8; 1024];
                let _ = s.read(&mut req);
                let _ = s.write_all(resp.as_bytes());
            }
        });
        addr
    }

    #[test]
    fn http_get_to_decodes_chunked() {
        // Two chunks + terminator -> body "abcde".
        let addr = serve_raw(
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
        );
        let mut buf = Vec::new();
        let n = http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2)).unwrap();
        assert_eq!(n, 5);
        assert_eq!(buf, b"abcde");
    }

    #[test]
    fn http_get_to_rejects_chunked_without_terminator() {
        // Data chunk but the connection closes before the 0-chunk -> truncated.
        let addr = serve_raw("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n");
        let mut buf = Vec::new();
        let err = http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("truncated") || err.contains("mid-chunk"),
            "got: {err}"
        );
    }

    #[test]
    fn http_get_to_rejects_unframed_body() {
        // HTTP/1.1 with neither Content-Length nor chunked -> cannot verify.
        let addr = serve_raw("HTTP/1.1 200 OK\r\n\r\nabc");
        let mut buf = Vec::new();
        assert!(http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2)).is_err());
    }

    #[test]
    fn parse_manifest_rejects_duplicate_names() {
        let body =
            r#"{"entries":[{"name":"1","qmdl_size_bytes":1},{"name":"1","qmdl_size_bytes":2}]}"#;
        assert!(parse_manifest(body).is_err());
        // A current_entry duplicating an entry name is also rejected.
        let body2 = r#"{"entries":[{"name":"1","qmdl_size_bytes":1}],"current_entry":{"name":"1","qmdl_size_bytes":2}}"#;
        assert!(parse_manifest(body2).is_err());
    }

    #[test]
    fn http_get_to_requires_200() {
        let addr = serve_raw("HTTP/1.0 204 No Content\r\n\r\n");
        let mut buf = Vec::new();
        let err = http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2))
            .unwrap_err()
            .to_string();
        assert!(err.contains("204"), "got: {err}");
    }

    #[test]
    fn http_get_to_rejects_truncated_content_length() {
        // Declares 100 bytes but sends 3, then closes -> must error, not accept.
        let addr = serve_raw("HTTP/1.0 200 OK\r\nContent-Length: 100\r\n\r\nabc");
        let mut buf = Vec::new();
        let err = http_get_to(addr, "/x", &mut buf, 1 << 20, Duration::from_secs(2))
            .unwrap_err()
            .to_string();
        assert!(err.contains("truncated"), "got: {err}");
    }

    /// Serve canned HTTP/1.0 responses keyed by request path, for `count` conns.
    fn serve(count: usize, routes: Vec<(&'static str, &'static str)>) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..count {
                let (mut s, _) = match l.accept() {
                    Ok(x) => x,
                    Err(_) => break,
                };
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]);
                let path = line.split_whitespace().nth(1).unwrap_or("");
                let body = routes.iter().find(|(p, _)| *p == path).map(|(_, b)| *b);
                let resp = match body {
                    Some(b) => format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n{b}",
                        b.len()
                    ),
                    None => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string(),
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        addr
    }

    #[test]
    fn pull_logs_downloads_then_skips_completed() {
        let manifest = r#"{"entries":[{"name":"1795","qmdl_size_bytes":5,"stop_reason":"UserRequested"}],"current_entry":{"name":"1796","qmdl_size_bytes":4,"stop_reason":null}}"#;
        let routes = vec![
            ("/api/qmdl-manifest", manifest),
            ("/api/qmdl/1795", "AAAAA"),
            ("/api/analysis-report/1795", "{\"report_version\":2}\n"),
            ("/api/qmdl/1796", "BBBB"),
            ("/api/analysis-report/1796", "{\"report_version\":2}\n"),
        ];
        // Run 1: manifest + both recordings' qmdl+ndjson+gps(404) + log(404) + 2
        // metadata = 10. Run 2: manifest + 1795's missing gps(404) + the live
        // 1796's qmdl+ndjson+gps(404) + log(404) + 2 metadata = 8 (1795's QMDL is
        // skipped).
        let addr = serve(18, routes);
        let dir = tmp();

        let o1 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        assert_eq!(o1.pulled, 2);
        assert_eq!(o1.skipped, 0);
        assert_eq!(std::fs::read(dir.join("1795.qmdl")).unwrap(), b"AAAAA");
        assert!(dir.join("1795.ndjson").is_file());
        assert!(dir.join("PULL-MANIFEST.txt").is_file());

        let o2 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        assert_eq!(o2.skipped, 1, "completed 1795 should be skipped");
        assert_eq!(o2.pulled, 1, "live 1796 is always re-pulled");
    }

    #[test]
    fn pull_logs_is_private_skips_on_ndjson_404_and_detects_local_changes() {
        use std::os::unix::fs::PermissionsExt;
        let manifest = r#"{"entries":[{"name":"1795","qmdl_size_bytes":5}]}"#;
        // No analysis-report route: the NDJSON is a genuine 404 every run.
        let routes = vec![
            ("/api/qmdl-manifest", manifest),
            ("/api/qmdl/1795", "AAAAA"),
        ];
        // Each run also asks for the GPS file, the log and 2 metadata routes (all
        // 404). Run 1: manifest + qmdl + ndjson(404) + 4 = 7. Run 2: manifest +
        // ndjson(404) + 4 = 6 (the QMDL is NOT re-downloaded). Run 3: 6.
        let addr = serve(19, routes);
        let parent = tmp();
        let dir = parent.join("captures");

        let o1 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        assert_eq!(o1.pulled, 1);
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700, "a created capture dir is private");
        assert_eq!(mode(&dir.join("1795.qmdl")), 0o600, "captures are private");
        assert!(!dir.join("1795.ndjson").exists());
        assert!(!dir.join("1795.qmdl.part").exists());

        let o2 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        assert_eq!(
            (o2.pulled, o2.skipped),
            (0, 1),
            "a missing report alone skips the QMDL"
        );

        // A pulled file that changed locally is not silently re-hashed.
        std::fs::write(dir.join("1795.qmdl"), b"XXXXX").unwrap();
        let err = pull_logs_at(addr, &dir, Duration::from_secs(3))
            .err()
            .expect("a locally changed capture must fail the pull");
        assert!(err.contains("no longer matches"), "got: {err}");
        let text = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        assert!(
            !text.contains("\n\n"),
            "no blank line in the manifest: {text:?}"
        );
    }

    #[test]
    fn read_pull_manifest_skips_comments_and_blank_lines() {
        let dir = tmp();
        let p = dir.join("PULL-MANIFEST.txt");
        assert!(read_pull_manifest(&p).unwrap().is_empty());
        let (a, d) = ("a".repeat(64), "d".repeat(64));
        std::fs::write(&p, format!("# header\n\n{a}  1.qmdl\n  \n{d}  1.ndjson\n")).unwrap();
        let m = read_pull_manifest(&p).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m.get("1.qmdl"), Some(&a));
    }

    #[test]
    fn pull_metadata_loaders_refuse_duplicates_and_trim_alike() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let err = parse_pull_manifest(&format!("{a}  1.qmdl\n{b}  1.qmdl\n")).unwrap_err();
        assert!(err.contains("line 2 repeats"), "{err}");
        // Leading/trailing whitespace and an indented comment parse the same way
        // in both loaders (purge used to reject what pull-logs accepted).
        let m = parse_pull_manifest(&format!("  # c\n  {a}  1.qmdl  \n")).unwrap();
        assert_eq!(m.get("1.qmdl"), Some(&a));
        let s = parse_pull_state("  # c\n  1795\t100  \n").unwrap();
        assert_eq!(s.get("1795"), Some(&100));
        let err = parse_pull_state("1795\t1\n1795\t100\n").unwrap_err();
        assert!(err.contains("line 2 repeats"), "{err}");
        assert!(parse_pull_state("1795\t+1\n").is_err());
        // pull-logs treats untrustworthy state as "nothing pulled" (re-download).
        let dir = tmp();
        let p = dir.join(".orx-pull-state");
        std::fs::write(&p, "1795\t1\n1795\t100\n").unwrap();
        assert!(read_pull_state(&p).is_empty());
    }

    #[test]
    fn write_until_deadline_bounds_the_whole_transfer() {
        use std::net::TcpListener;
        // A peer that drains slowly but steadily: every `send` makes partial
        // progress, so a per-syscall timeout would never fire. The deadline must.
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop2 = std::sync::Arc::clone(&stop);
        let peer = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = [0u8; 16 * 1024];
            while !stop2.load(std::sync::atomic::Ordering::Relaxed) {
                if matches!(s.read(&mut buf), Ok(0) | Err(_)) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let mut c = TcpStream::connect(addr).unwrap();
        // Far more than loopback buffers plus 400 ms of draining (~3 MB/s).
        let data = vec![0u8; 64 * 1024 * 1024];
        let start = Instant::now();
        let err = write_until_deadline(&mut c, &data, start + Duration::from_millis(400), "t")
            .unwrap_err();
        let took = start.elapsed();
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        drop(c);
        peer.join().unwrap();
        assert!(took < Duration::from_secs(3), "took {took:?}: {err}");
    }

    #[test]
    fn concurrent_downloads_use_distinct_temps() {
        let dir = tmp();
        let dest = dir.join("1795.qmdl");
        let (p1, f1) = create_temp_beside(&dest).unwrap();
        let (p2, f2) = create_temp_beside(&dest).unwrap();
        assert_ne!(p1, p2);
        drop((f1, f2));
    }

    #[test]
    fn pull_manifest_refuses_a_symlinked_capture() {
        let dir = tmp();
        let target = dir.join("real.bin");
        std::fs::write(&target, b"x").unwrap();
        std::os::unix::fs::symlink(&target, dir.join("9.qmdl")).unwrap();
        assert!(!is_regular_file(&dir.join("9.qmdl")));
        assert!(is_regular_file(&target));
        let addr = serve(
            1,
            vec![(
                "/api/qmdl-manifest",
                r#"{"entries":[],"current_entry":null}"#,
            )],
        );
        let err = pull_logs_at(addr, &dir, Duration::from_secs(2))
            .err()
            .unwrap();
        assert!(err.contains("is a symlink"), "{err}");
    }

    #[test]
    fn manifest_line_grammar_is_shared_with_purge() {
        let sha = "0123456789abcdef".repeat(4);
        assert_eq!(
            parse_manifest_line(&format!("{sha}  x.qmdl")),
            Some((sha.as_str(), "x.qmdl"))
        );
        assert_eq!(parse_manifest_line("abc  x.qmdl"), None, "short digest");
        assert_eq!(
            parse_manifest_line(&format!("{}  x", "g".repeat(64))),
            None,
            "non-hex"
        );
        assert_eq!(parse_manifest_line(&format!("{sha}  ")), None, "empty name");
        assert_eq!(
            parse_manifest_line(&format!("{sha} x.qmdl")),
            None,
            "one space"
        );
        // A name is one plain file: no path, no traversal, no control/invisible.
        for bad in [
            "/etc/passwd",
            "../x.qmdl",
            "a/b.qmdl",
            ".",
            "..",
            "x\u{1b}.qmdl",
            "x\u{202e}.qmdl",
        ] {
            assert_eq!(
                parse_manifest_line(&format!("{sha}  {bad}")),
                None,
                "{bad:?}"
            );
        }
    }

    #[test]
    fn pull_metadata_reader_refuses_symlinks_and_non_files() {
        let dir = tmp();
        let p = dir.join("PULL-MANIFEST.txt");
        assert_eq!(read_pull_metadata(&p).unwrap(), None, "missing is None");
        std::fs::write(&p, "x\n").unwrap();
        assert_eq!(read_pull_metadata(&p).unwrap().as_deref(), Some("x\n"));
        let link = dir.join("link.txt");
        std::os::unix::fs::symlink(&p, &link).unwrap();
        assert!(read_pull_metadata(&link).is_err(), "a symlink is refused");
        assert!(read_pull_metadata(&dir).is_err(), "a directory is refused");
    }

    #[test]
    fn read_pull_manifest_fails_closed_on_a_malformed_line() {
        let dir = tmp();
        let p = dir.join("PULL-MANIFEST.txt");
        let a = "a".repeat(64);
        std::fs::write(
            &p,
            format!("# header\n{a}  1.qmdl\ngarbage-without-separator\n"),
        )
        .unwrap();
        assert!(
            read_pull_manifest(&p)
                .unwrap_err()
                .contains("line 3 is malformed")
        );
    }

    #[test]
    fn refresh_pull_manifest_updates_only_listed_reports() {
        let dir = tmp();
        let p = dir.join("PULL-MANIFEST.txt");
        std::fs::write(dir.join("1.qmdl"), b"q").unwrap();
        std::fs::write(dir.join("1.ndjson"), b"new report").unwrap();
        std::fs::write(dir.join("2.ndjson"), b"other").unwrap();
        let (oldq, oldn) = ("a".repeat(64), "b".repeat(64));
        let before = format!("# orx pull-logs manifest\n{oldq}  1.qmdl\n{oldn}  1.ndjson\n");
        std::fs::write(&p, &before).unwrap();
        // 2.ndjson is not listed, so it is not added.
        let n = refresh_pull_manifest(&dir, &["1.ndjson".into(), "2.ndjson".into()]).unwrap();
        assert_eq!(n, 1);
        let after = std::fs::read_to_string(&p).unwrap();
        let sha = file_sha256(&dir.join("1.ndjson")).unwrap();
        assert_eq!(
            after,
            format!("# orx pull-logs manifest\n{oldq}  1.qmdl\n{sha}  1.ndjson\n")
        );
        // An indented entry (which the loaders accept, trimmed) is refreshed too,
        // not silently left with its stale digest.
        std::fs::write(&p, format!("  {oldn}  1.ndjson  \n")).unwrap();
        assert_eq!(
            refresh_pull_manifest(&dir, &["1.ndjson".into()]).unwrap(),
            1
        );
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            format!("{sha}  1.ndjson\n")
        );
        // A malformed or duplicated existing manifest is refused, not copied through.
        for bad in [
            format!("{oldq}  1.qmdl\ngarbage\n"),
            format!("{oldq}  1.ndjson\n{oldn}  1.ndjson\n"),
        ] {
            std::fs::write(&p, &bad).unwrap();
            assert!(
                refresh_pull_manifest(&dir, &["1.ndjson".into()]).is_err(),
                "{bad:?}"
            );
            assert_eq!(std::fs::read_to_string(&p).unwrap(), bad, "left untouched");
        }
        // Rewritten at mode 0600 and no temp file is left beside it.
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .count();
        assert_eq!(leftovers, 0);
        // No manifest at all: nothing to do.
        std::fs::remove_file(&p).unwrap();
        assert_eq!(
            refresh_pull_manifest(&dir, &["1.ndjson".into()]).unwrap(),
            0
        );
    }

    #[test]
    fn http_get_to_errors_on_404() {
        let addr = serve(1, vec![("/present", "x")]);
        let mut e = Vec::new();
        // A genuine 404 maps to the typed NotFound (so a best-effort NDJSON fetch
        // can treat it as absent); any other status must NOT be NotFound.
        let err =
            http_get_to(addr, "/missing", &mut e, 1 << 20, Duration::from_secs(2)).unwrap_err();
        assert!(matches!(err, PullError::NotFound), "got: {err}");
    }

    #[test]
    fn http_get_to_maps_500_to_http_not_notfound() {
        let addr = serve_raw("HTTP/1.0 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n");
        let mut e = Vec::new();
        let err = http_get_to(addr, "/x", &mut e, 1 << 20, Duration::from_secs(2)).unwrap_err();
        assert!(matches!(err, PullError::Http(500)), "got: {err}");
    }

    #[test]
    fn http_get_to_enforces_cap() {
        let addr = serve(1, vec![("/big", "0123456789")]);
        let mut buf = Vec::new();
        assert!(http_get_to(addr, "/big", &mut buf, 4, Duration::from_secs(2)).is_err());
    }

    fn tmp() -> crate::testutil::TestDir {
        crate::testutil::TestDir::new("pull")
    }

    // --- T-OR-215: GPS records and pull metadata ---

    #[test]
    fn a_recordings_gps_records_are_pulled_and_manifested() {
        use std::os::unix::fs::PermissionsExt;
        let manifest =
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":5,"stop_reason":"UserRequested"}]}"#;
        let gps = "{\"latest_packet_timestamp\":null,\"system_time\":1797000000,\"lat\":10.0,\"lon\":-30.0}\n";
        let routes = vec![
            ("/api/qmdl-manifest", manifest),
            ("/api/qmdl/1795", "AAAAA"),
            ("/api/gps-records/1795", gps),
        ];
        let addr = serve(16, routes);
        let dir = tmp();
        pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        let path = dir.join("1795-gps.ndjson");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), gps);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "GPS records are location history");
        let manifest = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        assert!(manifest.contains("  1795-gps.ndjson"), "{manifest}");
    }

    #[test]
    fn a_failed_pull_leaves_no_earlier_metadata_beside_its_recordings() {
        let dir = tmp();
        std::fs::write(
            dir.join("pull-metadata.json"),
            r#"{"release_version":"old"}"#,
        )
        .unwrap();
        // The new recording's report download fails (500) after its QMDL is written:
        // the pull fails, and the old snapshot must already be gone.
        let manifest =
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":5,"stop_reason":"UserRequested"}]}"#;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..3 {
                let Ok((mut s, _)) = l.accept() else { break };
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]).to_string();
                let path = line.split_whitespace().nth(1).unwrap_or("").to_string();
                let resp = match path.as_str() {
                    "/api/qmdl-manifest" => format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{manifest}",
                        manifest.len()
                    ),
                    "/api/qmdl/1795" => {
                        "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nAAAAA".to_string()
                    }
                    _ => "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n"
                        .to_string(),
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        assert!(pull_logs_at(addr, &dir, Duration::from_secs(3)).is_err());
        assert!(
            dir.join("1795.qmdl").is_file(),
            "the new recording was written"
        );
        assert!(
            !dir.join("pull-metadata.json").exists(),
            "an earlier pull's facts must not describe this pull"
        );
    }

    #[test]
    fn pull_metadata_keeps_only_the_allowlisted_fields() {
        let stats = r#"{"runtime_metadata":{"release_version":"2.4.3","rayhunter_version":"0.13.0","system_os":"Linux 3.18.48","arch":"armv7l"},"battery_status":{"level":90}}"#;
        let config = r#"{"device":"orbic","capture_profile":"full","ntfy_url":"https://ntfy.example/secret-topic","api_auth":{"username":"admin","password":"hunter2"},"analyzers":{"null_cipher":true,"imsi_paging":false,"cell_consistency":true}}"#;
        let meta = pull_metadata(stats, config, 1797000000).unwrap().to_json();
        for want in [
            "2.4.3",
            "0.13.0",
            "Linux 3.18.48",
            "orbic",
            "full",
            "null_cipher",
            "cell_consistency",
        ] {
            assert!(meta.contains(want), "missing {want}: {meta}");
        }
        for leaked in [
            "secret-topic",
            "hunter2",
            "admin",
            "ntfy",
            "imsi_paging",
            "battery",
        ] {
            assert!(!meta.contains(leaked), "leaked {leaked}: {meta}");
        }
        // Device text is stored without control characters.
        let hostile = r#"{"runtime_metadata":{"release_version":"2.4.3\u001b[31m"}}"#;
        let meta = pull_metadata(hostile, "{}", 0).unwrap();
        assert_eq!(
            meta.get("release_version")
                .and_then(crate::json::Json::as_str),
            Some("2.4.3[31m")
        );
    }

    // --- T-OR-192: the daemon log ---

    fn log_files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| is_daemon_log_name(n))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn the_daemon_log_is_kept_per_pull_and_manifested() {
        use std::os::unix::fs::PermissionsExt;
        let manifest =
            r#"{"entries":[{"name":"1795","qmdl_size_bytes":5,"stop_reason":"UserRequested"}]}"#;
        let routes = vec![
            ("/api/qmdl-manifest", manifest),
            ("/api/qmdl/1795", "AAAAA"),
            ("/api/log", "INFO daemon started, home PLMN 001-01\n"),
        ];
        let addr = serve(20, routes);
        let dir = tmp();
        let o1 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        let first = o1.daemon_log.expect("the log was pulled");
        let o2 = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        let second = o2.daemon_log.expect("the log was pulled again");
        assert_ne!(
            first, second,
            "a later pull never overwrites an earlier log"
        );
        let logs = log_files(&dir);
        assert_eq!(logs.len(), 2, "{logs:?}");
        for l in &logs {
            let p = dir.join(l);
            assert_eq!(
                std::fs::read_to_string(&p).unwrap(),
                "INFO daemon started, home PLMN 001-01\n"
            );
            let mode = std::fs::metadata(&p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "the log holds identifiers");
        }
        let text = std::fs::read_to_string(dir.join("PULL-MANIFEST.txt")).unwrap();
        let listed = parse_pull_manifest(&text).unwrap();
        for l in &logs {
            assert!(listed.contains_key(l), "{l} not in the manifest: {text}");
        }
        // Recording consumers do not take a log for a recording.
        let index = crate::archive::build_index(&dir).unwrap();
        assert_eq!(index.len(), 1);
        // A log changed after it was pulled is caught like a capture.
        std::fs::write(dir.join(&logs[0]), b"edited").unwrap();
        let err = pull_logs_at(addr, &dir, Duration::from_secs(3))
            .err()
            .expect("a changed log fails the pull");
        assert!(err.contains("no longer matches"), "{err}");
    }

    #[test]
    fn a_failed_log_fetch_does_not_fail_the_pull() {
        let manifest = r#"{"entries":[],"current_entry":null}"#;
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        std::thread::spawn(move || {
            for _ in 0..4 {
                let Ok((mut s, _)) = l.accept() else { break };
                let mut req = [0u8; 2048];
                let n = s.read(&mut req).unwrap_or(0);
                let line = String::from_utf8_lossy(&req[..n]).to_string();
                let resp = if line.starts_with("GET /api/qmdl-manifest ") {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{manifest}",
                        manifest.len()
                    )
                } else {
                    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n".to_string()
                };
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let dir = tmp();
        let o = pull_logs_at(addr, &dir, Duration::from_secs(3)).unwrap();
        assert!(o.daemon_log.is_none());
        assert!(log_files(&dir).is_empty());
    }

    #[test]
    fn daemon_log_names_are_recognised_exactly() {
        for ok in [
            "rayhunter-log-20261218T100000Z.log",
            "rayhunter-log-20261218T100000Z-4242-1.log",
        ] {
            assert!(is_daemon_log_name(ok), "{ok}");
        }
        for bad in [
            "rayhunter-log-.log",
            "rayhunter-log-x.log",
            "rayhunter.log",
            "rayhunter-log-20261218T100000Z.log.tmp",
            "1795.qmdl",
            "rayhunter-log-20261218T100000Z.qmdl",
        ] {
            assert!(!is_daemon_log_name(bad), "{bad}");
        }
    }
}
