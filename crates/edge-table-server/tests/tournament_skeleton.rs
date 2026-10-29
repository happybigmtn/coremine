//! TM-01's journey test (Tournament Mode, the walking skeleton): a node with the shipped
//! "Open" definition runs ten-minute American Roulette tournaments over MCP for up to five
//! local identities, on scripted clocks: every request is handed the instant the core
//! dequeues it, the wall clock follows from it, and the tournament clock τ and each
//! tournament ledger's economic clock follow from that, so a 600-second tournament runs in
//! seconds. Assertions are on the wallet log's escrow kinds, the public event stream, the
//! standings, the refusal values and the files in the state directory.
use craps_terminal::{
    american_roulette::economy::{request, rules},
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::types::QuoteRequest,
    },
};
use edge_table_server::{
    american_roulette::roster,
    backend::{
        local::{EscrowHandle, JournalHandle, LocalLedger, WalletMove},
        LedgerBackend,
    },
    game::GameRegistry,
    http,
    identity::{Budgets, Label, Registry, Request, Role},
    node::{Denied, Node},
    tournament::{self, ledger, Tournaments, WallClock},
};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The first instance's scheduled start S: 2026-10-22T14:15:00Z.
const SLOT: u64 = 1_792_678_500_000;
/// Test time 0 is 10 minutes before S (registration opened at 14:00).
const BEFORE: u64 = 600_000;
const ID: &str = "open-20261022T1415";
/// T0 and the horn, in test time.
const T0: u64 = BEFORE + 10_000;
const HORN: u64 = T0 + 600_000;
const BUY_IN: i64 = 1_000;
const S0: i64 = 100_000;
const SUB: i128 = 1_000_000_000_000_000_000;

fn state_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("edge-tm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("state dir: {e}"));
    dir
}

/// A node on scripted clocks with five writers, a watcher and a status reader.
struct World {
    node: Node,
    base: Instant,
    dir: PathBuf,
    tokens: BTreeMap<String, String>,
    mcp: BTreeMap<String, String>,
    escrow: EscrowHandle,
    casino: JournalHandle,
    /// Every MCP call: (test ms, who, tool, arguments, reply).
    log: Vec<Value>,
}

const WRITERS: [&str; 5] = ["ana", "bo", "cy", "di", "ed"];

impl World {
    fn new(name: &str) -> Self {
        Self::with(name, None)
    }

    /// A world whose state directory holds `definitions` as its `tournaments.json` (none: the
    /// shipped default).
    fn with(name: &str, definitions: Option<&Value>) -> Self {
        let dir = state_dir(name);
        if let Some(definitions) = definitions {
            std::fs::write(dir.join("tournaments.json"), definitions.to_string())
                .unwrap_or_else(|e| unreachable!("tournaments.json: {e}"));
        }
        let (definitions, errors) = tournament::definition::load(&dir);
        let mut tokens = BTreeMap::new();
        for writer in WRITERS {
            let (_, token) = Registry::issue(
                &dir,
                Request {
                    name: writer.into(),
                    label: if writer == "ed" {
                        Label::Human
                    } else {
                        Label::Agent
                    },
                    role: Role::Writer,
                    budgets: Budgets::default(),
                },
                0,
            )
            .unwrap_or_else(|e| unreachable!("issue: {e:?}"));
            tokens.insert(writer.to_owned(), token);
        }
        for (watcher, role) in [
            (
                "wa",
                Role::Watcher {
                    sessions: vec!["ana".into()],
                },
            ),
            ("st", Role::Status),
        ] {
            let (_, token) = Registry::issue(
                &dir,
                Request {
                    name: watcher.into(),
                    label: Label::Human,
                    role,
                    budgets: Budgets::default(),
                },
                0,
            )
            .unwrap_or_else(|e| unreachable!("issue: {e:?}"));
            tokens.insert(watcher.to_owned(), token);
        }
        let clock = ScriptedClock::at(UnixTime(1_792_000_000));
        let mut root = LocalLedger::development(clock.clone(), [3; 32])
            .unwrap_or_else(|e| unreachable!("ledger: {e}"));
        let escrow = root.escrow_handle();
        let casino = root.journal_handle();
        let seats = Box::new(move |identity| {
            root.seat_for(identity)
                .map(|ledger| Box::new(ledger) as Box<dyn LedgerBackend>)
        });
        let base = Instant::now();
        let mut seed = 0_u8;
        let tournaments = Tournaments::new(tournament::Config {
            dir: dir.clone(),
            definitions,
            errors,
            escrow: escrow.clone(),
            wall: WallClock {
                base,
                base_unix_ms: SLOT - BEFORE,
            },
            seeds: Box::new(move || {
                seed += 1;
                [seed; 32]
            }),
        });
        let registry = Registry::open(&dir).unwrap_or_else(|e| unreachable!("{e:?}"));
        let node = Node::new(
            registry,
            seats,
            GameRegistry::standard,
            clock,
            "local",
            None,
            None,
        )
        .with_tournaments(tournaments);
        Self {
            node,
            base,
            dir,
            tokens,
            mcp: BTreeMap::new(),
            escrow,
            casino,
            log: Vec::new(),
        }
    }

    fn at(&self, ms: u64) -> Instant {
        self.base + Duration::from_millis(ms)
    }

    fn post(&mut self, who: &str, body: &Value, session: Option<&str>, ms: u64) -> http::Message {
        let mut headers = BTreeMap::from([(
            "authorization".to_owned(),
            format!("Bearer {}", self.tokens[who]),
        )]);
        if let Some(session) = session {
            headers.insert("mcp-session-id".into(), session.into());
        }
        let _ = ms;
        http::Message {
            first: "POST".into(),
            second: "/mcp".into(),
            headers,
            body: body.to_string().into_bytes(),
        }
    }

    /// Calls `tool` as `who` over MCP, dequeued at test time `ms`: the reply's
    /// `structuredContent`.
    fn call(&mut self, who: &str, tool: &str, arguments: &Value, ms: u64) -> Value {
        let now = self.at(ms);
        if !self.mcp.contains_key(who) {
            let init = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18"}});
            let request = self.post(who, &init, None, ms);
            let response = self.node.mcp(&request, now);
            let session = response
                .session
                .unwrap_or_else(|| unreachable!("{who}: no MCP session ({})", response.status));
            self.mcp.insert(who.to_owned(), session);
        }
        let session = self.mcp[who].clone();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": tool, "arguments": arguments}});
        let request = self.post(who, &body, Some(&session), ms);
        let response = self.node.mcp(&request, now);
        let reply = response.body.map_or(Value::Null, |body| {
            body["result"]["structuredContent"].clone()
        });
        // The journey log keeps the reply without its snapshot and without a table's
        // drawing data, so it stays readable.
        let mut logged = reply.clone();
        if let Some(fields) = logged.as_object_mut() {
            fields.remove("state");
            if let Some(Value::Array(events)) = fields.get_mut("events") {
                events.retain(|event| event["kind"] != "table_opened");
            }
        }
        if let Some(Value::Object(view)) = logged.get_mut("tournament") {
            view.remove("changes");
        }
        if let Some(Value::Object(ok)) = logged.get_mut("ok") {
            if let Some(Value::Object(standings)) = ok.get_mut("standings") {
                standings.remove("changes");
            }
        }
        let changes = reply["tournament"]["changes"]
            .as_array()
            .map_or(0, Vec::len);
        self.log
            .push(json!({"ms": ms, "tau": ms.checked_sub(BEFORE), "who": who,
            "tool": tool, "arguments": arguments, "reply": logged, "changes": changes}));
        reply
    }

    fn wallet(&self, who: &str) -> i64 {
        let index = WRITERS.iter().position(|w| *w == who).unwrap_or(0);
        let id = u32::try_from(index).unwrap_or(0) + 1;
        self.escrow
            .wallet(edge_table_server::backend::IdentityId(id))
    }

    /// `GET /status` as the status reader, at test time `ms`.
    fn status(&mut self, ms: u64) -> Value {
        let request = http::Message {
            first: "GET".into(),
            second: "/status".into(),
            headers: BTreeMap::from([(
                "authorization".to_owned(),
                format!("Bearer {}", self.tokens["st"]),
            )]),
            body: Vec::new(),
        };
        let now = self.at(ms);
        self.node.status(&request, now).1.unwrap_or_default()
    }

    fn files(&self) -> Vec<(String, String)> {
        fn walk(dir: &Path, out: &mut Vec<(String, String)>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, out);
                } else {
                    let text = std::fs::read_to_string(&path).unwrap_or_default();
                    out.push((path.display().to_string(), text));
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.dir, &mut out);
        out
    }

    /// Writes the journey log to `research/evidence/tournament-tm01/<name>.jsonl` when
    /// `TOURNAMENT_EVIDENCE` names that directory.
    fn evidence(&self, name: &str) {
        if let Ok(dir) = std::env::var("TOURNAMENT_EVIDENCE") {
            let dir = PathBuf::from(dir);
            let _ = std::fs::create_dir_all(&dir);
            let text: String = self.log.iter().fold(String::new(), |mut text, line| {
                text.push_str(&line.to_string());
                text.push('\n');
                text
            });
            let _ = std::fs::write(dir.join(format!("{name}.jsonl")), text);
        }
    }
}

fn event<'a>(reply: &'a Value, kind: &str) -> Option<&'a Value> {
    reply["events"]
        .as_array()?
        .iter()
        .find(|event| event["kind"] == kind)
}

fn rule(reply: &Value) -> &str {
    reply["refused"]["rule"]
        .as_str()
        .or_else(|| reply["budget"]["rule"].as_str())
        .unwrap_or("")
}

/// Registers `who` (in order), each paying one buy-in.
fn register(world: &mut World, who: &[&str], ms: u64) {
    for name in who {
        let before = world.wallet(name);
        let reply = world.call(name, "register", &json!({"tournament": ID}), ms);
        assert!(reply["ok"]["registered"].is_object(), "{name}: {reply}");
        assert_eq!(
            world.wallet(name),
            before - BUY_IN,
            "{name}'s wallet pays the buy-in"
        );
    }
}

/// Takes `who`'s seat and lays its first book: `target` at `stake` (in 0.10 chips).
fn sit(world: &mut World, who: &str, target: &str, stake: i64, ms: u64) {
    let seat = world.call(who, "use_session", &json!({"tournament": ID}), ms);
    assert_eq!(seat["ok"]["session"], format!("{who}@{ID}"), "{seat}");
    let opened = world.call(who, "open_table", &json!({"game": "american-roulette"}), ms);
    assert!(opened["ok"].is_object(), "{opened}");
    assert_eq!(
        opened["state"]["rate"], "turbo",
        "every tournament table plays at Turbo"
    );
    assert_eq!(opened["state"]["balance"], S0);
    assert_eq!(opened["state"]["table"]["unit"]["symbol"], "pts");
    let chip = world.call(who, "select_chip", &json!({"value": 10}), ms);
    assert!(chip["ok"].is_object(), "{chip}");
    let placed = world.call(
        who,
        "place",
        &json!({"target": target, "chips": stake / 10}),
        ms,
    );
    assert_eq!(placed["state"]["total_bet"], stake, "{placed}");
}

/// The tournament time of a reply's reveal.
fn reveal(reply: &Value) -> u64 {
    event(reply, "outcome_determined")
        .and_then(|e| e["reveal_at"].as_u64())
        .map_or(0, |at| at - SLOT)
}

/// The add-back accumulator, computed independently: c = ⌊C·10¹⁸⌋, Δ = ⌊A/10¹⁸⌋ − M.
#[derive(Default)]
struct Accumulator {
    a: i128,
    m: i128,
}

impl Accumulator {
    fn settle(&mut self, cost: &str) -> i64 {
        let (n, d) = cost.split_once('/').map_or((cost, "1"), |(n, d)| (n, d));
        let (n, d): (i128, i128) = (n.parse().unwrap_or(0), d.parse().unwrap_or(1));
        self.a += (n * SUB).div_euclid(d);
        let due = self.a.div_euclid(SUB) - self.m;
        self.m += due;
        i64::try_from(due).unwrap_or(0)
    }
}

/// One entrant's play: what it bets, when it may commit next, what it saw.
struct Player {
    name: &'static str,
    target: &'static str,
    stake: i64,
    next: u64,
    rounds: u32,
    accumulator: Accumulator,
    last_reveal: u64,
}

/// What the journey reads before the tournament, to compare after it.
struct Before {
    casino: BTreeMap<&'static str, Value>,
    casino_journal: usize,
    wallets: BTreeMap<&'static str, i64>,
}

/// Registration: the lobby, the casino before, five buy-ins (identity 1 second), the
/// refusals of a watcher and of an early seat, and the result-free records.
fn registration(world: &mut World) -> Before {
    let lobby = world.call("ana", "tournaments", &json!({}), 1_000);
    let instance = &lobby["ok"]["definitions"][0]["instances"][0];
    assert_eq!(instance["id"], ID, "{lobby}");
    assert_eq!(instance["state"], "registering");
    assert_eq!(instance["buy_in"], BUY_IN);
    assert_eq!(instance["seed_digest"].as_str().map(str::len), Some(64));
    let digest = instance["seed_digest"].as_str().unwrap_or("?").to_owned();
    let mut casino = BTreeMap::new();
    for who in WRITERS {
        let account = world.call(who, "account", &json!({}), 1_000);
        casino.insert(who, account["ok"]["account"]["available"].clone());
    }
    let before = Before {
        casino,
        casino_journal: world.casino.envelopes().len(),
        wallets: WRITERS.iter().map(|w| (*w, world.wallet(w))).collect(),
    };
    register(world, &["bo", "ana", "cy", "di", "ed"], 2_000);
    assert_eq!(
        world.escrow.escrow(ID),
        5 * BUY_IN,
        "the escrow holds 50.00"
    );
    let watcher = world.call("wa", "register", &json!({"tournament": ID}), 2_000);
    assert_eq!(rule(&watcher), "role", "a watcher never enters: {watcher}");
    let early = world.call("ana", "use_session", &json!({"tournament": ID}), 2_000);
    assert_eq!(rule(&early), "tournament_not_started", "{early}");
    let record = world.dir.join("tournaments").join(ID);
    for file in ["definition.json", "entrants.json", "header.json"] {
        assert!(record.join(file).exists(), "{file} on disk at once");
    }
    let header = std::fs::read_to_string(record.join("header.json")).unwrap_or_default();
    assert!(
        header.contains(&digest),
        "the header carries the seed digest"
    );
    before
}

/// S: everyone takes a seat at exactly 1,000.00 pts, with an account view that carries no
/// band, EDGE or capacity, and the header records the sized ledger.
fn seats(world: &mut World) -> Vec<Player> {
    let players: Vec<Player> = vec![
        ("ana", "straight-17", 1_730),
        ("bo", "red", 10_010),
        ("cy", "straight-0", 1_730),
        ("di", "black", 10_010),
        // ed bets small enough never to bust, to take its last commit at H − 1.
        ("ed", "red", 1_000),
    ]
    .into_iter()
    .map(|(name, target, stake)| Player {
        name,
        target,
        stake,
        next: T0,
        rounds: 0,
        accumulator: Accumulator::default(),
        last_reveal: 0,
    })
    .collect();
    for player in &players {
        sit(world, player.name, player.target, player.stake, BEFORE + 1);
        let account = world.call(player.name, "account", &json!({}), BEFORE + 2);
        let view = &account["ok"]["account"];
        assert_eq!(view["spendable"], S0, "{}: {account}", player.name);
        assert_eq!(view["score"], S0);
        assert_eq!(view["unit"]["symbol"], "pts");
        for leak in ["band", "edge", "capacity", "wallet", "claimable"] {
            assert!(
                view.get(leak).is_none(),
                "the account view carries no {leak}"
            );
        }
    }
    let record = world.dir.join("tournaments").join(ID);
    let header = std::fs::read_to_string(record.join("header.json")).unwrap_or_default();
    let header: Value = serde_json::from_str(&header).unwrap_or_default();
    assert_eq!(header["k"], 32_900_000);
    assert_eq!(
        header["max_profit"], 60_725,
        "M: a straight of 17.35 at the cap"
    );
    assert_eq!(header["commits_per_entrant"], 69, "B = ⌈600 / 8.8⌉");
    assert_eq!(
        header["house_donation"],
        ledger::k_t(32_900_000, 5, 69 * 60_725) - 32_900_000
    );
    assert_eq!(
        header["transcript"]["house_donation"],
        header["house_donation"]
    );
    players
}

/// What the window showed of sizing.
#[derive(Default)]
struct Window {
    refusals: Vec<Value>,
    queued: i64,
    probes: u32,
}

/// One round of `players[index]` at its next instant: lay the bet again (or what the stack
/// covers), probe a rival's view around the commit, check the add-back and, now and then,
/// that the stack is the score once nothing is unrevealed.
fn round(world: &mut World, players: &mut [Player], index: usize, window: &mut Window) {
    let at = players[index].next;
    let name = players[index].name;
    if players[index].rounds > 0 {
        let state = world.call(name, "state", &json!({}), at);
        let balance = state["state"]["balance"].as_i64().unwrap_or(0);
        let chips = players[index].stake.min(balance) / 10;
        if chips == 0 {
            players[index].next = HORN;
            return;
        }
        let target = players[index].target;
        let again = world.call(
            name,
            "place",
            &json!({"target": target, "chips": chips}),
            at,
        );
        assert!(again["ok"].is_object(), "{name} place at {at}: {again}");
    }
    let rival = players[(index + 1) % players.len()].name;
    let seen = world.call(rival, "standings", &json!({"tournament": ID}), at);
    let committed = world.call(name, "commit", &json!({}), at);
    assert!(
        committed["ok"]["intent"].is_number(),
        "{name} at τ {}: {committed}",
        at - BEFORE
    );
    for event in committed["events"].as_array().into_iter().flatten() {
        if event["kind"] == "refused" {
            window.refusals.push(event.clone());
        }
    }
    let settled = event(&committed, "settled").cloned().unwrap_or_default();
    window.queued += settled["queued"].as_i64().unwrap_or(0);
    let added = event(&committed, "added_back")
        .cloned()
        .unwrap_or_else(|| unreachable!("{name}: no added_back: {committed}"));
    let player = &mut players[index];
    let due = player
        .accumulator
        .settle(added["cost"].as_str().unwrap_or("0"));
    assert_eq!(
        added["credited"], due,
        "{name}: ⌊A/10¹⁸⌋ − M credited: {added}"
    );
    let rho = reveal(&committed);
    assert_eq!(added["reveal_at"].as_u64(), Some(SLOT + rho));
    assert!(rho > at - BEFORE, "the result is revealed after its commit");
    player.rounds += 1;
    player.last_reveal = rho;
    player.next = BEFORE + rho + ledger::PACE_GAP_MS;
    // The Turbo Result window ends 8.4 s after the Commit: from here no full round fits.
    if name == "ed" && player.next + 8_400 + 1_500 > HORN - 1 && player.next < HORN - 1 {
        player.next = HORN - 1;
    }
    let check_stack = player.rounds % 10 == 1;
    // The spoiler probe: right after the commit, a rival's standings show this entrant
    // unchanged, because its result is not yet revealed.
    if window.probes < 25 {
        window.probes += 1;
        let after = world.call(rival, "standings", &json!({"tournament": ID}), at + 1);
        let score = |view: &Value| {
            view["ok"]["standings"]["rows"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["name"] == name))
                .map(|row| row["score_exact"].clone())
        };
        assert_eq!(
            score(&after),
            score(&seen),
            "{name}'s result before its reveal"
        );
    }
    if check_stack {
        let account = world.call(name, "account", &json!({}), BEFORE + rho + 100);
        let view = &account["ok"]["account"];
        let exact = |field: &str| -> i128 {
            view[field]
                .as_str()
                .unwrap_or("x")
                .parse()
                .unwrap_or(i128::MIN)
        };
        let spendable = i128::from(view["spendable"].as_i64().unwrap_or(0));
        assert_eq!(
            spendable * SUB + exact("uncredited"),
            exact("score_exact"),
            "{name}: stack = score: {view}"
        );
    }
}

/// The horn and the final standings: a command dequeued at H is refused, nothing in the
/// state directory held a result during play, the standings turn final at the last reveal,
/// the pool is paid and the escrow ends at zero.
fn horn_and_final(world: &mut World, players: &[Player], before: &Before) -> u64 {
    let ed = players
        .iter()
        .find(|p| p.name == "ed")
        .map_or(0, |p| p.last_reveal);
    let horn = world.call("ed", "commit", &json!({}), HORN);
    assert_eq!(rule(&horn), "tournament_over", "{horn}");
    let settling = world.call("ana", "standings", &json!({"tournament": ID}), HORN);
    assert_eq!(
        settling["ok"]["standings"]["state"], "settling",
        "{settling}"
    );
    assert!(
        ed > HORN - BEFORE,
        "ed's book at H − 1 reveals after the horn: {ed}"
    );
    for (path, text) in world.files() {
        assert!(
            !text.contains("outcome_determined") && !text.contains("added_back"),
            "{path} holds a result during play"
        );
    }
    assert!(world
        .node
        .new_records()
        .iter()
        .all(|record| !record.session.contains('@')));
    let last = players.iter().map(|p| p.last_reveal).max().unwrap_or(0);
    let waiting = world.call(
        "ana",
        "standings",
        &json!({"tournament": ID}),
        BEFORE + last - 1,
    );
    assert_eq!(waiting["ok"]["standings"]["state"], "settling");
    let done = world.call(
        "ana",
        "standings",
        &json!({"tournament": ID}),
        BEFORE + last,
    );
    let standings = &done["ok"]["standings"];
    assert_eq!(standings["state"], "final", "{done}");
    let rows = standings["rows"].as_array().cloned().unwrap_or_default();
    assert_eq!(rows.len(), 5);
    let paid: i64 = rows
        .iter()
        .filter_map(|r| r["projected_payout"].as_i64())
        .sum();
    assert_eq!(paid, 5 * BUY_IN, "the whole pool is paid");
    let winners = rows.iter().filter(|r| r["place"] == 1).count();
    for row in &rows {
        let name = row["name"].as_str().unwrap_or_default();
        let prize = row["projected_payout"].as_i64().unwrap_or(0);
        assert_eq!(
            world.wallet(name),
            before.wallets[name] - BUY_IN + prize,
            "{name}'s wallet: buy-in out, prize in"
        );
        if row["place"] == 1 {
            assert!(prize >= 5 * BUY_IN / i64::try_from(winners).unwrap_or(1));
        } else {
            assert_eq!(prize, 0);
        }
    }
    assert_eq!(world.escrow.escrow(ID), 0, "the escrow ends at zero");
    let moves = world.escrow.moves(ID);
    let sum = |kind: WalletMove| -> i64 {
        moves
            .iter()
            .filter(|m| m.kind == kind)
            .map(|m| m.amount)
            .sum()
    };
    assert_eq!(
        sum(WalletMove::BuyIn),
        sum(WalletMove::Prize) + sum(WalletMove::Refund),
        "conservation"
    );
    last
}

#[test]
fn five_entrants_play_ten_minutes_of_american_roulette_and_the_winner_takes_the_pool() {
    let mut world = World::new("journey");
    let before = registration(&mut world);
    let mut players = seats(&mut world);
    let early = world.call("ana", "commit", &json!({}), T0 - 1);
    assert_eq!(rule(&early), "tournament_not_started", "{early}");
    let mut window = Window::default();
    while let Some(index) = (0..players.len())
        .filter(|i| players[*i].next < HORN)
        .min_by_key(|i| players[*i].next)
    {
        round(&mut world, &mut players, index, &mut window);
    }
    assert!(
        window.refusals.is_empty(),
        "no A1–A8 refusal: {:?}",
        window.refusals
    );
    assert_eq!(window.queued, 0, "no payout queued");
    assert!(players.iter().all(|p| p.rounds <= 69), "at most 69 rounds");
    assert!(
        players.iter().any(|p| p.rounds >= 60),
        "the window at full pace"
    );
    let last = horn_and_final(&mut world, &players, &before);

    // The results publish the seed (its digest was published at registration), every
    // record is on disk, and the sessions have left memory.
    let results = world.call(
        "bo",
        "results",
        &json!({"tournament": ID}),
        BEFORE + last + 1,
    );
    let seed = results["ok"]["results"]["seed"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(seed.len(), 64, "{results}");
    let record = world.dir.join("tournaments").join(ID);
    for file in [
        "seed",
        "transcript.jsonl",
        "journal.jsonl",
        "standings.jsonl",
        "results.json",
        "payouts.json",
    ] {
        assert!(record.join(file).exists(), "{file} written at final");
    }
    let after = world.call("ana", "commit", &json!({}), BEFORE + last + 2);
    assert_eq!(
        rule(&after),
        "tournament_over",
        "the session left memory: {after}"
    );

    // The casino sessions are unchanged: balance and the casino ledger's journal.
    for who in WRITERS {
        let back = world.call(who, "use_session", &json!({}), BEFORE + last + 3);
        assert_eq!(back["ok"]["session"], who, "{back}");
        let account = world.call(who, "account", &json!({}), BEFORE + last + 4);
        assert_eq!(
            account["ok"]["account"]["available"], before.casino[who],
            "{who}"
        );
    }
    assert_eq!(world.casino.envelopes().len(), before.casino_journal);
    let status = world.status(BEFORE + last + 5);
    assert_eq!(
        status["tournaments"]["faults"],
        json!([]),
        "every add-back call succeeded and stack = score held at every check"
    );
    world.evidence("five-entrants-journey");
}

/// The risk of a book of red `r` and straight-17 `s` on a development ledger's quotes.
fn risk_of(r: i64, s: i64) -> i64 {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger =
        LocalLedger::development(clock, [5; 32]).unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let (red, straight) = (
        roster::bet("red").unwrap_or_else(|| unreachable!()),
        roster::bet("straight-17").unwrap_or_else(|| unreachable!()),
    );
    let book: QuoteRequest = request([(&red, &r), (&straight, &s)]);
    ledger::risk(&ledger, &book, &rules()).unwrap_or_else(|e| unreachable!("risk: {e}"))
}

/// Constructed books (found with exact fractions outside the server, then checked here
/// against the economy's own moments): red 92.50 with straight-17 9.60 has risk exactly
/// 100.00, and red 90.40 with straight-17 10.30 exactly 100.01.
const RISK_100_00: (i64, i64) = (9_250, 960);
const RISK_100_01: (i64, i64) = (9_040, 1_030);

#[test]
fn the_risk_cap_admits_100_00_refuses_100_01_and_names_the_largest_straight() {
    let mut world = World::new("risk");
    register(&mut world, &["ana", "bo"], 1_000);
    let (r, s) = RISK_100_00;
    let (r1, s1) = RISK_100_01;
    assert_eq!(risk_of(r, s), 10_000);
    assert_eq!(risk_of(r1, s1), 10_001);
    sit(&mut world, "ana", "red", r1, BEFORE + 1);
    let placed = world.call(
        "ana",
        "place",
        &json!({"target": "straight-17", "chips": s1 / 10}),
        BEFORE + 1,
    );
    assert_eq!(placed["state"]["total_bet"], r1 + s1);
    let over = world.call("ana", "commit", &json!({}), T0);
    assert_eq!(rule(&over), "tournament_risk", "{over}");
    assert_eq!(
        over["refused"]["risk"],
        json!({"open": 0, "book": 10_001, "cap": 10_000, "room": 10_000})
    );
    assert!(
        over["refused"]["live_limit"].is_null(),
        "no live limit for two targets"
    );
    world.call("ana", "clear", &json!({}), T0);
    world.call(
        "ana",
        "place",
        &json!({"target": "red", "chips": r / 10}),
        T0,
    );
    world.call(
        "ana",
        "place",
        &json!({"target": "straight-17", "chips": s / 10}),
        T0,
    );
    let fits = world.call("ana", "commit", &json!({}), T0 + 1);
    assert!(
        fits["ok"]["intent"].is_number(),
        "risk 100.00 is admitted: {fits}"
    );

    // A straight above 17.35 (17.40 on the 0.10 step) is refused with the room and the
    // largest admissible stake, 17.30.
    sit(&mut world, "bo", "straight-17", 1_740, BEFORE + 1);
    let straight = world.call("bo", "commit", &json!({}), T0 + 2);
    assert_eq!(rule(&straight), "tournament_risk", "{straight}");
    assert_eq!(straight["refused"]["risk"]["room"], 10_000);
    assert_eq!(straight["refused"]["live_limit"], 1_730, "{straight}");
    world.evidence("risk-cap");
}

/// Plays `rounds` books of `target` at `stake` for each of five seats on a sized tournament
/// ledger, through the seats (the economic clock stays inside the window's EDGE hour, so A2's
/// hourly room is what the pace would spread them over): the refusal rules met, and the
/// queued payouts. A seat whose stack no longer covers the stake stops (that is the game's
/// balance rule, not sizing).
fn play_at_the_cap(target: &str, stake: i64, rounds: u32) -> (Vec<String>, i64, u32) {
    use edge_table_server::backend::{IdentityId, Lifecycle};
    let entrants: Vec<IdentityId> = (1..=5).map(IdentityId).collect();
    let built = ledger::build(
        [11; 32],
        SLOT,
        &entrants,
        &["american-roulette".to_owned()],
        10_000,
        600_000,
        S0,
    )
    .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let bet = roster::bet(target).unwrap_or_else(|| unreachable!());
    let book = request([(&bet, &stake)]);
    assert_eq!(
        ledger::risk(&built.ledger, &book, &rules())
            .ok()
            .map(|r| r <= 10_000),
        Some(true)
    );
    let mut seats = built.seats;
    let (mut refusals, mut queued, mut played) = (Vec::new(), 0, 0);
    for _ in 0..rounds {
        for (seat, identity) in seats.iter_mut().zip(&entrants) {
            if seat.spendable(*identity).unwrap_or(0) < stake {
                continue;
            }
            let intent = seat
                .admit(*identity, &book)
                .unwrap_or_else(|e| unreachable!("admit: {e}"));
            for step in seat.lifecycle(intent) {
                match step {
                    Lifecycle::Refused(refusal) => refusals.push(refusal.rule),
                    Lifecycle::Settled { queued: q, .. } => queued += q,
                    Lifecycle::Accepted { .. } => played += 1,
                    _ => {}
                }
            }
        }
    }
    (refusals, queued, played)
}

#[test]
fn a_full_field_at_full_pace_at_the_cap_meets_no_capacity_refusal_and_queues_nothing() {
    for (target, stake) in [("straight-17", 1_730), ("red", 10_010)] {
        let (refusals, queued, played) = play_at_the_cap(target, stake, 69);
        assert!(refusals.is_empty(), "{target}: {refusals:?}");
        assert_eq!(queued, 0, "{target}: queued payouts");
        assert!(played > 100, "{target}: {played} books");
    }
}

#[test]
fn an_agent_committing_as_fast_as_it_may_gets_at_most_69_rounds() {
    let mut world = World::new("pace");
    register(&mut world, &["ana", "bo"], 1_000);
    sit(&mut world, "ana", "red", 100, BEFORE + 1);
    let (mut rounds, mut early) = (0, 0);
    let mut at = T0;
    while at < HORN {
        let committed = world.call("ana", "commit", &json!({}), at);
        if committed["ok"]["intent"].is_number() {
            rounds += 1;
            world.call("ana", "rebet", &json!({}), at);
        } else {
            assert_eq!(rule(&committed), "tournament_pace", "{committed}");
            assert_eq!(committed["refused"]["live_limit"], 0);
            assert!(committed["refused"]["reason"]
                .as_str()
                .is_some_and(|r| r.contains("1.5 s after")));
            early += 1;
        }
        at += 100;
    }
    assert!(rounds <= 69, "{rounds} rounds");
    assert!(rounds >= 60, "{rounds} rounds");
    assert!(early > 5_000, "{early} early commits refused");
}

#[test]
fn unregistering_refunds_a_short_field_cancels_and_an_empty_instance_leaves_no_record() {
    let mut world = World::new("cancel");
    register(&mut world, &["ana", "bo"], 1_000);
    let before = world.wallet("bo");
    let left = world.call("bo", "unregister", &json!({"tournament": ID}), 2_000);
    assert_eq!(left["ok"]["unregistered"]["refund"], BUY_IN, "{left}");
    assert_eq!(world.wallet("bo"), before + BUY_IN, "a full refund");
    let again = world.call("bo", "unregister", &json!({"tournament": ID}), 2_001);
    assert_eq!(rule(&again), "tournament_not_registered");
    let twice = world.call("ana", "register", &json!({"tournament": ID}), 2_002);
    assert_eq!(rule(&twice), "tournament_registered");
    let ana = world.wallet("ana");

    // At S one entrant is fewer than n_min: cancelled, refunded, recorded.
    let lobby = world.call("ana", "tournaments", &json!({}), BEFORE);
    assert!(lobby["ok"].is_object());
    let results = world.call("ana", "results", &json!({"tournament": ID}), BEFORE + 1);
    assert_eq!(results["ok"]["results"]["state"], "cancelled", "{results}");
    assert_eq!(world.wallet("ana"), ana + BUY_IN);
    assert_eq!(world.escrow.escrow(ID), 0);
    assert!(world
        .dir
        .join("tournaments")
        .join(ID)
        .join("results.json")
        .exists());
    let closed = world.call("cy", "register", &json!({"tournament": ID}), BEFORE + 2);
    assert_eq!(rule(&closed), "tournament_closed");

    // The next instance (14:30) opened at 14:15; nobody enters it, and at its start it
    // leaves no record.
    let next = "open-20261022T1430";
    let listed = world.call("cy", "tournaments", &json!({}), BEFORE + 3);
    assert_eq!(
        listed["ok"]["definitions"][0]["instances"][0]["id"], next,
        "{listed}"
    );
    world.call("cy", "tournaments", &json!({}), BEFORE + 900_001);
    assert!(!world.dir.join("tournaments").join(next).exists());
    let gone = world.call(
        "cy",
        "results",
        &json!({"tournament": next}),
        BEFORE + 900_002,
    );
    assert_eq!(rule(&gone), "tournament_unknown", "{gone}");
    world.evidence("cancel-and-refund");
}

#[test]
fn a_tournament_session_refuses_account_moves_rates_runs_and_unlisted_commands() {
    let mut world = World::new("allowlist");
    register(&mut world, &["ana", "bo"], 1_000);
    sit(&mut world, "ana", "red", 100, BEFORE + 1);
    let cases = [
        ("deposit", json!({"amount": 100}), "tournament_account"),
        ("withdraw", json!({"amount": 100}), "tournament_account"),
        ("claim", json!({}), "tournament_account"),
        ("set_rate", json!({"rate": "normal"}), "tournament_rate"),
        ("project", json!({"runs": 10}), "tournament_command"),
        (
            "run",
            json!({"runs": 10, "projection_id": "x"}),
            "tournament_runs",
        ),
        ("statistics", json!({}), "tournament_command"),
        ("miner_status", json!({}), "tournament_command"),
        ("favourites", json!({}), "tournament_command"),
    ];
    for (tool, arguments, expected) in cases {
        let reply = world.call("ana", tool, &arguments, T0);
        assert_eq!(rule(&reply), expected, "{tool}: {reply}");
    }
    // Every other game in the lobby is refused with its reason.
    let tables = world.call("ana", "list_tables", &json!({}), T0);
    let others: Vec<String> = tables["ok"]["tables"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["game"].as_str())
        .filter(|game| *game != "american-roulette")
        .map(str::to_owned)
        .collect();
    assert!(!others.is_empty(), "{tables}");
    for game in others {
        let other = world.call("ana", "open_table", &json!({"game": game}), T0);
        assert_eq!(rule(&other), "tournament_excluded", "{game}: {other}");
        assert!(other["refused"]["reason"]
            .as_str()
            .is_some_and(|r| r.contains("Not in tournaments yet")));
    }
    // The watcher's socket naming a tournament session is closed 4403; the entrant's own
    // writer socket may name it.
    let watcher = format!(
        r#"{{"auth": "{}", "session": "ana@{ID}"}}"#,
        world.tokens["wa"]
    );
    assert_eq!(
        world.node.open_socket(&watcher, world.at(T0)),
        Err(Denied::Forbidden)
    );
    let rival = format!(
        r#"{{"auth": "{}", "session": "ana@{ID}"}}"#,
        world.tokens["bo"]
    );
    assert_eq!(
        world.node.open_socket(&rival, world.at(T0)),
        Err(Denied::Forbidden)
    );
    let own = format!(
        r#"{{"auth": "{}", "session": "ana@{ID}"}}"#,
        world.tokens["ana"]
    );
    assert!(world.node.open_socket(&own, world.at(T0)).is_ok());
    world.evidence("allowlist");
}

#[test]
fn with_no_client_connected_the_ticker_alone_starts_ends_and_pays() {
    let mut world = World::new("ticker");
    register(&mut world, &["ana", "bo"], 1_000);
    let (ana, bo) = (world.wallet("ana"), world.wallet("bo"));
    let mut ms = 2_000;
    while ms <= HORN + 2_000 {
        world.node.tick_tournaments(world.at(ms));
        ms += 1_000;
    }
    let results =
        std::fs::read_to_string(world.dir.join("tournaments").join(ID).join("results.json"))
            .unwrap_or_default();
    let results: Value = serde_json::from_str(&results).unwrap_or_default();
    assert_eq!(results["state"], "final", "{results}");
    // Neither played: both are ranked on 1,000.00 and share first.
    assert_eq!(world.wallet("ana"), ana + BUY_IN);
    assert_eq!(world.wallet("bo"), bo + BUY_IN);
    assert_eq!(world.escrow.escrow(ID), 0);
    assert_eq!(results["conserved"], true);
}

#[test]
fn a_tied_field_splits_the_pool_with_the_remainder_in_registration_order() {
    // Three entrants who never play tie on 1,000.00; the pool of 30.00 splits 10.00 each.
    let mut world = World::new("tie");
    register(&mut world, &["cy", "ana", "bo"], 1_000);
    let wallets: Vec<i64> = ["cy", "ana", "bo"]
        .iter()
        .map(|w| world.wallet(w))
        .collect();
    world.node.tick_tournaments(world.at(HORN + 1));
    for (who, before) in ["cy", "ana", "bo"].iter().zip(wallets) {
        assert_eq!(world.wallet(who), before + BUY_IN, "{who}");
    }
}

#[test]
fn a_bad_definition_is_refused_at_load_with_its_reason_on_status() {
    let definitions = json!({"definitions": [
        {"id": "open", "name": "Open"},
        {"id": "wide", "name": "Wide", "n_max": 6},
        {"id": "short", "name": "Short", "duration_s": 300},
    ]});
    let mut world = World::with("definitions", Some(&definitions));
    let status = world.status(1_000);
    let invalid = status["tournaments"]["invalid"].to_string();
    assert!(invalid.contains("wide: n_max is at most 5"), "{status}");
    assert!(
        invalid.contains("short: duration_s must be 600"),
        "{status}"
    );
    let lobby = world.call("ana", "tournaments", &json!({}), 1_000);
    let ids: Vec<&str> = lobby["ok"]["definitions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|d| d["definition"]["id"].as_str())
        .collect();
    assert_eq!(ids, ["open"], "an invalid definition never schedules");
}

#[test]
fn registration_refuses_a_full_field_a_wrong_label_an_overlap_and_a_short_wallet() {
    let definitions = json!({"definitions": [
        {"id": "duo", "name": "Duo", "n_max": 2},
        {"id": "people", "name": "People", "label": "human"},
        {"id": "trio", "name": "Trio", "n_max": 3},
    ]});
    let mut world = World::with("refusals", Some(&definitions));
    let (duo, people, trio) = (
        "duo-20261022T1415",
        "people-20261022T1415",
        "trio-20261022T1415",
    );
    for who in ["ana", "bo"] {
        let ok = world.call(who, "register", &json!({"tournament": duo}), 1_000);
        assert!(ok["ok"]["registered"].is_object(), "{ok}");
    }
    let full = world.call("cy", "register", &json!({"tournament": duo}), 1_000);
    assert_eq!(rule(&full), "tournament_full", "{full}");
    assert_eq!(full["refused"]["live_limit"], 0);
    let agent = world.call("cy", "register", &json!({"tournament": people}), 1_000);
    assert_eq!(
        rule(&agent),
        "tournament_label",
        "an agent in a human field: {agent}"
    );
    // ed (human) enters trio, whose window overlaps people's: one tournament at a time.
    let entered = world.call("ed", "register", &json!({"tournament": trio}), 1_000);
    assert!(entered["ok"]["registered"].is_object(), "{entered}");
    let overlap = world.call("ed", "register", &json!({"tournament": people}), 1_000);
    assert_eq!(rule(&overlap), "tournament_overlap", "{overlap}");
    // di deposits most of its wallet into the casino and cannot cover the buy-in.
    let deposited = world.call("di", "deposit", &json!({"amount": 99_500}), 1_000);
    assert!(deposited["ok"].is_object(), "{deposited}");
    let short = world.call("di", "register", &json!({"tournament": trio}), 1_000);
    assert_eq!(rule(&short), "wallet_balance", "{short}");
    assert_eq!(short["refused"]["live_limit"], 500, "the wallet's room");
    let unknown = world.call(
        "di",
        "register",
        &json!({"tournament": "open-20261022T1415"}),
        1_000,
    );
    assert_eq!(rule(&unknown), "tournament_closed", "{unknown}");
    let status = world.status(1_000);
    assert_eq!(
        status["tournaments"]["faults"],
        json!([]),
        "every escrow reconciles"
    );
    assert_eq!(
        world.escrow.escrow(duo) + world.escrow.escrow(trio),
        3 * BUY_IN
    );
}

#[test]
fn the_ticker_sleeps_until_the_next_deadline_and_ticks_each_second_only_while_live() {
    let mut world = World::new("deadlines");
    let next = |world: &World, ms: u64| world.node.next_tournament_tick(world.at(ms));
    // Nothing ticked yet: registration for the 14:15 slot is due at once.
    assert_eq!(next(&world, 0), Some(world.at(0)));
    world.node.tick_tournaments(world.at(0));
    // Registering, nobody connected: nothing happens before S, ten minutes away.
    assert_eq!(next(&world, 1), Some(world.at(BEFORE)));
    register(&mut world, &["ana", "bo"], 1_000);
    assert_eq!(next(&world, 2_000), Some(world.at(BEFORE)));
    // S opens the countdown: from there the ticker ticks on each whole second of τ, T0 and
    // the horn among them.
    world.node.tick_tournaments(world.at(BEFORE));
    assert_eq!(next(&world, BEFORE + 300), Some(world.at(BEFORE + 1_000)));
    assert_eq!(next(&world, T0 - 1), Some(world.at(T0)));
    world.node.tick_tournaments(world.at(T0));
    assert_eq!(next(&world, HORN - 500), Some(world.at(HORN)));
    let mut ms = T0 + 1_000;
    while ms <= HORN + 2_000 {
        world.node.tick_tournaments(world.at(ms));
        ms += 1_000;
    }
    assert_eq!(world.escrow.escrow(ID), 0, "the tournament is paid");
    // Final: asleep again until the next slot (14:30) starts, and the one after opens.
    assert_eq!(next(&world, HORN + 2_500), Some(world.at(BEFORE + 900_000)));
}
