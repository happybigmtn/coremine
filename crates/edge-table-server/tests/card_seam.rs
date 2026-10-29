//! The core's half of the card protocol (seam S3) through the server's interface, with a
//! test-only table-drawn game that names no game of the lobby: an American wheel's red bet
//! whose "card" is the pocket, shown face down then turned. It proves three things the core
//! does for every card game:
//! - a module's opening steps (its shoe) follow `table_opened` (N4);
//! - a committed book the module changed at commit (a submission pass) is announced as
//!   `book_changed {command: "submit"}` before `committed`, with the refund in the balance (N3);
//! - `dealt`, `turned` and `shoe` steps become events stamped from the Commit, and fold into the
//!   snapshot's `cards` and `shoe`;
//! - a table-drawn round plays at the Playback Rate it was committed at (MB-40's seam part,
//!   forwarded by S6-followups): `GameModule::play_round` receives the committed rate and, by default, hands it
//!   to `GameModule::play_at_rate` (this test game implements only that hook).
use craps_terminal::{
    american_roulette::{
        economy,
        rules::{Bet, Pocket, Round},
    },
    economy::{
        clock::{ScriptedClock, UnixTime},
        quote::{shoe::ShoeState, types::QuoteRequest, validate::ValidateBook},
        run_draw::NativeRound,
        units::Cents,
    },
};
use edge_table_server::{
    backend::local::{LocalLedger, DEVELOPMENT},
    cards::{CardFamily, PublicCard, Rank, ShoeView, Suit},
    game::{
        Availability, Draws, Edit, GameCommand, GameModule, GameRegistry, OpenContext,
        TableListing, TargetQuote,
    },
    protocol::{
        EventBody, PublicBook, PublicEvent, Rate, Refusal, RosterSummary, Snapshot, TableInfo,
        TableLimits,
    },
    seat::{Played, Step, TableSeat},
    server::{Command, Identity, TableServer},
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const GAME: &str = "card-red";

fn view(shoe: u32, dealt: u32) -> ShoeView {
    ShoeView {
        decks: 1,
        remaining: 52 - dealt,
        dealt,
        burned: 0,
        burn_card: None,
        cut_reached: false,
        shoe,
        unseen: CardFamily::SPADES_HEARTS_DIAMONDS_CLUBS.unseen(&ShoeState::fresh(1)),
    }
}

/// Red only. Every chip is placed at 100; at commit the "submission pass" keeps 100 of it.
struct CardRed {
    seat: Option<TableSeat>,
    felt: i64,
    submitted: i64,
    spendable: i64,
    rules: Box<dyn ValidateBook>,
}

impl CardRed {
    fn new() -> Self {
        Self {
            seat: None,
            felt: 0,
            submitted: 0,
            spendable: 0,
            rules: Box::new(economy::rules()),
        }
    }
}

fn red(stake: i64) -> PublicBook {
    PublicBook::from([("red".to_owned(), stake)])
}

impl GameModule for CardRed {
    fn open(&mut self, context: OpenContext) -> TableInfo {
        self.spendable = context.spendable;
        self.seat = context.seat;
        TableInfo {
            game: GAME.into(),
            name: "Card Red".into(),
            backend: context.backend,
            unit: context.unit,
            chips: vec![100],
            limits: TableLimits {
                stake_quantum: 100,
                table_limit: 1_000,
            },
            roster: RosterSummary {
                artifact: "none".into(),
                schema: 0,
                targets: 1,
            },
            cadence: json!({}),
            actions: Vec::new(),
            runs: None,
        }
    }

    fn opening(&mut self) -> Vec<Step> {
        vec![
            Step::Shoe {
                view: view(1, 0),
                offset_ms: None,
            },
            Step::GameState {
                state: json!({"mode": "plain"}),
                offset_ms: None,
            },
        ]
    }

    fn draws(&self) -> Draws {
        Draws::Table
    }

    fn command(&mut self, command: &GameCommand) -> Result<Edit, Refusal> {
        match command {
            GameCommand::Place { target, chips } if target == "red" => {
                self.felt += 100 * i64::from(*chips);
                Ok(Edit::events(vec![EventBody::BookChanged {
                    command: "place".into(),
                    book: red(self.felt),
                    locked: std::collections::BTreeSet::default(),
                    total_bet: self.felt,
                    balance: self.spendable - self.felt,
                    reveal_at: None,
                }]))
            }
            _ => Err(Refusal::new("card_red", "Only red", None)),
        }
    }

    fn target_quote(&self, _target: &str) -> Result<TargetQuote, Refusal> {
        Err(Refusal::new("card_red", "No tooltips here", None))
    }

    fn quote_request(&self) -> Result<QuoteRequest, Refusal> {
        Ok(economy::request(&BTreeMap::from([(Bet::Red, 100)])))
    }

    fn rules(&self) -> &dyn ValidateBook {
        self.rules.as_ref()
    }

    fn commit(&mut self) -> Result<PublicBook, Refusal> {
        self.submitted = 100;
        Ok(red(self.submitted))
    }

    fn release(&mut self) {}

    fn outcome(&mut self, _outcome: &NativeRound) -> Result<(Value, PublicBook), Refusal> {
        Err(Refusal::new("card_red", "table-drawn", None))
    }

    fn play(&mut self) -> Result<Vec<Step>, Refusal> {
        self.play_at_rate(Rate::Normal)
    }

    /// Turbo plays the same round in half the time.
    fn play_at_rate(&mut self, rate: Rate) -> Result<Vec<Step>, Refusal> {
        let pace = |ms: u64| if rate == Rate::Turbo { ms / 2 } else { ms };
        let stake = self.submitted;
        let request = economy::request(&BTreeMap::from([(Bet::Red, stake)]));
        let seat = self
            .seat
            .as_mut()
            .ok_or_else(|| Refusal::new("no_seat", "", None))?;
        let seed = seat.chance().next_seed();
        let draw = move || {
            let round = Round {
                number: Pocket::from_index(u8::try_from(seed % 38).unwrap_or(0)),
            };
            let gross = stake * i64::from(round.return_multiple(Bet::Red));
            (round, Cents(gross))
        };
        match seat.play(request, &economy::rules(), draw)? {
            Played::Refused(reason) => Ok(vec![Step::refused(reason, format!("{reason:?}"))]),
            Played::Drawn(drawn) => {
                let multiple = drawn.outcome.return_multiple(Bet::Red);
                let pocket = drawn.outcome.number.label();
                let card = PublicCard {
                    rank: Rank::Seven,
                    suit: Suit::H,
                };
                self.felt = 0;
                Ok(drawn.steps(vec![
                    Step::Dealt {
                        spot: "pocket".into(),
                        index: 0,
                        card: None,
                        offset_ms: pace(100),
                    },
                    Step::Turned {
                        spot: "pocket".into(),
                        index: 0,
                        card,
                        offset_ms: pace(300),
                    },
                    Step::Shoe {
                        view: view(1, 1),
                        offset_ms: Some(pace(300)),
                    },
                    Step::Outcome {
                        outcome: json!({"pocket": pocket}),
                        returns: red(stake * i64::from(multiple)),
                        offset_ms: pace(400),
                    },
                ]))
            }
        }
    }

    fn credited(&mut self, available: i64) {
        self.spendable = available;
    }

    fn has_rate(&self, rate: Rate) -> bool {
        matches!(rate, Rate::Normal | Rate::Turbo)
    }
}

fn server() -> TableServer {
    let clock = ScriptedClock::at(UnixTime(1_792_000_000));
    let ledger = LocalLedger::development(clock.clone(), [3; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let mut games = GameRegistry::new();
    games.register(
        TableListing {
            game: GAME.into(),
            name: "Card Red".into(),
            round: "One pocket, shown as a card".into(),
            available: true,
            reason: None,
            projection: Availability::unavailable("a stub"),
            runs: Availability::unavailable("a stub"),
            targets: Vec::new(),
            commands: Vec::new(),
            price: None,
            draws: Draws::Ledger,
        }
        .table_drawn(),
        || Box::new(CardRed::new()) as Box<dyn GameModule>,
    );
    TableServer::new(
        Box::new(ledger),
        games,
        Identity {
            id: DEVELOPMENT,
            name: "dev".into(),
            label: "agent".into(),
        },
        Box::new(clock),
    )
}

fn run(server: &mut TableServer, command: Command) -> Value {
    let reply = server.execute("test", command).to_json();
    let events: Vec<PublicEvent> = serde_json::from_value(
        server
            .execute("test", Command::Events { since: Some(0) })
            .to_json()["events"]
            .clone(),
    )
    .unwrap_or_else(|e| unreachable!("events: {e}"));
    assert_eq!(
        &Snapshot::fold(&events),
        server.snapshot(),
        "fold equals served"
    );
    reply
}

fn kinds(reply: &Value) -> Vec<String> {
    reply["events"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|event| event["kind"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn the_opening_shoe_follows_table_opened() {
    let mut server = server();
    let opened = run(&mut server, Command::OpenTable { game: GAME.into() });
    assert_eq!(kinds(&opened), ["table_opened", "shoe", "game_state"]);
    assert!(opened["events"][1].get("reveal_at").is_none(), "unpaced");
    assert!(opened["events"][2].get("reveal_at").is_none(), "unpaced");
    assert_eq!(opened["state"]["shoe"]["shoe"], 1);
    assert_eq!(opened["state"]["game"], json!({"mode": "plain"}));
}

#[test]
fn a_book_changed_at_commit_is_announced_then_the_cards_are_stamped_from_the_commit() {
    let mut server = server();
    run(&mut server, Command::OpenTable { game: GAME.into() });
    let placed = run(
        &mut server,
        Command::Place {
            target: "red".into(),
            chips: 2,
        },
    );
    let balance = placed["state"]["balance"].as_i64().unwrap_or_default();
    let committed = run(&mut server, Command::Commit { quote_id: None });
    assert!(committed["ok"].is_object(), "{committed}");
    assert_eq!(
        kinds(&committed),
        [
            "book_changed",
            "committed",
            "accepted",
            "dealt",
            "turned",
            "shoe",
            "outcome_determined",
            "settled",
            "credited"
        ]
    );
    let events = &committed["events"];
    assert_eq!(events[0]["command"], "submit");
    assert_eq!(events[0]["book"], json!({"red": 100}));
    assert_eq!(events[0]["total_bet"], 100);
    assert_eq!(events[0]["balance"], balance + 100, "the refund at once");
    assert_eq!(events[1]["book"], json!({"red": 100}));
    assert_eq!(events[1]["stake"], 100);
    assert_eq!(events[2]["stake"], 100);
    let at = events[1]["at"].as_u64().unwrap_or_default();
    assert_eq!(events[3]["card"], Value::Null);
    assert_eq!(events[3]["reveal_at"], at + 100);
    assert_eq!(events[3]["intent"], events[1]["intent"]);
    assert_eq!(events[4]["card"], json!({"rank": "7", "suit": "H"}));
    assert_eq!(events[4]["reveal_at"], at + 300);
    assert_eq!(events[5]["reveal_at"], at + 300);
    assert_eq!(events[5]["view"]["dealt"], 1);
    assert_eq!(
        committed["state"]["cards"],
        json!({"pocket": [{"rank": "7", "suit": "H"}]})
    );
    assert_eq!(committed["state"]["shoe"]["dealt"], 1);

    // The next commit clears the round's cards.
    run(
        &mut server,
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let next = run(&mut server, Command::Commit { quote_id: None });
    assert_eq!(kinds(&next)[0], "committed", "an unchanged book: no submit");
}

/// MB-40's seam part: the rate committed with a table-drawn round reaches the module, so a Turbo
/// round is stamped at Turbo's pace, and a round committed after the change back at Normal's.
#[test]
fn a_table_drawn_round_plays_at_the_rate_it_was_committed_at() {
    let mut server = server();
    run(&mut server, Command::OpenTable { game: GAME.into() });
    let turbo = run(&mut server, Command::SetRate { rate: Rate::Turbo });
    assert!(turbo["ok"].is_object(), "{turbo}");
    let round = |server: &mut TableServer| {
        run(
            server,
            Command::Place {
                target: "red".into(),
                chips: 1,
            },
        );
        let committed = run(server, Command::Commit { quote_id: None });
        assert!(committed["ok"].is_object(), "{committed}");
        let events = committed["events"].as_array().cloned().unwrap_or_default();
        let find = |kind: &str| {
            events
                .iter()
                .find(|e| e["kind"] == kind)
                .cloned()
                .unwrap_or_else(|| unreachable!("no {kind}: {committed}"))
        };
        let commit = find("committed");
        let at = commit["at"].as_u64().unwrap_or_default();
        let outcome = find("outcome_determined")["reveal_at"]
            .as_u64()
            .unwrap_or_default();
        (commit["rate"].clone(), outcome - at)
    };
    assert_eq!(round(&mut server), (json!("turbo"), 200), "Turbo's pace");
    run(&mut server, Command::SetRate { rate: Rate::Normal });
    assert_eq!(round(&mut server), (json!("normal"), 400), "Normal's pace");
}
