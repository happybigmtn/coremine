//! LJ-15: the kept charge is the account's (ADR 0002). Two sessions of one account, each
//! with its own table, play on a development ledger whose clock the test moves (G3). A
//! charge that leaves is reported at the next request with the truth (G2): `expired` only
//! when the economy forfeited it at a daily close, `spent_elsewhere` when the other session's
//! Main redeemed it; a DEAL whose charge changed is refused `carry_changed` with its book
//! kept (Q58); a hand of the other session's still open is `round_elsewhere` (Q57, G13); a
//! won hand whose payout is owed shows `carry_on_payable` and no charge until the ledger
//! books it (G14). Refusals write nothing (Q67).
mod lightning_blackjack_support;

use craps_terminal::economy::journal::events::EconomicEvent;
use edge_table_server::protocol::Rate;
use edge_table_server::server::Command;
use lightning_blackjack_support::{
    deal, game, ledger_carry, noon_of, ok, pair, place, seed_where, stand_out, twin, twin_deal,
    twin_earned, twin_stand, Pair, DAY, GAME,
};
use serde_json::{json, Value};

/// A seed whose first hand of a 1.00 Main waits for a decision and wins by standing.
fn winning_seed() -> [u8; 32] {
    seed_where(0x15, |seed| {
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, 100);
        let waits = matches!(
            table.phase,
            craps_terminal::blackjack::rules::Phase::Player
                | craps_terminal::blackjack::rules::Phase::Insurance
        );
        twin_stand(&mut table);
        waits && twin_earned(&table, &lightning).is_some()
    })
}

/// The human session's first hand: a 1.00 Main that wins and keeps its charge.
fn earn(pair: &mut Pair) -> Value {
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert!(dealt["ok"].is_object(), "{dealt}");
    let last = stand_out(&mut pair.human, dealt, "earn");
    assert!(
        game(&last)["carry"].is_object(),
        "the win keeps its charge: {last}"
    );
    last
}

/// The next request of a session that has not acted since: an edit that changes nothing.
fn touch(server: &mut edge_table_server::server::TableServer) -> Value {
    ok(server, Command::SelectChip { value: 100 })
}

fn forfeits(pair: &Pair) -> usize {
    pair.journal
        .envelopes()
        .iter()
        .filter(|envelope| matches!(envelope.event, EconomicEvent::CarryForfeited(_)))
        .count()
}

#[test]
fn seven_closes_give_both_sessions_the_same_expired_notice() {
    let mut pair = pair(winning_seed());
    let earned = earn(&mut pair);
    let held = ledger_carry(&pair.wallet);
    assert_eq!(game(&earned)["carry"], held);
    assert_eq!(held["closes_left"], 7, "{held}");
    let seen = touch(&mut pair.agent);
    assert_eq!(
        game(&seen)["carry"],
        held,
        "the other session's table shows the account's charge"
    );
    assert!(game(&seen).get("notice").is_none(), "{seen}");

    // Six closes later the charge is on its last day, in both sessions.
    noon_of(&pair.clock, 7);
    for server in [&mut pair.human, &mut pair.agent] {
        let read = touch(server);
        assert_eq!(game(&read)["carry"]["closes_left"], 1, "{read}");
        assert!(game(&read).get("notice").is_none(), "{read}");
    }

    // The seventh close forfeits it; each session is told at its next request.
    noon_of(&pair.clock, 8);
    let mut notices = Vec::new();
    for server in [&mut pair.human, &mut pair.agent] {
        let read = touch(server);
        assert!(game(&read)["carry"].is_null(), "{read}");
        notices.push(game(&read)["notice"].clone());
    }
    assert_eq!(notices[0], json!({"kind": "expired"}));
    assert_eq!(notices[0], notices[1], "the same notice in both sessions");
    assert!(pair.wallet.open_carry().is_none());
    assert_eq!(forfeits(&pair), 1);

    // It is told once.
    let again = touch(&mut pair.human);
    assert!(game(&again).get("notice").is_none(), "{again}");
}

#[test]
fn a_charge_the_other_sessions_main_redeems_is_told_spent_elsewhere_there_only() {
    let mut pair = pair(winning_seed());
    earn(&mut pair);
    let held = ledger_carry(&pair.wallet);
    assert_eq!(game(&touch(&mut pair.agent))["carry"], held);

    // The agent's Main redeems the account's charge; its hand waits for a decision.
    place(&mut pair.agent, 100, 1);
    let dealt = deal(&mut pair.agent);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    assert!(pair.wallet.open_carry().is_none(), "redeemed at acceptance");

    let told = touch(&mut pair.human);
    assert!(game(&told)["carry"].is_null(), "{told}");
    assert_eq!(game(&told)["notice"], json!({"kind": "spent_elsewhere"}));
    assert_eq!(forfeits(&pair), 0);

    // The session that spent it is told nothing about its own Main.
    let last = stand_out(&mut pair.agent, dealt, "spend");
    assert_eq!(last["state"]["phase"], "open", "{last}");
    assert!(game(&last).get("notice").is_none(), "{last}");
    assert_eq!(game(&last)["carry"], ledger_carry(&pair.wallet));
}

/// The quote of the book on the human session's felt.
fn quote_id(server: &mut edge_table_server::server::TableServer) -> String {
    let quoted = ok(server, Command::Quote);
    quoted["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("a quote id: {quoted}"))
        .to_owned()
}

#[test]
fn a_deal_whose_charge_changed_since_its_quote_is_refused_carry_changed_and_keeps_its_book() {
    let mut pair = pair(winning_seed());
    earn(&mut pair);
    let first = ledger_carry(&pair.wallet);
    place(&mut pair.human, 100, 1);
    let seen = quote_id(&mut pair.human);

    // The agent's 2.00 Main redeems the charge the human's quote names, wins, and keeps a
    // charge of its own, covering 2.00.
    touch(&mut pair.agent);
    place(&mut pair.agent, 100, 2);
    let dealt = deal(&mut pair.agent);
    let spent = stand_out(&mut pair.agent, dealt, "spend");
    let now = ledger_carry(&pair.wallet);
    assert_eq!(game(&spent)["carry"], now);
    assert_eq!(now["limit"], 200, "{now}");
    assert_ne!(now, first);

    let envelopes = pair.journal.envelopes().len();
    let carry = pair.wallet.open_carry();
    let refused = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit {
            quote_id: Some(seen),
        },
        "carry_changed",
    );
    assert_eq!(
        refused["refused"]["reason"],
        "Your kept charge changed; DEAL again to quote the new book"
    );
    assert_eq!(pair.journal.envelopes().len(), envelopes, "nothing written");
    assert_eq!(pair.wallet.open_carry(), carry);
    // The book stays on the felt under the cover the ledger holds now; bets reopen.
    assert_eq!(refused["state"]["phase"], "open", "{refused}");
    assert_eq!(refused["state"]["book"], json!({"hand-1.main": 100}));
    assert_eq!(refused["state"]["total_bet"], 100);
    let betting = &game(&refused)["betting"];
    assert_eq!(
        (&betting["main"], &betting["cover"], &betting["qualified"]),
        (&json!(100), &json!(200), &json!(100)),
        "{refused}"
    );
    assert_eq!(game(&refused)["carry"], now, "{refused}");
    assert_eq!(game(&refused)["notice"], json!({"kind": "spent_elsewhere"}));

    // DEAL again quotes the book shown, and redeems the new charge.
    let redeemed = deal(&mut pair.human);
    assert!(redeemed["ok"].is_object(), "{redeemed}");
    let consumed = lightning_blackjack_support::events(&redeemed, "game_state")[0]["state"]
        ["consumed"]
        .clone();
    assert_eq!(consumed["multiplier"], now["multiplier"], "{redeemed}");
    assert_eq!(consumed["limit"], 200, "{redeemed}");
}

#[test]
fn a_deal_while_the_other_session_plays_its_hand_is_round_elsewhere_and_writes_nothing() {
    let mut pair = pair(winning_seed());
    place(&mut pair.agent, 100, 1);
    let dealt = deal(&mut pair.agent);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");

    place(&mut pair.human, 100, 1);
    let envelopes = pair.journal.envelopes().len();
    // A DEAL, a quote and a DEAL on a quote are refused alike while the agent's hand is open.
    for command in [
        Command::Commit { quote_id: None },
        Command::Quote,
        Command::Commit {
            quote_id: Some("0".repeat(64)),
        },
    ] {
        let refused =
            lightning_blackjack_support::refused(&mut pair.human, command, "round_elsewhere");
        assert_eq!(
            refused["refused"]["reason"],
            "Your other session is playing a hand at Leyden Twenty-One"
        );
        assert_eq!(refused["state"]["phase"], "open", "{refused}");
        assert_eq!(refused["state"]["book"], json!({"hand-1.main": 100}));
    }
    assert_eq!(pair.journal.envelopes().len(), envelopes, "nothing written");

    // Once the agent's hand is over, its win's charge is shown before the DEAL redeems it.
    stand_out(&mut pair.agent, dealt, "other");
    let changed = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit { quote_id: None },
        "carry_changed",
    );
    assert_eq!(game(&changed)["carry"], ledger_carry(&pair.wallet));
    assert!(game(&changed).get("notice").is_none(), "{changed}");
    let played = deal(&mut pair.human);
    assert!(played["ok"].is_object(), "{played}");
}

#[test]
fn a_won_hand_whose_payout_is_owed_shows_carry_on_payable_and_no_charge_until_the_ledger_books_it()
{
    let mut pair = pair(winning_seed());
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    // The economy cannot settle while its clock is behind its last close (as the terminal's
    // `a_payable_books_its_earned_carry_when_space_settles_it` trips it).
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    assert!(
        lightning_blackjack_support::events(&owed, "settled").is_empty(),
        "owed, not settled: {owed}"
    );
    let won = lightning_blackjack_support::earned(&owed);
    assert!(
        won.is_object(),
        "the outcome keeps the charge it earned: {owed}"
    );
    let awaiting =
        json!({"kind": "carry_on_payable", "multiplier": won["multiplier"], "limit": 100});
    assert!(pair.wallet.open_carry().is_none());
    assert!(game(&owed)["carry"].is_null(), "{owed}");
    assert_eq!(game(&owed)["notice"], awaiting, "{owed}");

    // Until the ledger settles it, the charge stays dark and a DEAL is refused.
    let still = touch(&mut pair.human);
    assert!(game(&still)["carry"].is_null(), "{still}");
    assert_eq!(game(&still)["notice"], awaiting);
    place(&mut pair.human, 100, 1);
    let refused = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit { quote_id: None },
        "payable_owed",
    );
    assert_eq!(
        refused["refused"]["reason"],
        "Your last hand's payout is not settled yet; DEAL again once it is"
    );
    assert_eq!(refused["state"]["book"], json!({"hand-1.main": 100}));

    // The clock recovers: the next request settles the payout, which books the charge.
    let book = last_accepted_book(&pair);
    let before = pair.wallet.available().0;
    pair.clock.set(at);
    let booked = touch(&mut pair.human);
    assert_eq!(
        game(&booked)["carry"],
        ledger_carry(&pair.wallet),
        "{booked}"
    );
    assert_eq!(game(&booked)["carry"]["multiplier"], won["multiplier"]);
    assert!(game(&booked).get("notice").is_none(), "{booked}");
    // LJ-23 (Codex 518956ab B1): the recovered payout reaches the wallet, the table's money and
    // the public stream once, and the staged Main stays on the felt.
    assert!(pair.wallet.available().0 > before, "the payout is paid");
    assert_recovered(&pair, &booked, book, 100);
    let redeemed = deal(&mut pair.human);
    assert!(redeemed["ok"].is_object(), "{redeemed}");
    assert!(
        public_settlements(&redeemed, book).is_empty(),
        "published once: {redeemed}"
    );
    assert_eq!(
        lightning_blackjack_support::events(&redeemed, "game_state")[0]["state"]["consumed"]
            ["multiplier"],
        won["multiplier"]
    );
}

/// The public `settled` events of `reply` that settle ledger book `book`.
fn public_settlements(reply: &Value, book: u64) -> Vec<Value> {
    lightning_blackjack_support::events(reply, "settled")
        .into_iter()
        .filter(|event| event["book_id"].as_str().and_then(|id| id.parse().ok()) == Some(book))
        .cloned()
        .collect()
}

/// After the reply that recovered `book`'s owed payout: one public settlement of it, then the
/// wallet's balance on the felt (less the staged `main` and its fee), the chip rail priced on
/// that balance, and the staged Main kept.
fn assert_recovered(pair: &Pair, reply: &Value, book: u64, main: i64) {
    assert_eq!(public_settlements(reply, book).len(), 1, "{reply}");
    let cost = game(reply)["betting"]["cost"]
        .as_i64()
        .unwrap_or_else(|| unreachable!("a cost: {reply}"));
    assert_eq!(game(reply)["betting"]["main"], main, "{reply}");
    let balance = pair.wallet.available().0 - cost;
    assert_eq!(
        reply["state"]["balance"], balance,
        "public balance: {reply}"
    );
    assert_eq!(
        reply["state"]["book"],
        if main == 0 {
            json!({})
        } else {
            json!({ "hand-1.main": main })
        },
        "{reply}"
    );
    for chip in game(reply)["chips"].as_array().into_iter().flatten() {
        let value = chip["value"].as_i64().unwrap_or_default();
        let fits =
            value + edge_table_server::games::lightning_blackjack::book::fee_of(value) <= balance;
        assert_eq!(
            chip["affordable"], fits,
            "chip {value} on {balance}: {reply}"
        );
    }
}

/// The `Settled` envelopes the economy journal holds for `book`.
fn settlements_of(pair: &Pair, book: u64) -> usize {
    pair.journal
        .envelopes()
        .iter()
        .filter(|envelope| {
            matches!(&envelope.event, EconomicEvent::Settled(settled) if settled.book.0 == book)
        })
        .count()
}

/// The book the human session's last accepted Main opened.
fn last_accepted_book(pair: &Pair) -> u64 {
    pair.journal
        .envelopes()
        .iter()
        .rev()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Accepted(accepted) => Some(accepted.book.0),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("an accepted book"))
}

#[test]
fn a_payable_owed_across_a_reopened_table_settles_once_and_is_never_round_elsewhere() {
    let mut pair = pair(winning_seed());
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let book = last_accepted_book(&pair);
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    let won = lightning_blackjack_support::earned(&owed);
    assert!(won.is_object(), "{owed}");
    let awaiting =
        json!({"kind": "carry_on_payable", "multiplier": won["multiplier"], "limit": 100});
    assert_eq!(settlements_of(&pair, book), 0, "owed, not settled");

    // While the ledger cannot settle, no table can be opened (the shared core refuses it
    // `backend_error`), so this table stays and refuses `payable_owed`, never naming another
    // session that does not exist.
    lightning_blackjack_support::refused(
        &mut pair.human,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
        "backend_error",
    );
    place(&mut pair.human, 100, 1);
    let quoted =
        lightning_blackjack_support::refused(&mut pair.human, Command::Quote, "payable_owed");
    assert_eq!(game(&quoted)["notice"], awaiting, "{quoted}");
    lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit { quote_id: None },
        "payable_owed",
    );
    assert_eq!(settlements_of(&pair, book), 0);

    // The clock recovers; the player leaves the table before any request here and comes
    // back: the reopened table settles the owed payout exactly once, shows the charge it
    // booked, quotes and deals a Main that redeems it.
    pair.clock.set(at);
    ok(
        &mut pair.human,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    let back = ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
    assert_eq!(
        settlements_of(&pair, book),
        1,
        "the owed payout settles once"
    );
    assert_eq!(game(&back)["carry"], ledger_carry(&pair.wallet), "{back}");
    assert_eq!(
        game(&back)["carry"]["multiplier"],
        won["multiplier"],
        "{back}"
    );
    assert!(game(&back).get("notice").is_none(), "{back}");
    // LJ-23 (Codex 518956ab B1): the reopened table spends the wallet's balance after the
    // payout, and its first reply publishes the settlement and that balance, once.
    let spendable = pair.wallet.available().0;
    for chip in game(&back)["chips"].as_array().into_iter().flatten() {
        let value = chip["value"].as_i64().unwrap_or_default();
        let fits = 2 * value <= spendable;
        assert_eq!(
            chip["affordable"], fits,
            "chip {value} on {spendable}: {back}"
        );
    }
    assert!(public_settlements(&back, book).is_empty(), "{back}");
    let selected = ok(&mut pair.human, Command::SelectChip { value: 100 });
    assert_recovered(&pair, &selected, book, 0);
    let placed = ok(
        &mut pair.human,
        Command::Place {
            target: "hand-1.main".into(),
            chips: 1,
        },
    );
    let chosen = pair.human.snapshot().clone();
    assert_eq!(chosen.balance, spendable - 200, "{chosen:?}");
    let quoted = ok(&mut pair.human, Command::Quote);
    let redeemed = deal(&mut pair.human);
    assert!(redeemed["ok"].is_object(), "{redeemed}");
    let published: usize = [&selected, &placed, &quoted, &redeemed]
        .iter()
        .map(|reply| public_settlements(reply, book).len())
        .sum();
    assert_eq!(published, 1, "the recovered settlement is public once");
    assert_eq!(
        lightning_blackjack_support::events(&redeemed, "game_state")[0]["state"]["consumed"]
            ["multiplier"],
        won["multiplier"]
    );
    touch(&mut pair.agent);
    assert_eq!(settlements_of(&pair, book), 1, "and never again");
}

/// A hand whose win's payout is owed while the ledger's clock is behind, with the next Main
/// staged and refused `payable_owed`; the clock then recovers. Returns the owed book, the
/// charge the win earned, the wallet's balance before the recovery and the quote seen of the
/// first hand's book (the same 1.00 Main, then under no charge).
fn owed_then_recovered(pair: &mut Pair) -> (u64, Value, i64, String) {
    place(&mut pair.human, 100, 1);
    let seen = quote_id(&mut pair.human);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let book = last_accepted_book(pair);
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    let won = lightning_blackjack_support::earned(&owed);
    assert!(won.is_object(), "{owed}");
    place(&mut pair.human, 100, 1);
    lightning_blackjack_support::refused(&mut pair.human, Command::Quote, "payable_owed");
    let before = pair.wallet.available().0;
    pair.clock.set(at);
    (book, won, before, seen)
}

/// LJ-23 (Codex 518956ab B3), as LJ-24 refines it (Codex 4272183c B1): the first request
/// after the clock recovers is a quote, with no edit before it: the payout settles, and the
/// quote prices the Main as the player was last shown it. A DEAL on that quote is refused
/// `carry_changed` with the charge the payout booked (the Quote reply publishes no state:
/// seam request R12); DEAL again deals, redeeming it, and the settlement is public once.
#[test]
fn a_quote_is_the_first_request_after_the_clock_recovers_and_its_deal_shows_the_charge_first() {
    let mut pair = pair(winning_seed());
    let (book, won, before, _) = owed_then_recovered(&mut pair);
    let quoted = ok(&mut pair.human, Command::Quote);
    assert_eq!(settlements_of(&pair, book), 1, "settled by the quote");
    assert!(pair.wallet.available().0 > before, "the payout is paid");
    assert_eq!(ledger_carry(&pair.wallet)["multiplier"], won["multiplier"]);
    let quote_id = quoted["ok"]["quote"]["quote_id"]
        .as_str()
        .unwrap_or_else(|| unreachable!("a quote id: {quoted}"))
        .to_owned();
    let changed = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit {
            quote_id: Some(quote_id),
        },
        "carry_changed",
    );
    assert_eq!(
        game(&changed)["carry"],
        ledger_carry(&pair.wallet),
        "{changed}"
    );
    let redeemed = deal(&mut pair.human);
    assert!(redeemed["ok"].is_object(), "{redeemed}");
    assert_eq!(
        lightning_blackjack_support::events(&redeemed, "game_state")[0]["state"]["consumed"]
            ["multiplier"],
        won["multiplier"],
        "{redeemed}"
    );
    let published: usize = [&quoted, &changed, &redeemed]
        .iter()
        .map(|reply| public_settlements(reply, book).len())
        .sum();
    assert_eq!(published, 1, "the recovered settlement is public once");
    assert_eq!(settlements_of(&pair, book), 1, "and settled once");
}

/// Retry and replay (S4, Codex `codex-6e55d5b9` B2): a decision sent while no hand waits is
/// refused `no_round`; the same request sent again while still no hand waits replays that
/// refusal, and once a hand waits it is refused `request_conflict` (S4 follow-up 12902fe25:
/// the answer is keyed to no round) and never becomes a decision of the later hand.
#[test]
fn a_decision_refused_no_round_never_becomes_a_decision_of_a_later_hand() {
    let seed = winning_seed();
    // A rehearsal on the same seed learns the first decision's offer and revision.
    let mut rehearsal = pair(seed);
    place(&mut rehearsal.human, 100, 1);
    let dealt = deal(&mut rehearsal.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let snapshot = rehearsal.human.snapshot().clone();
    let insurance = snapshot
        .offers
        .iter()
        .any(|offer| offer.action == "no_insurance");
    let action = if insurance { "no_insurance" } else { "stand" };
    let offer = snapshot
        .offers
        .iter()
        .find(|offer| offer.action == action)
        .unwrap_or_else(|| unreachable!("{action} is offered"))
        .clone();
    let early = || {
        Command::Decide(edge_table_server::decide::DecideArgs {
            action: action.into(),
            target: offer.target.clone(),
            intent: snapshot.intent.unwrap_or_default(),
            revision: snapshot.offers_revision.unwrap_or_default(),
            request: lightning_blackjack_support::must(
                edge_table_server::decide::RequestId::parse("early-1"),
            ),
        })
    };

    let mut pair = pair(seed);
    let first = lightning_blackjack_support::refused(&mut pair.human, early(), "no_round");
    let replayed = lightning_blackjack_support::refused(&mut pair.human, early(), "no_round");
    assert_eq!(replayed["refused"], first["refused"], "{replayed}");
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let before = pair.human.snapshot().clone();
    let accepted_before = pair.journal.envelopes().len();
    let retry = lightning_blackjack_support::refused(&mut pair.human, early(), "request_conflict");
    assert!(
        lightning_blackjack_support::events(&retry, "decided").is_empty(),
        "{retry}"
    );
    assert_eq!(
        pair.journal.envelopes().len(),
        accepted_before,
        "nothing journaled"
    );
    assert_eq!(
        *pair.human.snapshot(),
        before,
        "the waiting hand is untouched"
    );
}

/// A ledger holding a kept charge whose multiplier the economy's model does not offer (a model
/// change between sessions, F24), and answering for the development economy's real model.
struct Unpriceable(craps_terminal::economy::adapter::Wallet);

impl edge_table_server::games::lightning_blackjack::carry::CarryLedger for Unpriceable {
    fn open_carry(&self) -> Option<(craps_terminal::economy::journal::exposure::OpenCarry, u32)> {
        use craps_terminal::economy::{quote::types::Carry, units};
        Some((
            craps_terminal::economy::journal::exposure::OpenCarry {
                book: units::BookId(9),
                account: self.0.account(),
                carry: Carry {
                    multiplier: units::CarryMultiplier(7),
                    limit: units::Cents(100),
                },
                payable: units::Cents(100),
                exposure: units::Cents(1_400),
                forfeit_at: units::Epoch(9),
            },
            4,
        ))
    }

    fn prices(&self, multiplier: u8) -> bool {
        self.0.prices(multiplier)
    }
}

#[test]
fn a_kept_charge_the_economy_cannot_price_makes_the_table_unavailable_and_is_kept() {
    use edge_table_server::{
        backend::LedgerBackend,
        game::{GameCommand, GameModule, OpenContext},
        games::lightning_blackjack::{carry::CarryLedger, module::LeydenTable},
    };
    let (ledger, _clock) = lightning_blackjack_support::ledger([0x24; 32]);
    let wallet = ledger
        .seat(edge_table_server::backend::local::DEVELOPMENT)
        .unwrap_or_else(|| unreachable!("the development seat"))
        .wallet()
        .clone();
    assert!(
        !wallet.prices(7) && wallet.prices(8),
        "the model offers 8, never 7"
    );
    let mut table = LeydenTable::with_ledger(1, Box::new(Unpriceable(wallet)));
    table.open(OpenContext {
        spendable: 10_000,
        backend: "local".into(),
        unit: ledger.currency(),
        seat: None,
    });
    let placed = table.command(&GameCommand::Place {
        target: lightning_blackjack_support::MAIN.into(),
        chips: 1,
    });
    assert!(placed.is_ok(), "{placed:?}");
    let refused = table
        .quote_request()
        .err()
        .unwrap_or_else(|| unreachable!("a quote of a Main redeeming it is refused"));
    assert_eq!(refused.rule, "table_unavailable");
    assert_eq!(
        refused.reason,
        "Your kept charge needs a newer table; contact support"
    );
    let target = table.target_quote(lightning_blackjack_support::MAIN);
    assert_eq!(
        target.map(|_| ()).map_err(|refusal| refusal.rule),
        Err("table_unavailable".to_owned())
    );
    // The table neither drops nor rewrites the charge: it shows what the ledger holds.
    let state = table.game_state();
    assert_eq!(state["carry"]["multiplier"], 7, "{state}");
    assert_eq!(state["carry"]["limit"], 100, "{state}");
}

/// The redemptions of `carry` (its multiplier and limit) among the economy's acceptances.
fn redemptions(pair: &Pair, carry: &Value) -> usize {
    pair.journal
        .envelopes()
        .iter()
        .filter(|envelope| match &envelope.event {
            EconomicEvent::Accepted(accepted) => {
                accepted
                    .quote
                    .terms
                    .redeemed_carry()
                    .is_some_and(|redeemed| {
                        json!({"multiplier": redeemed.multiplier.0, "limit": redeemed.limit.0})
                            == json!({"multiplier": carry["multiplier"], "limit": carry["limit"]})
                    })
            }
            _ => false,
        })
        .count()
}

#[test]
fn a_rebet_after_the_other_session_changed_the_charge_is_split_by_the_new_cover_and_each_charge_is_redeemed_once(
) {
    use edge_table_server::transcript::canonical_journal;
    let seed = winning_seed();
    let mut pair = pair(seed);
    let setup = (pair.human.transcript().len(), pair.agent.transcript().len());

    // The human's book of a 2.00 chip and a 1.00 chip is accepted, wins and keeps a charge
    // covering 3.00.
    place(&mut pair.human, 200, 1);
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    let first = stand_out(&mut pair.human, dealt, "first");
    let kept = game(&first)["carry"].clone();
    assert_eq!(kept["limit"], 300, "{first}");
    let human_first = pair.human.transcript().len();

    // The agent's 1.00 Main redeems it and wins (its table deals the same first hand): the
    // account now holds a charge covering 1.00.
    touch(&mut pair.agent);
    place(&mut pair.agent, 100, 1);
    let dealt = deal(&mut pair.agent);
    let redeemed =
        lightning_blackjack_support::events(&dealt, "game_state")[0]["state"]["consumed"].clone();
    assert_eq!(
        redeemed,
        json!({"multiplier": kept["multiplier"], "limit": 300, "qualified": 100, "ordinary": 0})
    );
    stand_out(&mut pair.agent, dealt, "other");
    let changed = ledger_carry(&pair.wallet);
    assert_eq!(changed["limit"], 100, "{changed}");

    // Rebet repeats the human's chips, split by the cover the ledger holds now.
    let rebet = ok(&mut pair.human, Command::Rebet);
    assert_eq!(game(&rebet)["carry"], changed, "{rebet}");
    assert_eq!(game(&rebet)["notice"], json!({"kind": "spent_elsewhere"}));
    assert_eq!(
        game(&rebet)["betting"],
        json!({
            "main": 300,
            "fee": 300,
            "cost": 600,
            "qualified": 100,
            "ordinary": 200,
            "cover": 100,
            "unused": 0,
            "spot": [{"value": 200, "covered": 100}, {"value": 100, "covered": 0}],
        }),
        "{rebet}"
    );
    assert_eq!(rebet["state"]["total_bet"], 300);

    // Its DEAL redeems the new charge, on exactly the covered part shown.
    let dealt = deal(&mut pair.human);
    assert_eq!(
        lightning_blackjack_support::events(&dealt, "game_state")[0]["state"]["consumed"],
        json!({"multiplier": changed["multiplier"], "limit": 100, "qualified": 100, "ordinary": 200}),
        "{dealt}"
    );
    stand_out(&mut pair.human, dealt, "second");

    // Two tables, one account: each charge was redeemed by exactly one Main.
    assert_eq!(redemptions(&pair, &kept), 1);
    assert_eq!(redemptions(&pair, &changed), 1);

    // Replayed in the same order on a fresh pair, the commands rebuild the same journal and
    // each session's canonical journal.
    let mut again = lightning_blackjack_support::unopened_pair(seed);
    let human = pair.human.transcript().to_vec();
    let agent = pair.agent.transcript().to_vec();
    let order = [
        (true, 0..setup.0),
        (false, 0..setup.1),
        (true, setup.0..human_first),
        (false, setup.1..agent.len()),
        (true, human_first..human.len()),
    ];
    for (is_human, range) in order {
        let (records, server) = if is_human {
            (&human[range], &mut again.human)
        } else {
            (&agent[range], &mut again.agent)
        };
        for record in records {
            again
                .clock
                .set(craps_terminal::economy::clock::UnixTime(record.time));
            server.execute(&record.caller, record.command.clone());
        }
    }
    assert_eq!(again.journal.envelopes(), pair.journal.envelopes());
    assert_eq!(
        canonical_journal(again.human.transcript()),
        canonical_journal(&human)
    );
    assert_eq!(
        canonical_journal(again.agent.transcript()),
        canonical_journal(&agent)
    );
}

/// The `Accepted` envelopes the economy journal holds.
fn acceptances(pair: &Pair) -> usize {
    pair.journal
        .envelopes()
        .iter()
        .filter(|envelope| matches!(envelope.event, EconomicEvent::Accepted(_)))
        .count()
}

/// LJ-24 (Codex 4272183c B1, 265adc78 B1): the first request after the clock recovers is a
/// DEAL, plain or on a quote seen before the recovery. The shared core's recovery books the
/// charge the owed payout earned before the table commits, but the player has not been shown
/// it: the DEAL is refused `carry_changed` with the recovered charge's betting state, only the
/// original settlement is journaled, and the next DEAL deals under the charge now shown.
#[test]
fn a_restored_clock_deal_never_redeems_a_charge_the_player_was_not_shown() {
    for seen_quote in [false, true] {
        let mut pair = pair(winning_seed());
        let (book, won, _, seen) = owed_then_recovered(&mut pair);
        let accepted = acceptances(&pair);
        let refused = lightning_blackjack_support::refused(
            &mut pair.human,
            Command::Commit {
                quote_id: seen_quote.then_some(seen),
            },
            "carry_changed",
        );
        assert_eq!(
            settlements_of(&pair, book),
            1,
            "the original settlement only"
        );
        assert_eq!(acceptances(&pair), accepted, "no book accepted: {refused}");
        assert_eq!(
            game(&refused)["carry"],
            ledger_carry(&pair.wallet),
            "{refused}"
        );
        assert_eq!(game(&refused)["carry"]["multiplier"], won["multiplier"]);
        assert_eq!(refused["state"]["book"], json!({"hand-1.main": 100}));
        assert_eq!(refused["state"]["phase"], "open", "{refused}");
        let redeemed = deal(&mut pair.human);
        assert!(redeemed["ok"].is_object(), "{redeemed}");
        assert_eq!(
            lightning_blackjack_support::events(&redeemed, "game_state")[0]["state"]["consumed"]
                ["multiplier"],
            won["multiplier"],
            "{redeemed}"
        );
        let published: usize = [&refused, &redeemed]
            .iter()
            .map(|reply| public_settlements(reply, book).len())
            .sum();
        assert_eq!(published, 1, "the recovered settlement is public once");
        assert_eq!(settlements_of(&pair, book), 1, "and settled once");
    }
}

/// The `settled` and `credited` events of `reply` under the owed hand's intent 1.
fn recovered_receipts(reply: &Value) -> usize {
    ["settled", "credited"]
        .iter()
        .flat_map(|kind| lightning_blackjack_support::events(reply, kind))
        .filter(|event| event["intent"] == 1)
        .count()
}

/// LJ-24 (Codex def2bade B1, the slot's half), as LJ-31 states it (Codex 027a085c B2): a
/// Quote is the first request after the clock recovers, and settles the owed payout through
/// the seat. The Quote reply itself publishes nothing (seam request R12); the next reply, when
/// it is an accepted edit or an account movement (the requests that reach this table with
/// write access), publishes the settlement once, with the staged Main priced on the wallet's
/// balance now (wallet − Main − fee). Reads and refused edits are
/// [`first_reply_after_a_recovering_quote`]'s cases.
#[test]
fn the_reply_after_a_recovering_quote_publishes_the_settlement_once_on_current_funds() {
    let nexts = [
        Command::SelectChip { value: 100 },
        Command::Deposit { amount: 1_000 },
    ];
    for next in nexts {
        let label = format!("{next:?}");
        let mut pair = pair(winning_seed());
        let (book, _, _, _) = owed_then_recovered(&mut pair);
        let quoted = ok(&mut pair.human, Command::Quote);
        assert_eq!(settlements_of(&pair, book), 1, "settled by the quote");
        assert_eq!(recovered_receipts(&quoted), 0, "R12: {quoted}");
        let first = ok(&mut pair.human, next);
        assert_eq!(recovered_receipts(&first), 2, "{label}: {first}");
        assert_recovered(&pair, &first, book, 100);
        let later = ok(&mut pair.human, Command::SelectChip { value: 100 });
        assert_eq!(recovered_receipts(&later), 0, "{label}: no repeat: {later}");
        assert_recovered_balance(&pair, &later, 100);
    }
}

/// A refused edit: a target this table does not have.
fn refused_edit() -> Command {
    Command::Remove {
        target: "hand-2.main".into(),
    }
}

/// LJ-31 (Codex 027a085c B2): after a recovering Quote, `next` is the very first request. Its
/// own reply publishes the recovered settlement once, on the wallet's balance less the staged
/// Main and fee. No substitute reply is asserted on.
fn first_reply_after_a_recovering_quote(next: Command) {
    let label = format!("{next:?}");
    let mut pair = pair(winning_seed());
    let (book, _, _, _) = owed_then_recovered(&mut pair);
    let quoted = ok(&mut pair.human, Command::Quote);
    assert_eq!(settlements_of(&pair, book), 1, "settled by the quote");
    let first = lightning_blackjack_support::reply(&mut pair.human, next);
    assert_eq!(recovered_receipts(&first), 2, "{label}: {first}");
    assert_recovered(&pair, &first, book, 100);
    let published: usize = [&quoted, &first]
        .iter()
        .map(|reply| public_settlements(reply, book).len())
        .sum();
    assert_eq!(published, 1, "{label}: public once");
}

#[test]
#[ignore = "pending: seam request R25 (S2, miner-05): Account dispatches without any table hook"]
fn the_first_account_read_after_a_recovering_quote_publishes_its_settlement() {
    first_reply_after_a_recovering_quote(Command::Account);
}

#[test]
#[ignore = "pending: seam request R25 (S2, miner-05): State dispatches without any table hook"]
fn the_first_state_read_after_a_recovering_quote_publishes_its_settlement() {
    first_reply_after_a_recovering_quote(Command::State);
}

#[test]
#[ignore = "pending: seam request R25 (S2, miner-05): Events dispatches without any table hook"]
fn the_first_events_read_after_a_recovering_quote_publishes_its_settlement() {
    first_reply_after_a_recovering_quote(Command::Events { since: None });
}

#[test]
#[ignore = "pending: seam request R25 (S2, miner-05): `GameModule::statistics` reads `&self` and emits nothing"]
fn the_first_statistics_read_after_a_recovering_quote_publishes_its_settlement() {
    first_reply_after_a_recovering_quote(Command::Statistics { window: 500 });
}

#[test]
#[ignore = "pending: seam request R25 (S2, miner-05): a refused edit emits only the core's `refused`"]
fn the_first_refused_edit_after_a_recovering_quote_publishes_its_settlement() {
    first_reply_after_a_recovering_quote(refused_edit());
}

/// LJ-31, what the slot makes true until R25: a read or a refused edit after a recovering
/// Quote leaves the publication pending (never dropped, never doubled), and the next accepted
/// edit publishes it once on the wallet's balance now.
#[test]
fn a_settlement_a_read_cannot_publish_waits_for_the_next_edit_and_is_published_once() {
    let reads = [
        Command::Account,
        Command::State,
        Command::Events { since: None },
        Command::Statistics { window: 500 },
        refused_edit(),
    ];
    for read in reads {
        let label = format!("{read:?}");
        let mut pair = pair(winning_seed());
        let (book, _, _, _) = owed_then_recovered(&mut pair);
        let quoted = ok(&mut pair.human, Command::Quote);
        let read = lightning_blackjack_support::reply(&mut pair.human, read);
        let edited = ok(&mut pair.human, Command::SelectChip { value: 100 });
        assert_eq!(recovered_receipts(&edited), 2, "{label}: {edited}");
        assert_recovered(&pair, &edited, book, 100);
        let later = ok(&mut pair.human, Command::SelectChip { value: 100 });
        let published: usize = [&quoted, &read, &edited, &later]
            .iter()
            .map(|reply| public_settlements(reply, book).len())
            .sum();
        assert_eq!(published, 1, "{label}: public once");
        assert_eq!(settlements_of(&pair, book), 1, "{label}: settled once");
    }
}

/// The staged `main` and its fee less the wallet, as the public balance shows it.
fn assert_recovered_balance(pair: &Pair, reply: &Value, main: i64) {
    let fee = edge_table_server::games::lightning_blackjack::book::fee_of(main);
    assert_eq!(
        reply["state"]["balance"],
        pair.wallet.available().0 - main - fee,
        "{reply}"
    );
}

/// LJ-24 (Codex def2bade B2): a reopened table recovers its last hand's owed payout at open;
/// a deposit, a withdrawal or the other session's hand follows before any edit, then a chip
/// is selected. The settlement
/// is public once, and every reply leaves the public balance at the wallet's, the book on the
/// felt being empty: a recovered credit never rewinds a later movement.
#[test]
fn a_movement_after_a_reopened_tables_recovery_is_never_rewound_by_its_credit() {
    for movement in [
        Some(Command::Deposit { amount: 1_000 }),
        Some(Command::Withdraw { amount: 500 }),
        // The other session's hand moves the shared wallet, and this table hears nothing.
        None,
    ] {
        let label = format!("{movement:?}");
        let mut pair = pair(winning_seed());
        place(&mut pair.human, 100, 1);
        let dealt = deal(&mut pair.human);
        assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
        let book = last_accepted_book(&pair);
        let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
        pair.clock
            .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
        stand_out(&mut pair.human, dealt, "owed");
        assert_eq!(settlements_of(&pair, book), 0, "owed");
        pair.clock.set(at);
        ok(
            &mut pair.human,
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        let back = ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
        assert_eq!(settlements_of(&pair, book), 1, "recovered at open");
        let moved = if let Some(movement) = movement {
            let moved = ok(&mut pair.human, movement);
            assert_recovered_balance(&pair, &moved, 0);
            moved
        } else {
            touch(&mut pair.agent);
            place(&mut pair.agent, 100, 1);
            let dealt = deal(&mut pair.agent);
            stand_out(&mut pair.agent, dealt, "elsewhere");
            json!({})
        };
        let selected = ok(&mut pair.human, Command::SelectChip { value: 100 });
        assert_recovered_balance(&pair, &selected, 0);
        for chip in game(&selected)["chips"].as_array().into_iter().flatten() {
            let value = chip["value"].as_i64().unwrap_or_default();
            let fits = 2 * value <= pair.wallet.available().0;
            assert_eq!(
                chip["affordable"], fits,
                "{label}: chip {value}: {selected}"
            );
        }
        let published: usize = [&back, &moved, &selected]
            .iter()
            .map(|reply| public_settlements(reply, book).len())
            .sum();
        assert_eq!(
            published, 1,
            "{label}: the recovered settlement is public once"
        );
        assert_eq!(settlements_of(&pair, book), 1, "{label}: settled once");
    }
}

fn statistics(server: &mut edge_table_server::server::TableServer) -> Value {
    ok(server, Command::Statistics { window: 500 })["ok"]["statistics"]["charges"].clone()
}

/// LJ-24 (Codex 463d3036 B2): "Highest kept" is a charge the ledger kept. A winning hand whose
/// payout became a payable has earned a charge the ledger has not booked: no highest kept
/// charge until the payout settles (at the next request, or on a reopened table), then that
/// charge, counted once whatever follows.
#[test]
fn the_highest_kept_charge_is_one_the_ledger_booked_never_an_owed_payouts() {
    for reopen in [false, true] {
        let mut pair = pair(winning_seed());
        place(&mut pair.human, 100, 1);
        let dealt = deal(&mut pair.human);
        assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
        let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
        pair.clock
            .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
        let owed = stand_out(&mut pair.human, dealt, "owed");
        let won = lightning_blackjack_support::earned(&owed);
        assert!(won.is_object(), "{owed}");
        let before = statistics(&mut pair.human);
        assert!(before["highest"].is_null(), "not kept yet: {before}");
        pair.clock.set(at);
        if reopen {
            ok(
                &mut pair.human,
                Command::OpenTable {
                    game: "american-roulette".into(),
                },
            );
            ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
        }
        // No other request first: the statistics read itself settles the payable (LJ-28).
        let after = statistics(&mut pair.human);
        assert!(pair.wallet.open_carry().is_some(), "booked");
        assert_eq!(after["highest"], won["multiplier"], "{after}");
        ok(
            &mut pair.human,
            Command::OpenTable {
                game: "american-roulette".into(),
            },
        );
        ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
        let later = statistics(&mut pair.human);
        assert_eq!(later["highest"], won["multiplier"], "{later}");
        assert_eq!(later["kept"], 1, "booked once: {later}");
    }
}

/// LJ-28 (Codex 02fdff33 B1): a Quote that recovers an owed payout books its charge, and the
/// statistics read straight after it count that charge: no other request in between. A
/// second read counts it once.
#[test]
fn statistics_read_after_a_recovering_quote_count_its_booked_charge_once() {
    let mut pair = pair(winning_seed());
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    let won = lightning_blackjack_support::earned(&owed);
    assert!(won.is_object(), "{owed}");
    place(&mut pair.human, 100, 1);
    pair.clock.set(at);
    quote_id(&mut pair.human);
    assert!(pair.wallet.open_carry().is_some(), "the quote booked it");
    let read = statistics(&mut pair.human);
    assert_eq!(read["kept"], 1, "{read}");
    assert_eq!(read["highest"], won["multiplier"], "{read}");
    let again = statistics(&mut pair.human);
    assert_eq!(again["kept"], 1, "counted once: {again}");
    assert_eq!(again["highest"], won["multiplier"], "{again}");
}

/// The `expired` notices `reply`'s published betting states carry.
fn expired_notices(reply: &Value) -> usize {
    lightning_blackjack_support::events(reply, "game_state")
        .into_iter()
        .filter(|event| event["state"]["notice"]["kind"] == "expired")
        .count()
}

/// LJ-24 (Codex df9c20c0 B2): the keeper survives a table switch. A charge is earned, the
/// player opens another game, the charge runs out at its seventh daily close there, and the
/// player comes back: the reopened table tells the expiry once and the statistics count it
/// once; later requests tell and count nothing more.
#[test]
fn a_charge_that_expires_while_the_player_is_at_another_game_is_told_once_on_return() {
    let mut pair = pair(winning_seed());
    earn(&mut pair);
    assert!(pair.wallet.open_carry().is_some());
    ok(
        &mut pair.human,
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    noon_of(&pair.clock, 8);
    let back = ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
    assert_eq!(forfeits(&pair), 1, "the economy forfeited it");
    assert!(game(&back)["carry"].is_null(), "{back}");
    assert_eq!(game(&back)["notice"], json!({"kind": "expired"}), "{back}");
    assert_eq!(expired_notices(&back), 1, "{back}");
    assert_eq!(statistics(&mut pair.human)["expired"], 1);
    for _ in 0..2 {
        let later = touch(&mut pair.human);
        assert_eq!(expired_notices(&later), 0, "told once: {later}");
        assert!(game(&later).get("notice").is_none(), "{later}");
        assert_eq!(statistics(&mut pair.human)["expired"], 1);
    }
}

/// LJ-24 (Codex df9c20c0 B3): session A composes its book under a held charge; session B's
/// accepted Main redeems it and B's hand waits for a decision. A's DEAL is refused
/// `round_elsewhere`, and the reply shows the carry the ledger holds now, the covered part
/// allocated again under it and the departure notice; the wager is unchanged and nothing is
/// written.
#[test]
fn a_round_elsewhere_refusal_shows_the_carry_the_other_sessions_hand_redeemed() {
    round_elsewhere_refusal_shows_the_redeemed_carry(false);
}

/// LJ-31 (Codex fe1773cb B2): the same journey, with A's quote taken before B redeems the
/// charge and attached to A's DEAL. The shared core binds the seen quote (`book_quote`, which
/// reads the table by `&self`) before any table hook that may write, so its `round_elsewhere`
/// carries the core's `refused` alone.
#[test]
#[ignore = "pending: seam request R24 (S2, miner-05): a quote-bound DEAL is refused before any table hook can publish"]
fn a_quoted_round_elsewhere_refusal_shows_the_carry_the_other_sessions_hand_redeemed() {
    round_elsewhere_refusal_shows_the_redeemed_carry(true);
}

/// What the slot makes true until R24: after a quote-bound DEAL refused `round_elsewhere`,
/// the next request of A shows the carry the ledger holds, the cover allocated again and the
/// departure notice, the wager unchanged, and nothing was written.
#[test]
fn after_a_quoted_round_elsewhere_refusal_the_next_reply_shows_the_redeemed_carry() {
    let mut pair = pair(winning_seed());
    earn(&mut pair);
    place(&mut pair.human, 100, 1);
    let seen = quote_id(&mut pair.human);
    touch(&mut pair.agent);
    place(&mut pair.agent, 100, 1);
    let dealt = deal(&mut pair.agent);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let envelopes = pair.journal.envelopes().len();
    lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit {
            quote_id: Some(seen),
        },
        "round_elsewhere",
    );
    assert_eq!(pair.journal.envelopes().len(), envelopes, "nothing written");
    let next = touch(&mut pair.human);
    assert_departed(&pair, &next);
}

/// A's betting state once B's Main redeemed A's charge: the carry the ledger holds, the
/// 1.00 Main uncovered, the departure notice, the wager on the felt and bets open.
fn assert_departed(pair: &Pair, reply: &Value) {
    assert_eq!(game(reply)["carry"], ledger_carry(&pair.wallet), "{reply}");
    let betting = &game(reply)["betting"];
    assert_eq!(
        (&betting["main"], &betting["cover"], &betting["qualified"]),
        (&json!(100), &json!(0), &json!(0)),
        "{reply}"
    );
    assert_eq!(game(reply)["notice"], json!({"kind": "spent_elsewhere"}));
    assert_eq!(reply["state"]["book"], json!({"hand-1.main": 100}));
    assert_eq!(reply["state"]["phase"], "open", "{reply}");
}

/// LJ-24 (Codex df9c20c0 B3): A composes under a held charge; B's accepted Main redeems it
/// and B's hand is still open; A's DEAL (`quoted`: on the quote A saw before B's DEAL) is
/// refused `round_elsewhere` showing the carry the ledger holds, the cover allocated again
/// under it and the departure notice; the wager is unchanged and nothing is written.
fn round_elsewhere_refusal_shows_the_redeemed_carry(quoted: bool) {
    let mut pair = pair(winning_seed());
    earn(&mut pair);
    place(&mut pair.human, 100, 1);
    let composed = touch(&mut pair.human);
    assert_eq!(game(&composed)["betting"]["qualified"], 100, "{composed}");
    let seen = quoted.then(|| quote_id(&mut pair.human));
    touch(&mut pair.agent);
    place(&mut pair.agent, 100, 1);
    let dealt = deal(&mut pair.agent);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    assert!(
        pair.wallet.open_carry().is_none(),
        "redeemed by the agent's Main"
    );
    let envelopes = pair.journal.envelopes().len();
    let refused = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit { quote_id: seen },
        "round_elsewhere",
    );
    assert_eq!(pair.journal.envelopes().len(), envelopes, "nothing written");
    assert_departed(&pair, &refused);
}

/// LJ-25 (Codex 6514a211 B5): the clock recovers, the player reopens this game (which
/// recovers the owed payout at open), leaves again before any edit and comes back. The paid
/// settlement is still published by the next successful edit, once, under the owed hand's
/// book, and never again.
#[test]
fn a_recovered_payout_left_unpublished_survives_a_second_table_switch() {
    let mut pair = pair(winning_seed());
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let book = last_accepted_book(&pair);
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    stand_out(&mut pair.human, dealt, "owed");
    assert_eq!(settlements_of(&pair, book), 0, "owed");
    pair.clock.set(at);
    let away = Command::OpenTable {
        game: "american-roulette".into(),
    };
    let mut replies = vec![ok(&mut pair.human, away.clone())];
    replies.push(ok(
        &mut pair.human,
        Command::OpenTable { game: GAME.into() },
    ));
    assert_eq!(
        settlements_of(&pair, book),
        1,
        "recovered at the first reopen"
    );
    replies.push(ok(&mut pair.human, away));
    replies.push(ok(
        &mut pair.human,
        Command::OpenTable { game: GAME.into() },
    ));
    let selected = ok(&mut pair.human, Command::SelectChip { value: 100 });
    assert_recovered(&pair, &selected, book, 0);
    replies.push(selected);
    replies.push(ok(
        &mut pair.human,
        Command::Place {
            target: "hand-1.main".into(),
            chips: 1,
        },
    ));
    replies.push(deal(&mut pair.human));
    let published: usize = replies
        .iter()
        .map(|reply| public_settlements(reply, book).len())
        .sum();
    assert_eq!(published, 1, "the recovered settlement is public once");
    assert_eq!(settlements_of(&pair, book), 1, "and settled once");
}

/// A seed whose first hand of a 1.00 Main waits for a decision and loses by standing (its
/// settlement books no charge), and whose second hand waits for a decision too.
fn losing_then_waiting_seed() -> [u8; 32] {
    seed_where(0x25, |seed| {
        let waits = |table: &craps_terminal::blackjack::rules::Table| {
            matches!(
                table.phase,
                craps_terminal::blackjack::rules::Phase::Player
                    | craps_terminal::blackjack::rules::Phase::Insurance
            )
        };
        let (mut table, mut lightning) = twin(seed);
        twin_deal(&mut table, &mut lightning, 100);
        if !waits(&table) {
            return false;
        }
        twin_stand(&mut table);
        let lost = lightning_blackjack_support::twin_results(&table)
            .iter()
            .all(|result| result.gross == 0);
        if !lost || twin_earned(&table, &lightning).is_some() {
            return false;
        }
        if table.settle().is_err() || table.clear().is_err() {
            return false;
        }
        twin_deal(&mut table, &mut lightning, 100);
        waits(&table)
    })
}

/// LJ-25 (Codex 6514a211 B4): the shared core's commit recovery reserves the stake alone
/// (`Snapshot::reserved()`, seam request R13), while this table reserves Main and fee. A
/// DEAL is the first request after the clock recovers a lost hand's owed settlement (no
/// charge, so the DEAL deals): while the new hand waits for a decision and after it ends, the
/// public balance is the wallet's, never a fee too high.
#[test]
fn a_deal_that_recovers_an_owed_settlement_shows_the_wallet_balance_while_deciding() {
    let mut pair = pair(losing_then_waiting_seed());
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let book = last_accepted_book(&pair);
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    assert!(
        lightning_blackjack_support::earned(&owed).is_null(),
        "{owed}"
    );
    assert_eq!(settlements_of(&pair, book), 0, "owed");
    place(&mut pair.human, 100, 1);
    pair.clock.set(at);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    assert_eq!(settlements_of(&pair, book), 1, "recovered by the DEAL");
    assert_eq!(public_settlements(&dealt, book).len(), 1, "{dealt}");
    assert_eq!(
        dealt["state"]["balance"],
        pair.wallet.available().0,
        "deciding: {dealt}"
    );
    let done = stand_out(&mut pair.human, dealt, "after");
    assert_eq!(
        done["state"]["balance"],
        pair.wallet.available().0,
        "settled: {done}"
    );
}

/// LJ-25 (Codex 6514a211 B4), the refused form: a DEAL whose recovery books a charge is
/// refused `carry_changed`; the public balance is the wallet less the staged Main and its
/// fee, as this table reserves them.
#[test]
fn a_deal_refused_carry_changed_after_recovery_shows_the_wallet_less_main_and_fee() {
    let mut pair = pair(winning_seed());
    let _ = owed_then_recovered(&mut pair);
    let refused = lightning_blackjack_support::refused(
        &mut pair.human,
        Command::Commit { quote_id: None },
        "carry_changed",
    );
    assert_recovered_balance(&pair, &refused, 100);
    assert_eq!(
        pair.human.snapshot().balance,
        pair.wallet.available().0 - 200,
        "the open snapshot"
    );
}

/// Codex bcdadf9c's root seed `[88, 0, 37, …, 37]`: the first hand of a 1.00 Main waits for a
/// decision and loses by standing; the second is an opening natural, settled at its DEAL.
const LOSS_THEN_NATURAL: [u8; 32] = {
    let mut seed = [37; 32];
    seed[0] = 88;
    seed[1] = 0;
    seed
};

/// A lost 1.00 Main whose settlement is owed while the clock is behind, with the next 1.00
/// Main staged; the clock is not restored yet. Returns the owed book and the clock's now.
fn owed_loss_staged(pair: &mut Pair) -> (u64, craps_terminal::economy::clock::UnixTime) {
    place(&mut pair.human, 100, 1);
    let dealt = deal(&mut pair.human);
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    let book = last_accepted_book(pair);
    let at = craps_terminal::economy::clock::Clock::now(&pair.clock);
    pair.clock
        .set(craps_terminal::economy::clock::UnixTime(at.0 - 3 * DAY));
    let owed = stand_out(&mut pair.human, dealt, "owed");
    assert!(
        lightning_blackjack_support::events(&owed, "settled").is_empty(),
        "owed: {owed}"
    );
    place(&mut pair.human, 100, 1);
    (book, at)
}

/// The kinds of `reply`'s events, in order.
fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// The position of the first event of `kind` in `reply`.
fn position(reply: &Value, kind: &str) -> usize {
    kinds(reply)
        .iter()
        .position(|found| found == kind)
        .unwrap_or_else(|| unreachable!("a {kind} event: {reply}"))
}

/// LJ-31 (Codex bcdadf9c B1): a DEAL recovers an owed loss, and its own hand is an opening
/// natural that settles at once. The table's correction is the pre-commit state, published
/// ahead of the new hand's `accepted`: the staged Main on the book and the wallet's balance
/// now less Main and fee. No book of the new hand's settlement precedes its acceptance; its
/// own `credited` publishes the final balance.
#[test]
fn a_recovery_deal_whose_hand_is_an_opening_natural_publishes_the_pre_commit_correction_first() {
    recovery_deal_with_an_opening_natural(Rate::Normal);
}

/// The same at Turbo: every rate's DEAL reaches the table through `play_round`, which deals
/// at the committed rate and must publish the same correction (LJ-31 on LJ-09's `play_at`).
#[test]
fn a_turbo_recovery_deal_whose_hand_is_an_opening_natural_publishes_the_pre_commit_correction_first(
) {
    recovery_deal_with_an_opening_natural(Rate::Turbo);
}

fn recovery_deal_with_an_opening_natural(rate: Rate) {
    let mut pair = pair(LOSS_THEN_NATURAL);
    ok(&mut pair.human, Command::SetRate { rate });
    let (book, at) = owed_loss_staged(&mut pair);
    pair.clock.set(at);
    let before = pair.wallet.available().0;
    let dealt = deal(&mut pair.human);
    assert!(dealt["ok"].is_object(), "{dealt}");
    assert_eq!(settlements_of(&pair, book), 1, "recovered by the DEAL");
    assert_eq!(
        dealt["state"]["phase"], "open",
        "settled at its DEAL: {dealt}"
    );
    let events = dealt["events"].as_array().cloned().unwrap_or_default();
    let committed = position(&dealt, "committed");
    let accepted = position(&dealt, "accepted");
    // Between the commit and the acceptance: the table's correction alone.
    let between: Vec<&Value> = events[committed + 1..accepted].iter().collect();
    assert_eq!(between.len(), 1, "{dealt}");
    let correction = between[0];
    assert_eq!(
        (&correction["kind"], &correction["command"]),
        (&json!("book_changed"), &json!("carry")),
        "{dealt}"
    );
    assert_eq!(correction["book"], json!({"hand-1.main": 100}), "{dealt}");
    assert_eq!(correction["total_bet"], 100, "{dealt}");
    assert_eq!(correction["balance"], before - 200, "{dealt}");
    // The new hand's own events follow in their order: its outcome, then its settlement and
    // credit. The fee-aware credit publishes one final empty book and authoritative balance;
    // no carry book follows the acceptance.
    let outcome = position(&dealt, "outcome_determined");
    let credit = kinds(&dealt)
        .iter()
        .rposition(|kind| kind == "credited")
        .unwrap_or_default();
    assert!(
        accepted < outcome && outcome < credit,
        "{:?}",
        kinds(&dealt)
    );
    let after_credit = &events[credit + 1..];
    let final_book = after_credit
        .iter()
        .find(|event| event["kind"] == "book_changed")
        .expect("the credit's fee-aware book publication");
    assert_eq!(final_book["command"], "credited", "{dealt}");
    assert_eq!(final_book["book"], json!({}), "{dealt}");
    assert_eq!(final_book["total_bet"], 0, "{dealt}");
    assert_eq!(final_book["balance"], pair.wallet.available().0, "{dealt}");
    assert!(
        events[accepted..]
            .iter()
            .all(|event| event["kind"] != "book_changed" || event["command"] != "carry"),
        "no carry after the acceptance: {:?}",
        kinds(&dealt)
    );
    assert_eq!(
        after_credit
            .iter()
            .filter(|event| event["kind"] == "book_changed")
            .count(),
        1,
        "one final book: {dealt}"
    );
    assert_eq!(events[credit]["balance"], pair.wallet.available().0);
    assert_eq!(
        dealt["state"]["balance"],
        pair.wallet.available().0,
        "{dealt}"
    );
    assert_eq!(dealt["state"]["book"], json!({}), "{dealt}");
}

/// LJ-31 (Codex bcdadf9c B2): a DEAL recovers an owed loss after the other session withdrew
/// until the wallet holds less than the staged Main and fee; the hand cannot be staked and
/// the DEAL is refused. The refusal still publishes the correction: the staged Main on the
/// book, the wallet's balance less Main and fee (never the core's stake-only figure), and the
/// next accepted edit has nothing left to correct. The settlement is public once.
#[test]
fn a_recovery_deal_refused_after_a_withdrawal_elsewhere_still_publishes_the_correction() {
    recovery_deal_refused_after_a_withdrawal(Rate::Normal);
}

/// The same at Turbo (LJ-31 on LJ-09's `play_at`).
#[test]
fn a_turbo_recovery_deal_refused_after_a_withdrawal_elsewhere_still_publishes_the_correction() {
    recovery_deal_refused_after_a_withdrawal(Rate::Turbo);
}

fn recovery_deal_refused_after_a_withdrawal(rate: Rate) {
    let mut pair = pair(LOSS_THEN_NATURAL);
    ok(&mut pair.human, Command::SetRate { rate });
    let (book, at) = owed_loss_staged(&mut pair);
    pair.clock.set(at);
    touch(&mut pair.agent);
    let leave = pair.wallet.available().0 - 50;
    ok(&mut pair.agent, Command::Withdraw { amount: leave });
    assert_eq!(pair.wallet.available().0, 50, "the wallet holds 0.50");
    let dealt =
        lightning_blackjack_support::reply(&mut pair.human, Command::Commit { quote_id: None });
    assert!(dealt["refused"].is_object(), "{dealt}");
    assert_eq!(settlements_of(&pair, book), 1, "recovered by the DEAL");
    let reservation = 100 + edge_table_server::games::lightning_blackjack::book::fee_of(100);
    assert_eq!(reservation, 200);
    assert_eq!(
        dealt["state"]["book"],
        json!({"hand-1.main": 100}),
        "{dealt}"
    );
    assert_eq!(dealt["state"]["balance"], 50 - reservation, "{dealt}");
    assert_eq!(dealt["state"]["phase"], "open", "{dealt}");
    let next = ok(&mut pair.human, Command::SelectChip { value: 100 });
    assert_eq!(next["state"]["balance"], 50 - reservation, "{next}");
    assert!(
        lightning_blackjack_support::events(&next, "book_changed").is_empty(),
        "nothing left to correct: {next}"
    );
    let published: usize = [&dealt, &next]
        .iter()
        .map(|reply| public_settlements(reply, book).len())
        .sum();
    assert_eq!(published, 1, "public once");
}

/// LJ-33 (Codex 0480e121 B1): a recovery DEAL keeps the selected chip. The wallet holds
/// 85.00 when a DEAL recovers an owed loss with a 20.00 Main and its 20.00 fee staged from
/// 5.00 chips, and the new hand waits for a decision. Refreshed against the wallet after the
/// hand debits Main and fee, the book would subtract the still-reserved Main and fee again
/// (85.00 - 40.00 - 40.00 = 5.00, short of a 5.00 chip and its fee) and silently lower the
/// chip to 2.00; refreshed before the commit, the chip stays 5.00. The published chip and the
/// snapshot agree while deciding and after the hand, and the next placement stakes 5.00.
#[test]
fn a_recovery_deal_keeps_the_selected_chip() {
    let mut pair = pair(losing_then_waiting_seed());
    let leave = pair.wallet.available().0 - 8_700;
    ok(&mut pair.human, Command::Withdraw { amount: leave });
    let (book, at) = owed_loss_staged(&mut pair);
    ok(&mut pair.human, Command::Clear);
    place(&mut pair.human, 500, 4);
    assert_eq!(
        pair.wallet.available().0,
        8_500,
        "the wallet after the lost 1.00 and fee"
    );
    pair.clock.set(at);
    let dealt = deal(&mut pair.human);
    assert!(dealt["ok"].is_object(), "{dealt}");
    assert_eq!(settlements_of(&pair, book), 1, "recovered by the DEAL");
    assert_eq!(dealt["state"]["phase"], "deciding", "{dealt}");
    assert_eq!(dealt["state"]["chip"], 500, "deciding: {dealt}");
    assert!(
        lightning_blackjack_support::events(&dealt, "chip_selected").is_empty(),
        "no lowering: {dealt}"
    );
    assert_eq!(pair.human.snapshot().chip, Some(500), "the snapshot's chip");
    let done = stand_out(&mut pair.human, dealt, "lj33");
    assert_eq!(done["state"]["phase"], "open", "{done}");
    assert_eq!(
        (&game(&done)["selected"], &done["state"]["chip"]),
        (&json!(500), &json!(500)),
        "settled: {done}"
    );
    assert!(game(&done)["lowered"].is_null(), "no lowering: {done}");
    let placed = ok(
        &mut pair.human,
        Command::Place {
            target: "hand-1.main".into(),
            chips: 1,
        },
    );
    assert_eq!(
        placed["state"]["book"],
        json!({"hand-1.main": 500}),
        "the next placement stakes the selected chip: {placed}"
    );
}

/// The events `server` emitted from its `from`th on, in their wire form: a command's own,
/// whatever backlog its reply page also carries.
fn emitted_since(server: &edge_table_server::server::TableServer, from: usize) -> Vec<Value> {
    server.events()[from..]
        .iter()
        .map(|event| serde_json::to_value(event).unwrap_or_default())
        .collect()
}

/// Where the events of `kind` stand among `events`.
fn positions(events: &[Value], kind: &str) -> Vec<usize> {
    events
        .iter()
        .enumerate()
        .filter(|(_, event)| event["kind"] == kind)
        .map(|(at, _)| at)
        .collect()
}

/// The `settled` and `credited` events among `events` under `intent`.
fn receipts_under(events: &[Value], intent: u64) -> usize {
    events
        .iter()
        .filter(|event| event["kind"] == "settled" || event["kind"] == "credited")
        .filter(|event| event["intent"] == intent)
        .count()
}

/// The `settled` events among `events` that name ledger book `id`.
fn settlements_named(events: &[Value], id: &str) -> usize {
    events
        .iter()
        .filter(|event| event["kind"] == "settled" && event["book_id"] == id)
        .count()
}

/// The intent `server` published `book`'s acceptance under.
fn accepted_intent(server: &edge_table_server::server::TableServer, book: u64) -> u64 {
    let id = book.to_string();
    emitted_since(server, 0)
        .iter()
        .find(|event| event["kind"] == "accepted" && event["book_id"] == id)
        .and_then(|event| event["intent"].as_u64())
        .unwrap_or_else(|| unreachable!("book {book} was accepted in this session"))
}

/// The economy's `settled` envelope of `book`: its gross, paid now and queued.
fn ledger_settlement(pair: &Pair, book: u64) -> (i64, i64, i64) {
    pair.journal
        .envelopes()
        .iter()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Settled(settled) if settled.book.0 == book => {
                Some((settled.gross.0, settled.paid_now.0, settled.queued.0))
            }
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("book {book} is settled"))
}

/// Everything `book` was charged: its stake and fees at acceptance, and any stake added since.
fn ledger_charge(pair: &Pair, book: u64) -> i64 {
    let envelopes = pair.journal.envelopes();
    let accepted = envelopes
        .iter()
        .find_map(|envelope| match &envelope.event {
            EconomicEvent::Accepted(accepted) if accepted.book.0 == book => {
                Some(accepted.quote.terms.stake.0 + accepted.quote.terms.fees.0)
            }
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("book {book} is accepted"));
    let added: i64 = envelopes
        .iter()
        .filter_map(|envelope| match &envelope.event {
            EconomicEvent::StakeAdded(added) if added.book.0 == book => Some(added.amount.0),
            _ => None,
        })
        .sum();
    accepted + added
}

/// The integration review of the merged recovery seam (the seat's `take_recovered`, typed
/// since with the intent a payable was accepted under): whichever publishes a won hand's owed
/// payout once the clock recovers, this table at an accepted edit (`publish_recovered`) or the
/// shared core's commit recovery at a DEAL (`recover_payables`, before the table refuses that
/// DEAL `carry_changed`), publishes it as the hand's. `settled` names the owed book under the
/// intent the hand was accepted under, with the ledger's gross, paid now and queued and its net
/// against everything the book was charged; `credited` follows at once under that intent with
/// the wallet's balance, then the book on the felt. Nothing publishes the book again: not the
/// next DEAL's commit recovery, the hand it deals, a read, a table switch or the other session.
fn a_recovery_is_published_once_as_its_hands(first: Command) {
    let label = format!("{first:?}");
    let deals = matches!(first, Command::Commit { .. });
    let mut pair = pair(winning_seed());
    let (book, _, _, _) = owed_then_recovered(&mut pair);
    let id = book.to_string();
    let intent = accepted_intent(&pair.human, book);
    let charge = ledger_charge(&pair, book);
    let (human, agent) = (pair.human.events().len(), pair.agent.events().len());

    let reply = lightning_blackjack_support::reply(&mut pair.human, first);
    if deals {
        assert_eq!(reply["refused"]["rule"], "carry_changed", "{reply}");
    } else {
        assert!(reply["ok"].is_object(), "{reply}");
    }
    assert_eq!(settlements_of(&pair, book), 1, "{label}: {reply}");
    let emitted = emitted_since(&pair.human, human);
    let settled = positions(&emitted, "settled");
    assert_eq!(settled.len(), 1, "{label}: one settlement: {reply}");
    let receipt = &emitted[settled[0]];
    let (gross, paid_now, queued) = ledger_settlement(&pair, book);
    assert_eq!(receipt["book_id"], id, "{label}: {reply}");
    assert_eq!(receipt["intent"], intent, "{label}: the hand's: {reply}");
    assert_eq!(receipt["gross"], gross, "{label}: {reply}");
    assert_eq!(receipt["paid_now"], paid_now, "{label}: {reply}");
    assert_eq!(receipt["queued"], queued, "{label}: {reply}");
    assert_eq!(paid_now + queued, gross, "{label}: paid now or queued");
    assert_eq!(receipt["net"], gross - charge, "{label}: {reply}");
    let credited = emitted.get(settled[0] + 1).unwrap_or(&Value::Null);
    assert_eq!(credited["kind"], "credited", "{label}: at once: {reply}");
    assert_eq!(credited["intent"], intent, "{label}: {reply}");
    let balance = pair.wallet.available().0;
    assert_eq!(credited["balance"], balance, "{label}: {reply}");
    let credits = positions(&emitted, "credited");
    assert_eq!(credits, [settled[0] + 1], "{label}: one credit: {reply}");
    let books = positions(&emitted, "book_changed");
    assert!(
        books.iter().any(|&at| at > settled[0] + 1),
        "{label}: the book follows the credit: {reply}"
    );
    assert_eq!(reply["state"]["book"], json!({"hand-1.main": 100}));
    assert_recovered_balance(&pair, &reply, 100);

    // The next DEAL runs the shared core's commit recovery before it commits: nothing of the
    // book is left for it, the hand it deals, a read, a table switch or the other session.
    let dealt = deal(&mut pair.human);
    assert!(dealt["ok"].is_object(), "{label}: {dealt}");
    stand_out(&mut pair.human, dealt, "after");
    ok(&mut pair.human, Command::Account);
    let away = Command::OpenTable {
        game: "american-roulette".into(),
    };
    ok(&mut pair.human, away);
    ok(&mut pair.human, Command::OpenTable { game: GAME.into() });
    touch(&mut pair.human);
    touch(&mut pair.agent);
    let later = emitted_since(&pair.human, human + emitted.len());
    assert_eq!(receipts_under(&later, intent), 0, "{label}: not again");
    let whole = emitted_since(&pair.human, 0);
    assert_eq!(settlements_named(&whole, &id), 1, "{label}: once");
    let other = emitted_since(&pair.agent, agent);
    assert_eq!(settlements_named(&other, &id), 0, "{label}: not there");
    assert_eq!(settlements_of(&pair, book), 1, "{label}: settled once");
}

#[test]
fn a_payout_this_table_recovers_is_published_once_as_its_hands() {
    a_recovery_is_published_once_as_its_hands(Command::SelectChip { value: 100 });
}

#[test]
fn a_payout_the_cores_commit_recovery_takes_is_published_once_as_its_hands() {
    a_recovery_is_published_once_as_its_hands(Command::Commit { quote_id: None });
}

/// Cross-session ownership of an owed payout (the integration review of the merged seam): the
/// node gives each session a seat payable list of its own (`LocalLedger::seat_for`), as this
/// pair's agent has, while both play on one account. Once the clock recovers, the other
/// session's edits, account read and DEAL (whose commit recovery runs before the table refuses
/// it `round_elsewhere`) neither settle nor publish the owed hand; the hand's own session
/// settles it at its next edit and publishes it once, under the hand's intent.
#[test]
fn another_session_of_the_account_never_settles_or_publishes_the_owed_hand() {
    let mut pair = pair(winning_seed());
    let (book, _, _, _) = owed_then_recovered(&mut pair);
    let id = book.to_string();
    let intent = accepted_intent(&pair.human, book);
    let agent = pair.agent.events().len();

    place(&mut pair.agent, 100, 1);
    ok(&mut pair.agent, Command::Account);
    let refused = lightning_blackjack_support::refused(
        &mut pair.agent,
        Command::Commit { quote_id: None },
        "round_elsewhere",
    );
    assert_eq!(settlements_of(&pair, book), 0, "not settled: {refused}");
    let other = emitted_since(&pair.agent, agent);
    assert!(positions(&other, "settled").is_empty(), "{refused}");

    let human = pair.human.events().len();
    let first = ok(&mut pair.human, Command::SelectChip { value: 100 });
    assert_eq!(settlements_of(&pair, book), 1, "its own session: {first}");
    let emitted = emitted_since(&pair.human, human);
    let settled = positions(&emitted, "settled");
    assert_eq!(settled.len(), 1, "{first}");
    assert_eq!(emitted[settled[0]]["book_id"], id, "{first}");
    assert_eq!(emitted[settled[0]]["intent"], intent, "{first}");

    touch(&mut pair.agent);
    let other = emitted_since(&pair.agent, agent);
    assert_eq!(settlements_named(&other, &id), 0, "never the agent's");
    assert!(positions(&other, "settled").is_empty(), "nor any");
    assert_eq!(settlements_of(&pair, book), 1, "settled once");
}
