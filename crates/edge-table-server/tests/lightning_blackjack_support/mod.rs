//! What this table's server-seam tests share (LJ-15): the development ledger on a manual
//! clock with the journeys' house donation (G3), two sessions of one account, seeded hands
//! found with the rule crate's own table and the public chance derivation (the twin, which
//! never reads the module), and a hand's moves through the public command grammar.
#![allow(dead_code)]

use craps_terminal::blackjack::economy::{winning_category, Variant};
use craps_terminal::blackjack::rules::{Bet, Decision, Phase, Settlement, Table};
use craps_terminal::economy::{
    adapter::Wallet,
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use craps_terminal::lightning_blackjack::rules::Lightning;
use edge_table_server::{
    backend::{
        local::{JournalHandle, LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    games::lightning_blackjack::book,
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

pub const GAME: &str = "lightning-blackjack";
pub const MAIN: &str = "hand-1.main";
/// 10:00 UTC of a day: the development ledger's genesis in these tests.
pub const GENESIS: i64 = 1_792_108_800 + 10 * 3_600;
pub const DAY: i64 = 86_400;
/// The journeys' development house donation (LJ-02's fixture): stock genesis refuses even a
/// 1.00 Main (A5; CR-LJ3 asks the capacity question).
pub const DONATION: i64 = 1_000_000_000;

pub fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

/// Moves the clock to noon of EDGE day `day` after genesis's.
pub fn noon_of(clock: &ScriptedClock, day: i64) {
    let midnight = GENESIS - GENESIS.rem_euclid(DAY);
    clock.set(UnixTime(midnight + day * DAY + 12 * 3_600));
}

/// A development ledger on a manual clock at genesis, with the journeys' donation.
pub fn ledger(seed: [u8; 32]) -> (LocalLedger, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    let ledger = must(
        LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(DONATION))),
    );
    (ledger, clock)
}

/// A session of the development identity on `backend`, labelled `label`.
pub fn session(backend: LocalLedger, label: &str, clock: &ScriptedClock) -> TableServer {
    TableServer::new(
        Box::new(backend),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: label.into(),
        },
        Box::new(clock.clone()),
    )
}

/// Two sessions of the development identity on one account, each with its own table: the
/// browser's (`human`) and an agent's (grill log Q57). Both draw table chance from the same
/// root, so their first tables of a game deal the same shoes and offers.
pub struct Pair {
    pub human: TableServer,
    pub agent: TableServer,
    pub wallet: Wallet,
    pub journal: JournalHandle,
    pub clock: ScriptedClock,
}

/// [`Pair`] on `seed` at noon of the first day, before either session has sent anything.
pub fn unopened_pair(seed: [u8; 32]) -> Pair {
    let (mut root, clock) = ledger(seed);
    // The first seat handed out is the genesis player account, which the root also seats.
    let second = must(root.seat_for(DEVELOPMENT));
    let wallet = root
        .seat(DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("the development seat"))
        .wallet()
        .clone();
    let journal = root.journal_handle();
    let human = session(root, "human", &clock);
    let agent = session(second, "agent", &clock);
    noon_of(&clock, 1);
    Pair {
        human,
        agent,
        wallet,
        journal,
        clock,
    }
}

/// [`Pair`] on `seed`, after the healthy daily close that anchors the donated capacity, with
/// this table open in both sessions.
pub fn pair(seed: [u8; 32]) -> Pair {
    let mut pair = unopened_pair(seed);
    ok(&mut pair.human, Command::Account);
    for server in [&mut pair.human, &mut pair.agent] {
        ok(server, Command::OpenTable { game: GAME.into() });
    }
    pair
}

/// The reply to `command`, in its wire form.
pub fn reply(server: &mut TableServer, command: Command) -> Value {
    server.execute("lj15", command).to_json()
}

/// The reply to a command that must succeed.
pub fn ok(server: &mut TableServer, command: Command) -> Value {
    let reply = reply(server, command);
    assert!(reply["ok"].is_object(), "{reply}");
    reply
}

/// The reply to a command that must be refused with `rule`.
pub fn refused(server: &mut TableServer, command: Command, rule: &str) -> Value {
    let reply = reply(server, command);
    assert_eq!(reply["refused"]["rule"], rule, "{reply}");
    reply
}

/// `chips` of the `chip` chip on the Main.
pub fn place(server: &mut TableServer, chip: i64, chips: u32) -> Value {
    ok(server, Command::SelectChip { value: chip });
    ok(
        server,
        Command::Place {
            target: MAIN.into(),
            chips,
        },
    )
}

/// DEAL with no quote seen.
pub fn deal(server: &mut TableServer) -> Value {
    reply(server, Command::Commit { quote_id: None })
}

/// Decides `action` on the deciding round's offer of it, under request ID `request`.
pub fn decide(server: &mut TableServer, action: &str, request: &str) -> Value {
    let snapshot = server.snapshot().clone();
    let offer = snapshot
        .offers
        .iter()
        .find(|offer| offer.action == action && offer.unavailable.is_none())
        .unwrap_or_else(|| unreachable!("{action} is offered: {:?}", snapshot.offers));
    ok(
        server,
        Command::Decide(DecideArgs {
            action: action.into(),
            target: offer.target.clone(),
            intent: snapshot.intent.unwrap_or_default(),
            revision: snapshot.offers_revision.unwrap_or_default(),
            request: must(RequestId::parse(request)),
        }),
    )
}

/// Plays out the deciding round by declining insurance and standing; the last reply (or
/// `last` when the round was already over).
pub fn stand_out(server: &mut TableServer, last: Value, tag: &str) -> Value {
    let mut last = last;
    let mut count = 0;
    while last["state"]["phase"] == "deciding" {
        count += 1;
        assert!(count < 8, "a bounded hand: {last}");
        let insurance = server
            .snapshot()
            .offers
            .iter()
            .any(|offer| offer.action == "no_insurance");
        let action = if insurance { "no_insurance" } else { "stand" };
        last = decide(server, action, &format!("{tag}-{count}"));
    }
    last
}

/// The table's published game state in a reply.
pub fn game(reply: &Value) -> &Value {
    &reply["state"]["game"]
}

/// The carry the ledger holds now, in `game_state.carry`'s shape (ADR 0001; Q49).
pub fn ledger_carry(wallet: &Wallet) -> Value {
    wallet.open_carry().map_or(Value::Null, |(open, left)| {
        json!({
            "multiplier": open.carry.multiplier.0,
            "limit": open.carry.limit.0,
            "closes_left": left,
            "reserve": open.exposure.0,
        })
    })
}

/// The twin of the identity's first table of this game: the rule crate's own table and
/// offer draw from the public chance derivation (generation 0), funded far past any book.
pub fn twin(seed: &[u8; 32]) -> (Table, Lightning) {
    let (mut table, lightning) = book::configured(table_seed(seed, DEVELOPMENT, GAME, 0));
    table.balance = 1_000_000_000;
    (table, lightning)
}

/// Deals the twin a Main of `main` with `lightning`'s carry frozen and its offer published,
/// as the module does at an accepted DEAL.
pub fn twin_deal(table: &mut Table, lightning: &mut Lightning, main: i64) {
    must(table.place(0, Bet::Main, main));
    lightning.pending_fee = main;
    lightning.allocated_lightning = main.min(lightning.eligible_limit);
    let offer = lightning.pending_offer();
    lightning.freeze(table, offer);
    lightning.publish_offer();
    must(table.deal());
    must(table.reveal_opening());
}

/// Declines insurance and stands on every hand, then completes the dealer.
pub fn twin_stand(table: &mut Table) {
    if table.phase == Phase::Insurance {
        must(table.decide(Decision::DeclineInsurance));
    }
    while table.phase == Phase::Player {
        must(table.decide(Decision::Stand));
    }
    must(table.complete_dealer());
}

/// The twin's results once its hand is complete.
pub fn twin_results(table: &Table) -> Vec<Settlement> {
    table
        .projected_settlements()
        .unwrap_or_else(|| unreachable!("the twin's outcome is fixed"))
}

/// Whether the twin's hand won something (it earns a carry), by `winning_category`.
pub fn twin_won(table: &Table) -> bool {
    winning_category(&twin_results(table), table).is_some()
}

/// The carry the twin's frozen round earns, as the module books it (`Variant::earned`).
pub fn twin_earned(table: &Table, lightning: &Lightning) -> Option<u8> {
    Variant::Lightning(lightning.boost())
        .earned(&twin_results(table), table)
        .map(|multiplier| multiplier.0)
}

/// The first of 65,536 seeds `[prefix; 32]` with a two-byte counter for which `wanted` holds.
pub fn seed_where(prefix: u8, wanted: impl Fn(&[u8; 32]) -> bool) -> [u8; 32] {
    (0..=u16::MAX)
        .find_map(|counter| {
            let mut seed = [prefix; 32];
            seed[..2].copy_from_slice(&counter.to_le_bytes());
            wanted(&seed).then_some(seed)
        })
        .unwrap_or_else(|| unreachable!("no seed with prefix {prefix:#x} in 65,536 candidates"))
}

/// The settled hand's earned charge in a reply's `outcome_determined`, if it earned one.
pub fn earned(reply: &Value) -> Value {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|event| event["kind"] == "outcome_determined")
        .map_or(Value::Null, |event| event["outcome"]["earned"].clone())
}

/// The events of `kind` in a reply.
pub fn events<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|event| event["kind"] == kind)
        .collect()
}
