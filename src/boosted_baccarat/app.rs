use super::{
    economy,
    rules::{settle_book, Bet, LightningCard, Round, Rules, Table},
};
use crate::{
    baccarat::rules::{Card, Winner},
    economy::{
        adapter::{Payable, PreviewError, Wallet},
        admission::LiveLimit,
        quote::types::Quote,
    },
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
    presentation::{money, BG, GOLD},
    results::{ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::{layout::Rect, Frame};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tachyonfx::{fx, Effect, EffectManager, Interpolation, Motion};

mod continuation;

pub const LIGHTNING_END_MS: u64 = 2800;
pub const SETTLEMENT_MS: u64 = 6200;
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct CaptureFixture {
    pub schema_version: u8,
    pub game_id: String,
    pub observation_mode: String,
    pub fixture_id: String,
    pub initial_balance_cents: i64,
    pub initial_round: u64,
    pub initial_cards_dealt: usize,
    pub book: BTreeMap<Bet, i64>,
    pub round: Round,
    pub after_place_balance_cents: i64,
    pub gross_cents: i64,
    pub settled_balance_cents: i64,
}
impl CaptureFixture {
    pub fn validate_for(&self, rules: &Rules) -> Result<(), String> {
        if self.schema_version != 1
            || self.game_id != rules.game_id
            || self.observation_mode != "normal-demo"
        {
            return Err("Unsupported Lightning capture identity".into());
        }
        let debit: i64 = self.book.values().map(|s| s + rules.fee(*s)).sum();
        let gross: i64 = settle_book(&self.book, &self.round, rules)?
            .iter()
            .map(|s| s.gross)
            .sum();
        if self.initial_balance_cents - debit != self.after_place_balance_cents
            || gross != self.gross_cents
            || self.after_place_balance_cents + gross != self.settled_balance_cents
        {
            return Err("Captured accounting does not reconcile".into());
        }
        Ok(())
    }
}
struct Pending {
    round: Round,
    elapsed: Duration,
    /// The CHIPS the economy paid at the draw, hidden from the balance until the reveal.
    paid_now: i64,
}
pub struct App {
    pub quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected: Bet,
    pub chip: usize,
    pub menu: Option<KeyboardMenu<Bet>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub message: String,
    pub reduced_motion: bool,
    pub quitting: bool,
    pub menu_requested: bool,
    pub help: bool,
    pub results: ResultView,
    pub effects: EffectManager<&'static str>,
    pub stage_area: Rect,
    pub(super) chip_cues: BTreeMap<Bet, Effect>,
    pending: Option<Pending>,
    replay: Option<CaptureFixture>,
    replay_used: bool,
    pub(super) last_face_count: usize,
    pub(super) presented_cards: BTreeSet<(usize, usize)>,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    wallet: Option<Wallet>,
    payable: Option<Payable>,
    recovery: continuation::Recovery,
    projected_book: Option<crate::economy::units::BookId>,
}
impl App {
    pub fn new(seed: u64, reduced: bool, rules: &'static Rules) -> Self {
        Self {
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed, rules),
            selected: Bet::Player,
            chip: 0,
            menu: None,
            chip_menu: None,
            message: "b → p → Enter · add bets with b · Space deal · every chip adds 20% fee"
                .into(),
            reduced_motion: reduced,
            quitting: false,
            menu_requested: false,
            help: false,
            results: ResultView::default(),
            effects: EffectManager::default(),
            stage_area: Rect::default(),
            chip_cues: BTreeMap::new(),
            pending: None,
            replay: None,
            replay_used: false,
            last_face_count: 0,
            presented_cards: BTreeSet::new(),
            refusal: None,
            wallet: None,
            payable: None,
            recovery: continuation::Recovery::Ready,
            projected_book: None,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and Space commits through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_boosted();
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. While a drawn round is unrevealed the
    /// CHIPS paid at the draw stay hidden, so the view shows the wallet as it stood after
    /// acceptance.
    pub(super) fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        let held = match &self.pending {
            Some(pending) => pending.paid_now,
            None => self.table.active(),
        };
        self.table.balance = wallet.available().0 - held;
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        let bet = self
            .menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or(self.selected, |entry| entry.value);
        crate::economy::quote_ui::QuoteRows::new(
            &self.preview_quote(bet, self.table.rules.chips[self.chip]),
            self.wallet.as_ref(),
        )
    }

    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let projected = self
            .table
            .preview_place(entry.value, self.table.rules.chips[self.chip])
            .and_then(|book| economy::request(&self.table, &book).map_err(|e| e.to_string()));
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            projected,
            &economy::rules(self.table.rules),
        )
    }

    /// The quote of `chip` cents on one target, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the target fails the table rules or cannot be priced.
    pub fn preview_quote(&self, bet: Bet, chip: i64) -> Result<Quote, PreviewError> {
        self.preview(&BTreeMap::from([(bet, chip)]))
    }
    /// The quote of the whole book on the table, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, the book is empty, or it cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        self.preview(&self.table.book)
    }
    fn preview(&self, stakes: &BTreeMap<Bet, i64>) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(&self.table, stakes)?;
        Ok(wallet.preview(&request, &economy::rules(self.table.rules))?)
    }
    /// Why `bet` cannot take a chip at the current house capacity: its live limit is below
    /// the 1 CHIP minimum (ECONOMY §3.4; in practice the Tie at K = 500k). Only the Tie is
    /// probed, because its maximum profit is the 500,000 round cap at any stake.
    fn capacity_gate(&self, bet: Bet) -> Option<String> {
        let wallet = self.wallet.as_ref().filter(|_| bet == Bet::Tie)?;
        let limit = economy::wager(&self.table, bet)
            .map_err(|error| error.to_string())
            .and_then(|wager| {
                wallet
                    .live_limit(&wager, &economy::rules(self.table.rules))
                    .map_err(|error| error.to_string())
            });
        match limit {
            Ok(LiveLimit::Available { .. }) => None,
            Ok(LiveLimit::Unavailable { .. }) => Some(format!(
                "{} unavailable at current house capacity",
                bet.name()
            )),
            Err(error) => Some(format!("{} limit unavailable: {error}", bet.name())),
        }
    }
    fn eligibility(&self, bet: Bet, amount: i64) -> Result<(), String> {
        self.table
            .eligibility(bet, amount)
            .map_err(|e| crate::presentation::restate_amounts(&e))?;
        self.capacity_gate(bet).map_or(Ok(()), Err)
    }
    pub fn capture_replay(
        fixture: CaptureFixture,
        reduced: bool,
        rules: &'static Rules,
    ) -> Result<Self, String> {
        fixture.validate_for(rules)?;
        let mut a = Self::new(0, reduced, rules);
        a.table.balance = fixture.initial_balance_cents;
        a.table.rounds = fixture.initial_round;
        a.table.cards_dealt = fixture.initial_cards_dealt;
        a.message = "CAPTURE REPLAY · place the recorded mixed book, then Space".into();
        a.replay = Some(fixture);
        Ok(a)
    }
    pub fn rules(&self) -> &'static Rules {
        self.table.rules
    }
    pub fn result_rows(&self) -> Vec<ResultRow> {
        self.table
            .settlements
            .iter()
            .map(|s| ResultRow {
                label: s.bet.name().into(),
                stake: s.stake,
                fee: s.fee,
                gross: s.gross,
                net: s.net,
                kind: if s.push {
                    ResultKind::Return
                } else if s.gross > 0 {
                    ResultKind::Win
                } else {
                    ResultKind::Loss
                },
                matched_multiplier: (s.multiplier > 1).then_some(s.multiplier),
            })
            .collect()
    }
    pub fn replay_mode(&self) -> bool {
        self.replay.is_some()
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn elapsed(&self) -> Duration {
        self.pending
            .as_ref()
            .map_or(Duration::from_millis(SETTLEMENT_MS), |p| p.elapsed)
    }
    fn round(&self) -> Option<&Round> {
        self.pending
            .as_ref()
            .map(|p| &p.round)
            .or_else(|| self.table.history.last())
    }
    pub fn public_lightning(&self) -> Vec<LightningCard> {
        let Some(r) = self.round() else { return vec![] };
        let count = if self.busy() {
            self.elapsed().as_millis().saturating_sub(400) / 450
        } else {
            5
        };
        r.lightning.iter().take(count as usize).cloned().collect()
    }
    pub fn dealt(&self, hand: usize, index: usize) -> bool {
        if !self.busy() {
            return self.round().is_some_and(|r| {
                if hand == 0 {
                    r.hand.player.len() > index
                } else {
                    r.hand.banker.len() > index
                }
            });
        }
        let order = match (hand, index) {
            (0, 0) => 0,
            (1, 0) => 1,
            (0, 1) => 2,
            (1, 1) => 3,
            (0, 2) => 4,
            _ => 5,
        };
        let at = if index < 2 {
            LIGHTNING_END_MS + order * 175
        } else if hand == 0 {
            4800
        } else {
            5150
        };
        self.elapsed().as_millis() >= u128::from(at)
            && self.round().is_some_and(|r| {
                if hand == 0 {
                    r.hand.player.len() > index
                } else {
                    r.hand.banker.len() > index
                }
            })
    }
    pub fn public_card(&self, hand: usize, index: usize) -> Option<Card> {
        let r = self.round()?;
        let order = match (hand, index) {
            (0, 0) => 0,
            (0, 1) => 1,
            (1, 0) => 2,
            (1, 1) => 3,
            (0, 2) => 4,
            _ => 5,
        };
        if self.busy()
            && self.elapsed().as_millis() < u128::from(LIGHTNING_END_MS + 700 + order * 350)
        {
            return None;
        }
        if hand == 0 {
            r.hand.player.get(index).copied()
        } else {
            r.hand.banker.get(index).copied()
        }
    }
    pub fn public_result(&self) -> Option<Winner> {
        let r = self.round()?;
        let all = (0..r.hand.player.len()).all(|i| self.public_card(0, i).is_some())
            && (0..r.hand.banker.len()).all(|i| self.public_card(1, i).is_some());
        all.then_some(r.hand.winner)
    }
    pub fn public_multiplier(&self, bet: Bet) -> Option<i64> {
        let sides: &[usize] = match bet {
            Bet::Player | Bet::PlayerPair => &[0],
            Bet::Banker | Bet::BankerPair => &[1],
            Bet::Tie => &[0, 1],
        };
        let selection = self.public_lightning();
        let cards: Vec<_> = sides
            .iter()
            .flat_map(|side| {
                (0..if bet.pair() { 2 } else { 3 }).filter_map(|i| self.public_card(*side, i))
            })
            .collect();
        (!cards.is_empty()).then(|| {
            cards
                .iter()
                .map(|card| {
                    selection
                        .iter()
                        .find(|selected| selected.card == *card)
                        .map_or(1, |selected| i64::from(selected.multiplier))
                })
                .product()
        })
    }
    pub fn phase(&self) -> &'static str {
        if !self.busy() {
            "BETTING OPEN"
        } else if self.elapsed().as_millis() < u128::from(LIGHTNING_END_MS) {
            self.table.rules.selection_name
        } else {
            "DEAL / REVEAL · BETTING LOCKED"
        }
    }
    pub fn place(&mut self, bet: Bet) {
        if self.busy() {
            return;
        }
        self.sync_balance();
        self.selected = bet;
        let chip = self.table.rules.chips[self.chip];
        let placed = self
            .capacity_gate(bet)
            .map_or_else(|| self.table.place(bet, chip), Err);
        self.message = match placed {
            Ok(()) => {
                if !self.reduced_motion {
                    self.chip_cues
                        .insert(bet, fx::fade_from_fg(GOLD, (250, Interpolation::SineOut)));
                }
                format!(
                    "{} +{} +{} fee · active {} · b add another bet · Space deal",
                    bet.name(),
                    money(self.table.rules.chips[self.chip]),
                    money(self.table.rules.fee(self.table.rules.chips[self.chip])),
                    money(self.table.active())
                )
            }
            Err(e) => e,
        };
    }
    fn open_bets(&mut self) {
        let entries = Bet::ALL
            .into_iter()
            .map(|b| {
                let e = MenuEntry::new(
                    b,
                    format!(
                        "{} · {} placed · {}",
                        b.name(),
                        money(self.table.book.get(&b).copied().unwrap_or(0)),
                        self.table.rules.ratio(b)
                    ),
                    b.mnemonic(),
                );
                match self.eligibility(b, self.table.rules.chips[self.chip]) {
                    Ok(()) => e,
                    Err(reason) => e.disabled(crate::presentation::restate_amounts(&reason)),
                }
            })
            .collect();
        self.menu = Some(
            KeyboardMenu::new(entries).with_selected_index(
                Bet::ALL
                    .iter()
                    .position(|b| *b == self.selected)
                    .unwrap_or(0),
            ),
        );
    }
    /// Space (and `f`, a free hand): at a wallet the book is validated, quoted, accepted,
    /// drawn, settled and finalized in this call; the reveal only projects.
    pub fn start_deal(&mut self, free: bool) {
        if self.busy() || self.retry_boosted() {
            return;
        }
        self.sync_balance();
        if !free && self.table.book.is_empty() {
            self.message = "Place a bet first · f free hand".into();
            return;
        }
        if free && !self.table.book.is_empty() {
            self.message = "Clear wagers before a free hand".into();
            return;
        }
        let drawn = if self.replay.is_some() {
            self.replay_round(free).map(|round| (round, 0))
        } else if free {
            self.durable_free()
        } else {
            self.draw_round()
        };
        let Some((round, paid_now)) = drawn else {
            return;
        };
        self.chip_cues.clear();
        self.pending = Some(Pending {
            round,
            elapsed: Duration::ZERO,
            paid_now,
        });
        self.sync_balance();
        self.last_face_count = 0;
        self.presented_cards.clear();
        self.message = format!(
            "{} cards first, then hand reveals · betting locked",
            self.table.rules.selection_name
        );
        if let Some(text) = self.payable.as_ref().map(Payable::text) {
            self.refuse(text);
        }
        if !self.reduced_motion {
            self.effects.add_unique_effect(
                "lightning",
                fx::sweep_in(Motion::LeftToRight, 5, 1, BG, (600, Interpolation::QuadOut))
                    .with_area(self.stage_area),
            );
        } else {
            self.finish();
        }
    }
    /// The captured round, when the book and debit match the capture; draws no chance and
    /// emits nothing.
    fn replay_round(&mut self, free: bool) -> Option<Round> {
        let f = self.replay.as_ref()?;
        if self.replay_used {
            self.message = "Capture replay complete · repeat / undo still available".into();
            return None;
        }
        if free || self.table.book != f.book || self.table.balance != f.after_place_balance_cents {
            self.message = "Replay requires its original mixed book and fee debit".into();
            return None;
        }
        let round = f.round.clone();
        self.replay_used = true;
        self.table.cards_dealt += round.hand.player.len() + round.hand.banker.len();
        Some(round)
    }
    /// Draws the round. At a wallet the shoe is reshuffled first when it is short (so the
    /// quoted shoe is the dealt shoe), then the book is committed, drawn and settled here; a
    /// refusal leaves every chip on the table as a reservation.
    fn draw_round(&mut self) -> Option<(Round, i64)> {
        let Some(wallet) = self.wallet.clone() else {
            return Some((self.table.next_round(), 0));
        };
        self.durable_paid(&wallet)
    }
    pub fn finish(&mut self) {
        self.chip_cues.clear();
        if let Some(p) = self.pending.take() {
            self.effects = EffectManager::default();
            match self.table.settle(p.round.clone()) {
                Ok(()) => {
                    let gross: i64 = self.table.settlements.iter().map(|s| s.gross).sum();
                    let net: i64 = self.table.settlements.iter().map(|s| s.net).sum();
                    self.message = format!(
                        "{:?} · returned {} · net {} · b bet · r repeat · betting restored",
                        p.round.hand.winner,
                        money(gross),
                        money(net)
                    );
                    if let Some(text) = self.payable.as_ref().map(Payable::text) {
                        self.refuse(text);
                    }
                    if !self.reduced_motion {
                        self.effects.add_unique_effect(
                            "settlement",
                            fx::fade_from_fg(GOLD, (600, Interpolation::SineOut))
                                .with_area(self.stage_area),
                        );
                    }
                }
                Err(e) => {
                    self.message = e;
                    self.pending = Some(Pending {
                        elapsed: Duration::from_millis(SETTLEMENT_MS),
                        ..p
                    });
                }
            }
            self.sync_balance();
        }
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(key) {
            return;
        }
        self.route_key(key);
        self.sync_balance();
    }
    fn handle_bet_menu(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Enter {
            if let Some(reason) = self.candidate_refusal() {
                self.refuse(reason);
                return true;
            }
        }
        let Some(menu) = &mut self.menu else {
            return false;
        };
        match menu.handle(key) {
            MenuAction::Highlight(b) => self.selected = b,
            MenuAction::Select(b) => {
                self.menu = None;
                self.place(b)
            }
            MenuAction::Cancel => self.menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        let key = if self.menu.is_none() && self.chip_menu.is_none() && !self.help {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if ignored_input(key) {
            return;
        }
        if self.close_or_recover(key) {
            return;
        }
        if self.results.handle(key, self.table.settlements.len()) {
            return;
        }
        if let Some(menu) = self.chip_menu.as_mut() {
            match menu.handle(key) {
                MenuAction::Select(i) => {
                    self.chip = i;
                    self.chip_menu = None
                }
                MenuAction::Cancel => self.chip_menu = None,
                _ => {}
            }
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if self.help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                self.help = false
            }
            return;
        }
        if self.busy() {
            if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) {
                self.finish()
            }
            return;
        }
        match key.code {
            KeyCode::Char('v') if key.kind != KeyEventKind::Repeat => self.results.open(),
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('b') => self.open_bets(),
            KeyCode::Char('i') => {
                self.chip_menu = Some(crate::navigation::chip_menu_for_at(
                    self.table.rules.chips,
                    self.chip,
                ))
            }
            KeyCode::Char('1'..='7') => {
                if let KeyCode::Char(c) = key.code {
                    let index = c as usize - '1' as usize;
                    if index < self.table.rules.chips.len() {
                        self.chip = index;
                    }
                }
            }
            KeyCode::Enter => self.place(self.selected),
            KeyCode::Char(' ') => self.start_deal(false),
            KeyCode::Char('f') => self.start_deal(true),
            KeyCode::Char('u') => {
                self.table.undo();
                self.chip_cues.clear();
            }
            KeyCode::Char('x') => {
                self.table.clear();
                self.chip_cues.clear();
            }
            KeyCode::Char('r') => {
                self.message = match self.table.repeat() {
                    Ok(()) => {
                        self.chip_cues.clear();
                        "Full book repeated including 20% fees · Space deal".into()
                    }
                    Err(e) => e,
                }
            }
            KeyCode::Char('d') => {
                self.message = match self.table.double() {
                    Ok(()) => {
                        self.chip_cues.clear();
                        "Full book doubled including 20% fees · Space deal".into()
                    }
                    Err(e) => e,
                }
            }
            KeyCode::Backspace => {
                match self
                    .table
                    .remove(self.selected, self.table.rules.chips[self.chip])
                {
                    Ok(()) => self.chip_cues.clear(),
                    Err(e) => self.message = e,
                }
            }
            KeyCode::Char('?') => self.help = true,
            KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                let i = Bet::ALL
                    .iter()
                    .position(|b| *b == self.selected)
                    .unwrap_or(0);
                let delta = if matches!(key.code, KeyCode::Left | KeyCode::Up) {
                    4
                } else {
                    1
                };
                self.selected = Bet::ALL[(i + delta) % 5]
            }
            _ => {}
        }
    }
    pub fn render_with_selection(
        &mut self,
        frame: &mut Frame,
        elapsed: Duration,
        selection: Option<super::ui::SelectionPresenter<'_>>,
    ) {
        self.render_with_presenters(frame, elapsed, selection, None);
    }
    /// Render variant-owned scenes while retaining shared effect and receipt ownership.
    pub fn render_with_presenters(
        &mut self,
        frame: &mut Frame,
        elapsed: Duration,
        selection: Option<super::ui::SelectionPresenter<'_>>,
        board: Option<super::ui::BoardPresenter<'_>>,
    ) {
        if self.quote_inspector.is_open() {
            let bet = self
                .menu
                .as_ref()
                .and_then(|menu| menu.selected())
                .map_or(self.selected, |entry| entry.value);
            let preview = self.preview_quote(bet, self.table.rules.chips[self.chip]);
            self.quote_inspector.render_table(
                frame,
                &preview,
                self.wallet.as_ref(),
                &economy::rules(self.table.rules),
            );
            return;
        }
        self.sync_balance();
        super::ui::render_with_presenters(frame, self, elapsed, selection, board);
        let area = frame.area();
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
        if self.results.open {
            crate::results::render_overlay(
                frame,
                self.table.completed,
                &self.result_rows(),
                self.results.selected,
                self.table.rules.title,
            );
        }
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            return;
        }
        if let Some(p) = &mut self.pending {
            p.elapsed += elapsed;
            if p.elapsed >= Duration::from_millis(SETTLEMENT_MS) {
                self.finish();
            }
        }
        self.sync_balance();
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        self.render_with_selection(frame, elapsed, None);
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key)
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, _: MouseEvent) {}
    fn resized(&mut self) {
        self.results.clear_effects();
        self.effects = EffectManager::default();
        self.chip_cues.clear();
        self.stage_area = Rect::default();
    }
    fn quitting(&self) -> bool {
        self.quitting
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.menu_requested)
    }
    fn menu_requested(&self) -> bool {
        self.menu_requested
    }
}

fn ignored_input(key: KeyEvent) -> bool {
    key.kind == KeyEventKind::Release
        || (key.kind == KeyEventKind::Repeat && key.code == KeyCode::Enter)
}

impl App {
    fn close_or_recover(&mut self, key: KeyEvent) -> bool {
        if key.code == KeyCode::Char('q')
            || (key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            self.quitting = true;
            return true;
        }
        self.handle_recovery(key)
    }
}
