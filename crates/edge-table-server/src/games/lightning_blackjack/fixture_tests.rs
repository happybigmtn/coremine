//! LJ-02's retained receipts through the real module projection, without a production
//! recorded-deck API. The cards and money oracle both come from the native Rust crate.
use super::{
    book,
    module::LeydenTable,
    round::{self, Round},
};
use craps_terminal::blackjack::economy::Variant;
use craps_terminal::blackjack::rules::{score, Bet, Decision, Phase};
use craps_terminal::{economy::units::BookId, lightning_blackjack::capture::CaptureFixture};
use serde_json::{json, Value};

fn must<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|error| unreachable!("{error}"))
}

#[expect(
    clippy::too_many_lines,
    reason = "one recorded receipt replayed in full, the round's fields listed"
)]
fn replay(receipt: &CaptureFixture) {
    let (mut table, mut lightning) = book::configured(0);
    table.balance = receipt.initial_balance_cents;
    must(table.replay_cards(must(receipt.card_sequence())));
    must(table.place(0, Bet::Main, receipt.stake_cents));
    lightning.carried_multiplier = receipt.current_multiplier.unwrap_or(1);
    lightning.eligible_limit = receipt.initial_eligible_cents;
    lightning.pending_fee = receipt.stake_cents;
    lightning.allocated_lightning = receipt.stake_cents.min(receipt.initial_eligible_cents);
    lightning.freeze(&table, receipt.next_quotes);
    lightning.publish_offer();
    let round = Round {
        book: BookId(1),
        revision: 0,
        peek_no_natural: false,
        peek_natural: false,
        main: receipt.stake_cents,
        fee: lightning.round_fee,
        boost: lightning.boost(),
        cadence: super::cadence::NORMAL,
    };
    must(table.deal());
    must(table.reveal_opening());
    must(table.decide(Decision::Stand));
    must(table.complete_dealer());
    let results = table
        .projected_settlements()
        .unwrap_or_else(|| unreachable!("recorded outcome fixed"));
    let carry = Variant::Lightning(round.boost).earned(&results, &table);
    let (outcome, returns) = round::outcome(&table, &round, &results, carry);
    assert_eq!(
        outcome["gross"], receipt.gross_cents,
        "{}",
        receipt.fixture_id
    );
    assert_eq!(outcome["net"], receipt.net_cents);
    assert_eq!(outcome["fee"], receipt.fee_cents);
    assert_eq!(outcome["offer"], json!(receipt.next_quotes));
    assert_eq!(outcome["dealer"]["total"], score(&table.dealer).0);
    assert_eq!(
        outcome["dealer"]["cards"],
        json!(table
            .dealer
            .iter()
            .copied()
            .map(round::public)
            .collect::<Vec<_>>())
    );
    assert!(outcome["insurance"].is_null());
    if let Some(multiplier) = receipt.current_multiplier {
        assert_eq!(outcome["consumed"]["multiplier"], multiplier);
        assert_eq!(outcome["consumed"]["limit"], receipt.initial_eligible_cents);
    } else {
        assert!(outcome["consumed"].is_null());
    }
    assert_eq!(returns.get("hand-1.main"), Some(&receipt.gross_cents));
    if let Some(multiplier) = receipt.next_multiplier {
        assert_eq!(outcome["earned"]["multiplier"], multiplier);
        assert_eq!(outcome["earned"]["limit"], receipt.next_eligible_cents);
    } else {
        assert!(outcome["earned"].is_null());
        assert_eq!(receipt.next_eligible_cents, 0);
    }
    let hands = outcome["hands"]
        .as_array()
        .unwrap_or_else(|| unreachable!("hands"));
    for (display, result) in hands
        .iter()
        .zip(results.iter().filter(|result| result.hand.is_some()))
    {
        let index = result.hand.unwrap_or_default();
        let hand = &table.seats[result.seat].hands[index];
        let covered = result.stake * round.boost.eligible / round.boost.stake;
        assert_eq!(display["base_gross"], result.gross);
        assert_eq!(display["boost"], round.boost.addition(result));
        assert_eq!(display["covered"], covered);
        assert_eq!(display["plain"], result.stake - covered);
        assert_eq!(display["stake"], result.stake);
        assert_eq!(display["id"], round::id(index));
        assert_eq!(display["result"], result.label);
        assert_eq!(display["doubled"], false);
        assert_eq!(display["from_split"], hand.from_split);
        assert_eq!(
            display["jar"],
            json!(round::jar(&table, index, hand.cards.len()))
        );
        assert_eq!(display["total"], score(&hand.cards).0);
        assert_eq!(
            display["cards"],
            json!(hand
                .cards
                .iter()
                .copied()
                .map(round::public)
                .collect::<Vec<_>>())
        );
    }
    assert_eq!(
        Variant::Lightning(round.boost).gross(&results),
        receipt.gross_cents
    );
    assert_receipt_returns(&outcome, receipt);
}

/// The receipt's lines: every hand's return and insurance's make the round's gross (LJ-22).
fn assert_receipt_returns(outcome: &Value, receipt: &CaptureFixture) {
    let hands = outcome["hands"]
        .as_array()
        .unwrap_or_else(|| unreachable!("hands"));
    // Each hand's final gross return, served so the receipt adds nothing (B2).
    for hand in hands {
        assert_eq!(
            hand["returns"].as_i64(),
            Some(
                hand["base_gross"].as_i64().unwrap_or_default()
                    + hand["boost"].as_i64().unwrap_or_default()
            )
        );
    }
    let returned: i64 = hands
        .iter()
        .map(|hand| hand["returns"].as_i64().unwrap_or(i64::MIN / 4))
        .sum::<i64>()
        + outcome["insurance"]["gross"].as_i64().unwrap_or_default();
    assert_eq!(returned, receipt.gross_cents, "{}", receipt.fixture_id);
}

#[test]
fn five_retained_receipts_use_the_actual_module_projection() {
    for source in [
        include_str!("../../../../../games/lightning-blackjack/fixtures/ordinary-main-win-carry6-001.json"),
        include_str!("../../../../../games/lightning-blackjack/fixtures/ordinary-carried-two-win-001.json"),
        include_str!("../../../../../games/lightning-blackjack/fixtures/ordinary-carried-five-loss-001.json"),
        include_str!("../../../../../games/lightning-blackjack/fixtures/ordinary-above-limit-mixed-loss-001.json"),
        include_str!("../../../../../games/lightning-blackjack/fixtures/ordinary-earned-two-mixed-loss-journey-001.json"),
    ] {
        let receipt: CaptureFixture = must(serde_json::from_str(source));
        for preceding in &receipt.preceding_rounds { replay(preceding); }
        replay(&receipt);
    }
}

#[test]
fn frozen_unpublished_offer_is_redacted_from_wrapper_debug() {
    let mut debug = None;
    for seed in 0..64 {
        let mut wrapper = LeydenTable::new(seed);
        wrapper.table.balance = 100_000;
        must(wrapper.table.place(0, Bet::Main, 100));
        wrapper.lightning.pending_fee = 100;
        let pending = wrapper.lightning.pending_offer();
        wrapper.lightning.freeze(&wrapper.table, pending);
        let actual = format!("{wrapper:?}");
        if let Some(expected) = &debug {
            assert_eq!(&actual, expected);
        }
        debug = Some(actual);
    }
}

#[test]
fn published_walk_uses_native_categories_and_advice_only_while_deciding() {
    let (mut table, mut lightning) = book::configured(7);
    table.balance = 100_000;
    must(
        table.replay_cards(
            ["2C", "6C", "5C", "TC", "4C", "KC"]
                .into_iter()
                .map(|text| must(craps_terminal::blackjack::rules::Card::parse(text)))
                .collect(),
        ),
    );
    must(table.place(0, Bet::Main, 100));
    lightning.pending_fee = 100;
    let pending = lightning.pending_offer();
    lightning.freeze(&table, pending);
    lightning.publish_offer();
    let round = Round {
        book: BookId(1),
        revision: 0,
        peek_no_natural: false,
        peek_natural: false,
        main: 100,
        fee: 100,
        boost: lightning.boost(),
        cadence: super::cadence::NORMAL,
    };
    must(table.deal());
    must(table.reveal_opening());
    assert_eq!(table.phase, Phase::Player);
    assert_eq!(lightning.quotes, lightning.round_offer);
    let state = round::game_state(&table, &lightning, &round, true, Value::Null);
    assert!(state.get("advice").is_some());
    let walk = state["hands"][0]["walk"]
        .as_array()
        .unwrap_or_else(|| unreachable!("walk"));
    for entry in walk {
        let cards =
            usize::try_from(entry["cards"].as_u64().unwrap_or_default()).unwrap_or_default();
        assert_eq!(
            entry["total"],
            score(&table.seats[0].hands[0].cards[..cards]).0
        );
        assert_eq!(entry["jar"], json!(round::jar(&table, 0, cards)));
        // LJ-07: the walk prints each prefix as the hand's badge does (soft totals as
        // "7 / 17") and says when it is bust, so the browser derives neither.
        let prefix = &table.seats[0].hands[0].cards[..cards];
        assert_eq!(entry["printed"], round::printed(prefix));
        assert_eq!(entry["bust"], score(prefix).0 > 21);
    }
    must(table.decide(Decision::Stand));
    must(table.complete_dealer());
    let state = round::game_state(&table, &lightning, &round, false, Value::Null);
    assert!(state.get("advice").is_none());
    must(table.settle());
    assert!(
        round::game_state(&table, &lightning, &round, false, Value::Null)
            .get("advice")
            .is_none()
    );
}
