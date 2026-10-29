//! Keystroke parity (spec "Required tests", ADR 0018): CLIENT §4.3's `am-rl` keys driven
//! through the unchanged terminal `App`, and the equivalent commands through the book model,
//! give equal books, balances and chips after every step.
//!
//! The terminal's focus is presentation: a step that places on the focused target names the
//! target as a literal and the test checks the `App` is focused on it, so the script cannot
//! drift from what the keys did. Space with a book commits it; the terminal (without a
//! wallet, with reduced motion) draws and settles it at once, and the model commits and
//! settles on the pocket the terminal revealed. Space on an empty book is the terminal's
//! rebet, so its command is `Rebet`.
use craps_terminal::american_roulette::{
    app::App,
    grid::navigate_bet,
    rules::{Bet, Pocket, CHIPS, INITIAL_BALANCE},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use edge_table_server::american_roulette::book::{BookCommand, BookModel};

const SEVENTEEN: Bet = Bet::Straight(Pocket::Number(17));

struct Parity {
    app: App,
    model: BookModel,
    steps: usize,
    refusals: usize,
    spins: usize,
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn chars(text: &str) -> Vec<KeyEvent> {
    text.chars().map(|c| key(KeyCode::Char(c))).collect()
}

const ENTER: KeyCode = KeyCode::Enter;

impl Parity {
    fn new(seed: u64) -> Self {
        let parity = Self {
            app: App::new(seed, true),
            model: BookModel::new(INITIAL_BALANCE),
            steps: 0,
            refusals: 0,
            spins: 0,
        };
        parity.check("start");
        parity
    }

    fn press(&mut self, keys: &[KeyEvent]) {
        for key in keys {
            self.app.handle_key(*key);
        }
    }

    fn check(&self, step: &str) {
        assert_eq!(
            &self.app.table.stakes,
            self.model.book(),
            "book differs after step {} ({step})",
            self.steps
        );
        assert_eq!(
            self.app.table.balance,
            self.model.balance(),
            "balance differs after step {} ({step})",
            self.steps
        );
        assert_eq!(
            CHIPS[self.app.chip],
            self.model.chip(),
            "chip differs after step {} ({step})",
            self.steps
        );
    }

    /// Presses `keys` on the terminal and applies `command` to the model.
    fn step(&mut self, keys: &[KeyEvent], command: BookCommand) {
        self.press(keys);
        if self.model.apply(command).is_err() {
            self.refusals += 1;
        }
        self.steps += 1;
        self.check(&format!("{command:?}"));
    }

    /// Keys that edit no book: the book, balance and chip stay as they are.
    fn inert(&mut self, keys: &[KeyEvent]) {
        self.press(keys);
        self.steps += 1;
        self.check("inert keys");
    }

    /// Moves the terminal's focus with `keys` and checks it landed on `target`.
    fn focus(&mut self, keys: &[KeyEvent], target: Bet) {
        self.inert(keys);
        assert_eq!(self.app.selected, target, "focus after step {}", self.steps);
    }

    /// Enter on the focused target.
    fn place_focused(&mut self, target: Bet) {
        assert_eq!(
            self.app.selected, target,
            "focus before step {}",
            self.steps
        );
        self.step(&[key(ENTER)], BookCommand::Place { target, chips: 1 });
    }

    /// An arrow or Vim key, then Enter on wherever the table's geometry moved the focus.
    fn move_and_place(&mut self, code: KeyCode) {
        let direction = match code {
            KeyCode::Char('h') => KeyCode::Left,
            KeyCode::Char('j') => KeyCode::Down,
            KeyCode::Char('k') => KeyCode::Up,
            KeyCode::Char('l') => KeyCode::Right,
            other => other,
        };
        let target = navigate_bet(self.app.selected, direction);
        self.focus(&[key(code)], target);
        self.place_focused(target);
    }

    /// Space with a book on the table: commit, draw, settle.
    fn spin(&mut self) {
        assert!(!self.app.table.stakes.is_empty(), "spin needs a book");
        let rounds = self.app.table.history.len();
        self.press(&[key(KeyCode::Char(' '))]);
        assert_eq!(
            self.app.table.history.len(),
            rounds + 1,
            "the round settled"
        );
        let pocket = self.app.table.history[rounds].number;
        let committed = self.model.commit();
        assert!(committed.is_ok(), "{committed:?}");
        let settled = self.model.settle(pocket);
        assert!(settled.is_ok(), "{settled:?}");
        self.spins += 1;
        self.steps += 1;
        self.check(&format!("spin on {}", pocket.label()));
    }
}

#[test]
fn the_client_keys_and_the_book_commands_build_equal_books() {
    let mut p = Parity::new(38);
    compose_double_undo_clear(&mut p);
    limits_and_the_racetrack(&mut p);
    p.spin();
    rebet_and_the_undo_depth(&mut p);
    walk_the_roster_and_the_felt(&mut p);
    p.spin();
    rebet_after_a_spin_and_until_unaffordable(&mut p);
    assert!(p.steps > 300, "{} steps", p.steps);
    assert!(
        p.refusals >= 5,
        "the script reaches refusals: {}",
        p.refusals
    );
    assert!(p.spins >= 3, "{} spins", p.spins);
}

fn compose_double_undo_clear(p: &mut Parity) {
    // 1–7 select a chip; Enter places it on the focus (17 at the start).
    p.step(&chars("3"), BookCommand::SelectChip { value: 100 });
    p.place_focused(SEVENTEEN);
    p.place_focused(SEVENTEEN);
    p.move_and_place(KeyCode::Right);
    p.move_and_place(KeyCode::Char('l'));
    // b opens the bet menu; a mnemonic and Enter place one chip on that target.
    p.step(
        &[chars("br"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: Bet::Red,
            chips: 1,
        },
    );
    p.step(
        &[chars("bco1"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: Bet::Column(1),
            chips: 1,
        },
    );
    // d doubles; u and Backspace undo; x clears and u brings it back.
    p.step(&chars("d"), BookCommand::Double);
    p.step(&chars("u"), BookCommand::Undo);
    p.step(&[key(KeyCode::Backspace)], BookCommand::Undo);
    p.step(&chars("x"), BookCommand::Clear);
    p.step(&chars("u"), BookCommand::Undo);
}

fn limits_and_the_racetrack(p: &mut Parity) {
    // The $500 chip on 17 is clamped to the straight's limit; the next is refused.
    p.step(&chars("7"), BookCommand::SelectChip { value: 50_000 });
    p.step(
        &[chars("b17"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: SEVENTEEN,
            chips: 1,
        },
    );
    p.place_focused(SEVENTEEN);
    p.step(&chars("d"), BookCommand::Double);
    // i opens the chip menu; a digit and Enter choose the fifth chip.
    p.step(
        &[chars("i5"), vec![key(ENTER)]].concat(),
        BookCommand::SelectChip { value: 2_500 },
    );
    // The racetrack: n00 with + is 00 and three neighbours each side, one undo.
    p.step(
        &[chars("bn00+"), vec![key(ENTER)]].concat(),
        BookCommand::PlaceNeighbours {
            centre: Pocket::DoubleZero,
            count: 3,
        },
    );
    p.step(
        &[key(ENTER)],
        BookCommand::PlaceNeighbours {
            centre: Pocket::DoubleZero,
            count: 3,
        },
    );
    // The third bundle does not fit the balance.
    p.step(
        &[key(ENTER)],
        BookCommand::PlaceNeighbours {
            centre: Pocket::DoubleZero,
            count: 3,
        },
    );
    p.step(&chars("u"), BookCommand::Undo);
    // - outside the bet menu, receipts, help and the selector edit no book.
    p.inert(&chars("-+"));
    p.inert(&[key(KeyCode::Char('v')), key(KeyCode::Esc)]);
    p.inert(&[key(KeyCode::Char('?')), key(KeyCode::Esc)]);
    p.inert(&[key(KeyCode::Char('V')), key(KeyCode::Esc)]);
    p.inert(&[
        key(KeyCode::F(1)),
        key(KeyCode::Home),
        key(KeyCode::PageDown),
        key(KeyCode::End),
        key(KeyCode::PageUp),
    ]);
    // Game-local c and t belong to the account view, which a table without a wallet lacks.
    p.inert(&chars("ct"));
}

fn rebet_and_the_undo_depth(p: &mut Parity) {
    // Space on an empty table restores the previous book; r does the same after x.
    p.step(&chars(" "), BookCommand::Rebet);
    p.step(&chars("x"), BookCommand::Clear);
    p.step(&chars("r"), BookCommand::Rebet);
    p.step(&chars("r"), BookCommand::Rebet);
    p.step(&chars("x"), BookCommand::Clear);
    // Undo remembers 128 edits.
    p.step(&chars("1"), BookCommand::SelectChip { value: 10 });
    p.step(
        &[chars("br"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: Bet::Red,
            chips: 1,
        },
    );
    for _ in 0..130 {
        p.place_focused(Bet::Red);
    }
    for _ in 0..131 {
        p.step(&chars("u"), BookCommand::Undo);
    }
}

fn walk_the_roster_and_the_felt(p: &mut Parity) {
    // Tab and Shift+Tab walk the roster; arrows and Vim keys walk the felt.
    p.focus(&[key(KeyCode::Tab)], Bet::Black);
    p.place_focused(Bet::Black);
    p.focus(&[key(KeyCode::BackTab)], Bet::Red);
    p.place_focused(Bet::Red);
    for code in [
        KeyCode::Char('k'),
        KeyCode::Char('k'),
        KeyCode::Char('h'),
        KeyCode::Up,
        KeyCode::Left,
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::Right,
    ] {
        p.move_and_place(code);
    }
}

fn rebet_after_a_spin_and_until_unaffordable(p: &mut Parity) {
    p.step(&chars("d"), BookCommand::Double);
    p.step(&chars("u"), BookCommand::Undo);
    // A run of rebets and spins until the previous book is no longer affordable.
    p.step(&chars("4"), BookCommand::SelectChip { value: 500 });
    p.step(
        &[chars("bd2"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: Bet::Dozen(2),
            chips: 1,
        },
    );
    p.spin();
    for _ in 0..40 {
        p.step(&chars("r"), BookCommand::Rebet);
        if p.app.table.stakes.is_empty() {
            break;
        }
        p.step(&chars("d"), BookCommand::Double);
        p.spin();
    }
}

#[test]
fn a_chip_above_the_balance_is_not_selected_by_either() {
    let mut p = Parity::new(7);
    p.step(&chars("7"), BookCommand::SelectChip { value: 50_000 });
    p.step(
        &[chars("bhi"), vec![key(ENTER)]].concat(),
        BookCommand::Place {
            target: Bet::High,
            chips: 1,
        },
    );
    p.place_focused(Bet::High);
    // Balance is now 0: the $0.10 chip is above it and stays unselected.
    p.step(&chars("1"), BookCommand::SelectChip { value: 10 });
    p.step(
        &[chars("i1"), vec![key(ENTER), key(KeyCode::Esc)]].concat(),
        BookCommand::SelectChip { value: 10 },
    );
    p.place_focused(Bet::High);
    p.step(&chars("d"), BookCommand::Double);
    assert!(p.refusals >= 3);
}
