//! The smallest WebSocket (RFC 6455) the browser transport needs: the opening handshake's
//! accept key, and frames read and written over any byte stream. Text, binary, ping, pong
//! and close frames; fragmented messages reassembled; a size limit; no extensions (no
//! compression) and no subprotocols. The server reads masked frames and writes unmasked
//! ones; a client (the tests) does the reverse.
use sha1::{Digest, Sha1};
use std::io::{self, Read, Write};

/// The largest message read, reassembled.
pub const MAX_MESSAGE: usize = 1024 * 1024;

/// RFC 6455's handshake GUID.
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Close codes this server sends.
pub mod close {
    /// The peer broke the protocol (an unmasked client frame, a bad opcode).
    pub const PROTOCOL: u16 = 1002;
    /// A message the transport does not take (binary, not JSON).
    pub const UNSUPPORTED: u16 = 1003;
    /// A message above [`super::MAX_MESSAGE`].
    pub const TOO_BIG: u16 = 1009;
    /// No valid `{"auth": …}` as the first message within the deadline.
    pub const UNAUTHORIZED: u16 = 4401;
}

/// `Sec-WebSocket-Accept` for a client's `Sec-WebSocket-Key`.
#[must_use]
pub fn accept_key(key: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(key.trim().as_bytes());
    hasher.update(GUID.as_bytes());
    base64(&hasher.finalize())
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (index, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if index <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> shift) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One complete message, or a control frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    Text(String),
    Binary(Vec<u8>),
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    /// The peer's close code, if it sent one.
    Close(Option<u16>),
}

/// Frame opcodes.
mod op {
    pub const CONTINUATION: u8 = 0x0;
    pub const TEXT: u8 = 0x1;
    pub const BINARY: u8 = 0x2;
    pub const CLOSE: u8 = 0x8;
    pub const PING: u8 = 0x9;
    pub const PONG: u8 = 0xA;
}

/// Why a peer's frames were refused, with the close code to answer it with.
#[derive(Debug)]
pub struct Violation {
    pub code: u16,
    pub reason: &'static str,
}

/// A read failed on I/O, or the peer broke the protocol.
#[derive(Debug)]
pub enum ReadError {
    Io(io::Error),
    Violation(Violation),
}

impl From<io::Error> for ReadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

fn violation(code: u16, reason: &'static str) -> ReadError {
    ReadError::Violation(Violation { code, reason })
}

/// Which side reads: a server requires masked frames, a client unmasked ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Server,
    Client,
}

/// Reads messages from one side of a connection, reassembling fragmented messages; a
/// control frame between the fragments of a message is returned at once and the message
/// completes on a later call, as RFC 6455 allows.
pub struct Reader<R> {
    inner: R,
    side: Side,
    partial: Option<(u8, Vec<u8>)>,
}

impl<R: Read> Reader<R> {
    pub fn new(inner: R, side: Side) -> Self {
        Self {
            inner,
            side,
            partial: None,
        }
    }

    /// The underlying stream, to adjust its timeouts.
    pub fn get_ref(&self) -> &R {
        &self.inner
    }

    /// Reads the next message or control frame.
    ///
    /// # Errors
    /// I/O failure, or a [`Violation`] the caller should close with.
    pub fn read(&mut self) -> Result<Message, ReadError> {
        let reader = &mut self.inner;
        loop {
            let mut head = [0_u8; 2];
            reader.read_exact(&mut head)?;
            let fin = head[0] & 0x80 != 0;
            if head[0] & 0x70 != 0 {
                return Err(violation(close::PROTOCOL, "reserved bits set"));
            }
            let opcode = head[0] & 0x0F;
            let masked = head[1] & 0x80 != 0;
            if masked != (self.side == Side::Server) {
                return Err(violation(close::PROTOCOL, "wrong masking"));
            }
            let length = match head[1] & 0x7F {
                126 => {
                    let mut bytes = [0_u8; 2];
                    reader.read_exact(&mut bytes)?;
                    u64::from(u16::from_be_bytes(bytes))
                }
                127 => {
                    let mut bytes = [0_u8; 8];
                    reader.read_exact(&mut bytes)?;
                    u64::from_be_bytes(bytes)
                }
                short => u64::from(short),
            };
            let control = opcode & 0x08 != 0;
            if control && (length > 125 || !fin) {
                return Err(violation(close::PROTOCOL, "bad control frame"));
            }
            let buffered = self.partial.as_ref().map_or(0, |(_, bytes)| bytes.len());
            let length = usize::try_from(length).unwrap_or(usize::MAX);
            if buffered.saturating_add(length) > MAX_MESSAGE {
                return Err(violation(close::TOO_BIG, "message too large"));
            }
            let mut mask = [0_u8; 4];
            if masked {
                reader.read_exact(&mut mask)?;
            }
            let mut payload = vec![0_u8; length];
            reader.read_exact(&mut payload)?;
            if masked {
                for (index, byte) in payload.iter_mut().enumerate() {
                    *byte ^= mask[index % 4];
                }
            }
            match opcode {
                op::PING => return Ok(Message::Ping(payload)),
                op::PONG => return Ok(Message::Pong(payload)),
                op::CLOSE => {
                    let code =
                        (payload.len() >= 2).then(|| u16::from_be_bytes([payload[0], payload[1]]));
                    return Ok(Message::Close(code));
                }
                op::TEXT | op::BINARY => {
                    if self.partial.is_some() {
                        return Err(violation(
                            close::PROTOCOL,
                            "new message inside a fragmented one",
                        ));
                    }
                    self.partial = Some((opcode, payload));
                }
                op::CONTINUATION => match self.partial.as_mut() {
                    Some((_, bytes)) => bytes.extend_from_slice(&payload),
                    None => {
                        return Err(violation(close::PROTOCOL, "continuation without a message"))
                    }
                },
                _ => return Err(violation(close::PROTOCOL, "unknown opcode")),
            }
            if fin {
                let Some((opcode, bytes)) = self.partial.take() else {
                    continue;
                };
                return Ok(if opcode == op::TEXT {
                    Message::Text(
                        String::from_utf8(bytes)
                            .map_err(|_| violation(close::PROTOCOL, "text is not UTF-8"))?,
                    )
                } else {
                    Message::Binary(bytes)
                });
            }
        }
    }
}

/// Writes one unfragmented frame; `mask` is required of a client and absent for a server.
///
/// # Errors
/// I/O failure.
pub fn write_frame(
    writer: &mut impl Write,
    message: &Message,
    mask: Option<[u8; 4]>,
) -> io::Result<()> {
    let (opcode, payload): (u8, Vec<u8>) = match message {
        Message::Text(text) => (op::TEXT, text.as_bytes().to_vec()),
        Message::Binary(bytes) => (op::BINARY, bytes.clone()),
        Message::Ping(bytes) => (op::PING, bytes.clone()),
        Message::Pong(bytes) => (op::PONG, bytes.clone()),
        Message::Close(code) => (
            op::CLOSE,
            code.map(|code| code.to_be_bytes().to_vec())
                .unwrap_or_default(),
        ),
    };
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | opcode);
    let mask_bit = if mask.is_some() { 0x80 } else { 0 };
    match payload.len() {
        short @ 0..=125 => frame.push(mask_bit | u8::try_from(short).unwrap_or(125)),
        medium @ 126..=0xFFFF => {
            frame.push(mask_bit | 0x7E);
            frame.extend_from_slice(&u16::try_from(medium).unwrap_or(u16::MAX).to_be_bytes());
        }
        long => {
            frame.push(mask_bit | 0x7F);
            frame.extend_from_slice(&(long as u64).to_be_bytes());
        }
    }
    match mask {
        Some(mask) => {
            frame.extend_from_slice(&mask);
            frame.extend(
                payload
                    .iter()
                    .enumerate()
                    .map(|(i, byte)| byte ^ mask[i % 4]),
            );
        }
        None => frame.extend_from_slice(&payload),
    }
    writer.write_all(&frame)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accept_key_is_rfc_6455s_worked_example() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn a_masked_fragmented_text_reassembles_around_a_ping() {
        let mask = [1, 2, 3, 4];
        let mut wire = Vec::new();
        // "Hel" unfinished text, a ping, then "lo" as the final continuation.
        let mut part = |fin: bool, opcode: u8, bytes: &[u8]| {
            wire.push(if fin { 0x80 } else { 0 } | opcode);
            wire.push(0x80 | u8::try_from(bytes.len()).unwrap_or(0));
            wire.extend_from_slice(&mask);
            wire.extend(bytes.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        };
        part(false, op::TEXT, b"Hel");
        part(true, op::PING, b"p");
        part(true, op::CONTINUATION, b"lo");
        let mut reader = Reader::new(wire.as_slice(), Side::Server);
        assert_eq!(reader.read().ok(), Some(Message::Ping(b"p".to_vec())));
        assert_eq!(reader.read().ok(), Some(Message::Text("Hello".into())));
    }

    #[test]
    fn frames_round_trip_at_every_length_class() {
        for length in [0, 125, 126, 65_535, 65_536] {
            let text = "x".repeat(length);
            let mut wire = Vec::new();
            write_frame(&mut wire, &Message::Text(text.clone()), Some([9, 8, 7, 6]))
                .unwrap_or_default();
            assert_eq!(
                Reader::new(wire.as_slice(), Side::Server).read().ok(),
                Some(Message::Text(text))
            );
        }
    }

    #[test]
    fn an_unmasked_client_frame_is_a_protocol_violation() {
        let mut wire = Vec::new();
        write_frame(&mut wire, &Message::Text("hi".into()), None).unwrap_or_default();
        assert!(matches!(
            Reader::new(wire.as_slice(), Side::Server).read(),
            Err(ReadError::Violation(Violation {
                code: close::PROTOCOL,
                ..
            }))
        ));
    }

    #[test]
    fn a_message_above_the_limit_is_refused_before_it_is_read() {
        let mut wire = vec![0x81, 0x80 | 127];
        wire.extend_from_slice(&(MAX_MESSAGE as u64 + 1).to_be_bytes());
        assert!(matches!(
            Reader::new(wire.as_slice(), Side::Server).read(),
            Err(ReadError::Violation(Violation {
                code: close::TOO_BIG,
                ..
            }))
        ));
    }
}
