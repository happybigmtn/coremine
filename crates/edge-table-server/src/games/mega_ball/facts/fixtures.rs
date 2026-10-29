//! The generated draw-facts fixtures (MB-17; ADR 0001, grill F32): rounds built by the rule
//! crate's `Generator` or laid out cell by cell, their outcome and returns through `Round`, and
//! their facts, for the browser's validator (MB-06), the mosaic and the reveal (MB-06, MB-08,
//! MB-20). `EDGE_WRITE_FIXTURES=1 cargo test -p edge-table-server --lib write_fixtures --
//! --ignored` rewrites them; `the_committed_fixtures_are_what_the_writer_writes` checks them.
use super::{facts, DrawFacts};
use craps_terminal::mega_ball::rules::{Generator, Mega, Round};
use serde::Serialize;
use std::{fs, path::PathBuf};

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/mega-ball/draw/fixtures/generated")
}

#[derive(Serialize)]
struct Gilt {
    number: u8,
    multiplier: u16,
}

/// The compact outcome (ADR 0001) as these fixtures carry it; MB-05 owns the served one.
#[derive(Serialize)]
struct Outcome {
    balls: Vec<u8>,
    gilt: Vec<Gilt>,
    /// Cards whose credited return is above zero.
    winning_cards: Vec<String>,
    /// Lines complete over every card.
    lines: usize,
    /// The most lines on one card.
    best_lines: usize,
    capped: bool,
    /// Each card's credited gross after the shared cap (`Round::returns`).
    returns: super::CardMap<i64>,
    /// Each card's gross before the cap (`Round::uncapped_returns`).
    uncapped: super::CardMap<i64>,
}

#[derive(Serialize)]
struct Fixture {
    name: &'static str,
    note: &'static str,
    price: i64,
    stake: i64,
    cards: super::CardMap<[u8; 25]>,
    outcome: Outcome,
    facts: DrawFacts,
    /// The settlement the Table Server emits for the round (MB-76): the gross is the credited
    /// returns' sum and the net is the gross less the stake charged, as `emit_settled` does.
    settled: Settled,
}

#[derive(Serialize)]
struct Settled {
    gross: i64,
    net: i64,
}

fn ids(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("card-{i}")).collect()
}

/// `n` generated cards and a generated draw, its gilt balls set to `multipliers` on the next
/// undrawn numbers.
fn generated(seed: u64, n: usize, price: i64, multipliers: &[u16]) -> Round {
    let mut generator = Generator::new(seed);
    let cards = (0..n).map(|_| generator.card()).collect::<Vec<_>>();
    let drawn = generator.round(cards, price);
    let spare = drawn
        .megas
        .iter()
        .map(|m| m.number)
        .chain((1..=51u8).filter(|b| !drawn.balls.contains(b)))
        .collect::<Vec<_>>();
    let mut megas = Vec::new();
    for (m, number) in multipliers.iter().zip(spare) {
        if megas.iter().all(|g: &Mega| g.number != number) {
            megas.push(Mega {
                number,
                multiplier: *m,
            });
        }
    }
    Round { megas, ..drawn }
}

/// One generated card whose `drawn` cells are among the twenty (the rest off the card) and
/// whose gilt balls lie on the given cells.
fn laid_out(seed: u64, price: i64, drawn: &[usize], gilt: &[(usize, u16)]) -> Round {
    let card = Generator::new(seed).card();
    let mut balls = drawn.iter().map(|i| card.numbers[*i]).collect::<Vec<_>>();
    balls.extend(
        (1..=51u8)
            .filter(|n| !card.numbers.contains(n))
            .take(20 - drawn.len()),
    );
    Round {
        megas: gilt
            .iter()
            .map(|(i, multiplier)| Mega {
                number: card.numbers[*i],
                multiplier: *multiplier,
            })
            .collect(),
        cards: vec![card],
        stake_cents: price,
        balls,
    }
}

/// The first seed from `from` whose generated round satisfies `want`.
fn first(from: u64, n: usize, price: i64, ms: &[u16], want: impl Fn(&Round) -> bool) -> Round {
    (from..from + 10_000)
        .map(|seed| generated(seed, n, price, ms))
        .find(|r| want(r))
        .unwrap_or_else(|| unreachable!("no seed from {from} fits"))
}

fn credited(r: &Round) -> Vec<i64> {
    r.returns().unwrap_or_else(|e| unreachable!("{e}"))
}

fn fixture(name: &'static str, note: &'static str, r: &Round) -> Fixture {
    let ids = ids(r.cards.len());
    let drawn = r
        .balls
        .iter()
        .copied()
        .chain(r.megas.iter().map(|m| m.number))
        .collect::<Vec<_>>();
    let lines = r
        .cards
        .iter()
        .map(|c| c.lines(&drawn).len())
        .collect::<Vec<_>>();
    let returns = credited(r);
    let uncapped = r.uncapped_returns();
    let stake = r.stake_cents * i64::try_from(r.cards.len()).unwrap_or(0);
    let gross: i64 = returns.iter().sum();
    Fixture {
        name,
        note,
        price: r.stake_cents,
        stake,
        cards: super::CardMap(
            ids.iter()
                .cloned()
                .zip(r.cards.iter().map(|c| c.numbers))
                .collect(),
        ),
        outcome: Outcome {
            balls: r.balls.clone(),
            gilt: r
                .megas
                .iter()
                .map(|m| Gilt {
                    number: m.number,
                    multiplier: m.multiplier,
                })
                .collect(),
            winning_cards: ids
                .iter()
                .zip(&returns)
                .filter(|(_, g)| **g > 0)
                .map(|(id, _)| id.clone())
                .collect(),
            lines: lines.iter().sum(),
            best_lines: lines.iter().copied().max().unwrap_or(0),
            capped: returns != uncapped,
            returns: super::CardMap(ids.iter().cloned().zip(returns).collect()),
            uncapped: super::CardMap(ids.iter().cloned().zip(uncapped).collect()),
        },
        facts: facts(&ids, r).unwrap_or_else(|e| unreachable!("{e}")),
        settled: Settled {
            gross,
            net: gross - stake,
        },
    }
}

/// Every fixture, by file name, as the writer writes it.
fn all() -> Vec<(String, String)> {
    let total = |r: &Round| credited(r).iter().sum::<i64>();
    let stake = |r: &Round| r.stake_cents * i64::try_from(r.cards.len()).unwrap_or(0);
    let rounds = [
        fixture(
            "one-card-one-gilt",
            "one card, one gilt ball; generated draw",
            &generated(1, 1, 20, &[10]),
        ),
        fixture(
            "ten-cards-two-gilt",
            "ten cards, two gilt balls; generated draw",
            &generated(2, 10, 20, &[25, 5]),
        ),
        fixture(
            "hundred-cards-one-gilt",
            "a hundred cards, one gilt ball; generated draw",
            &generated(3, 100, 100, &[15]),
        ),
        fixture(
            "four-hundred-cards-two-gilt",
            "four hundred cards, two gilt balls; generated draw (the largest book)",
            &generated(4, 400, 100, &[50, 100]),
        ),
        fixture(
            "win",
            "ten cards, one gilt ball; the first generated draw whose returns exceed the stake",
            &first(100, 10, 50, &[20], |r| total(r) > stake(r)),
        ),
        fixture(
            "returned",
            "ten cards, one gilt ball; the first generated draw whose returns are above zero and \
             below the stake (MB-08's RETURNED branch)",
            &first(200, 10, 20, &[5], |r| (1..stake(r)).contains(&total(r))),
        ),
        fixture(
            "push",
            "one card; the middle row complete in the twenty, the gilt ball off the card: one \
             line returns the price",
            &laid_out(5, 100, &[2, 7, 17, 22], &[]).with_gilt_off_card(10),
        ),
        fixture(
            "gilded-multi-line",
            "one card; the middle row and middle column, the gilt ball completing the row: two \
             lines at ×20",
            &laid_out(6, 100, &[2, 7, 17, 10, 11, 13, 14], &[(22, 20)]),
        ),
        fixture(
            "capped",
            "one card at 100.00; four rows, the gilt ball completing the fourth at ×100: the \
             shared round cap divides the return",
            &laid_out(
                7,
                10_000,
                &[
                    0, 5, 10, 15, 20, 1, 6, 11, 16, 21, 2, 7, 17, 22, 3, 8, 13, 18,
                ],
                &[(23, 100)],
            ),
        ),
    ];
    rounds
        .iter()
        .map(|f| {
            let json = serde_json::to_string(f).unwrap_or_else(|e| unreachable!("{e}"));
            (format!("{}.json", f.name), json + "\n")
        })
        .collect()
}

trait GiltOffCard {
    fn with_gilt_off_card(self, multiplier: u16) -> Round;
}

impl GiltOffCard for Round {
    /// The round with one gilt ball on the first number neither drawn nor on any card.
    fn with_gilt_off_card(mut self, multiplier: u16) -> Round {
        let number = (1..=51u8)
            .find(|n| !self.balls.contains(n) && self.cards.iter().all(|c| !c.numbers.contains(n)))
            .unwrap_or_else(|| unreachable!("a 24-number card leaves free numbers"));
        self.megas.push(Mega { number, multiplier });
        self
    }
}

#[test]
#[ignore = "writes the fixtures: EDGE_WRITE_FIXTURES=1"]
fn write_fixtures() {
    if std::env::var("EDGE_WRITE_FIXTURES").as_deref() != Ok("1") {
        return;
    }
    let dir = dir();
    fs::create_dir_all(&dir).unwrap_or_else(|e| unreachable!("{e}"));
    for (name, json) in all() {
        fs::write(dir.join(name), json).unwrap_or_else(|e| unreachable!("{e}"));
    }
}

#[test]
fn the_committed_fixtures_are_what_the_writer_writes() {
    let mut committed = fs::read_dir(dir())
        .unwrap_or_else(|e| unreachable!("{e}: run the writer"))
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| {
            std::path::Path::new(n)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect::<Vec<_>>();
    committed.sort();
    let mut written = all();
    written.sort();
    assert_eq!(
        committed,
        written.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>()
    );
    for (name, json) in written {
        let on_disk = fs::read_to_string(dir().join(&name)).unwrap_or_default();
        assert!(
            on_disk == json,
            "{name} differs from the writer's: rewrite it"
        );
    }
}

#[test]
fn the_fixtures_cover_the_cases_their_names_claim() {
    let parsed = all()
        .into_iter()
        .map(|(name, json)| {
            let v: serde_json::Value =
                serde_json::from_str(&json).unwrap_or_else(|e| unreachable!("{e}"));
            (name, v)
        })
        .collect::<Vec<_>>();
    let get = |name: &str| {
        parsed
            .iter()
            .find(|(n, _)| n == &format!("{name}.json"))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let sum = |v: &serde_json::Value| {
        v["outcome"]["returns"].as_object().map_or(0, |o| {
            o.values()
                .filter_map(serde_json::Value::as_i64)
                .sum::<i64>()
        })
    };
    let cards = |v: &serde_json::Value| v["cards"].as_object().map_or(0, serde_json::Map::len);
    let gilt = |v: &serde_json::Value| v["outcome"]["gilt"].as_array().map_or(0, Vec::len);
    for (name, n, g) in [
        ("one-card-one-gilt", 1, 1),
        ("ten-cards-two-gilt", 10, 2),
        ("hundred-cards-one-gilt", 100, 1),
        ("four-hundred-cards-two-gilt", 400, 2),
    ] {
        assert_eq!((cards(&get(name)), gilt(&get(name))), (n, g), "{name}");
    }
    let win = get("win");
    assert!(sum(&win) > win["stake"].as_i64().unwrap_or(i64::MAX));
    let push = get("push");
    assert_eq!(sum(&push), push["price"].as_i64().unwrap_or(0));
    assert_eq!(push["outcome"]["lines"], 1);
    // MB-76: the settlement each fixture carries is the one its returns and stake make.
    for (name, v) in &parsed {
        let gross = v["settled"]["gross"].as_i64();
        assert_eq!(gross, Some(sum(v)), "{name}");
        assert_eq!(
            v["settled"]["net"].as_i64(),
            Some(sum(v) - v["stake"].as_i64().unwrap_or(0)),
            "{name}"
        );
    }
    assert_eq!(push["settled"]["net"], 0);
    let returned = get("returned");
    let (gross, stake) = (
        returned["settled"]["gross"].as_i64().unwrap_or(0),
        returned["stake"].as_i64().unwrap_or(0),
    );
    assert!(
        0 < gross && gross < stake,
        "a returned stake: {gross} of {stake}"
    );
    assert!(win["settled"]["net"].as_i64().unwrap_or(0) > 0);
    let gilded = get("gilded-multi-line");
    assert_eq!(gilded["outcome"]["best_lines"], 2);
    assert_eq!(gilded["facts"]["steps"][22]["gilded"][0][1], 20);
    assert_eq!(sum(&gilded), 100 * 5 * 20);
    let capped = get("capped");
    assert_eq!(capped["facts"]["capped"], true);
    assert_eq!(capped["outcome"]["capped"], true);
    assert_eq!(sum(&capped), 50_000_000);
    for (name, v) in &parsed {
        let back: Result<DrawFacts, _> = serde_json::from_value(v["facts"].clone());
        assert!(back.is_ok(), "{name}: the facts read back as DrawFacts");
    }
}

fn parse<T: serde::de::DeserializeOwned>(x: &serde_json::Value) -> T {
    serde_json::from_value(x.clone()).unwrap_or_else(|e| unreachable!("{e}"))
}

/// MB-06's hand-written fixtures say they are cross-checked by these facts: rebuilt from their
/// cards, price and outcome, the facts this module computes are the facts they hold.
#[test]
fn the_hand_written_fixtures_hold_the_facts_this_module_computes() {
    let hand = dir().join("../hand");
    let mut names = fs::read_dir(&hand)
        .unwrap_or_else(|e| unreachable!("{e}"))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect::<Vec<_>>();
    names.sort();
    assert!(!names.is_empty());
    for path in names {
        let v: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap_or_default())
                .unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
        let cards = v["cards"].as_object().cloned().unwrap_or_default();
        let ids = cards.keys().cloned().collect::<Vec<_>>();
        let round = Round {
            cards: cards
                .values()
                .map(|n| craps_terminal::mega_ball::rules::Card { numbers: parse(n) })
                .collect(),
            stake_cents: v["price"].as_i64().unwrap_or(0),
            balls: parse(&v["outcome"]["balls"]),
            megas: v["outcome"]["gilt"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|g| Mega {
                    number: parse(&g["number"]),
                    multiplier: parse(&g["multiplier"]),
                })
                .collect(),
        };
        let computed =
            serde_json::to_value(facts(&ids, &round).unwrap_or_else(|e| unreachable!("{e}")))
                .unwrap_or_default();
        assert_eq!(computed, v["facts"], "{}", path.display());
    }
}
