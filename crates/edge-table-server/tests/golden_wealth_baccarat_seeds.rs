//! Rare coups from determinism, not luck (GW-07; grill Q85, Q175a, F15, C11): an offline search
//! over the crate's own `Table` finds seeds whose coups are a losing match, a boosted Tie, one
//! assay card matched twice, both hands hallmarked (the same cards under a boosted and a
//! losing-match book, F6), an unbacked winning-hand hallmark (C11) and a plain coup of each card
//! count, and records them as the planner's fixtures with each coup's public form in ADR
//! GW-0001's shape. The capped coup is not reachable by seed search in practice (a ×128 Player
//! pair at the limits), so it is constructed through the crate's public `Round` and settled with
//! its own `pay` (Q175a, F24).
//!
//! The outcome built here is the fixture's stand-in for the walking skeleton's (GW-02): every
//! number is the crate's (`next_round`, `Round::multiplier` on the turned prefix, `pay`), and
//! `offsets` (Normal) and `turbo_offsets` (Turbo, GW-09) are the steps' offsets from `committed`
//! as [`cadence::schedule_at`] lays them, which the core turns into `reveal_at` stamps.
//!
//! Regenerate with `cargo test --test golden_wealth_baccarat_seeds -- --ignored`; the
//! non-ignored tests replay every committed seed and fail when the crate or the shape drifts.
use craps_terminal::baccarat::rules::{score, Card, Hand, Winner};
use craps_terminal::boosted_baccarat::rules::{pay, Bet, LightningCard, Round, Rules, Table};
use craps_terminal::golden_wealth_baccarat::rules::RULES;
use edge_table_server::games::golden_wealth_baccarat::{
    boosted::{outcome::outcome, roster::target_id},
    cadence, profile,
};
use edge_table_server::protocol::Rate;
use serde_json::{json, Map, Value};
use std::{collections::BTreeMap, path::PathBuf};

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/golden-wealth-baccarat/reveal/fixtures")
}

fn card(c: Card) -> Value {
    let rank = match c.rank {
        1 => "A".to_owned(),
        11 => "J".to_owned(),
        12 => "Q".to_owned(),
        13 => "K".to_owned(),
        n => n.to_string(),
    };
    let suit = ["S", "H", "D", "C"][usize::from(c.suit)];
    json!({"rank": rank, "suit": suit})
}

/// Every dealt card in turn order: Player 1, Player 2, Banker 1, Banker 2, Player 3, Banker 3.
fn turn_order(hand: &Hand) -> Vec<(&'static str, usize, Card)> {
    let mut cards = vec![
        ("player", 0, hand.player[0]),
        ("player", 1, hand.player[1]),
        ("banker", 0, hand.banker[0]),
        ("banker", 1, hand.banker[1]),
    ];
    if let Some(c) = hand.player.get(2) {
        cards.push(("player", 2, *c));
    }
    if let Some(c) = hand.banker.get(2) {
        cards.push(("banker", 2, *c));
    }
    cards
}

fn marks(round: &Round) -> Value {
    Value::Object(
        Bet::ALL
            .into_iter()
            .map(|bet| (target_id(bet).to_owned(), json!(round.multiplier(bet))))
            .collect(),
    )
}

/// Which Pairs won, by the crate's own `pay` on a one-chip book on each Pair (a Pair wins
/// whichever hand wins; grill Q-H6).
fn pair_wins(round: &Round) -> (bool, bool) {
    let book = BTreeMap::from([(Bet::PlayerPair, 100), (Bet::BankerPair, 100)]);
    let won = |bet: Bet| {
        pay(&book, round, &RULES)
            .iter()
            .any(|s| s.bet == bet && s.gross > s.stake)
    };
    (won(Bet::PlayerPair), won(Bet::BankerPair))
}

fn pairs(round: &Round) -> Value {
    let (player, banker) = pair_wins(round);
    json!({"player": player, "banker": banker})
}

/// The coup's public form (ADR GW-0001) and the per-target gross for `book`.
fn public(round: &Round, book: &BTreeMap<Bet, i64>, shoe: u64, coup: u64) -> Value {
    let hand = &round.hand;
    let order = turn_order(hand);
    let mut arcs = Vec::new();
    for (i, (spot, index, c)) in order.iter().enumerate() {
        let Some(assay) = round.lightning.iter().find(|l| l.card == *c) else {
            continue;
        };
        let turned = &order[..=i];
        let prefix = Round {
            hand: Hand {
                player: turned
                    .iter()
                    .filter(|t| t.0 == "player")
                    .map(|t| t.2)
                    .collect(),
                banker: turned
                    .iter()
                    .filter(|t| t.0 == "banker")
                    .map(|t| t.2)
                    .collect(),
                ..hand.clone()
            },
            lightning: round.lightning.clone(),
        };
        arcs.push(json!({
            "spot": spot, "index": index, "charge": assay.multiplier, "marks": marks(&prefix),
        }));
    }
    let settlements = pay(book, round, &RULES);
    let unbounded = Rules {
        profit_cap: i64::MAX,
        ..RULES
    };
    let capped = settlements != pay(book, round, &unbounded);
    let returns: Map<String, Value> = settlements
        .iter()
        .map(|s| (target_id(s.bet).to_owned(), json!(s.gross)))
        .collect();
    let mut outcome = json!({
        "shoe": shoe,
        "coup": coup,
        "player": hand.player.iter().copied().map(card).collect::<Vec<_>>(),
        "banker": hand.banker.iter().copied().map(card).collect::<Vec<_>>(),
        "totals": {"player": score(&hand.player), "banker": score(&hand.banker)},
        "winner": match hand.winner {
            Winner::Player => "player",
            Winner::Banker => "banker",
            Winner::Tie => "tie",
        },
        "natural": hand.natural,
        "pairs": pairs(round),
        "charged": round.lightning.iter()
            .map(|l| json!({"card": card(l.card), "charge": l.multiplier}))
            .collect::<Vec<_>>(),
        "arcs": arcs,
        "charges": marks(round),
    });
    if capped {
        outcome["capped"] = json!(true);
    }
    let cards = hand.player.len() + hand.banker.len();
    let branch = profile::branch(round, book);
    let offsets = |rate: Rate| {
        let schedule = cadence::schedule_at(rate, cards, branch)
            .unwrap_or_else(|| unreachable!("{rate:?} has a schedule"));
        json!({
            "assay": schedule.assay[0],
            "faces": schedule.faces,
            "result": schedule.result,
            "gather": schedule.gather,
            "clear": schedule.touchstone_clear,
        })
    };
    json!({
        "offsets": offsets(Rate::Normal),
        "turbo_offsets": offsets(Rate::Turbo),
        "book": book.iter().map(|(b, s)| (target_id(*b).to_owned(), json!(s))).collect::<Map<_, _>>(),
        "cards": cards,
        "branch": branch.band(),
        "outcome": outcome,
        "returns": returns,
        "gross": settlements.iter().map(|s| s.gross).sum::<i64>(),
    })
}

/// The `n`th coup (from 1) of table `seed`, with its shoe number and its coup in that shoe.
fn replay(seed: u64, n: u64) -> (Round, u64, u64) {
    let mut table = Table::new(seed, &RULES);
    let (mut shoe, mut in_shoe) = (1, 0);
    let mut round = None;
    for _ in 0..n {
        let before = table.cards_dealt;
        let r = table.next_round();
        if table.cards_dealt < before {
            shoe += 1;
            in_shoe = 0;
        }
        in_shoe += 1;
        round = Some(r);
    }
    let Some(round) = round else {
        unreachable!("coup {n} of seed {seed}")
    };
    (round, shoe, in_shoe)
}

fn stakes(bets: &[Bet]) -> BTreeMap<Bet, i64> {
    bets.iter().map(|bet| (*bet, 1_000)).collect()
}

fn matched(round: &Round, cards: &[Card]) -> bool {
    cards
        .iter()
        .any(|c| round.lightning.iter().any(|l| l.card == *c))
}

/// The losing hand holds a match that raises a winning Pair: a match on its first two cards
/// when those two share a rank (grill Q-H6). Such a match is paid by its Pair, not tarnished.
fn losing_match_raises_its_pair(round: &Round) -> bool {
    let (player, banker) = pair_wins(round);
    let h = &round.hand;
    let (cards, pair) = match h.winner {
        Winner::Player => (&h.banker, banker),
        Winner::Banker => (&h.player, player),
        Winner::Tie => return false,
    };
    pair && matched(round, &cards[..2])
}

fn winning_and_losing(round: &Round) -> Option<(&[Card], &[Card], Bet, Bet)> {
    let h = &round.hand;
    match h.winner {
        Winner::Player => Some((&h.player, &h.banker, Bet::Player, Bet::Banker)),
        Winner::Banker => Some((&h.banker, &h.player, Bet::Banker, Bet::Player)),
        Winner::Tie => None,
    }
}

/// The fixtures, each a predicate on a coup giving the book it is recorded with.
type Want = (&'static str, fn(&Round) -> Option<BTreeMap<Bet, i64>>);

const WANTED: [Want; 10] = [
    // A losing match whose hallmarks raise no winning target: they tarnish (Q-H6).
    ("losing_match", |r| {
        let (win, lose, _, _) = winning_and_losing(r)?;
        (!matched(r, win) && matched(r, lose) && !losing_match_raises_its_pair(r))
            .then(|| stakes(&[Bet::Player, Bet::Banker]))
    }),
    // The losing hand's match raises its winning Pair, which the book does not back: neither
    // burnished nor tarnished, so the coup takes the plain branch (Q-H6).
    ("losing_hand_unbacked_pair", |r| {
        let (win, _, _, _) = winning_and_losing(r)?;
        (!matched(r, win) && losing_match_raises_its_pair(r))
            .then(|| stakes(&[Bet::Player, Bet::Banker]))
    }),
    ("unbacked_winning_hallmark", |r| {
        let (win, lose, _, losing) = winning_and_losing(r)?;
        (matched(r, win) && !matched(r, lose)).then(|| stakes(&[losing]))
    }),
    ("both_hands_boosted", |r| {
        let (win, lose, winning, _) = winning_and_losing(r)?;
        (matched(r, win) && matched(r, lose)).then(|| stakes(&[winning]))
    }),
    ("boosted_tie", |r| {
        (r.hand.winner == Winner::Tie && r.multiplier(Bet::Tie) > 1)
            .then(|| stakes(&[Bet::Player, Bet::Banker, Bet::Tie]))
    }),
    ("twice_matched", |r| {
        let h = &r.hand;
        let twice = |cards: &[Card]| {
            r.lightning
                .iter()
                .any(|l| cards.iter().filter(|c| **c == l.card).count() >= 2)
        };
        (twice(&h.player) || twice(&h.banker)).then(|| stakes(&[Bet::Player, Bet::Banker]))
    }),
    ("plain_4", |r| plain(r, 4)),
    ("plain_5", |r| plain(r, 5)),
    ("plain_6", |r| plain(r, 6)),
    ("plain_tie", |r| {
        (r.hand.winner == Winner::Tie && r.multiplier(Bet::Tie) == 1)
            .then(|| stakes(&[Bet::Player, Bet::Banker]))
    }),
];

fn plain(r: &Round, cards: usize) -> Option<BTreeMap<Bet, i64>> {
    let h = &r.hand;
    (h.winner != Winner::Tie
        && h.player.len() + h.banker.len() == cards
        && r.multiplier(Bet::Tie) == 1)
        .then(|| stakes(&[Bet::Player, Bet::Banker]))
}

/// The losing-match book on `both_hands_boosted`'s coup: only the losing hand's main is backed.
fn losing_book(round: &Round) -> BTreeMap<Bet, i64> {
    let Some((_, _, _, losing)) = winning_and_losing(round) else {
        unreachable!("both_hands_boosted is a Player or Banker win")
    };
    stakes(&[losing])
}

/// A Player 7♠ 7♥ 2♦ (6) over Banker K♣ 4♦ K♠ (4), the Player Pair, at the limits, with 7♠ and
/// 7♥ marked ×8 and 2♦ ×2: ×128 on Player and ×64 on the Pair bind the round profit cap.
fn capped_coup() -> (Round, BTreeMap<Bet, i64>) {
    let c = |rank, suit| Card { rank, suit };
    let assay = |card, multiplier| LightningCard { card, multiplier };
    let round = Round {
        hand: Hand {
            player: vec![c(7, 0), c(7, 1), c(2, 2)],
            banker: vec![c(13, 3), c(4, 2), c(13, 0)],
            winner: Winner::Player,
            natural: false,
        },
        lightning: vec![
            assay(c(7, 0), 8),
            assay(c(7, 1), 8),
            assay(c(2, 2), 2),
            assay(c(9, 3), 2),
            assay(c(12, 1), 3),
        ],
    };
    if let Err(e) = RULES.validate_round(&round) {
        unreachable!("the capped coup is a coup: {e}")
    }
    let book = BTreeMap::from([
        (Bet::Player, RULES.max(Bet::Player)),
        (Bet::PlayerPair, RULES.max(Bet::PlayerPair)),
    ]);
    (round, book)
}

fn capped() -> Value {
    let (round, book) = capped_coup();
    let mut fixture = public(&round, &book, 1, 1);
    fixture["constructed"] = json!("not reachable by seed search; built through the crate's Round and settled with its pay (Q175a)");
    fixture
}

/// The guide's second coup (worked.json `pair_coup`; grill Q-H6): Player 4♠ 4♥ (8) loses to
/// Banker 4♦ 5♣ (9) with 4♠ marked ×2, the Player and the Player Pair backed. The Player Pair
/// wins at ×2 on a hallmark of the losing hand.
fn losing_hand_pair_coup() -> (Round, BTreeMap<Bet, i64>) {
    let c = |rank, suit| Card { rank, suit };
    let assay = |card, multiplier| LightningCard { card, multiplier };
    let round = Round {
        hand: Hand {
            player: vec![c(4, 0), c(4, 1)],
            banker: vec![c(4, 2), c(5, 3)],
            winner: Winner::Banker,
            natural: true,
        },
        lightning: vec![
            assay(c(4, 0), 2),
            assay(c(13, 3), 2),
            assay(c(7, 2), 3),
            assay(c(9, 1), 5),
            assay(c(12, 0), 8),
        ],
    };
    if let Err(e) = RULES.validate_round(&round) {
        unreachable!("the losing-hand pair coup is a coup: {e}")
    }
    (round, stakes(&[Bet::Player, Bet::PlayerPair]))
}

fn losing_hand_pair() -> Value {
    let (round, book) = losing_hand_pair_coup();
    let mut fixture = public(&round, &book, 1, 1);
    fixture["constructed"] =
        json!("the guide's pair_coup, built through the crate's Round and settled with its pay");
    fixture
}

fn generate() -> Value {
    let mut found: BTreeMap<&str, Value> = BTreeMap::new();
    'search: for seed in 1..20_000_u64 {
        let mut table = Table::new(seed, &RULES);
        let (mut shoe, mut in_shoe) = (1, 0);
        for n in 1..=80_u64 {
            let before = table.cards_dealt;
            let round = table.next_round();
            if table.cards_dealt < before {
                shoe += 1;
                in_shoe = 0;
            }
            in_shoe += 1;
            for (name, want) in WANTED {
                if found.contains_key(name) {
                    continue;
                }
                if let Some(book) = want(&round) {
                    let mut fixture = public(&round, &book, shoe, in_shoe);
                    fixture["seed"] = json!(seed);
                    fixture["n"] = json!(n);
                    if name == "both_hands_boosted" {
                        let mut losing = public(&round, &losing_book(&round), shoe, in_shoe);
                        losing["seed"] = json!(seed);
                        losing["n"] = json!(n);
                        found.insert("both_hands_losing_match", losing);
                    }
                    found.insert(name, fixture);
                }
            }
            if WANTED.iter().all(|(name, _)| found.contains_key(name)) {
                break 'search;
            }
        }
    }
    found.insert("capped", capped());
    found.insert("losing_hand_pair", losing_hand_pair());
    json!({
        "source": "crates/edge-table-server/tests/golden_wealth_baccarat_seeds.rs; regenerate with `cargo test --test golden_wealth_baccarat_seeds -- --ignored`",
        "seeds": "craps_terminal::boosted_baccarat::rules::Table::new(seed, &golden_wealth_baccarat RULES); the nth next_round",
        "stakes": "atomic units (1,000 = 10.00 per stake)",
        "coups": found,
    })
}

fn write(name: &str, value: &Value) {
    let dir = fixtures();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        unreachable!("{}: {e}", dir.display())
    }
    let text = serde_json::to_string_pretty(value).unwrap_or_else(|e| unreachable!("{e}"));
    if let Err(e) = std::fs::write(dir.join(name), text + "\n") {
        unreachable!("{name}: {e}")
    }
}

fn read(name: &str) -> Value {
    let path = fixtures().join(name);
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| unreachable!("{}: {e} (regenerate with --ignored)", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("{name}: {e}"))
}

#[test]
#[ignore = "offline seed search: writes the planner's fixtures"]
fn search_seeds_and_write_the_fixtures() {
    write("coups.json", &generate());
    write("cadence.json", &cadence::table());
}

#[test]
fn every_committed_coup_replays_from_its_seed() {
    let committed = read("coups.json");
    let coups = committed["coups"].as_object().cloned().unwrap_or_default();
    assert!(coups.len() >= 13, "{} fixtures", coups.len());
    for (name, fixture) in coups {
        if name == "capped" {
            assert_eq!(fixture, capped(), "capped");
            continue;
        }
        if name == "losing_hand_pair" {
            assert_eq!(fixture, losing_hand_pair(), "losing_hand_pair");
            continue;
        }
        let seed = fixture["seed"]
            .as_u64()
            .unwrap_or_else(|| unreachable!("{name}: seed"));
        let n = fixture["n"]
            .as_u64()
            .unwrap_or_else(|| unreachable!("{name}: n"));
        let (round, shoe, in_shoe) = replay(seed, n);
        let book: BTreeMap<Bet, i64> = fixture["book"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(target, stake)| {
                let bet = Bet::ALL
                    .into_iter()
                    .find(|b| target_id(*b) == target)
                    .unwrap_or_else(|| unreachable!("{target}"));
                (bet, stake.as_i64().unwrap_or(0))
            })
            .collect();
        let mut again = public(&round, &book, shoe, in_shoe);
        again["seed"] = json!(seed);
        again["n"] = json!(n);
        assert_eq!(
            again, fixture,
            "{name} no longer replays from seed {seed}, coup {n}"
        );
    }
}

/// The book a fixture records, as the crate's targets.
fn book_of(fixture: &Value) -> BTreeMap<Bet, i64> {
    fixture["book"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(target, stake)| {
            let bet = Bet::ALL
                .into_iter()
                .find(|b| target_id(*b) == target)
                .unwrap_or_else(|| unreachable!("{target}"));
            (bet, stake.as_i64().unwrap_or(0))
        })
        .collect()
}

/// The planner's fixtures are the walking skeleton's served outcome, field for field (ADR
/// GW-0001): `pairs` and every arc's `marks` included, `returns` beside it.
#[test]
fn every_fixture_outcome_is_the_served_outcome() {
    let coups = read("coups.json")["coups"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    for (name, fixture) in coups {
        let (round, book, shoe, coup) = match name.as_str() {
            "capped" => {
                let (round, book) = capped_coup();
                (round, book, 1, 1)
            }
            "losing_hand_pair" => {
                let (round, book) = losing_hand_pair_coup();
                (round, book, 1, 1)
            }
            _ => {
                let seed = fixture["seed"].as_u64().unwrap_or_default();
                let n = fixture["n"].as_u64().unwrap_or_default();
                let (round, shoe, in_shoe) = replay(seed, n);
                (round, book_of(&fixture), shoe, in_shoe)
            }
        };
        let shoe = u32::try_from(shoe).unwrap_or_else(|e| unreachable!("{e}"));
        let coup = usize::try_from(coup).unwrap_or_else(|e| unreachable!("{e}"));
        let (mut served, returns) = outcome(&round, &book, &RULES, shoe, coup);
        assert_eq!(json!(returns), fixture["returns"], "{name}: returns");
        if let Some(served) = served.as_object_mut() {
            served.remove("returns");
        }
        assert_eq!(served, fixture["outcome"], "{name}: the served outcome");
        assert!(fixture["outcome"]["pairs"]["player"].is_boolean(), "{name}");
        assert!(fixture["outcome"]["pairs"]["banker"].is_boolean(), "{name}");
        for arc in fixture["outcome"]["arcs"].as_array().into_iter().flatten() {
            assert!(arc["marks"].is_object(), "{name}: {arc}");
        }
    }
}

#[test]
fn the_fixtures_are_the_rare_coups_they_name() {
    let coups = read("coups.json")["coups"].clone();
    let branch = |name: &str| {
        coups[name]["branch"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    assert_eq!(branch("losing_match"), "losing_match");
    assert_eq!(branch("losing_hand_unbacked_pair"), "plain_win");
    assert_eq!(branch("losing_hand_pair"), "boosted_win");
    // The pair coups' losing hand is a winning Pair the crate pays (Q-H6); the losing match's
    // hallmarks raise no winning Pair.
    let pairs = |name: &str| coups[name]["outcome"]["pairs"].clone();
    assert_eq!(
        pairs("losing_hand_pair"),
        json!({"player": true, "banker": false})
    );
    assert_eq!(
        coups["losing_hand_pair"]["returns"],
        json!({"player": 0, "player_pair": 19000})
    );
    let losing = |name: &str| {
        let o = &coups[name]["outcome"];
        if o["winner"] == "player" {
            "banker"
        } else {
            "player"
        }
    };
    assert_eq!(
        pairs("losing_hand_unbacked_pair")[losing("losing_hand_unbacked_pair")],
        json!(true)
    );
    assert_eq!(branch("unbacked_winning_hallmark"), "plain_win");
    assert_eq!(branch("both_hands_boosted"), "boosted_win");
    assert_eq!(branch("both_hands_losing_match"), "losing_match");
    assert_eq!(branch("boosted_tie"), "boosted_win");
    assert_eq!(branch("plain_tie"), "tie");
    assert_eq!(coups["capped"]["outcome"]["capped"], json!(true));
    for cards in [4, 5, 6] {
        let fixture = &coups[format!("plain_{cards}")];
        assert_eq!(fixture["cards"], json!(cards));
        assert_eq!(fixture["branch"], "plain_win");
    }
    // One assay card matched twice: two arcs share a card's identity and its mark compounds.
    let twice = &coups["twice_matched"]["outcome"];
    let arcs = twice["arcs"].as_array().cloned().unwrap_or_default();
    let identity = |a: &Value| {
        let hand = twice[a["spot"].as_str().unwrap_or_default()].clone();
        hand[usize::try_from(a["index"].as_u64().unwrap_or(0)).unwrap_or(0)].clone()
    };
    let repeated = arcs
        .iter()
        .enumerate()
        .any(|(i, a)| arcs[..i].iter().any(|b| identity(b) == identity(a)));
    assert!(repeated, "twice_matched: {arcs:?}");
}

#[test]
fn the_committed_cadence_fixture_is_the_served_table() {
    assert_eq!(read("cadence.json"), cadence::table());
}
