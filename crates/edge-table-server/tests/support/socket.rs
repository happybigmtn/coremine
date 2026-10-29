//! A browser-transport client for the tests: the WebSocket upgrade on `/ws`, the first
//! `{"auth": …}` message, then `{id, tool, arguments}` calls answered by `{id, reply}`.
use edge_table_server::{
    http,
    websocket::{self, Message, Reader, Side},
};
use serde_json::{json, Value};
use std::{io::BufReader, net::TcpStream, path::Path, time::Duration};

/// The `host:port` of a server's MCP URL.
pub fn authority(url: &str) -> String {
    url.trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The upgrade response's status, and the stream if it switched protocols.
pub fn upgrade(authority: &str, headers: &[(&str, &str)]) -> (String, Option<TcpStream>) {
    let stream = TcpStream::connect(authority).unwrap_or_else(|e| unreachable!("connect: {e}"));
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap_or_else(|e| unreachable!("timeout: {e}"));
    let mut writer = stream
        .try_clone()
        .unwrap_or_else(|e| unreachable!("clone: {e}"));
    let mut all = vec![
        ("Upgrade", "websocket"),
        ("Connection", "Upgrade"),
        ("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ=="),
        ("Sec-WebSocket-Version", "13"),
    ];
    all.extend_from_slice(headers);
    http::request(&mut writer, "GET", "/ws", &all, b"")
        .unwrap_or_else(|e| unreachable!("write: {e}"));
    // Read the head byte by byte so no frame bytes are buffered away from the stream.
    let mut reader = BufReader::with_capacity(1, stream);
    let response = http::read(&mut reader)
        .unwrap_or_else(|e| unreachable!("read: {e}"))
        .unwrap_or_else(|| unreachable!("no response"));
    if response.first != "101" {
        return (response.first, None);
    }
    assert_eq!(
        response.header("sec-websocket-accept"),
        Some("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="),
        "the accept key answers the client's key"
    );
    (response.first, Some(reader.into_inner()))
}

/// An authenticated browser-transport session.
pub struct Socket {
    writer: TcpStream,
    reader: Reader<TcpStream>,
    next_id: u64,
    /// What the server answered the `auth` message with.
    pub welcome: Value,
}

impl Socket {
    /// Upgrades with the server's own origin and authenticates with `token`.
    pub fn open(url: &str, token: &str) -> Result<Self, Option<u16>> {
        Self::open_with(url, &json!({ "auth": token }))
    }

    /// Upgrades with the server's own origin and sends `first` as the first message.
    pub fn open_with(url: &str, first: &Value) -> Result<Self, Option<u16>> {
        let authority = authority(url);
        let origin = format!("http://{authority}");
        let (status, stream) = upgrade(&authority, &[("Host", &authority), ("Origin", &origin)]);
        let stream = stream.unwrap_or_else(|| unreachable!("upgrade refused: {status}"));
        let mut socket = Self::from_stream(stream);
        socket.send(first);
        match socket.receive() {
            Message::Text(text) => {
                socket.welcome = serde_json::from_str(&text).unwrap_or(Value::Null);
                Ok(socket)
            }
            Message::Close(code) => Err(code),
            other => unreachable!("unexpected {other:?}"),
        }
    }

    /// The session opened with the token stored in `dir`.
    pub fn connect(url: &str, dir: &Path) -> Self {
        let token = std::fs::read_to_string(dir.join("token")).unwrap_or_default();
        Self::open(url, token.trim()).unwrap_or_else(|code| unreachable!("auth closed {code:?}"))
    }

    pub fn from_stream(stream: TcpStream) -> Self {
        let writer = stream
            .try_clone()
            .unwrap_or_else(|e| unreachable!("clone: {e}"));
        Self {
            writer,
            reader: Reader::new(stream, Side::Client),
            next_id: 1,
            welcome: Value::Null,
        }
    }

    pub fn send(&mut self, message: &Value) {
        websocket::write_frame(
            &mut self.writer,
            &Message::Text(message.to_string()),
            Some([0x5a, 0x17, 0x9c, 0x03]),
        )
        .unwrap_or_else(|e| unreachable!("send: {e}"));
    }

    pub fn send_frame(&mut self, message: &Message) {
        websocket::write_frame(&mut self.writer, message, Some([1, 2, 3, 4]))
            .unwrap_or_else(|e| unreachable!("send: {e}"));
    }

    /// The next message; a read failure or a dropped connection reads as a close.
    pub fn receive(&mut self) -> Message {
        self.reader.read().unwrap_or(Message::Close(None))
    }

    /// Sends one tool call and returns the whole answer, `{id, reply}` or `{id, error}`.
    pub fn request(&mut self, tool: &str, arguments: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"id": id, "tool": tool, "arguments": arguments}));
        loop {
            match self.receive() {
                Message::Text(text) => {
                    let answer: Value = serde_json::from_str(&text)
                        .unwrap_or_else(|e| unreachable!("answer {text:?}: {e}"));
                    assert_eq!(answer["id"], id, "answer to another call: {answer}");
                    return answer;
                }
                Message::Ping(_) | Message::Pong(_) => {}
                other => unreachable!("{tool}: unexpected {other:?}"),
            }
        }
    }

    /// Calls a tool and returns its `{seq, ok | refused, state, events}` reply.
    pub fn call(&mut self, tool: &str, arguments: &Value) -> Value {
        let answer = self.request(tool, arguments);
        assert!(answer.get("error").is_none(), "{tool} failed: {answer}");
        answer["reply"].clone()
    }
}
