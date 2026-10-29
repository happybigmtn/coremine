//! Many coups of this table at the module, on the stock local ledger's own seat (LB-02):
//! every return is the crate's `pay` on the round the outcome publishes, the crate's
//! `settle_book` never refuses it, the quote conditions on the crate's unseen shoe, a new
//! shoe begins before the quote when fewer than six cards remain, and the rebuilt table
//! (from the public table-chance derivation) deals the same cards and charges.
use craps_terminal::baccarat::rules::{score, Card};
use craps_terminal::boosted_baccarat::economy;
use craps_terminal::boosted_baccarat::rules::{pay, settle_book, Bet, LightningCard, Round, Table};
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use craps_terminal::lightning_baccarat::rules::RULES;
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::{GameModule, OpenContext},
    games::lightning_baccarat::{module::LightningBaccarat, shoe},
    protocol::{PublicBook, Unit},
    seat::{table_seed, Step},
};
use serde_json::Value;
use std::collections::BTreeMap;

const SEED: [u8; 32] = [0x4c; 32];

/// The opt-in development house donation. Measured on the economy as authored: at stock
/// capacity A5 refuses even a 1.00 Player deep in the shoe (21 cards left), and a refused
/// book deals no card, so the shoe cannot move on; with the donation every coup here admits.
const DONATION: i64 = 1_000_000_000;

/// Eight decks; the crate counts the burn indicator and the burns in `cards_dealt`, so
/// `SHOE - cards_dealt` cards remain to deal.
const SHOE: usize = 416;

/// The module opened on the stock development ledger's seat for the development identity.
fn opened() -> (LightningBaccarat, LocalLedger, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let seat = ledger.seat(DEVELOPMENT);
    assert!(seat.is_some(), "the local ledger seats");
    let mut table = LightningBaccarat::new(0);
    GameModule::open(
        &mut table,
        OpenContext {
            spendable: seat
                .as_ref()
                .map_or(0, edge_table_server::seat::TableSeat::available),
            backend: "local".into(),
            unit: Unit {
                symbol: "CMLOC".into(),
                atomic_per_unit: 100,
            },
            seat,
        },
    );
    (table, ledger, clock)
}

/// The crate table the module was opened on, rebuilt from the public derivation: an
/// unbound seat's first generation.
fn rebuilt() -> Table {
    Table::new(table_seed(&SEED, DEVELOPMENT, "", 0), &RULES)
}

/// A public card back as the crate's card (suit letters in the crate's `label()` order).
fn card(value: &Value) -> Card {
    let rank = match value["rank"].as_str().unwrap_or_default() {
        "A" => 1,
        "J" => 11,
        "Q" => 12,
        "K" => 13,
        n => n.parse().unwrap_or_else(|_| unreachable!("rank {value}")),
    };
    let suit = match value["suit"].as_str().unwrap_or_default() {
        "S" => 0,
        "H" => 1,
        "D" => 2,
        "C" => 3,
        _ => unreachable!("suit {value}"),
    };
    Card { rank, suit }
}

fn cards(value: &Value) -> Vec<Card> {
    value
        .as_array()
        .unwrap_or_else(|| unreachable!("cards {value}"))
        .iter()
        .map(card)
        .collect()
}

/// The crate's round as the outcome publishes it.
fn round_of(outcome: &Value, rebuilt: &Round) -> Round {
    let mut hand = rebuilt.hand.clone();
    hand.player = cards(&outcome["player"]);
    hand.banker = cards(&outcome["banker"]);
    hand.winner = match outcome["winner"].as_str() {
        Some("player") => craps_terminal::baccarat::rules::Winner::Player,
        Some("banker") => craps_terminal::baccarat::rules::Winner::Banker,
        _ => craps_terminal::baccarat::rules::Winner::Tie,
    };
    hand.natural = outcome["natural"].as_bool().unwrap_or_default();
    let lightning = outcome["charged"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|lit| LightningCard {
            card: card(&lit["card"]),
            multiplier: u16::try_from(lit["charge"].as_u64().unwrap_or_default())
                .unwrap_or_default(),
        })
        .collect();
    Round { hand, lightning }
}

fn place(table: &mut LightningBaccarat, target: &str, chips: u32) {
    let command = edge_table_server::game::GameCommand::Place {
        target: target.into(),
        chips,
    };
    if let Err(refusal) = GameModule::command(table, &command) {
        unreachable!("{target}: {refusal:?}");
    }
}

/// A small deterministic book. The economy prices Player and Banker on the exact law of the
/// shoe (slow in a debug build), the Pairs without it, so most coups book a Pair and every
/// tenth a main bet with one.
fn book_for(coup: usize) -> Vec<&'static str> {
    match coup % 10 {
        0 => vec!["player", "player_pair"],
        5 => vec!["banker", "banker_pair"],
        n if n % 2 == 0 => vec!["player_pair"],
        _ => vec!["banker_pair", "player_pair"],
    }
}

#[test]
#[expect(
    clippy::too_many_lines,
    reason = "one coup's checks read best in order"
)]
fn a_thousand_coups_pay_the_crates_pay_on_the_published_round_and_match_the_rebuilt_table() {
    let (mut table, _ledger, clock) = opened();
    let mut twin = rebuilt();
    let mut shoes = 1;
    let mut last_shoe = 1;
    let mut refusals = 0;
    for coup in 0..1_000_usize {
        // A2 holds each hour's accepted maximum profit to a tenth of its starting capacity
        // (about fifty 1.00 books at stock capacity): a coup an hour keeps inside it.
        clock.advance(3_600);
        // Late in the shoe a Pair may hold only a fifth of the main bets: late coups book a
        // main bet alone. Measured on the economy as authored: deep in some shoes A5 refuses
        // a main bet (the house's mean on it turns), so a refused book is taken back and the
        // other main bet, then a Pair, offered instead; a refusal deals no card.
        let mut candidates = if table.late_shoe() {
            vec![vec![if coup.is_multiple_of(2) {
                "player"
            } else {
                "banker"
            }]]
        } else {
            vec![book_for(coup)]
        };
        candidates.extend([vec!["banker"], vec!["player"], vec!["player_pair"]]);
        // The quote conditions on the crate's unseen shoe, made ready as the crate's own
        // reshuffle would before the quote.
        let short_before = SHOE - twin.cards_dealt < 6;
        let expected_shoe = last_shoe + u64::from(short_before);
        twin.reshuffle_if_short();
        let mut drawn = None;
        for candidate in candidates {
            for target in candidate {
                place(&mut table, target, 1);
            }
            let request = GameModule::quote_request(&table)
                .unwrap_or_else(|refusal| unreachable!("quote {refusal:?}"));
            let book: BTreeMap<Bet, i64> = table.model().book().clone();
            let expected = economy::request(&twin, &book).unwrap_or_else(|e| unreachable!("{e}"));
            assert_eq!(
                request, expected,
                "coup {coup}: the quoted shoe is the dealt shoe"
            );
            // ...and the shoe view's `unseen` is that composition.
            let view = table.shoe_view();
            let craps_terminal::economy::quote::types::TableState::Shoe { shoe: quoted } =
                &request.table
            else {
                unreachable!("a shoe quote: {request:?}")
            };
            assert_eq!(
                shoe::FAMILY.shoe_state(&view.unseen).as_ref(),
                Some(quoted),
                "coup {coup}: the view's unseen is the quote's shoe"
            );
            assert_eq!(
                u64::from(view.shoe),
                expected_shoe,
                "coup {coup}: the view's shoe"
            );
            GameModule::commit(&mut table).unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
            let steps =
                GameModule::play(&mut table).unwrap_or_else(|refusal| unreachable!("{refusal:?}"));
            if let [Step::Refused(_)] = steps.as_slice() {
                refusals += 1;
                GameModule::release(&mut table);
                assert_eq!(
                    table.model().book(),
                    &book,
                    "coup {coup}: a refusal keeps the book"
                );
                if let Err(refusal) =
                    GameModule::command(&mut table, &edge_table_server::game::GameCommand::Clear)
                {
                    unreachable!("clear {refusal:?}");
                }
                continue;
            }
            drawn = Some((book, steps));
            break;
        }
        let Some((book, steps)) = drawn else {
            unreachable!(
                "coup {coup}: every book refused at {} cards dealt",
                twin.cards_dealt
            )
        };
        let dealt = twin.next_round();
        let (outcome, returns) = steps
            .iter()
            .find_map(|step| match step {
                Step::Outcome {
                    outcome, returns, ..
                } => Some((outcome.clone(), returns.clone())),
                _ => None,
            })
            .unwrap_or_else(|| unreachable!("coup {coup} drew no outcome: {steps:?}"));
        let published = round_of(&outcome, &dealt);
        assert_eq!(
            published, dealt,
            "coup {coup}: the rebuilt table's cards and charges"
        );
        // The running totals: after each turn, in turn order (P1, P2, B1, B2, then each
        // third card), the crate's score of the cards that spot has turned so far; the last
        // of each spot is its total.
        let hand = &published.hand;
        let mut turns = vec![("player", 0), ("player", 1), ("banker", 0), ("banker", 1)];
        if hand.player.len() > 2 {
            turns.push(("player", 2));
        }
        if hand.banker.len() > 2 {
            turns.push(("banker", 2));
        }
        let expected: Vec<Value> = turns
            .iter()
            .map(|&(spot, index)| {
                let cards = if spot == "player" { &hand.player } else { &hand.banker };
                serde_json::json!({ "spot": spot, "index": index, "total": score(&cards[..=index]) })
            })
            .collect();
        assert_eq!(
            outcome["running"],
            Value::Array(expected),
            "coup {coup}: running totals"
        );
        assert!(
            settle_book(&book, &published, &RULES).is_ok(),
            "coup {coup}: the crate settles the book"
        );
        let paid: PublicBook = pay(&book, &published, &RULES)
            .into_iter()
            .map(|s| {
                (
                    edge_table_server::games::lightning_baccarat::roster::target_id(s.bet),
                    s.gross,
                )
            })
            .collect();
        assert_eq!(returns, paid, "coup {coup}: returns are the crate's pay");
        let gross = steps.iter().find_map(|step| match step {
            Step::Settled { gross, .. } => Some(*gross),
            _ => None,
        });
        assert_eq!(
            gross,
            Some(paid.values().sum()),
            "coup {coup}: settled gross"
        );
        for step in &steps {
            if let Step::Credited { available, .. } = step {
                GameModule::credited(&mut table, *available);
            }
        }
        twin.settle(dealt).unwrap_or_else(|e| unreachable!("{e}"));

        // The shoe's number rises by one exactly when a new shoe began before the quote.
        let number = outcome["shoe"].as_u64().unwrap_or_default();
        assert_eq!(number, expected_shoe, "coup {coup}");
        if number != last_shoe {
            shoes += 1;
            assert_eq!(outcome["coup"], 1, "coup {coup}: the first of its shoe");
        }
        last_shoe = number;
        assert!(
            table.model().book().is_empty(),
            "coup {coup}: the book settled"
        );
    }
    assert!(
        shoes >= 10,
        "1,000 coups run through several shoes ({shoes})"
    );
    assert!(refusals < 100, "{refusals} refused books");
}
