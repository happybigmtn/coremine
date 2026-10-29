//! The roster artifact of this table and the module's displayed strings. Expected values
//! are the spec's (user story 4, grill Q13, Q16, Q17, Q41), not the generator's.
use edge_table_server::{
    games::lightning_baccarat::{
        module::LightningBaccarat,
        refusals::Refusal,
        roster::{self, RosterArtifact},
        GAME,
    },
    protocol::PublicBook,
};

fn artifact() -> RosterArtifact {
    roster::artifact(&GAME)
}

#[test]
fn lists_the_five_targets_with_names_payout_lines_and_limits() {
    let artifact = artifact();
    assert_eq!(artifact.game, "lightning-baccarat");
    assert_eq!(artifact.name, "Baccarat with multiplier cards");
    let rows: Vec<(&str, &str, &str, &str, i64, bool)> = artifact
        .targets
        .iter()
        .map(|t| {
            (
                t.id.as_str(),
                t.name.as_str(),
                t.printed.as_str(),
                t.payout_line.as_str(),
                t.limit,
                t.pair,
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("player", "Player", "1:1", "1:1 × charge", 200_000, false),
            (
                "banker",
                "Banker",
                "0.95:1",
                "0.95 + 1:1 × charge",
                200_000,
                false
            ),
            ("tie", "Tie", "5:1", "5:1 × charge", 25_000, false),
            (
                "player_pair",
                "Player Pair",
                "9:1",
                "9:1 × charge",
                50_000,
                true
            ),
            (
                "banker_pair",
                "Banker Pair",
                "9:1",
                "9:1 × charge",
                50_000,
                true
            ),
        ]
    );
}

#[test]
fn the_table_rules_are_the_published_ones() {
    let table = artifact().table;
    assert_eq!(table.stake_quantum, 100);
    assert_eq!(table.chips, [100, 200, 500, 2_500, 10_000, 50_000, 100_000]);
    assert_eq!(table.fee_divisor, 5);
    assert_eq!(table.table_limit, 2 * 200_000 + 25_000 + 2 * 50_000);
    assert_eq!((table.late_shoe_cards, table.pair_share_divisor), (312, 5));
}

#[test]
fn ids_round_trip_through_the_rules_roster() {
    for target in artifact().targets {
        let bet = roster::bet(&target.id).unwrap_or_else(|| unreachable!("{}", target.id));
        assert_eq!(roster::target_id(bet), target.id);
    }
    assert_eq!(roster::bet("red"), None);
}

#[test]
fn the_checked_in_artifact_is_the_generated_one() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/artifacts/lightning-baccarat-roster.json"
    );
    let generated = roster::artifact_json(&GAME).unwrap_or_else(|e| unreachable!("{e}"));
    if std::env::var_os("EDGE_WRITE_ARTIFACTS").is_some() {
        std::fs::write(path, &generated).unwrap_or_else(|e| unreachable!("{e}"));
    }
    let checked_in = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        checked_in == generated,
        "{path} is stale: regenerate with EDGE_WRITE_ARTIFACTS=1 cargo test -p edge-table-server --test lightning_baccarat_roster"
    );
}

#[test]
fn a_target_quote_names_the_spot_its_payout_and_limits() {
    let mut table = LightningBaccarat::new(3);
    table.open(10_000);
    let quote = table
        .target_quote("tie")
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(
        (
            quote.id.as_str(),
            quote.name.as_str(),
            quote.payout.as_str()
        ),
        ("tie", "Tie", "5:1 × charge")
    );
    assert_eq!(
        (quote.stake, quote.chip, quote.limit, quote.live_max),
        (0, 100, 25_000, 25_000)
    );
    assert_eq!(
        table.target_quote("straight-17").map_err(|r| r.rule).err(),
        Some("unknown_target".to_owned())
    );
}

#[test]
fn a_favourite_counts_the_fewest_chips_and_names_its_targets() {
    let table = LightningBaccarat::new(3);
    // 1,601.00 = 1,000 + 500 + 100 + 1; 3.00 = 2 + 1.
    let book = PublicBook::from([("banker".to_owned(), 160_100), ("tie".to_owned(), 300)]);
    let facts = table
        .describe_book(&book)
        .unwrap_or_else(|r| unreachable!("{r:?}"));
    assert_eq!(facts.chips, 6);
    // The drawer names the targets the book holds, in roster order (LB-11).
    assert_eq!(facts.numbers, ["Banker", "Tie"]);
}

/// The reference's marks and other currencies (Q10, F23), compared without case.
const MARKS: [&str; 7] = [
    "first person",
    "evolution",
    "lightning",
    "xxxtreme",
    "golden wealth",
    "$",
    "usd",
];

fn assert_unmarked(text: &str) {
    let lower = text.to_lowercase();
    for mark in MARKS {
        assert!(!lower.contains(mark), "{text:?} carries {mark:?}");
    }
}

#[test]
fn no_refusal_text_or_displayed_string_carries_a_mark() {
    let refusals = [
        Refusal::UnknownTarget,
        Refusal::TargetLimit { limit: 25_000 },
        Refusal::BelowStep { quantum: 100 },
        Refusal::InsufficientBalance,
        Refusal::PairLateShoe { limit: 200 },
        Refusal::PairDependent,
        Refusal::NothingOnTarget,
        Refusal::NothingToUndo,
        Refusal::EmptyBook,
        Refusal::BookNotEmpty,
        Refusal::NoPreviousBook,
        Refusal::BetsClosed,
        Refusal::ChipUnavailable { value: 1 },
        Refusal::NotAtThisTable,
        Refusal::Unnamed,
    ];
    for refusal in refusals {
        assert_unmarked(&refusal.to_string());
        assert_unmarked(refusal.code());
    }
    let artifact = artifact();
    assert_unmarked(&artifact.name);
    assert_unmarked(GAME.round);
    for target in &artifact.targets {
        for text in [
            &target.name,
            &target.printed,
            &target.payout_line,
            &target.family,
        ] {
            assert_unmarked(text);
        }
    }
    let table = LightningBaccarat::new(3);
    for id in ["player", "banker", "tie", "player_pair", "banker_pair"] {
        let quote = table
            .target_quote(id)
            .unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_unmarked(&quote.name);
        assert_unmarked(&quote.payout);
    }
}
