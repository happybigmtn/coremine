//! The browser's transport (ADR 0007): the WebSocket session's JSON messages, mapped onto
//! the same tool grammar ([`crate::tools`]) and the same core replies as MCP. This module
//! holds no socket: the runtime reads frames and passes each text message here.
//!
//! - The first message is `{"auth": "<token>"}` (a watcher may add `"session"`); [`auth`]
//!   reads it and the node checks it (spec "Tokens travel": never in a URL or a cookie).
//!   The answer carries a 15-minute session token; `{"refresh": {}}` gets a new one.
//! - Then each call is `{"id": n, "tool": "<name>", "arguments": {…}}` and is answered by
//!   `{"id": n, "reply": {seq, ok | refused, state, events}}`, or `{"id": n, "error": "…"}`
//!   for a malformed call (an unknown tool, bad arguments), exactly as MCP answers a
//!   malformed `tools/call` with a JSON-RPC error.
//! - `{"ping": x}` is answered `{"pong": x}` without reaching the core, so an idle page
//!   keeps its socket without writing reads to the transcript.
use crate::{
    server::{Command, Reply},
    tools,
};
use serde_json::{json, Value};

/// A first message `{"auth": "<token>"}`, optionally naming the session a watcher watches
/// (`{"auth": "<token>", "session": "<name>"}`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Auth {
    pub token: String,
    pub session: Option<String>,
}

/// The first message's credentials, if that is what `text` is.
#[must_use]
pub fn auth(text: &str) -> Option<Auth> {
    let message: Value = serde_json::from_str(text).ok()?;
    let object = message.as_object()?;
    let token = object.get("auth")?.as_str()?.to_owned();
    let session = match object.get("session") {
        None => None,
        Some(Value::String(name)) => Some(name.clone()),
        Some(_) => return None,
    };
    let fields = 1 + usize::from(object.contains_key("session"));
    (object.len() == fields).then_some(Auth { token, session })
}

/// Whether `text` is `{"refresh": …}`: the page asks for a new session token.
#[must_use]
pub fn is_refresh(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|message| {
            let object = message.as_object()?;
            Some(object.len() == 1 && object.contains_key("refresh"))
        })
        .unwrap_or(false)
}

/// The keep-alive answer to `text`, if it is `{"ping": x}`.
#[must_use]
pub fn pong(text: &str) -> Option<String> {
    let message: Value = serde_json::from_str(text).ok()?;
    let object = message.as_object()?;
    (object.len() == 1)
        .then(|| object.get("ping").map(|x| json!({ "pong": x }).to_string()))
        .flatten()
}

/// Executes one call message from `caller` through `execute` and returns the answer to
/// send; `execute` answers `None` when the caller may no longer act at all.
pub fn handle(
    execute: &mut dyn FnMut(&str, Command) -> Option<Reply>,
    caller: &str,
    text: &str,
) -> String {
    let Ok(message) = serde_json::from_str::<Value>(text) else {
        return json!({"id": null, "error": "Parse error"}).to_string();
    };
    let id = message.get("id").cloned().unwrap_or(Value::Null);
    let answer = match message.get("tool").and_then(Value::as_str) {
        None => json!({"id": id, "error": "A call needs a tool"}),
        Some(tool) => match tools::command(tool, &message["arguments"]) {
            Ok(command) => match execute(caller, command) {
                Some(reply) => json!({"id": id, "reply": reply.to_json()}),
                None => json!({"id": id, "error": "This identity can no longer act here"}),
            },
            Err(error) => json!({"id": id, "error": error}),
        },
    };
    answer.to_string()
}
