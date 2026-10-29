//! The account journey over MCP through the real binary and its stdio proxy: an agent
//! deposits from its own wallet, plays, claims after a close and withdraws, and after every
//! event the balances it is served equal the exported journal's own projection, custody is
//! conserved and the wallet reconciles. `withdraw` names no other account, there is no
//! transfer tool, and `miner_status` is a read of the stub worker status.
mod support;

use edge_table_server::audit::audit;
use serde_json::{json, Value};
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use support::{serve_with, state_dir, Client};

/// A development seed whose first two red books both lose (so the house has a surplus to
/// split at the close after the second).
const LOSING_SEED: &str = "0303030303030303030303030303030303030303030303030303030303030303";
const DAY: i64 = 86_400;

fn started(name: &str) -> (support::Server, std::path::PathBuf) {
    let dir = state_dir(name);
    let seed = dir.with_extension("seed");
    std::fs::write(&seed, LOSING_SEED).unwrap_or_else(|e| unreachable!("{e}"));
    let clock = dir.with_extension("clock");
    std::fs::write(&clock, "0").unwrap_or_else(|e| unreachable!("{e}"));
    let options = [
        "--seed-file",
        seed.to_str().unwrap_or_default(),
        "--clock-file",
        clock.to_str().unwrap_or_default(),
    ];
    (serve_with(&dir, &options), clock)
}

fn ok(reply: &Value) -> &Value {
    assert!(reply["refused"].is_null(), "refused: {reply}");
    &reply["ok"]
}

/// Sets the economic clock to noon of the EDGE day `days` after today's.
fn noon_after(clock: &Path, days: i64) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or_default());
    let target = now - now.rem_euclid(DAY) + days * DAY + 12 * 3_600;
    std::fs::write(clock, (target - now).to_string()).unwrap_or_else(|e| unreachable!("{e}"));
}

/// The served account equals the exported journal's projection, custody is conserved and
/// the exported wallet reconciles with the journal.
fn assert_reconciled(client: &mut Client, dir: &Path) -> Value {
    let account = ok(&client.call("account", &json!({})))["account"].clone();
    let audited = audit(dir).unwrap_or_else(|e| unreachable!("audit: {e}"));
    assert_eq!(audited["custody"]["conserved"], true, "{audited}");
    assert_eq!(audited["wallet"]["reconciled"], true, "{audited}");
    assert_eq!(account["available"], audited["available"]);
    assert_eq!(account["claimable"], audited["claimable"]);
    assert_eq!(account["wallet"], audited["wallet"]["balance"]);
    assert_eq!(account["edge"]["earned"], audited["edge"]["earned"]);
    account
}

fn red_500(client: &mut Client) -> Value {
    ok(&client.call("select_chip", &json!({"value": 50_000})));
    ok(&client.call("place", &json!({"target": "red"})));
    client.call("commit", &json!({}))
}

#[test]
fn an_agent_deposits_plays_claims_after_a_close_and_withdraws_with_coremine_conserved() {
    let (server, clock) = started("account-journey");
    let mut client = Client::connect(&server);
    ok(&client.call("open_table", &json!({"game": "american-roulette"})));
    let opening = assert_reconciled(&mut client, &server.dir);
    assert_eq!(opening["unit"]["symbol"], "CMLOC");
    assert_eq!(
        (opening["wallet"].clone(), opening["available"].clone()),
        (json!(100_000), json!(100_000))
    );

    let deposit = client.call("deposit", &json!({"amount": 50_000}));
    assert_eq!(ok(&deposit)["account"]["available"], 150_000);
    assert_eq!(deposit["events"][0]["kind"], "deposited");
    assert_eq!(deposit["state"]["balance"], 150_000);
    assert_reconciled(&mut client, &server.dir);

    let first = red_500(&mut client);
    assert_eq!(first["state"]["last_net"], -50_000, "{first}");
    let after_first = assert_reconciled(&mut client, &server.dir);
    assert_eq!(after_first["edge"]["earned"], 2_631);
    let early = client.call("claim", &json!({}));
    assert_eq!(early["refused"]["rule"], "nothing_to_claim");

    noon_after(&clock, 1);
    let second = red_500(&mut client);
    assert_eq!(second["state"]["last_net"], -50_000, "{second}");
    assert_reconciled(&mut client, &server.dir);

    noon_after(&clock, 2);
    let before_claim = assert_reconciled(&mut client, &server.dir);
    let claimable = before_claim["claimable"].as_i64().unwrap_or_default();
    assert!(claimable > 0, "the close paid holders: {before_claim}");
    let claim = client.call("claim", &json!({}));
    assert_eq!(claim["events"][0]["kind"], "claimed");
    assert_eq!(claim["events"][0]["amount"], claimable);
    let claimed = assert_reconciled(&mut client, &server.dir);
    assert_eq!(claimed["claimable"], 0);

    let everything = claimed["available"].as_i64().unwrap_or_default();
    let out = client.call("withdraw", &json!({"amount": everything}));
    assert_eq!(out["events"][0]["kind"], "withdrawn");
    let closed = assert_reconciled(&mut client, &server.dir);
    assert_eq!(closed["available"], 0);
    assert_eq!(closed["wallet"], 50_000 + everything);
    let audited = audit(&server.dir).unwrap_or_else(|e| unreachable!("{e}"));
    let kinds: Vec<&str> = audited["journal"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["kind"].as_str())
        .filter(|kind| ["deposited", "accepted", "settled", "claimed", "withdrawn"].contains(kind))
        .collect();
    assert_eq!(
        kinds,
        // The economy's genesis grant is the first `deposited`; then the journey's own.
        [
            "deposited",
            "deposited",
            "accepted",
            "settled",
            "accepted",
            "settled",
            "claimed",
            "withdrawn"
        ]
    );
    let dir = server.dir.clone();
    drop(client);
    drop(server);
    replays(&dir);
}

/// The exported transcript replays, on the seed, to the exported journal and wallet.
fn replays(dir: &Path) {
    use craps_terminal::economy::clock::{ScriptedClock, UnixTime};
    use edge_table_server::{
        backend::local::{LocalLedger, DEVELOPMENT},
        game::GameRegistry,
        server::{Identity, TableServer},
        transcript,
    };
    let text = std::fs::read_to_string(dir.join("transcript.jsonl")).unwrap_or_default();
    let (header, records) =
        transcript::parse(&text).unwrap_or_else(|e| unreachable!("transcript: {e}"));
    let clock = ScriptedClock::at(UnixTime(header.genesis));
    let ledger = LocalLedger::development(clock.clone(), [3; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let (journal, wallet) = (ledger.journal_handle(), ledger.wallet_handle());
    let mut replayed = TableServer::new(
        Box::new(ledger),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    transcript::replay(&records, &mut replayed, &clock)
        .unwrap_or_else(|e| unreachable!("replay: {e}"));
    assert_eq!(journal.envelopes(), support::journal(dir).0);
    let exported: Vec<Value> = std::fs::read_to_string(dir.join("wallet.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let replayed: Vec<Value> = wallet
        .entries()
        .iter()
        .map(|entry| serde_json::to_value(entry).unwrap_or_default())
        .collect();
    assert_eq!(replayed, exported);
}

#[test]
fn withdraw_cannot_name_another_account_and_there_is_no_transfer_tool() {
    let (server, _clock) = started("account-reach");
    let mut client = Client::connect(&server);
    let tools = client.request("tools/list", &json!({}));
    let names: Vec<String> = tools["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect();
    for tool in ["account", "deposit", "withdraw", "claim", "miner_status"] {
        assert!(
            names.iter().any(|name| name == tool),
            "{tool} missing from {names:?}"
        );
    }
    // The Run tools steer a Run (spec "Keyed tools"), not the miner or money.
    let run_tools = ["pause_run", "resume_run", "finish_run", "stop_run"];
    for forbidden in ["transfer", "send", "pay", "start", "stop", "resume"] {
        assert!(
            !names
                .iter()
                .any(|name| name.contains(forbidden) && !run_tools.contains(&name.as_str())),
            "{forbidden} in {names:?}"
        );
    }
    let withdraw = tools["result"]["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|tool| tool["name"] == "withdraw")
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        withdraw["inputSchema"]["properties"],
        json!({"amount": {"type": "integer", "minimum": 1}})
    );
    assert_eq!(withdraw["inputSchema"]["additionalProperties"], false);

    let before = audit(&server.dir).unwrap_or_else(|e| unreachable!("{e}"));
    for arguments in [
        json!({"amount": 100, "to": "CMLoca1Somebody1111111111111111111111111111"}),
        json!({"amount": 100, "account": 2}),
        json!({"amount": 100, "destination": "elsewhere"}),
    ] {
        let reply = client.request(
            "tools/call",
            &json!({"name": "withdraw", "arguments": arguments}),
        );
        assert_eq!(reply["error"]["code"], -32602, "{reply}");
    }
    for tool in ["transfer", "miner_start", "miner_stop"] {
        let reply = client.request(
            "tools/call",
            &json!({"name": tool, "arguments": {"amount": 100}}),
        );
        assert!(
            reply["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("Unknown tool")),
            "{reply}"
        );
    }
    let after = audit(&server.dir).unwrap_or_else(|e| unreachable!("{e}"));
    assert_eq!(after["journal"], before["journal"], "nothing journaled");
    assert_eq!(after["wallet"], before["wallet"], "the wallet did not move");
}

#[test]
fn miner_status_reads_the_stub_worker_status_and_offers_no_control() {
    let (server, _clock) = started("miner");
    let mut client = Client::connect(&server);
    let reply = client.call("miner_status", &json!({}));
    let miner = &ok(&reply)["miner"];
    assert_eq!(miner["status"], "running");
    assert_eq!(miner["current_epoch"], 61);
    assert_eq!(miner["mined"]["atomic"], "333333333");
    assert_eq!(reply["events"], json!([]));
}
