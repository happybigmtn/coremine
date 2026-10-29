//! LB-11: statistics read the public coup alone, with session counts and current-shoe roads.
use edge_table_server::games::lightning_baccarat::statistics::statistics;
use serde_json::{json, Value};

fn player(shoe: u64, coup: u64) -> Value {
    json!({
        "shoe": shoe, "coup": coup,
        "player": [{"rank":"4", "suit":"S"}, {"rank":"4", "suit":"H"}],
        "banker": [{"rank":"3", "suit":"D"}, {"rank":"2", "suit":"C"}],
        "totals": {"player":8, "banker":5}, "winner":"player", "natural":true,
        "charged": [
            {"card":{"rank":"4", "suit":"S"}, "charge":2},
            {"card":{"rank":"3", "suit":"D"}, "charge":8},
            {"card":{"rank":"2", "suit":"C"}, "charge":8}
        ],
        "arcs": [{"spot":"player", "index":0, "charge":2},
            {"spot":"banker", "index":0, "charge":8},
            {"spot":"banker", "index":1, "charge":8}],
        "charges":{"player":2, "banker":64, "tie":128, "player_pair":2, "banker_pair":64}
    })
}

fn banker(shoe: u64, coup: u64) -> Value {
    json!({
        "shoe":shoe, "coup":coup,
        "player":[{"rank":"2","suit":"S"},{"rank":"3","suit":"H"}],
        "banker":[{"rank":"4","suit":"D"},{"rank":"4","suit":"C"}],
        "totals":{"player":5,"banker":8}, "winner":"banker", "natural":true,
        "charged":[{"card":{"rank":"4","suit":"D"},"charge":8}],
        "arcs":[{"spot":"banker","index":0,"charge":8}],
        "charges":{"player":1,"banker":8,"tie":8,"player_pair":1,"banker_pair":8}
    })
}

fn tie(shoe: u64, coup: u64) -> Value {
    json!({
        "shoe":shoe, "coup":coup,
        "player":[{"rank":"3","suit":"S"},{"rank":"4","suit":"H"}],
        "banker":[{"rank":"2","suit":"D"},{"rank":"5","suit":"C"}],
        "totals":{"player":7,"banker":7}, "winner":"tie", "natural":false,
        "charged":[{"card":{"rank":"3","suit":"S"},"charge":4}],
        "arcs":[{"spot":"player","index":0,"charge":4}],
        "charges":{"player":4,"banker":1,"tie":4,"player_pair":4,"banker_pair":1}
    })
}

fn of(history: &[Value]) -> Value {
    serde_json::to_value(statistics(history).unwrap_or_else(|e| unreachable!("{e:?}")))
        .unwrap_or_else(|e| unreachable!("{e}"))
}

#[test]
fn all_requested_session_metrics_count_public_coups() {
    let stats = of(&[banker(2, 1), tie(1, 2), player(1, 1)]);
    assert_eq!(stats["coups"], 3);
    assert_eq!(stats["wins"], json!({"player":1,"banker":1,"tie":1}));
    assert_eq!(stats["naturals"], 2);
    assert_eq!(stats["pairs"], json!({"player":1,"banker":1}));
    assert_eq!(stats["charged_cards_seen"], 5);
    assert_eq!(stats["arcs"], 5);
    assert_eq!(stats["coups_with_arc"], 3);
    assert_eq!(stats["highest_compound_charge"], 8);
}

#[test]
fn highest_charge_excludes_losing_targets_and_pushed_main_bets() {
    // player(1, 1)'s losing Banker and Tie targets carry 64 and 128; only winners count.
    assert_eq!(of(&[player(1, 1)])["highest_compound_charge"], 2);
    // A valid tie with charged cards in both hands: Player 3S x4 and Banker 5C x8.
    // Rust pushes both main bets (charges 4 and 8) and pays Tie at 4 x 8 = 32. A pushed
    // main charge never exceeds Tie's on a valid coup, so the figure is the Tie's charge.
    let mut pushed = tie(1, 1);
    pushed["charged"] = json!([
        {"card":{"rank":"3","suit":"S"},"charge":4},
        {"card":{"rank":"5","suit":"C"},"charge":8}
    ]);
    pushed["arcs"] = json!([{"spot":"player","index":0,"charge":4},
        {"spot":"banker","index":1,"charge":8}]);
    pushed["charges"] = json!({"player":4,"banker":8,"tie":32,"player_pair":4,"banker_pair":8});
    let stats = of(&[pushed]);
    assert_eq!(stats["wins"], json!({"player":0,"banker":0,"tie":1}));
    assert_eq!(stats["pairs"], json!({"player":0,"banker":0}));
    assert_eq!(stats["highest_compound_charge"], 32);
}

#[test]
fn a_winning_pair_counts_even_when_its_side_loses() {
    let mut outcome = player(1, 1);
    outcome["banker"] = json!([{"rank":"2","suit":"D"},{"rank":"2","suit":"C"}]);
    outcome["totals"]["banker"] = json!(4);
    outcome["charged"] = json!([{ "card":{"rank":"2","suit":"D"},"charge":8 }]);
    outcome["arcs"] = json!([{"spot":"banker","index":0,"charge":8}]);
    outcome["charges"] = json!({"player":1,"banker":8,"tie":8,"player_pair":1,"banker_pair":8});
    let stats = of(&[outcome]);
    assert_eq!(stats["pairs"], json!({"player":1,"banker":1}));
    assert_eq!(stats["highest_compound_charge"], 8);
}

#[test]
fn roads_use_only_the_newest_shoe_in_chronological_order() {
    let stats = of(&[banker(2, 3), tie(2, 2), player(2, 1), banker(1, 1)]);
    assert_eq!(stats["coups"], 4, "session counts survive the shuffle");
    assert_eq!(stats["shoe"], 2);
    assert_eq!(stats["bead_road"][0][0]["winner"], "player");
    assert_eq!(stats["bead_road"][0][1]["winner"], "tie");
    assert_eq!(stats["bead_road"][0][2]["winner"], "banker");
    assert_eq!(stats["bead_road"][0][3], Value::Null);
    assert_eq!(stats["big_road"][0][0], json!({"winner":"player","ties":1}));
    assert_eq!(stats["big_road"][1][0], json!({"winner":"banker","ties":0}));
    assert_eq!(stats["big_road_latest"], json!([1, 0]), "the newest result's cell, for a window to keep in view");
}

#[test]
fn roads_stop_at_a_reopened_table_whose_shoe_shares_the_number() {
    // Newest first: this table's shoe 1 (coups 2, 1), then an earlier table's shoe 1,
    // which restarted the numbering when the table was opened again.
    let stats = of(&[banker(1, 2), player(1, 1), tie(1, 4), banker(1, 3)]);
    assert_eq!(stats["coups"], 4, "session counts keep every coup");
    assert_eq!(stats["shoe"], 1);
    let beads: Vec<&Value> = stats["bead_road"][0]
        .as_array()
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(beads[0]["winner"], "player");
    assert_eq!(beads[1]["winner"], "banker");
    assert_eq!(
        beads[2],
        &Value::Null,
        "the earlier table's coups are not this shoe"
    );
}

#[test]
fn the_shoe_counts_tally_the_roads_coups_by_side() {
    let stats = of(&[
        tie(2, 4),
        banker(2, 3),
        tie(2, 2),
        player(2, 1),
        banker(1, 9),
    ]);
    assert_eq!(
        stats["shoe_counts"],
        json!({"coups":4, "player":1, "banker":1, "tie":2})
    );
}

#[test]
fn an_empty_session_has_zero_counts_and_empty_roads() {
    assert_eq!(
        of(&[]),
        json!({
            "coups":0, "spins":0, "note":"Past coups do not change the next coup.",
            "wins":{"player":0,"banker":0,"tie":0}, "naturals":0,
            "pairs":{"player":0,"banker":0}, "charged_cards_seen":0,"arcs":0,
            "coups_with_arc":0,"highest_compound_charge":0,"shoe":null,
            "shoe_counts":{"coups":0,"player":0,"banker":0,"tie":0},
            "bead_road":[],"big_road":[],"big_road_latest":null
        })
    );
}

#[test]
fn an_unmatched_gallery_card_counts_as_seen_without_an_arc() {
    let mut outcome = player(1, 1);
    outcome["charged"] = json!([{ "card":{"rank":"A","suit":"C"},"charge":2 }]);
    outcome["arcs"] = json!([]);
    outcome["charges"] = json!({"player":1,"banker":1,"tie":1,"player_pair":1,"banker_pair":1});
    let stats = of(&[outcome]);
    assert_eq!(stats["charged_cards_seen"], 1);
    assert_eq!(stats["arcs"], 0);
    assert_eq!(stats["coups_with_arc"], 0);
    assert_eq!(stats["highest_compound_charge"], 1);
}

#[test]
fn malformed_public_outcomes_are_refused_instead_of_silently_dropped() {
    let mut broken = Vec::new();
    broken.push(Value::Null);
    broken.push(json!({"winner":"player"}));
    for (field, value) in [
        ("winner", json!("dragon")),
        ("shoe", json!(0)),
        ("coup", json!(-1)),
        ("natural", json!("yes")),
        ("charged", json!([])),
        ("arcs", json!({})),
        ("charges", json!({})),
        ("player", json!([])),
    ] {
        let mut outcome = player(1, 1);
        outcome[field] = value;
        broken.push(outcome);
    }
    let mut invalid_card = player(1, 1);
    invalid_card["player"][0]["rank"] = json!("14");
    broken.push(invalid_card);
    for outcome in broken {
        let Err(refusal) = statistics(std::slice::from_ref(&outcome)) else {
            unreachable!("malformed public outcome accepted: {outcome}");
        };
        assert_eq!(refusal.rule, "foreign_outcome", "{outcome}");
    }
}

#[test]
fn unsupported_charges_are_refused_by_the_authored_rules_before_settlement() {
    let mut outcome = player(1, 1);
    outcome["charged"][0]["charge"] = json!(65535);
    let Err(refusal) = statistics(&[outcome]) else {
        unreachable!("unsupported multiplier cannot enter pay");
    };
    assert_eq!(refusal.rule, "foreign_outcome");
}

#[test]
fn the_module_hook_matches_the_projection_and_keeps_the_composed_book() {
    use edge_table_server::{
        game::GameCommand, games::lightning_baccarat::module::LightningBaccarat,
    };
    let mut table = LightningBaccarat::new(11);
    table.open(10_000);
    table
        .command(&GameCommand::Place {
            target: "player".into(),
            chips: 1,
        })
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    let before = (
        table.public_book(),
        table.previous_book(),
        table.model().balance(),
        table.model().total_bet(),
        table.model().chip(),
        table.model().phase(),
        table.model().table().cards_dealt,
        table.model().table().rounds,
    );
    let history = [player(1, 1)];
    // The hook passes the live table: it has dealt no coup of its shoe 1, so the history's
    // coup counts in the session's figures but its roads are not this table's (LB-11).
    let mut live = edge_table_server::games::lightning_baccarat::statistics::ShoeRoads::default();
    live.follow(1);
    let hooked = table.statistics(&history);
    assert_eq!(
        hooked,
        edge_table_server::games::lightning_baccarat::statistics::statistics_at(
            &history,
            Some(&live)
        )
    );
    let (hooked, projected) = (
        hooked.unwrap_or_default(),
        statistics(&history).unwrap_or_default(),
    );
    for figure in [
        "coups",
        "wins",
        "naturals",
        "pairs",
        "charged_cards_seen",
        "arcs",
        "highest_compound_charge",
    ] {
        assert_eq!(hooked[figure], projected[figure], "{figure}");
    }
    assert_eq!(hooked["shoe_counts"]["coups"], 0);
    assert!(table.statistics(&[Value::Null]).is_err());
    let after = (
        table.public_book(),
        table.previous_book(),
        table.model().balance(),
        table.model().total_bet(),
        table.model().chip(),
        table.model().phase(),
        table.model().table().cards_dealt,
        table.model().table().rounds,
    );
    assert_eq!(after, before);
    table
        .command(&GameCommand::Undo)
        .unwrap_or_else(|e| unreachable!("{e:?}"));
    assert!(table.public_book().is_empty());
    assert_eq!(table.model().balance(), 10_000);
}

fn public_card(card: craps_terminal::baccarat::rules::Card) -> Value {
    const RANKS: [&str; 13] = [
        "A", "2", "3", "4", "5", "6", "7", "8", "9", "10", "J", "Q", "K",
    ];
    const SUITS: [&str; 4] = ["S", "H", "D", "C"];
    json!({"rank":RANKS[usize::from(card.rank)-1],"suit":SUITS[usize::from(card.suit)]})
}

/// Test-only public projection while LB-02's real outcome producer is unavailable.
fn public_round(round: &craps_terminal::boosted_baccarat::rules::Round, coup: u64) -> Value {
    use craps_terminal::baccarat::rules::{score, Winner};
    use craps_terminal::boosted_baccarat::rules::Bet;
    use edge_table_server::games::lightning_baccarat::roster::target_id;
    let mut arcs = Vec::new();
    for (spot, cards) in [
        ("player", &round.hand.player),
        ("banker", &round.hand.banker),
    ] {
        for (index, card) in cards.iter().enumerate() {
            if let Some(selected) = round
                .lightning
                .iter()
                .find(|selected| selected.card == *card)
            {
                arcs.push(json!({"spot":spot,"index":index,"charge":selected.multiplier}));
            }
        }
    }
    let charges: std::collections::BTreeMap<String, i64> = Bet::ALL
        .into_iter()
        .map(|bet| (target_id(bet), round.multiplier(bet)))
        .collect();
    json!({
        "shoe":1,"coup":coup,
        "player":round.hand.player.iter().copied().map(public_card).collect::<Vec<_>>(),
        "banker":round.hand.banker.iter().copied().map(public_card).collect::<Vec<_>>(),
        "totals":{"player":score(&round.hand.player),"banker":score(&round.hand.banker)},
        "winner":match round.hand.winner { Winner::Player=>"player",Winner::Banker=>"banker",Winner::Tie=>"tie" },
        "natural":round.hand.natural,
        "charged":round.lightning.iter().map(|selected| json!({"card":public_card(selected.card),"charge":selected.multiplier})).collect::<Vec<_>>(),
        "arcs":arcs,"charges":charges,
    })
}

#[test]
fn forty_real_rust_coups_project_to_the_same_public_counts() {
    use craps_terminal::baccarat::rules::Winner;
    use craps_terminal::boosted_baccarat::rules::{pay, Bet, Table};
    use edge_table_server::games::lightning_baccarat::GAME;
    let mut table = Table::new(11, GAME.rules);
    let unit_book = Bet::ALL.into_iter().map(|bet| (bet, 100)).collect();
    let mut history = Vec::new();
    let mut wins = [0; 3];
    let mut pairs = [0; 2];
    let mut naturals = 0;
    let mut charged_cards = 0;
    let mut arcs = 0;
    let mut coups_with_arc = 0;
    let mut highest_charge = 0;
    let mut chronological_winners = Vec::new();
    for coup in 1..=40 {
        let round = table.next_round();
        let outcome = public_round(&round, coup);
        let winner = match round.hand.winner {
            Winner::Player => {
                wins[0] += 1;
                "player"
            }
            Winner::Banker => {
                wins[1] += 1;
                "banker"
            }
            Winner::Tie => {
                wins[2] += 1;
                "tie"
            }
        };
        chronological_winners.push(winner);
        naturals += usize::from(round.hand.natural);
        charged_cards += round.lightning.len();
        let matches = round
            .hand
            .player
            .iter()
            .chain(&round.hand.banker)
            .filter(|card| {
                round
                    .lightning
                    .iter()
                    .any(|selected| selected.card == **card)
            })
            .count();
        arcs += matches;
        coups_with_arc += usize::from(matches > 0);
        for paid in pay(&unit_book, &round, GAME.rules) {
            if !paid.push && paid.gross > 0 {
                if paid.bet == Bet::PlayerPair {
                    pairs[0] += 1;
                }
                if paid.bet == Bet::BankerPair {
                    pairs[1] += 1;
                }
                highest_charge = highest_charge.max(paid.multiplier);
            }
        }
        history.insert(0, outcome);
        let stats = of(&history);
        assert_eq!(stats["coups"], coup);
        assert_eq!(
            stats["wins"],
            json!({"player":wins[0],"banker":wins[1],"tie":wins[2]})
        );
        assert_eq!(stats["pairs"], json!({"player":pairs[0],"banker":pairs[1]}));
        assert_eq!(stats["naturals"], naturals);
        assert_eq!(stats["charged_cards_seen"], charged_cards);
        assert_eq!(stats["arcs"], arcs);
        assert_eq!(stats["coups_with_arc"], coups_with_arc);
        assert_eq!(stats["highest_compound_charge"], highest_charge);
        let bead_winners: Vec<&str> = stats["bead_road"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_array)
            .flatten()
            .filter_map(|cell| cell["winner"].as_str())
            .collect();
        assert_eq!(bead_winners, chronological_winners);
        let tally = |side| chronological_winners.iter().filter(|&&w| w == side).count();
        assert_eq!(
            stats["shoe_counts"],
            json!({"coups":coup,"player":tally("player"),"banker":tally("banker"),"tie":tally("tie")})
        );
        table.settle(round).unwrap_or_else(|e| unreachable!("{e}"));
    }
    assert_eq!(table.rounds, 40);
}

#[test]
fn invalid_selection_refusals_do_not_expose_rule_crate_branding() {
    let outcome = json!({
        "shoe":1,"coup":1,
        "player":[{"rank":"4","suit":"S"},{"rank":"4","suit":"H"}],
        "banker":[{"rank":"3","suit":"S"},{"rank":"3","suit":"H"}],
        "totals":{"player":8,"banker":6},"winner":"player","natural":true,
        "charged":[{"card":{"rank":"4","suit":"S"},"charge":0}],
        "arcs":[],
        "charges":{"player":1,"banker":1,"tie":1,"player_pair":1,"banker_pair":1}
    });
    let refusal = edge_table_server::games::lightning_baccarat::module::LightningBaccarat::new(7)
        .statistics(&[outcome])
        .err()
        .unwrap_or_else(|| unreachable!("invalid selection accepted"));
    assert_eq!(refusal.rule, "foreign_outcome");
    assert_eq!(refusal.reason, "Invalid public coup");
}

fn refused(outcome: &Value) -> bool {
    statistics(std::slice::from_ref(outcome))
        .is_err_and(|refusal| refusal.rule == "foreign_outcome")
}

#[test]
fn an_altered_winning_target_charge_is_refused_as_a_foreign_outcome() {
    // Rust settles player(1, 1)'s winning Player bet at 2; a published 999 is not this coup.
    let mut altered = player(1, 1);
    altered["charges"]["player"] = json!(999);
    assert!(refused(&altered), "contradictory winning charge accepted");
}

#[test]
fn an_altered_losing_or_pushed_target_charge_is_refused_as_a_foreign_outcome() {
    // Banker loses in player(1, 1) at a true charge of 64.
    let mut losing = player(1, 1);
    losing["charges"]["banker"] = json!(999);
    assert!(refused(&losing), "contradictory losing charge accepted");
    // Player pushes in tie(1, 1) at a true charge of 4.
    let mut pushed = tie(1, 1);
    pushed["charges"]["player"] = json!(512);
    assert!(refused(&pushed), "contradictory pushed charge accepted");
    // A missing target is not a published charge at all.
    let mut missing = player(1, 1);
    missing["charges"]
        .as_object_mut()
        .map(|charges| charges.remove("banker_pair"));
    assert!(refused(&missing), "missing target charge accepted");
}
