use super::{
    capture::CaptureFixture,
    ceremony::Award,
    rules::{Lightning, CARRY_DISCLOSURE, CHIPS, MAX_HANDS},
    strategy,
    tutorial::{Guide, GuideAction},
    ui,
};
use crate::{
    blackjack::{
        app::App as CardsApp,
        economy::{Boost, Variant},
        rules::{Bet, Decision, Phase},
    },
    economy::adapter::Wallet,
    navigation::{chip_menu_for_at, KeyboardMenu, MenuAction, MenuEntry},
    presentation::money,
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::{layout::Rect, Frame};
use std::time::Duration;
use tachyonfx::{fx, Interpolation};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Main,
    Chip(usize),
    Decision(Decision),
}
pub struct App {
    /// Reuse the independently tested card/decision clock, not its five-seat UI.
    pub cards: CardsApp,
    pub lightning: Lightning,
    pub chip: usize,
    pub menu: Option<KeyboardMenu<Target>>,
    pub help: bool,
    pub guide: Option<Guide>,
    pub message: String,
    projected_refusal: Option<String>,
    pub fixture: Option<CaptureFixture>,
    previous_stake: i64,
    book_history: Vec<(i64, i64)>,
    replay_round: usize,
    pub allocation_areas: [Rect; 2],
    pub award: Option<Award>,
    pub offer_areas: [Rect; 6],
    pub protected_areas: Vec<Rect>,
    pub travel_clip: Rect,
    /// Shows the declared optimal action (`t` toggles; off by default).
    pub strategy_hint: bool,
    /// Epochs of life the open carry has left at the wallet (ECONOMY §14): 7 in its fee
    /// round's epoch, 1 in its last; `None` without a wallet or a carry.
    pub carry_life: Option<u32>,
}
impl App {
    pub fn new(seed: u64, reduced: bool) -> Self {
        let mut cards = CardsApp::new(seed, reduced);
        cards.selected_seat = 0;
        cards.table.max_hands = MAX_HANDS;
        cards.table.double_after_split = false;
        cards.table.reshuffle_every_round = true;
        cards.variant = Variant::Lightning(Boost::default());
        Self {
            cards,
            lightning: Lightning::new(seed),
            chip: 0,
            menu: None,
            help: false,
            guide: Some(Guide::default()),
            message: "b bets · i chips · Enter places Main plus its equal Lightning fee".into(),
            projected_refusal: None,
            fixture: None,
            previous_stake: 0,
            book_history: vec![],
            replay_round: 0,
            allocation_areas: [Rect::default(); 2],
            award: None,
            offer_areas: [Rect::default(); 6],
            protected_areas: Vec::new(),
            travel_clip: Rect::default(),
            strategy_hint: false,
            carry_life: None,
        }
    }
    /// Seats this table at the casino's wallet (the adapter contract, ticket 22): the Main
    /// and its fee are one book, its split, double and insurance stakes are added to it, and
    /// the round's gross, the redeemed boost included, settles it.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.cards.attach_wallet(wallet);
        if let Some(restored) = self.cards.restored_lightning.take() {
            self.lightning = restored;
            self.sync();
        }
        self.sync_carry(false);
        self
    }
    /// The status line shows a refusal, rendered in red.
    #[must_use]
    pub fn refused(&self) -> bool {
        self.cards.current_refusal() == Some(self.message.as_str())
            || self.projected_refusal.as_deref() == Some(self.message.as_str())
    }
    /// Shows the card table's refusal, if its last call refused.
    fn adopt_refusal(&mut self) {
        if let Some(refusal) = self.cards.current_refusal() {
            self.message = refusal.to_owned();
        }
    }
    pub fn capture_replay(f: CaptureFixture, reduced: bool) -> Result<Self, String> {
        f.validate()?;
        let mut app = Self::new(0, reduced);
        app.guide = None;
        let first = f.preceding_rounds.first().unwrap_or(&f);
        app.cards.table.balance = first.initial_balance_cents;
        let mut sequence = Vec::new();
        for round in f.preceding_rounds.iter().chain(std::iter::once(&f)) {
            sequence.extend(round.card_sequence()?);
        }
        app.cards.table.replay_cards(sequence)?;
        app.chip = CHIPS
            .iter()
            .position(|c| *c == first.stake_cents)
            .ok_or("Unsupported observed chip")?;
        app.lightning.carried_multiplier = first.current_multiplier.unwrap_or(1);
        app.lightning.eligible_limit = first.initial_eligible_cents;
        app.lightning.quotes = first.next_quotes;
        app.fixture = Some(f);
        app.message =
            "ORDINARY CAPTURE REPLAY · original Main stake then Stand · no RNG fallback".into();
        Ok(app)
    }
    pub fn can_place(&self, amount: i64) -> Result<(), String> {
        if self.guide.is_some() || self.help {
            return Err("Close the guide or evidence notes before betting".into());
        }
        if self.cards.busy() {
            return Err("Wait for card/result motion".into());
        }
        if !(100..=500000).contains(&amount) {
            return Err("Main stake 1–5,000 CMLOC".into());
        }
        if amount * 2 > self.cards.table.balance {
            return Err("Stake plus100% fee exceeds balance".into());
        }
        self.cards.table.can_place(0, Bet::Main, amount)
    }
    pub fn place(&mut self, amount: i64) {
        if let Err(e) = self.can_place(amount) {
            self.message = e;
            return;
        }
        if self.book_history.len() == 128 {
            self.book_history.remove(0);
        }
        self.book_history.push((
            self.lightning.pending_fee,
            self.lightning.allocated_lightning,
        ));
        if let Err(e) = self.cards.table.place(0, Bet::Main, amount) {
            self.message = e;
            return;
        }
        self.cards.table.balance -= amount;
        self.lightning.pending_fee += amount;
        let eligible = (self.lightning.eligible_limit - self.lightning.allocated_lightning)
            .max(0)
            .min(amount);
        self.lightning.allocated_lightning += eligible;
        if !self.cards.reduced_motion {
            for (index, added) in [eligible, amount - eligible].into_iter().enumerate() {
                let area = self.allocation_areas[index];
                if added > 0 && !area.is_empty() {
                    self.cards.effects.add_unique_effect(
                        ("allocation", index),
                        fx::fade_from_fg(
                            if index == 0 {
                                crate::presentation::WHITE
                            } else {
                                crate::presentation::GOLD
                            },
                            (220, Interpolation::SineOut),
                        )
                        .with_area(area),
                    );
                }
            }
        }
        self.message = if self.lightning.eligible_limit > 0
            && self.cards.table.seats[0].stakes[0] > self.lightning.eligible_limit
        {
            "Lightning limit reached".into()
        } else {
            "b bets · i chips · Enter adds selected chip".into()
        };
    }
    /// Checks the same current book and replay constraints used when dealing.
    /// This read-only query never consumes cards or publishes a future offer.
    pub fn can_start_deal(&self) -> Result<(), String> {
        if self.guide.is_some() || self.help {
            return Err("Close the guide or evidence notes before dealing".into());
        }
        if self.cards.busy() {
            return Err("Wait for card/result motion".into());
        }
        let recorded = self.recorded_round()?;
        if !self.cards.table.betting() || self.cards.table.seats[0].stakes[0] == 0 {
            return Err("Place a main wager before dealing".into());
        }
        if let Some(round) = recorded {
            if !self.matches_recorded_book(round) {
                return Err("Replay requires original stake and fee".into());
            }
        }
        Ok(())
    }
    fn recorded_round(&self) -> Result<Option<&CaptureFixture>, String> {
        let Some(fixture) = &self.fixture else {
            return Ok(None);
        };
        fixture
            .preceding_rounds
            .get(self.replay_round)
            .or_else(|| (self.replay_round == fixture.preceding_rounds.len()).then_some(fixture))
            .map(Some)
            .ok_or_else(|| "Capture complete; restart for another exact replay".into())
    }
    fn matches_recorded_book(&self, round: &CaptureFixture) -> bool {
        self.cards.table.seats[0].stakes[0] == round.stake_cents
            && self.lightning.pending_fee == round.fee_cents
            && self.lightning.carried_multiplier == round.current_multiplier.unwrap_or(1)
            && self.lightning.eligible_limit == round.initial_eligible_cents
    }
    /// The declared optimal action for the focused hand while the hint is on.
    pub fn strategy_advice(&self) -> Option<Decision> {
        if !self.strategy_hint || self.cards.busy() {
            return None;
        }
        strategy::advise(&self.cards.table, &self.lightning, true)
    }
    /// Returns whether undo can restore a recorded betting-book edit now.
    pub fn can_undo(&self) -> bool {
        self.cards.table.betting()
            && !self.cards.busy()
            && !self.book_history.is_empty()
            && self.guide.is_none()
            && !self.help
    }
    /// Returns whether the previous Main stake and its fee can be placed now.
    pub fn can_repeat(&self) -> bool {
        self.cards.table.active() == 0 && self.can_place(self.previous_stake).is_ok()
    }
    pub fn start_deal(&mut self) {
        if let Err(error) = self.can_start_deal() {
            self.message = error;
            return;
        }
        if let Ok(Some(round)) = self.recorded_round() {
            self.lightning.quotes = round.next_quotes;
        }
        let before = self.cards.table.round;
        let offer = if self.cards.table.replays_recorded_cards() {
            self.lightning.quotes
        } else {
            self.lightning.pending_offer()
        };
        self.lightning.freeze(&self.cards.table, offer);
        self.cards.variant = Variant::Lightning(self.lightning.boost());
        self.cards.start_deal();
        self.adopt_refusal();
        if self.cards.table.round != before {
            self.award = None;
            self.previous_stake = self.lightning.round_stake;
            self.book_history.clear();
            self.replay_round += 1;
            self.lightning.publish_offer();
        }
        self.sync();
    }
    fn sync(&mut self) {
        if self.lightning.settle(&mut self.cards.table) {
            self.award = Award::from_public_receipt(self);
            if self.cards.reduced_motion {
                if let Some(award) = &mut self.award {
                    award.cancel();
                }
            }
            self.message = format!(
                "Returned {} · net {} incl fee {} · next {}x eligible {}{}",
                money(self.cards.table.last_gross),
                money(self.cards.table.last_net),
                money(self.lightning.last_fee),
                self.lightning.carried_multiplier,
                money(self.lightning.eligible_limit),
                if self.lightning.eligible_limit > 0 {
                    format!(" · {CARRY_DISCLOSURE}")
                } else {
                    String::new()
                }
            );
            self.adopt_refusal();
        }
    }
    pub fn decision(&mut self, d: Decision) {
        if self.guide.is_some() || self.help {
            return;
        }
        if d == Decision::CashOut {
            self.message =
                "Lightning Cash Out requires its own captured quotes and fee/carry policy".into();
            return;
        }
        if self.fixture.is_some() && d != Decision::Stand {
            self.message =
                "Recorded fixture supports Stand only; other branches remain open".into();
            return;
        }
        self.cards.decision(d);
        self.adopt_refusal();
        self.sync();
    }
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.menu.as_ref()?.selected()?;
        if !entry.enabled || entry.value != Target::Main {
            return None;
        }
        self.cards.placement_refusal(0, Bet::Main, CHIPS[self.chip])
    }

    fn open_bets(&mut self) {
        let entry = MenuEntry::new(Target::Main, "Main · automatic equal Lightning fee", "m");
        let entry = match self.can_place(CHIPS[self.chip]) {
            Ok(()) => entry,
            Err(e) => entry.disabled(e),
        };
        self.menu = Some(KeyboardMenu::new(vec![entry]));
    }
    fn open_decisions(&mut self) {
        let ds = if self.cards.table.phase == Phase::Insurance {
            vec![Decision::Insure, Decision::DeclineInsurance]
        } else {
            vec![
                Decision::Hit,
                Decision::Stand,
                Decision::Double,
                Decision::Split,
            ]
        };
        self.menu = Some(KeyboardMenu::new(
            ds.into_iter()
                .map(|d| {
                    let e = MenuEntry::new(Target::Decision(d), d.name(), d.mnemonic());
                    match self.cards.table.can_decide(d) {
                        Ok(()) => e,
                        Err(reason) => e.disabled(reason),
                    }
                })
                .collect(),
        ));
    }
    pub fn handle_key(&mut self, k: KeyEvent) {
        if self.cards.quote_inspector.handle(k) {
            return;
        }
        self.sync_carry(true);
        self.cards.sync_balance();
        self.route_key(k);
        self.cards.sync_balance();
    }
    /// Follows the wallet's carry between rounds: its remaining life, and a carry the daily
    /// close forfeited, which the table drops with its eligible allocation. With `catch_up`
    /// the economy first emits the boundaries the clock has passed.
    fn sync_carry(&mut self, catch_up: bool) {
        let Some(wallet) = self.cards.wallet().cloned() else {
            return;
        };
        if !self.cards.table.betting() || self.cards.busy() {
            return;
        }
        if !self.catch_up_carry_clock(&wallet, catch_up) {
            return;
        }
        let open = wallet.open_carry();
        self.carry_life = open.map(|(_, left)| left);
        if let Some((carry, _)) = open {
            self.lightning.carried_multiplier = carry.carry.multiplier.0;
            self.lightning.eligible_limit = carry.carry.limit.0;
            self.lightning.allocated_lightning =
                self.cards.table.seats[0].stakes[0].min(carry.carry.limit.0);
        }
        if open.is_none() && self.lightning.eligible_limit > 0 {
            self.clear_forfeited_carry();
        }
    }
    /// Catching up can fail without changing the table's view of its carry.
    fn catch_up_carry_clock(&mut self, wallet: &Wallet, catch_up: bool) -> bool {
        if catch_up {
            if let Err(error) = wallet.tick() {
                self.message = format!("Economy error: {error}");
                return false;
            }
        }
        true
    }
    fn clear_forfeited_carry(&mut self) {
        self.lightning.forfeit();
        for (_, eligible) in &mut self.book_history {
            *eligible = 0;
        }
        self.message = format!("Lightning boost forfeited at the daily close · {CARRY_DISCLOSURE}");
    }
    fn handle_bet_menu(&mut self, k: KeyEvent) -> bool {
        if k.code == KeyCode::Enter {
            if let Some(reason) = self.candidate_refusal() {
                self.message.clone_from(&reason);
                self.projected_refusal = Some(reason);
                return true;
            }
        }
        let Some(menu) = &mut self.menu else {
            return false;
        };
        match menu.handle(k) {
            MenuAction::Select(target) => {
                self.menu = None;
                match target {
                    Target::Main => self.place(CHIPS[self.chip]),
                    Target::Chip(i) => self.chip = i,
                    Target::Decision(d) => self.decision(d),
                }
            }
            MenuAction::Cancel => self.menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, k: KeyEvent) {
        let k = if self.menu.is_none()
            && !self.help
            && self.guide.is_none()
            && (self.cards.table.betting() || k.code != KeyCode::Char('h'))
        {
            crate::navigation::normalize_navigation_key(k)
        } else {
            k
        };
        if k.code == KeyCode::Char('q')
            || k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL)
        {
            self.cards.quitting = true;
            return;
        }
        if k.kind == KeyEventKind::Release
            || k.kind == KeyEventKind::Repeat
                && !((self.menu.is_some())
                    && k.modifiers.is_empty()
                    && matches!(k.code, KeyCode::Char('h' | 'j' | 'k' | 'l')))
                && !matches!(k.code, KeyCode::Up | KeyCode::Down)
        {
            return;
        }
        if let Some(guide) = &mut self.guide {
            match guide.handle(k) {
                GuideAction::Stay => {}
                GuideAction::Close => self.guide = None,
                GuideAction::Notes => {
                    self.guide = None;
                    self.help = true;
                }
            }
            return;
        }
        if self.handle_bet_menu(k) {
            return;
        }
        if self.help {
            if k.code == KeyCode::Char('?') {
                self.help = false;
                self.guide = Some(Guide::default());
            } else if matches!(k.code, KeyCode::Esc | KeyCode::Char('e')) {
                self.help = false;
            }
            return;
        }
        if k.code == KeyCode::Char('?') {
            self.guide = Some(Guide::default());
            return;
        }
        if k.code == KeyCode::Char('e') {
            self.help = true;
            return;
        }
        if self.cards.busy() {
            if matches!(k.code, KeyCode::Char(' ') | KeyCode::Enter | KeyCode::Esc) {
                self.cards.skip();
                self.sync();
                if let Some(award) = &mut self.award {
                    award.cancel();
                }
            }
            return;
        }
        self.table_key(k);
    }

    fn table_key(&mut self, k: KeyEvent) {
        match k.code {
            KeyCode::Esc => self.cards.menu_requested = true,
            KeyCode::Char('b') => {
                if self.cards.table.betting() {
                    self.open_bets()
                } else {
                    self.open_decisions()
                }
            }
            KeyCode::Char('i') if self.cards.table.betting() => {
                let entries = chip_menu_for_at(&CHIPS, self.chip)
                    .entries()
                    .iter()
                    .map(|e| MenuEntry::new(Target::Chip(e.value), &e.label, &e.mnemonic))
                    .collect();
                self.menu = Some(KeyboardMenu::new(entries).with_selected_index(self.chip));
            }
            KeyCode::Char(c @ '1'..='6') if self.cards.table.betting() => {
                self.chip = c as usize - '1' as usize
            }
            KeyCode::Enter if self.cards.table.betting() => self.place(CHIPS[self.chip]),
            KeyCode::Char(' ') => self.start_deal(),
            KeyCode::Char('u') if self.can_undo() => {
                if self.cards.table.undo().is_ok() {
                    if let Some((fee, light)) = self.book_history.pop() {
                        self.lightning.pending_fee = fee;
                        self.lightning.allocated_lightning = light;
                    }
                }
            }
            KeyCode::Char('x') if self.cards.table.betting() => {
                let fee = self.lightning.pending_fee;
                if self.cards.table.clear().is_ok() {
                    self.cards.table.balance += fee;
                    self.book_history
                        .push((fee, self.lightning.allocated_lightning));
                    self.lightning.pending_fee = 0;
                    self.lightning.allocated_lightning = 0;
                }
            }
            KeyCode::Char('r') if self.can_repeat() => self.place(self.previous_stake),
            KeyCode::Char('t') => {
                self.strategy_hint = !self.strategy_hint;
                self.message = if self.strategy_hint {
                    "Lightning strategy hint on · optimal play for this boost and offer".into()
                } else {
                    "Lightning strategy hint off".into()
                };
            }
            KeyCode::Char('h' | 'H') => self.decision(Decision::Hit),
            KeyCode::Char('s') => self.decision(Decision::Stand),
            KeyCode::Char('d') => self.decision(Decision::Double),
            KeyCode::Char('p') => self.decision(Decision::Split),
            KeyCode::Char('y') => self.decision(Decision::Insure),
            KeyCode::Char('n') => self.decision(Decision::DeclineInsurance),
            _ => {}
        }
    }
}
impl TerminalGame for App {
    fn tick(&mut self, dt: Duration) {
        if self.cards.quote_inspector.is_open() {
            return;
        }
        if let Some(guide) = &mut self.guide {
            guide.tick(dt);
            return;
        }
        if self.help {
            return;
        }
        self.cards.tick(dt);
        if let Some(award) = &mut self.award {
            if self.cards.reduced_motion {
                award.cancel();
            } else {
                award.tick(dt);
            }
        }
        self.sync();
        self.sync_carry(true);
        self.cards.sync_balance();
    }
    fn render(&mut self, f: &mut Frame, dt: Duration) {
        if self.cards.quote_inspector.is_open() {
            self.cards
                .render_precommit(f, 0, Bet::Main, CHIPS[self.chip]);
            return;
        }
        self.sync_carry(false);
        self.cards.sync_balance();
        if let Some(guide) = &self.guide {
            guide.render(f, self.cards.reduced_motion);
            return;
        }
        ui::render(f, self);
        if self.help {
            return;
        }
        let area = f.area();
        self.cards
            .effects
            .process_effects(dt.into(), f.buffer_mut(), area);
    }
    fn key(&mut self, k: KeyEvent) {
        self.handle_key(k);
    }
    fn presentation_paused(&self) -> bool {
        self.cards.quote_inspector.is_open() || self.guide.is_some() || self.help
    }
    fn mouse(&mut self, _: MouseEvent) {}
    fn resized(&mut self) {
        self.cards.resized();
        if let Some(award) = &mut self.award {
            award.cancel();
        }
        self.allocation_areas = [Rect::default(); 2];
    }
    fn quitting(&self) -> bool {
        self.cards.quitting
    }
    fn menu_requested(&self) -> bool {
        self.cards.menu_requested
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.cards.menu_requested)
    }
}
