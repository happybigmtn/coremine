//! LB-11: the table's game state carries the current shoe's roads, so a stage draws them at
//! rest and after a reload, and they are the roads `statistics` serves over the same coups.
//! The roads of a coup appear only at its collection, never with its charged cards, so the
//! game state never shows a winner before the cards.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    units::Cents,
};
use edge_table_server::{
    backend::{
        local::{LocalLedger, DEVELOPMENT},
        LedgerBackend,
    },
    game::{GameCommand, GameModule, OpenContext},
    games::lightning_baccarat::{
        module::LightningBaccarat,
        roads::Winner,
        statistics::{statistics, ShoeRoads},
    },
    protocol::Unit,
    seat::Step,
};
use serde_json::{json, Value};

const SEED: [u8; 32] = [0x4c; 32];
const DONATION: i64 = 1_000_000_000;
/// The keys the roads panel reads, served alike by `statistics` and the game state.
const ROAD_KEYS: [&str; 5] = ["shoe", "shoe_counts", "bead_road", "big_road", "big_road_latest"];

fn opened() -> (LightningBaccarat, LocalLedger, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), SEED)
        .and_then(|ledger| ledger.with_house_donation(Cents(DONATION)))
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let seat = ledger.seat(DEVELOPMENT);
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

fn states(steps: &[Step]) -> Vec<&Value> {
    steps
        .iter()
        .filter_map(|step| match step {
            Step::GameState { state, .. } => Some(state),
            _ => None,
        })
        .collect()
}

fn outcome(steps: &[Step]) -> Value {
    steps
        .iter()
        .find_map(|step| match step {
            Step::Outcome { outcome, .. } => Some(outcome.clone()),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("a drawn coup publishes its outcome"))
}

fn roads_of(statistics: &Value) -> Value {
    ROAD_KEYS
        .iter()
        .map(|key| ((*key).to_owned(), statistics[*key].clone()))
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn an_opened_table_serves_empty_roads_in_its_game_state() {
    let (mut table, _ledger, _clock) = opened();
    let opening = GameModule::opening(&mut table);
    let state = states(&opening)[0];
    assert_eq!(state["roads"], roads_of(&served(&table, &[])));
    assert_eq!(state["roads"]["shoe"], 1);
    assert_eq!(state["roads"]["shoe_counts"]["coups"], 0);
}

#[test]
fn forty_coups_leave_the_game_states_roads_equal_to_the_statistics_roads() {
    let (mut table, _ledger, clock) = opened();
    let mut history: Vec<Value> = Vec::new();
    for coup in 0..40 {
        clock.advance(3_600);
        let command = GameCommand::Place {
            target: "player_pair".into(),
            chips: 1,
        };
        if let Err(refusal) = GameModule::command(&mut table, &command) {
            unreachable!("coup {coup}: {refusal:?}");
        }
        let before = roads_of(&served(&table, &history));
        let steps = GameModule::play(&mut table).unwrap_or_else(|r| unreachable!("{r:?}"));
        let states = states(&steps);
        assert!(
            states.len() >= 2,
            "coup {coup}: charged and collected states"
        );
        // The charged cards come before the cards: the roads are still the last coup's.
        assert_eq!(
            states[0]["roads"], before,
            "coup {coup}: no winner before the cards"
        );
        history.insert(0, outcome(&steps));
        let stats = served(&table, &history);
        let last = states[states.len() - 1];
        assert_eq!(
            last["roads"],
            roads_of(&stats),
            "coup {coup}: collected roads"
        );
        // The pure projection without a live table reads the same shoe from the outcomes.
        let projected = statistics(&history).unwrap_or_else(|r| unreachable!("{r:?}"));
        assert_eq!(
            roads_of(&projected),
            roads_of(&stats),
            "coup {coup}: projection"
        );
        assert_eq!(last["roads"]["shoe_counts"]["coups"], coup + 1);
    }
}

#[test]
fn a_new_shoe_clears_the_roads_when_it_is_shuffled() {
    let mut roads = ShoeRoads::default();
    roads.follow(1);
    assert_eq!(roads.view()["shoe"], 1);
    assert_eq!(roads.view()["shoe_counts"]["coups"], 0);
    roads.record(1, Winner::Player);
    roads.record(1, Winner::Tie);
    assert_eq!(roads.view()["shoe"], 1);
    assert_eq!(
        roads.view()["shoe_counts"],
        json!({"coups": 2, "player": 1, "banker": 0, "tie": 1})
    );
    // The reshuffle: shoe 2's roads are empty before its first coup.
    roads.follow(2);
    assert_eq!(roads.view()["shoe"], 2);
    assert_eq!(roads.view()["bead_road"], json!([]));
    roads.record(2, Winner::Banker);
    assert_eq!(roads.view()["shoe"], 2);
    assert_eq!(
        roads.view()["shoe_counts"],
        json!({"coups": 1, "player": 0, "banker": 1, "tie": 0})
    );
    assert_eq!(
        roads.view()["bead_road"][0][0],
        json!({"winner": "banker", "ties": 0})
    );
}

#[test]
fn statistics_count_coups_for_the_shells_drawer_with_the_coups_note() {
    let served = statistics(&[]).unwrap_or_default();
    assert_eq!(served["spins"], 0);
    assert_eq!(served["note"], "Past coups do not change the next coup.");
}

/// The module's own statistics (the server's `statistics` tool reads it) over `history`.
fn served(table: &LightningBaccarat, history: &[Value]) -> Value {
    GameModule::statistics(table, history).unwrap_or_else(|r| unreachable!("{r:?}"))
}

/// One coup of a book the economy admits at any depth of the shoe: a Pair early, a main bet
/// late (a Pair may then hold only a fifth of the main bets), the other main bet or a Pair
/// when the economy refuses one. Returns the coup's steps.
fn deal_one(table: &mut LightningBaccarat, clock: &ScriptedClock, coup: usize) -> Vec<Step> {
    clock.advance(3_600);
    let first = if table.late_shoe() {
        if coup.is_multiple_of(2) {
            "player"
        } else {
            "banker"
        }
    } else {
        "player_pair"
    };
    for target in [first, "banker", "player", "player_pair"] {
        let place = GameCommand::Place {
            target: target.into(),
            chips: 1,
        };
        if GameModule::command(table, &place).is_err() {
            continue;
        }
        let steps = GameModule::play(table).unwrap_or_else(|r| unreachable!("{r:?}"));
        if steps
            .iter()
            .any(|step| matches!(step, Step::Outcome { .. }))
        {
            return steps;
        }
        let _ = GameModule::command(table, &GameCommand::Clear);
    }
    unreachable!("coup {coup}: no book was admitted")
}

fn shoe_of(steps: &[Step]) -> u32 {
    steps
        .iter()
        .rev()
        .find_map(|step| match step {
            Step::Shoe { view, .. } => Some(view.shoe),
            _ => None,
        })
        .unwrap_or_else(|| unreachable!("a coup publishes its shoe"))
}

#[test]
fn a_reopened_table_serves_empty_roads_for_its_new_shoe_while_the_session_keeps_its_coups() {
    let (mut table, _ledger, clock) = opened();
    let mut history: Vec<Value> = Vec::new();
    for coup in 0..5 {
        history.insert(0, outcome(&deal_one(&mut table, &clock, coup)));
    }
    // The server keeps the identity's history across tables; a table opened again starts its
    // own first shoe, so its roads are empty until its first coup.
    let (mut reopened, _ledger, _clock) = opened();
    let opening = GameModule::opening(&mut reopened);
    let snapshot = states(&opening)[0].clone();
    let shoe = opening
        .iter()
        .find_map(|step| match step {
            Step::Shoe { view, .. } => Some(view.shoe),
            _ => None,
        })
        .unwrap_or_default();
    let stats = served(&reopened, &history);
    assert_eq!(stats["coups"], 5, "the session's figures keep every coup");
    assert_eq!(stats["shoe"], shoe);
    assert_eq!(
        stats["shoe_counts"],
        json!({"coups": 0, "player": 0, "banker": 0, "tie": 0})
    );
    assert_eq!(stats["bead_road"], json!([]));
    assert_eq!(stats["big_road"], json!([]));
    assert_eq!(
        snapshot["roads"],
        roads_of(&stats),
        "the snapshot's roads are the same"
    );
}

#[test]
fn an_automatic_reshuffle_clears_the_roads_before_the_new_shoes_first_coup() {
    let (mut table, _ledger, clock) = opened();
    let mut history: Vec<Value> = Vec::new();
    for coup in 0..200 {
        let steps = deal_one(&mut table, &clock, coup);
        history.insert(0, outcome(&steps));
        let shoe = shoe_of(&steps);
        let stats = served(&table, &history);
        let collected = states(&steps).last().map(|state| state["roads"].clone());
        assert_eq!(
            collected,
            Some(roads_of(&stats)),
            "coup {coup}: game state and statistics"
        );
        if shoe == 2 {
            // The coup that ended shoe 1 has collected and the shoe view shows shoe 2.
            assert_eq!(stats["shoe"], 2);
            assert_eq!(stats["shoe_counts"]["coups"], 0);
            assert_eq!(stats["bead_road"], json!([]));
            assert_eq!(
                stats["coups"],
                coup + 1,
                "the session's figures keep shoe 1"
            );
            return;
        }
        assert_eq!(stats["shoe"], 1);
        assert_eq!(stats["shoe_counts"]["coups"], coup + 1);
    }
    unreachable!("the shoe never reshuffled");
}

#[test]
fn statistics_over_a_window_shorter_than_the_shoe_serve_the_whole_shoes_roads() {
    // Fix round 1: the drawer's 50-coup window (and MCP's) must not cut the shoe's roads.
    let (mut table, _ledger, clock) = opened();
    let mut history: Vec<Value> = Vec::new();
    let mut collected = Value::Null;
    for coup in 0..60 {
        let steps = deal_one(&mut table, &clock, coup);
        assert_eq!(shoe_of(&steps), 1, "coup {coup}: still the first shoe");
        history.insert(0, outcome(&steps));
        let states = states(&steps);
        collected = states[states.len() - 1]["roads"].clone();
    }
    assert_eq!(collected["shoe_counts"]["coups"], 60);
    let windowed = served(&table, &history[..50]);
    assert_eq!(windowed["coups"], 50, "the session figures keep the window");
    assert_eq!(roads_of(&windowed), collected, "the roads are the whole shoe");
}
