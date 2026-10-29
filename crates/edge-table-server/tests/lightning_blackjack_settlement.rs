//! LJ-02: the public settlement is the existing card table's settlement, plus its frozen
//! Boost. The twin uses only the native rule crate and the public chance derivation; it
//! neither reads the module's private table nor trusts its outcome as an oracle.
use craps_terminal::blackjack::economy::{winning_category, Boost, Variant};
use craps_terminal::blackjack::rules::{score, Bet, Decision, Phase, Settlement, Table};
use craps_terminal::{
    economy::{
        clock::{ScriptedClock, UnixTime},
        journal::events::EconomicEvent,
        units::Cents,
    },
    lightning_blackjack::capture::CaptureFixture,
};
use edge_table_server::{
    backend::local::{JournalHandle, LocalLedger, DEVELOPMENT},
    cards::CardFamily,
    decide::{DecideArgs, RequestId},
    game::GameRegistry,
    games::lightning_blackjack::{book, round},
    seat::table_seed,
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};

const GAME: &str = "lightning-blackjack";
const MAIN: i64 = 100;
const GENESIS: i64 = 1_792_000_000;

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

fn run(server: &mut TableServer, command: Command, stream: &mut Vec<Value>, clock: &ScriptedClock) {
    clock.advance(2);
    let reply = server.execute("settlement", command).to_json();
    assert!(reply["ok"].is_object(), "{reply}");
    stream.extend(reply["events"].as_array().into_iter().flatten().cloned());
}

fn open(seed: [u8; 32]) -> (TableServer, JournalHandle, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(GENESIS));
    // Public local-capacity fixture, identical to the stdio journey's --house-donation.
    // Genesis cannot admit a whole Lightning chip (A5); the game still uses its real quote.
    let mut ledger = must(
        LocalLedger::development(clock.clone(), seed)
            .and_then(|ledger| ledger.with_house_donation(Cents(1_000_000_000))),
    );
    let seated = must(ledger.seat_for(DEVELOPMENT));
    let journal = ledger.journal_handle();
    let mut server = TableServer::new(
        Box::new(seated),
        GameRegistry::standard(),
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock.clone()),
    );
    // A real daily close re-anchors the donated capital before underwriting the carry
    // chain. Account catches up the same journal used for every subsequent decision.
    clock.advance(86_401);
    run(&mut server, Command::Account, &mut Vec::new(), &clock);
    run(
        &mut server,
        Command::OpenTable { game: GAME.into() },
        &mut Vec::new(),
        &clock,
    );
    (server, journal, clock)
}

fn event<'a>(stream: &'a [Value], kind: &str) -> &'a Value {
    stream
        .iter()
        .find(|event| event["kind"] == kind)
        .unwrap_or_else(|| unreachable!("missing {kind}: {}", json!(stream)))
}

fn decision(table: &Table, seed: u64) -> (Decision, &'static str) {
    if table.phase == Phase::Insurance {
        return (Decision::Insure, "insurance");
    }
    if table.can_decide(Decision::Split).is_ok() {
        return (Decision::Split, "split");
    }
    if seed.is_multiple_of(3) && table.can_decide(Decision::Double).is_ok() {
        return (Decision::Double, "double");
    }
    let total = table
        .turn
        .map(|(seat, hand)| score(&table.seats[seat].hands[hand].cards).0)
        .unwrap_or_default();
    if total < 17 {
        (Decision::Hit, "hit")
    } else {
        (Decision::Stand, "stand")
    }
}

/// Independent calculation from each native result, including insurance, so a display
/// breakdown that accidentally omits insurance or applies the boost twice fails here.
fn assert_outcome(outcome: &Value, results: &[Settlement], table: &Table, boost: Boost) {
    let expected: i64 = results
        .iter()
        .map(|result| result.gross + boost.addition(result))
        .sum();
    let variant = Variant::Lightning(boost);
    assert_eq!(variant.gross(results), expected);
    assert_eq!(outcome["gross"], expected, "{outcome}");
    assert_eq!(outcome["fee"], boost.stake, "{outcome}");
    assert_eq!(outcome["offer"], json!(boost.offer), "{outcome}");
    let paid: i64 = results.iter().map(|result| result.stake).sum();
    assert_eq!(outcome["net"], expected - paid - boost.stake, "{outcome}");
    let hands = outcome["hands"]
        .as_array()
        .unwrap_or_else(|| unreachable!("hands: {outcome}"));
    let native_hands: Vec<_> = results
        .iter()
        .filter(|result| result.hand.is_some())
        .collect();
    assert_eq!(hands.len(), native_hands.len());
    for (hand, result) in hands.iter().zip(native_hands) {
        assert_eq!(hand["base_gross"], result.gross, "{hand}");
        assert_eq!(hand["boost"], boost.addition(result), "{hand}");
        assert_eq!(hand["stake"], result.stake, "{hand}");
        let covered = result.stake * boost.eligible / boost.stake;
        assert_eq!(hand["covered"], covered, "{hand}");
        assert_eq!(hand["plain"], result.stake - covered, "{hand}");
        // LJ-03: what the hand won over its stake, for the browser's money-first line.
        let won = (result.gross + boost.addition(result) - result.stake).max(0);
        assert_eq!(hand["won"], won, "{hand}");
        // LJ-03: whether the rules pay the hand as a natural (the offer's sixth category),
        // so the browser writes NATURAL from a served fact, never from the rules' own label.
        let natural = winning_category(std::slice::from_ref(result), table) == Some(5);
        assert_eq!(hand["natural"], natural, "{hand}");
    }
    match (
        variant.earned(results, table),
        winning_category(results, table),
    ) {
        (Some(multiplier), Some(category)) => {
            assert_eq!(outcome["earned"]["category"], category);
            assert_eq!(outcome["earned"]["multiplier"], multiplier.0);
            assert_eq!(outcome["earned"]["limit"], boost.stake);
        }
        (None, None) => assert!(outcome["earned"].is_null(), "{outcome}"),
        _ => unreachable!("the native earned carry has a winning category"),
    }
}

fn assert_cards(server: &TableServer, table: &Table) {
    for (spot, cards) in std::iter::once(("dealer".to_owned(), &table.dealer)).chain(
        table.seats[0]
            .hands
            .iter()
            .enumerate()
            .map(|(hand, model)| (format!("hand-1/{}", hand + 1), &model.cards)),
    ) {
        let expected: Vec<_> = cards
            .iter()
            .map(|card| CardFamily::CLUBS_DIAMONDS_HEARTS_SPADES.card(card.rank, card.suit))
            .collect();
        assert_eq!(
            server.snapshot().cards.get(&spot),
            Some(&expected),
            "{spot}"
        );
    }
}

/// LJ-03: the between-hands state (the new carry, the offer withdrawn) is stamped no earlier
/// than the Result, so a browser that shows each game state at its `reveal_at` cannot show the
/// earned carry, or a dark battery, before the hand's Result.
fn assert_between_hands_after_result(stream: &[Value]) {
    let result = event(stream, "outcome_determined")["reveal_at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("the Result is stamped"));
    let last = stream
        .iter()
        .rev()
        .find(|event| event["kind"] == "game_state")
        .unwrap_or_else(|| unreachable!("a closing game state"));
    assert!(last["state"]["betting"].is_object(), "{last}");
    let shows = last["reveal_at"]
        .as_u64()
        .unwrap_or_else(|| unreachable!("the between-hands state is stamped: {last}"));
    assert!(shows >= result, "{last}");
}

/// LJ-03: every in-hand `game_state` prints each hand's figure from its cards on the table.
fn assert_printed(stream: &[Value], table: &Table) {
    let last = stream
        .iter()
        .rev()
        .find(|event| event["kind"] == "game_state" && event["state"]["hands"].is_array())
        .unwrap_or_else(|| unreachable!("an in-hand game state"));
    // The hand's fee, as served, for the spot while the hand plays (LJ-03).
    assert_eq!(last["state"]["fee"], MAIN, "{last}");
    for (index, hand) in table.seats[0].hands.iter().enumerate() {
        assert_eq!(
            last["state"]["hands"][index]["printed"],
            round::printed(&hand.cards),
            "{last}"
        );
    }
}

fn assert_insurance_and_consumed(outcome: &Value, results: &[Settlement], boost: Boost) {
    let insurance = results.iter().find(|result| result.label == "Insurance");
    if let Some(result) = insurance {
        assert_eq!(outcome["insurance"]["stake"], result.stake);
        assert_eq!(outcome["insurance"]["gross"], result.gross);
    } else {
        assert!(outcome["insurance"].is_null());
    }
    if boost.limit > 0 {
        assert_eq!(outcome["consumed"]["multiplier"], boost.multiplier);
        assert_eq!(outcome["consumed"]["limit"], boost.limit);
        assert_eq!(outcome["consumed"]["qualified"], boost.eligible);
        assert_eq!(
            outcome["consumed"]["ordinary"],
            boost.stake - boost.eligible
        );
    } else {
        assert!(outcome["consumed"].is_null());
    }
    let hand_gross: i64 = outcome["hands"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|hand| {
            hand["base_gross"].as_i64().unwrap_or_default()
                + hand["boost"].as_i64().unwrap_or_default()
        })
        .sum();
    assert_eq!(
        outcome["gross"],
        hand_gross + insurance.map_or(0, |result| result.gross)
    );
}

fn play_decisions(
    server: &mut TableServer,
    table: &mut Table,
    seed_number: u64,
    round: u32,
    stream: &mut Vec<Value>,
    coverage: &mut [usize; 4],
    clock: &ScriptedClock,
) {
    let mut decisions = 0_u32;
    while matches!(table.phase, Phase::Player | Phase::Insurance) {
        let (choice, action) = decision(table, seed_number);
        let offer = server
            .snapshot()
            .offers
            .iter()
            .find(|offer| offer.action == action)
            .unwrap_or_else(|| unreachable!("native {action} offered; seed {seed_number}"));
        let target = offer.target.clone();
        let revision = server.snapshot().offers_revision.unwrap_or_default();
        decisions += 1;
        assert!(decisions < 20, "bounded native hand");
        for (index, tracked) in [Decision::Insure, Decision::Split, Decision::Double]
            .into_iter()
            .enumerate()
        {
            coverage[index] += usize::from(choice == tracked);
        }
        must(table.decide(choice));
        let intent = server.snapshot().intent.unwrap_or_default();
        run(
            server,
            Command::Decide(DecideArgs {
                action: action.into(),
                target,
                intent,
                revision,
                request: must(RequestId::parse(&format!(
                    "s{seed_number}-{round}-{decisions}"
                ))),
            }),
            stream,
            clock,
        );
    }
}

fn assert_round(
    server: &TableServer,
    journal: &JournalHandle,
    records: usize,
    stream: &[Value],
    table: &Table,
    boost: Boost,
    coverage: &mut [usize; 4],
) -> Option<craps_terminal::economy::units::CarryMultiplier> {
    let results = table
        .projected_settlements()
        .unwrap_or_else(|| unreachable!("native outcome fixed"));
    let outcome = &event(stream, "outcome_determined")["outcome"];
    assert_cards(server, table);
    assert_printed(stream, table);
    assert_between_hands_after_result(stream);
    assert_outcome(outcome, &results, table, boost);
    assert_insurance_and_consumed(outcome, &results, boost);
    let gross = Variant::Lightning(boost).gross(&results);
    let settled = event(stream, "settled");
    assert_eq!(settled["gross"], gross, "native and public settlement");
    assert_eq!(settled["net"], outcome["net"]);
    assert_eq!(
        event(stream, "outcome_determined")["returns"]["hand-1.main"],
        gross
    );
    assert_eq!(event(stream, "accepted")["fees"], MAIN);
    coverage[3] +=
        usize::from(boost.eligible > 0 && results.iter().any(|result| boost.addition(result) > 0));
    let earned = Variant::Lightning(boost).earned(&results, table);
    let booked: Vec<_> = journal
        .envelopes_since(records)
        .into_iter()
        .filter_map(|envelope| {
            if let EconomicEvent::CarryBooked(carry) = envelope.event {
                Some(carry)
            } else {
                None
            }
        })
        .collect();
    assert_eq!(booked.len(), usize::from(earned.is_some()));
    if let Some(multiplier) = earned {
        assert_eq!(booked[0].carry.multiplier, multiplier);
        assert_eq!(booked[0].carry.limit.0, MAIN);
    }
    earned
}

#[test]
fn one_thousand_seeded_hands_match_native_settlement_and_boost() {
    // insurance, split, double, covered wins
    let mut coverage = [0_usize; 4];
    // Fifty fresh-shoe hands per seeded table exercise continuous earning/redemption,
    // while twenty independent RNG lineages avoid repeating the costly ledger bootstrap.
    for seed_number in 0..20_u64 {
        let mut seed = [0x5a; 32];
        seed[..8].copy_from_slice(&seed_number.to_be_bytes());
        let (mut server, journal, clock) = open(seed);
        let (mut table, mut lightning) = book::configured(table_seed(&seed, DEVELOPMENT, GAME, 0));
        table.balance = 1_000_000_000;
        for round in 0..50 {
            let mut stream = Vec::new();
            let records = journal.envelopes().len();
            must(table.place(0, Bet::Main, MAIN));
            lightning.pending_fee = MAIN;
            lightning.allocated_lightning = MAIN.min(lightning.eligible_limit);
            let offer = lightning.pending_offer();
            lightning.freeze(&table, offer);
            lightning.publish_offer();
            let boost = lightning.boost();
            must(table.deal());
            must(table.reveal_opening());
            run(
                &mut server,
                Command::SelectChip { value: MAIN },
                &mut stream,
                &clock,
            );
            run(
                &mut server,
                Command::Place {
                    target: "hand-1.main".into(),
                    chips: 1,
                },
                &mut stream,
                &clock,
            );
            run(
                &mut server,
                Command::Commit { quote_id: None },
                &mut stream,
                &clock,
            );
            play_decisions(
                &mut server,
                &mut table,
                seed_number,
                round,
                &mut stream,
                &mut coverage,
                &clock,
            );
            must(table.complete_dealer());
            let earned = assert_round(
                &server,
                &journal,
                records,
                &stream,
                &table,
                boost,
                &mut coverage,
            );
            must(table.settle());
            lightning.carried_multiplier = earned.map_or(1, |multiplier| multiplier.0);
            lightning.eligible_limit = if earned.is_some() { MAIN } else { 0 };
        }
    }
    assert!(
        coverage.into_iter().all(|count| count > 0),
        "all decision and carry paths: {coverage:?}"
    );
}

fn replay_fixture(receipt: &CaptureFixture) {
    let (mut table, mut lightning) = book::configured(0);
    table.balance = receipt.initial_balance_cents;
    must(table.replay_cards(must(receipt.card_sequence())));
    lightning.carried_multiplier = receipt.current_multiplier.unwrap_or(1);
    lightning.eligible_limit = receipt.initial_eligible_cents;
    must(table.place(0, Bet::Main, receipt.stake_cents));
    lightning.pending_fee = receipt.stake_cents;
    lightning.allocated_lightning = receipt.stake_cents.min(receipt.initial_eligible_cents);
    table.balance -= lightning.pending_fee;
    assert_eq!(
        lightning.pending_fee, receipt.fee_cents,
        "{}",
        receipt.fixture_id
    );
    assert_eq!(table.balance, receipt.after_place_balance_cents);
    lightning.freeze(&table, receipt.next_quotes);
    let variant = Variant::Lightning(lightning.boost());
    must(table.deal());
    must(table.reveal_opening());
    for decision in &receipt.decisions {
        assert_eq!(decision, "stand", "fixture supplies its decisions");
        must(table.decide(Decision::Stand));
    }
    must(table.complete_dealer());
    let results = table
        .projected_settlements()
        .unwrap_or_else(|| unreachable!("recorded hand fixed"));
    let gross = variant.gross(&results);
    assert_eq!(gross, receipt.gross_cents, "{}", receipt.fixture_id);
    assert_eq!(
        gross - receipt.stake_cents - receipt.fee_cents,
        receipt.net_cents
    );
    assert_eq!(table.balance + gross, receipt.final_balance_cents);
    let earned = variant.earned(&results, &table);
    assert_eq!(
        earned.map(|multiplier| multiplier.0),
        receipt.next_multiplier
    );
    assert_eq!(
        if earned.is_some() {
            receipt.fee_cents
        } else {
            0
        },
        receipt.next_eligible_cents
    );
}

#[test]
fn five_fixture_receipts_replay_native_gross_net_fee_and_carry() {
    for source in [
        include_str!("../../../games/lightning-blackjack/fixtures/ordinary-main-win-carry6-001.json"),
        include_str!("../../../games/lightning-blackjack/fixtures/ordinary-carried-two-win-001.json"),
        include_str!("../../../games/lightning-blackjack/fixtures/ordinary-carried-five-loss-001.json"),
        include_str!("../../../games/lightning-blackjack/fixtures/ordinary-above-limit-mixed-loss-001.json"),
        include_str!("../../../games/lightning-blackjack/fixtures/ordinary-earned-two-mixed-loss-journey-001.json"),
    ] {
        let receipt: CaptureFixture = must(serde_json::from_str(source));
        for previous in &receipt.preceding_rounds {
            replay_fixture(previous);
        }
        replay_fixture(&receipt);
    }
}
