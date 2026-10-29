//! S4's `decide {action, target?, intent, revision, request}` grammar at the tool seam
//! ([`tools::command`] and [`tools::list`]): the one command every transport (MCP, the
//! browser socket, the decision bar's keys) compiles a player decision to. The tool checks
//! the shape; whether the action is on offer is the table's answer (`not_offered`).
use edge_table_server::{decide::DecideArgs, server::Command, tools};
use serde_json::{json, Value};

fn decide(args: &Value) -> Result<DecideArgs, String> {
    match tools::command("decide", args)? {
        Command::Decide(args) => Ok(args),
        other => Err(format!("not a decide: {other:?}")),
    }
}

#[test]
fn a_decide_names_its_action_target_revision_and_request() {
    let args = decide(&json!({
        "action": "hit", "target": "hand-1/1", "intent": 1, "revision": 0, "request": "r-1"
    }))
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(args.action, "hit");
    assert_eq!(args.target.as_deref(), Some("hand-1/1"));
    assert_eq!(args.intent, 1);
    assert_eq!(args.revision, 0);
    assert_eq!(args.request.as_str(), "r-1");
}

#[test]
fn insurance_is_decided_without_a_target() {
    let args = decide(&json!({"action": "insurance", "intent": 1, "revision": 0, "request": "a"}))
        .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(args.target, None);
}

#[test]
fn a_decide_without_its_intent_revision_or_request_is_not_a_command() {
    for args in [
        json!({"action": "hit", "request": "r"}),
        // BJ-25 #1: the round it is for is required.
        json!({"action": "hit", "revision": 0, "request": "r"}),
        json!({"action": "hit", "intent": 1, "revision": 0}),
        json!({"intent": 1, "revision": 0, "request": "r"}),
        json!(null),
    ] {
        assert!(decide(&args).is_err(), "{args}");
    }
}

#[test]
fn request_ids_are_one_to_sixty_four_safe_characters() {
    let long = "x".repeat(64);
    let too_long = "x".repeat(65);
    assert!(decide(&json!({"action": "hit", "intent": 1, "revision": 0, "request": long})).is_ok());
    for request in ["", too_long.as_str(), "a b", "a/b", "ü", "r\n"] {
        let refused =
            decide(&json!({"action": "hit", "intent": 1, "revision": 0, "request": request}));
        assert!(refused.is_err(), "{request:?}");
    }
}

#[test]
fn an_action_is_a_lowercase_word_and_extra_fields_are_refused() {
    for args in [
        json!({"action": "", "intent": 1, "revision": 0, "request": "r"}),
        json!({"action": "Hit", "intent": 1, "revision": 0, "request": "r"}),
        json!({"action": "hit now", "intent": 1, "revision": 0, "request": "r"}),
        json!({"action": "hit", "intent": 1, "revision": -1, "request": "r"}),
        json!({"action": "hit", "intent": 1, "revision": 0, "request": "r", "amount": 500}),
        json!({"action": "hit", "target": "", "intent": 1, "revision": 0, "request": "r"}),
    ] {
        assert!(decide(&args).is_err(), "{args}");
    }
    // A word the table does not know is still a command: the table refuses it not_offered.
    assert!(
        decide(&json!({"action": "cash_out", "intent": 1, "revision": 0, "request": "r"})).is_ok()
    );
}

#[test]
fn decide_is_a_command_that_edits_and_is_journaled() {
    let command = tools::command(
        "decide",
        &json!({"action": "stand", "intent": 1, "revision": 2, "request": "q"}),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(command.name(), "decide");
    assert!(!command.is_read());
    assert_eq!(
        serde_json::to_value(&command).unwrap_or_default(),
        json!({"decide": {"action": "stand", "intent": 1, "revision": 2, "request": "q"}})
    );
    let back: Command = serde_json::from_value(
        json!({"decide": {"action": "stand", "target": "hand-2/1", "intent": 1, "revision": 2, "request": "q"}}),
    )
    .unwrap_or_else(|e| unreachable!("{e}"));
    assert!(matches!(
        back,
        Command::Decide(DecideArgs {
            target: Some(_),
            ..
        })
    ));
}

#[test]
fn the_tool_list_carries_decide_with_its_schema() {
    let list = tools::list();
    let tool = list
        .iter()
        .find(|tool| tool["name"] == "decide")
        .unwrap_or_else(|| unreachable!("no decide tool"));
    let schema = &tool["inputSchema"];
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["required"],
        json!(["action", "intent", "revision", "request"])
    );
    for field in ["action", "target", "intent", "revision", "request"] {
        assert!(schema["properties"][field].is_object(), "{field}");
    }
    assert_eq!(schema["properties"]["request"]["maxLength"], 64);
    assert_eq!(schema["properties"]["revision"]["minimum"], 0);
    assert_eq!(schema["properties"]["intent"]["minimum"], 0);
}
