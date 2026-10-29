//! The lobby's listings (seam S1, spec "The lobby and listings"): every game has a slot from
//! the first seam ticket, listed in lobby order with its working title and round line; a table
//! that is not open yet says why and cannot be opened; and the projection and Runs lines are
//! the economy's own words. This file is the registry's own test, so it names every game.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    quote::types::GameId,
    run_pricing::{availability, UnavailableReason},
    run_projection::{method_slot, MethodSlot},
    units::Cents,
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    game::{Draws, GameRegistry, TableListing, TABLE_DRAWN_RUNS},
    runtime::FUNDED_LOCAL_DONATION,
    server::{Command, Identity, TableServer},
};
use serde_json::Value;

fn server(
    games: GameRegistry,
) -> (
    TableServer,
    edge_table_server::backend::local::JournalHandle,
) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    // The funded local profile (MB-27): on the stock ledger a table-drawn table whose smallest
    // book the house refuses is listed unavailable (`tests/mega_ball_listing.rs`).
    let ledger = LocalLedger::development(clock.clone(), [7; 32])
        .and_then(|ledger| ledger.with_house_donation(Cents(FUNDED_LOCAL_DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let journal = ledger.journal_handle();
    let server = TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    );
    (server, journal)
}

fn tables(server: &mut TableServer) -> Vec<Value> {
    let reply = server.execute("test", Command::ListTables).to_json();
    reply["ok"]["tables"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| unreachable!("{reply}"))
}

/// The lobby order the spec sets ("Slots"), with each table's working title (ADR 0008).
const LOBBY: [(&str, &str); 11] = [
    ("american-roulette", "American Roulette"),
    ("xxxtreme-lightning-roulette", "Stormglass Roulette"),
    ("dream-catcher", "Lantern Wheel"),
    ("mega-ball", "Gilt Ball"),
    ("craps", "Craps"),
    ("baccarat", "Baccarat"),
    ("golden-wealth-baccarat", "Touchstone Baccarat"),
    ("lightning-baccarat", "Baccarat with multiplier cards"),
    ("dragon-tiger", "Meridian Dragon Tiger"),
    ("blackjack", "Blackjack"),
    ("lightning-blackjack", "Leyden Twenty-One"),
];

const ARRIVING: &str = "Arriving: this table is being built";

/// The tables whose modules have landed; every other slot is arriving.
const OPEN: [&str; 11] = [
    "american-roulette",
    "xxxtreme-lightning-roulette",
    "dream-catcher",
    "mega-ball",
    "baccarat",
    "golden-wealth-baccarat",
    "craps",
    "dragon-tiger",
    "blackjack",
    "lightning-baccarat",
    "lightning-blackjack",
];

#[test]
fn the_lobby_lists_eleven_tables_in_order_each_open_or_arriving() {
    let (mut server, _) = server(GameRegistry::standard());
    let tables = tables(&mut server);
    let listed: Vec<(&str, &str)> = tables
        .iter()
        .map(|t| {
            (
                t["game"].as_str().unwrap_or(""),
                t["name"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(listed, LOBBY);
    for table in &tables {
        let round = table["round"].as_str().unwrap_or("");
        assert!(
            !round.is_empty() && !round.contains('\n'),
            "one round line: {table}"
        );
        if OPEN.contains(&table["game"].as_str().unwrap_or("")) {
            assert_eq!(table["available"], true, "{table}");
        }
        // A game whose module has landed is open with no reason; every other slot says why.
        if table["available"] == true {
            assert!(table["reason"].is_null(), "{table}");
        } else {
            assert_eq!(table["available"], false, "{table}");
            assert_eq!(table["reason"], ARRIVING, "{table}");
        }
    }
}

#[test]
fn every_projection_and_runs_line_is_the_economys_own() {
    let (mut server, _) = server(GameRegistry::standard());
    for table in tables(&mut server) {
        let id = table["game"].as_str().unwrap_or("");
        let game = GameId::from_ledger_name(id).unwrap_or_else(|| unreachable!("{id}"));
        let economy: Option<UnavailableReason> = availability(game).err();

        // Runs: offered where the economy prices them and the ledger draws the table's rounds
        // (CM-50's composer serves them); a table-drawn table commits none (S2,
        // `TABLE_DRAWN_RUNS`); otherwise the economy's disclosure. A game whose module cannot
        // yet play a priced Run withholds it in its listing with its own "Runs unavailable"
        // reason (SR-11 interim), so no Run is offered or drawn there.
        let withheld = economy.is_none()
            && table["runs"]["available"] == false
            && table["runs"]["reason"]
                .as_str()
                .is_some_and(|r| r.starts_with("Runs unavailable"));
        if !withheld {
            let table_drawn = GameRegistry::standard()
                .listing(id)
                .is_some_and(|listing| listing.draws == Draws::Table);
            let runs = match economy {
                Some(reason) => Some(reason.message()),
                None if table_drawn => Some(TABLE_DRAWN_RUNS),
                None => None,
            };
            assert_eq!(table["runs"]["available"], runs.is_none(), "{table}");
            assert_eq!(table["runs"]["reason"].as_str(), runs, "{table}");
        }

        // Projection: offered exactly where `project` has a method, otherwise the economy's
        // player-facing reason.
        let projected = method_slot(game) == MethodSlot::IndependentDraws;
        assert_eq!(table["projection"]["available"], projected, "{table}");
        if !projected {
            let reason = economy.unwrap_or_else(|| unreachable!("{id}: reserved but priced"));
            assert_eq!(table["projection"]["reason"], reason.message(), "{table}");
        }
    }
}

#[test]
fn the_listed_reasons_match_known_good_wording() {
    let (mut server, _) = server(GameRegistry::standard());
    let tables = tables(&mut server);
    let find = |id: &str| {
        tables
            .iter()
            .find(|t| t["game"] == id)
            .cloned()
            .unwrap_or_else(|| unreachable!("{id}"))
    };
    assert_eq!(
        find("baccarat")["runs"]["reason"],
        "Runs unavailable · rounds share a shoe"
    );
    assert_eq!(
        find("craps")["projection"]["reason"],
        "Runs unavailable · decision or contract policy"
    );
    assert_eq!(find("dream-catcher")["projection"]["available"], true);
    assert_eq!(find("american-roulette")["runs"]["available"], true);
}

#[test]
fn opening_an_arriving_table_is_refused_with_its_reason_and_writes_nothing() {
    // Every slot of the standard registry has landed, so the test lists its own arriving slot
    // in one game's place (a later registration replaces the earlier one in the lobby).
    let mut games = GameRegistry::standard();
    let arriving = GameId::from_ledger_name("golden-wealth-baccarat")
        .unwrap_or_else(|| unreachable!("golden-wealth-baccarat"));
    games.list(TableListing::arriving(arriving, "Touchstone Baccarat", "One coup"));
    let (mut server, journal) = server(games);
    let before = journal.envelopes().len();
    let refused = server
        .execute(
            "test",
            Command::OpenTable {
                game: "golden-wealth-baccarat".into(),
            },
        )
        .to_json();
    assert_eq!(refused["refused"]["rule"], "table_unavailable", "{refused}");
    assert_eq!(refused["refused"]["reason"], ARRIVING, "{refused}");
    assert!(refused["state"]["table"].is_null(), "{refused}");
    assert_eq!(
        journal.envelopes().len(),
        before,
        "the journal is unchanged"
    );

    let unknown = server
        .execute(
            "test",
            Command::OpenTable {
                game: "pachinko".into(),
            },
        )
        .to_json();
    assert_eq!(unknown["refused"]["rule"], "unknown_table", "{unknown}");
}

/// The reference's marks (ADR 0008; COREMINE ADR 0014), never in a displayed string.
const MARKS: [&str; 7] = [
    "first person",
    "evolution",
    "lightning",
    "xxxtreme",
    "dream catcher",
    "mega ball",
    "golden wealth",
];

#[test]
fn no_displayed_string_in_the_listings_carries_a_mark_of_the_reference() {
    let (mut server, _) = server(GameRegistry::standard());
    for table in tables(&mut server) {
        let shown = [
            &table["name"],
            &table["round"],
            &table["reason"],
            &table["projection"]["reason"],
            &table["runs"]["reason"],
        ];
        for text in shown.iter().filter_map(|value| value.as_str()) {
            let lower = text.to_lowercase();
            for mark in MARKS {
                assert!(!lower.contains(mark), "{mark:?} in {text:?} ({table})");
            }
        }
    }
}

#[test]
fn a_reload_reads_the_open_table_from_the_session() {
    // The page decides between the lobby and the table from `state`: no table before one
    // is opened, the opened game after.
    let (mut server, _) = server(GameRegistry::standard());
    let fresh = server.execute("test", Command::State).to_json();
    assert!(fresh["state"]["table"].is_null(), "{fresh}");
    server.execute(
        "test",
        Command::OpenTable {
            game: "american-roulette".into(),
        },
    );
    let back = server.execute("reloaded", Command::State).to_json();
    assert_eq!(
        back["state"]["table"]["game"], "american-roulette",
        "{back}"
    );
}

/// The price each tile's tag prints (S23; brand guide §7, "The math on the table"): the house
/// edge most of the table's bets carry, read from the economy's exact law rows, never typed,
/// with its quote-line terms naming each bet whose edge differs. A table that serves no
/// price is listed without one.
#[test]
fn a_priced_table_lists_the_edge_its_law_rows_give_and_its_quote_line_terms() {
    use craps_terminal::economy::{quote::registry::Registry, ratio::Ratio};
    let (mut server, _) = server(GameRegistry::standard());
    let tables = tables(&mut server);
    let roulette = tables
        .iter()
        .find(|t| t["game"] == "american-roulette")
        .unwrap_or_else(|| unreachable!("listed"));

    // The economy's own rows: every American Roulette bet but the five-number bet at 1/19.
    let registry = Registry::embedded().unwrap_or_else(|e| unreachable!("{e}"));
    let edge = |id: &str| registry.row(id).and_then(|row| row.edge);
    let one_in_19 = Ratio::new(1, 19).ok();
    assert_eq!(edge("american-roulette.red"), one_in_19);
    assert_eq!(edge("american-roulette.straight"), one_in_19);
    assert_eq!(edge("american-roulette.five"), Ratio::new(3, 38).ok());

    assert_eq!(roulette["price"]["edge"], "5.26%", "{roulette}");
    assert_eq!(
        roulette["price"]["terms"], "house edge on every bet but one · the five-number bet 7.89%",
        "{roulette}"
    );
    for table in &tables {
        let price = &table["price"];
        if price.is_null() {
            continue;
        }
        let edge = price["edge"].as_str().unwrap_or("");
        assert!(edge.ends_with('%') && !edge.contains(' '), "{table}");
        assert!(
            price["terms"]
                .as_str()
                .is_some_and(|t| t.starts_with("house edge on every bet")),
            "{table}"
        );
    }
}

/// `TablePrice::of` over the economy's rows (S23): the headline is the edge most bets carry,
/// each other bet is named in order, and an unknown or unpriced row gives no price.
#[test]
fn a_price_reads_its_headline_and_exceptions_from_the_law_rows() {
    use edge_table_server::price::{PriceError, PricedBet, TablePrice};
    let bet = |name, row| PricedBet { name, row };
    assert_eq!(
        TablePrice::of(&[bet("split", "xxxtreme.split"), bet("red", "xxxtreme.red")]),
        Ok(TablePrice {
            edge: "2.70%".into(),
            terms: "house edge on every bet".into(),
        })
    );
    assert_eq!(
        TablePrice::of(&[
            bet("pass", "craps.pass_come"),
            bet("field", "craps.field"),
            bet("come", "craps.pass_come"),
            bet("any seven", "craps.seven"),
        ]),
        Ok(TablePrice {
            edge: "1.41%".into(),
            terms:
                "house edge on every bet but two · the field bet 5.55% · the any seven bet 16.66%"
                    .into(),
        })
    );
    assert_eq!(
        TablePrice::of(&[bet("x", "no.such.row")]),
        Err(PriceError::UnknownRow("no.such.row".into()))
    );
    assert_eq!(
        TablePrice::of(&[bet("main", "lightning-blackjack.main")]),
        Err(PriceError::Unpriced("lightning-blackjack.main".into()))
    );
    assert_eq!(TablePrice::of(&[]), Err(PriceError::NoBets));
}
