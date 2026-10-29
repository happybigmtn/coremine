//! The smallest HTTP/1.1 the Table Server needs: requests with a `Content-Length` body
//! (no chunked uploads), responses with one, persistent connections, and size limits. The
//! server reads requests and writes responses; the stdio proxy writes requests and reads
//! responses.
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    io::{self, BufRead, BufReader, Read, Write},
};

/// The largest head (request or status line plus headers) read.
pub const MAX_HEAD: usize = 16 * 1024;
/// The largest body read.
pub const MAX_BODY: usize = 1024 * 1024;

/// A parsed message: the start line's parts, lowercase header names, the body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// The method (request) or the status code (response).
    pub first: String,
    /// The path (request) or the reason (response).
    pub second: String,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Message {
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

/// Reads one message, or `None` at a clean end of stream before it began.
///
/// # Errors
/// I/O failure, a malformed or oversized message, or a chunked body.
pub fn read(reader: &mut BufReader<impl Read>) -> io::Result<Option<Message>> {
    let mut head = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = reader
            .by_ref()
            .take((MAX_HEAD - head.len().min(MAX_HEAD)) as u64 + 1)
            .read_until(b'\n', &mut line)?;
        if read == 0 {
            return if head.is_empty() {
                Ok(None)
            } else {
                Err(invalid("truncated head"))
            };
        }
        head.extend_from_slice(&line);
        if head.len() > MAX_HEAD {
            return Err(invalid("head too large"));
        }
        if line == b"\r\n" || line == b"\n" {
            if head.len() == line.len() {
                // Tolerate blank lines between messages.
                head.clear();
                continue;
            }
            break;
        }
    }
    let text = std::str::from_utf8(&head).map_err(|_| invalid("head is not UTF-8"))?;
    let mut lines = text.lines();
    let start = lines.next().unwrap_or_default();
    let mut parts = start.splitn(3, ' ');
    let (a, b, c) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    // A request is `METHOD PATH VERSION`; a response is `VERSION CODE REASON`.
    let (first, second) = if a.starts_with("HTTP/") {
        (b.to_owned(), c.to_owned())
    } else {
        (a.to_owned(), b.to_owned())
    };
    let mut headers = BTreeMap::new();
    for line in lines.filter(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':').ok_or_else(|| invalid("bad header"))?;
        headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
    }
    if headers.contains_key("transfer-encoding") {
        return Err(invalid("chunked bodies are not supported"));
    }
    let length = match headers.get("content-length") {
        Some(length) => length
            .parse::<usize>()
            .map_err(|_| invalid("bad content-length"))?,
        None => 0,
    };
    if length > MAX_BODY {
        return Err(invalid("body too large"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(Message {
        first,
        second,
        headers,
        body,
    }))
}

fn reason(status: u16) -> &'static str {
    match status {
        101 => "Switching Protocols",
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    }
}

/// Writes a response with `headers` and an optional body, JSON unless `headers` name a
/// `Content-Type`.
///
/// # Errors
/// I/O failure.
pub fn respond(
    writer: &mut impl Write,
    status: u16,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {}\r\n", reason(status));
    for (name, value) in headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let body = body.unwrap_or_default();
    let typed = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-type"));
    if !body.is_empty() && !typed {
        head.push_str("Content-Type: application/json\r\n");
    }
    let _ = write!(head, "Content-Length: {}\r\n\r\n", body.len());
    writer.write_all(head.as_bytes())?;
    writer.write_all(body)?;
    writer.flush()
}

/// Writes a request with `headers` and a JSON body.
///
/// # Errors
/// I/O failure.
pub fn request(
    writer: &mut impl Write,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!("{method} {path} HTTP/1.1\r\n");
    for (name, value) in headers {
        let _ = write!(head, "{name}: {value}\r\n");
    }
    let _ = write!(
        head,
        "Content-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    writer.write_all(head.as_bytes())?;
    writer.write_all(body)?;
    writer.flush()
}
