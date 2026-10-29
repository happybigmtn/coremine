//! The agent protocol over MCP (ADR 0007): JSON-RPC 2.0 messages as the Streamable HTTP
//! transport delivers them, mapped onto the Table Server's commands. This module holds no
//! socket: [`Mcp::post`] takes one POST body and returns the HTTP status, the session
//! header and the body to send, so the transport and the stdio proxy stay thin.
//!
//! Each tool call answers with the server's reply `{seq, ok | refused, state, events}` as
//! both `structuredContent` and its JSON text; a refusal is a value (`isError: false`). Only
//! malformed calls (an unknown tool, bad arguments) are JSON-RPC errors.
use crate::{
    server::{Command, Reply},
    tools,
};
use rand::{rngs::OsRng, TryRngCore};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Protocol revisions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// What the transport sends back for one POST.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    /// The `Mcp-Session-Id` to set (on `initialize`).
    pub session: Option<String>,
    /// The JSON body, absent for 202 and bodiless errors.
    pub body: Option<Value>,
}

impl Response {
    fn status(status: u16, message: &str) -> Self {
        Self {
            status,
            session: None,
            body: Some(json!({
                "jsonrpc": "2.0",
                "id": null,
                "error": {"code": -32600, "message": message}
            })),
        }
    }
}

struct Session {
    /// The caller name the core and the transcript know this session by.
    caller: String,
    version: String,
    /// The identity that initialized it; no other identity's token can use it.
    owner: u32,
    /// When it was opened, by [`Mcp::opened`], to retire the oldest past the cap.
    order: u64,
}

/// The MCP sessions one identity may hold open; initializing another ends its oldest.
pub const SESSIONS_PER_IDENTITY: usize = 16;

/// Executes one command for a caller; `None` when the caller may no longer act.
pub type Execute<'a> = dyn FnMut(&str, Command) -> Option<Reply> + 'a;

/// The MCP endpoint's sessions.
#[derive(Default)]
pub struct Mcp {
    sessions: BTreeMap<String, Session>,
    opened: u64,
}

fn session_id() -> Option<String> {
    let mut bytes = [0_u8; 16];
    OsRng.try_fill_bytes(&mut bytes).ok()?;
    Some(crate::hex(&bytes))
}

fn result(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: &Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

const INVALID_PARAMS: i64 = -32602;

impl Mcp {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Handles one POST to `/mcp` by the identity `owner`: `session` is its
    /// `Mcp-Session-Id` header, `version` its `MCP-Protocol-Version` header. A session
    /// another identity opened is unknown to this one.
    pub fn post(
        &mut self,
        execute: &mut Execute<'_>,
        owner: u32,
        session: Option<&str>,
        version: Option<&str>,
        body: &[u8],
    ) -> Response {
        let Ok(message) = serde_json::from_slice::<Value>(body) else {
            return Response {
                status: 400,
                session: None,
                body: Some(error(&Value::Null, -32700, "Parse error")),
            };
        };
        if message.get("method").and_then(Value::as_str) == Some("initialize") {
            return self.initialize(&message, owner);
        }
        let Some(session) = session else {
            return Response::status(400, "Missing Mcp-Session-Id; initialize first");
        };
        let Some(open) = self
            .sessions
            .get(session)
            .filter(|open| open.owner == owner)
        else {
            return Response::status(404, "Unknown or ended session; initialize again");
        };
        if version.is_some_and(|version| version != open.version) {
            return Response::status(400, "Unsupported MCP-Protocol-Version");
        }
        let caller = open.caller.clone();
        let replies: Vec<Value> = match &message {
            Value::Array(batch) => batch
                .iter()
                .filter_map(|one| Self::message(execute, &caller, one))
                .collect(),
            one => Self::message(execute, &caller, one).into_iter().collect(),
        };
        let body = match (message.is_array(), replies.len()) {
            (_, 0) => None,
            (false, _) => replies.into_iter().next(),
            (true, _) => Some(Value::Array(replies)),
        };
        Response {
            status: if body.is_some() { 200 } else { 202 },
            session: None,
            body,
        }
    }

    /// Ends a session of `owner`'s (`DELETE /mcp`).
    pub fn delete(&mut self, owner: u32, session: Option<&str>) -> Response {
        let ended = session
            .filter(|session| {
                self.sessions
                    .get(*session)
                    .is_some_and(|s| s.owner == owner)
            })
            .and_then(|session| self.sessions.remove(session));
        match ended {
            Some(_) => Response {
                status: 200,
                session: None,
                body: None,
            },
            None => Response::status(404, "Unknown session"),
        }
    }

    fn initialize(&mut self, message: &Value, owner: u32) -> Response {
        let id = message.get("id").cloned().unwrap_or(Value::Null);
        let requested = message["params"]["protocolVersion"].as_str();
        let version = PROTOCOL_VERSIONS
            .into_iter()
            .find(|known| Some(*known) == requested)
            .unwrap_or(PROTOCOL_VERSIONS[0]);
        let Some(session) = session_id() else {
            return Response::status(503, "No entropy for a session ID");
        };
        self.opened += 1;
        let held: Vec<(u64, String)> = self
            .sessions
            .iter()
            .filter(|(_, open)| open.owner == owner)
            .map(|(id, open)| (open.order, id.clone()))
            .collect();
        if held.len() >= SESSIONS_PER_IDENTITY {
            if let Some((_, oldest)) = held.into_iter().min() {
                self.sessions.remove(&oldest);
            }
        }
        self.sessions.insert(
            session.clone(),
            Session {
                caller: format!("mcp-{}", self.opened),
                version: version.into(),
                owner,
                order: self.opened,
            },
        );
        Response {
            status: 200,
            session: Some(session),
            body: Some(result(
                &id,
                &json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {
                        "name": "edge-table-server",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": concat!(
                        "EDGE Table Server. Tools mirror the table's keys: open_table, ",
                        "select_chip, place, then quote and commit. Amounts are integers of ",
                        "the atomic unit (100 = 1.00 COREMINE). Every reply is ",
                        "{seq, ok | refused, state, events}; refusals are values."
                    ),
                }),
            )),
        }
    }

    /// Answers one JSON-RPC message; notifications and client responses get none.
    fn message(execute: &mut Execute<'_>, caller: &str, message: &Value) -> Option<Value> {
        let id = message.get("id")?;
        let method = message.get("method").and_then(Value::as_str)?;
        Some(match method {
            "ping" => result(id, &json!({})),
            "tools/list" => result(id, &json!({ "tools": tools::list() })),
            "tools/call" => match message["params"]["name"]
                .as_str()
                .ok_or_else(|| "tools/call needs a name".to_owned())
                .and_then(|tool| tools::command(tool, &message["params"]["arguments"]))
            {
                Ok(command) => {
                    let Some(reply) = execute(caller, command) else {
                        return Some(error(id, -32001, "This identity can no longer act here"));
                    };
                    let reply = reply.to_json();
                    result(
                        id,
                        &json!({
                            "content": [{"type": "text", "text": reply.to_string()}],
                            "structuredContent": reply,
                            "isError": false,
                        }),
                    )
                }
                Err(message) => error(id, INVALID_PARAMS, message),
            },
            other => error(id, -32601, format!("Method not found: {other}")),
        })
    }
}
