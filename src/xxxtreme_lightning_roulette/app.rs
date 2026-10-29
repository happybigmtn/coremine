#[path = "run_controls.rs"]
mod run_controls;
use super::{
    capture::CaptureFixture,
    economy,
    rules::{Bet, Lightning, Round, Table, CHIPS},
    ui,
};
use crate::{
    economy::{
        adapter::{
            refusal_text, NativePlay, NativeReceipt, NativeRecovery, NativeRecoveryStage,
            PreviewError, Wallet,
        },
        quote::types::{GameId, Quote, QuoteRequest},
        run_draw::{NativeInputs, NativeRound},
        units::BookId,
    },
    navigation::{KeyboardMenu, MenuAction, MenuEntry},
    presentation::{money, GOLD},
    results::{CompletedMeta, CreditBalances, ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{layout::Rect, Frame};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tachyonfx::{fx, EffectManager, Interpolation};
struct Spin {
    round: Round,
    elapsed: Duration,
    /// The table has projected the round (results, history, returned chips).
    settled: bool,
    /// The CHIPS the economy credited at the draw (`paid_now`), hidden from the balance view
    /// until the round is projected.
    paid_now: i64,
}
struct RevealTimes {
    chain: u128,
    double: u128,
    wheel: u128,
    number: u128,
    settlement: u128,
    ready: u128,
}
impl Spin {
    fn times(&self) -> RevealTimes {
        let base_count = self
            .round
            .lightning
            .iter()
            .filter(|l| !self.round.chains.iter().any(|c| c.to == l.number))
            .count();
        let chain = 1500.max(600 + base_count as u128 * 180);
        let double = 2400.max(chain + self.round.chains.len() as u128 * 180);
        let wheel = 2900.max(double + self.round.doubles.len() as u128 * 180);
        RevealTimes {
            chain,
            double,
            wheel,
            number: wheel + 400,
            settlement: wheel + 900,
            ready: wheel + 1700,
        }
    }
}
/// Logical board geometry shared by keyboard focus and rendered hit targets.
/// Even coordinates are number centres; odd coordinates are their boundaries.
pub fn betting_anchor(bet: Bet) -> Option<(i16, i16)> {
    if !bet.valid() {
        return None;
    }
    let number = |n: u8| {
        (
            2 + 2 * i16::from((n - 1) / 3),
            2 * (2 - i16::from((n - 1) % 3)),
        )
    };
    Some(match bet {
        Bet::Straight(0) => (0, 2),
        Bet::Straight(n) => number(n),
        Bet::Split([0, n]) => (1, number(n).1),
        Bet::Split([a, b]) => {
            let (ax, ay) = number(a);
            let (bx, by) = number(b);
            ((ax + bx) / 2, (ay + by) / 2)
        }
        Bet::Corner(n) => {
            let (x, y) = number(n);
            (x + 1, y - 1)
        }
        Bet::Street(n) => (number(n).0, 5),
        Bet::Line(n) => (number(n).0 + 1, 5),
        Bet::ZeroTrio(1) => (1, 3),
        Bet::ZeroTrio(_) => (1, 1),
        Bet::ZeroFour => (1, 5),
        Bet::Column(n) => (26, 2 * (3 - i16::from(n))),
        Bet::Dozen(n) => (5 + 8 * (i16::from(n) - 1), 6),
        Bet::Low => (3, 7),
        Bet::Even => (7, 7),
        Bet::Red => (11, 7),
        Bet::Black => (15, 7),
        Bet::Odd => (19, 7),
        Bet::High => (23, 7),
    })
}

/// Move geometrically without wrapping to an unrelated wager at an edge.
pub fn navigate_bet(selected: Bet, direction: KeyCode) -> Bet {
    let Some((x, y)) = betting_anchor(selected) else {
        return selected;
    };
    let (dx, dy) = match direction {
        KeyCode::Left => (-1, 0),
        KeyCode::Right => (1, 0),
        KeyCode::Up => (0, -1),
        KeyCode::Down => (0, 1),
        _ => return selected,
    };
    let candidates = Bet::roster()
        .into_iter()
        .filter_map(|bet| {
            let (bx, by) = betting_anchor(bet)?;
            let forward = (bx - x) * dx + (by - y) * dy;
            let transverse = ((bx - x) * dy - (by - y) * dx).abs();
            (forward > 0).then_some((bet, forward, transverse))
        })
        .collect::<Vec<_>>();
    if y >= 6 && dy != 0 {
        return candidates
            .into_iter()
            .min_by_key(|(_, forward, transverse)| (*forward, *transverse))
            .map_or(selected, |(bet, _, _)| bet);
    }
    // The regular lattice has a target on every edge and intersection. When
    // entering the sparse outside rows, use the closest anchor on the next row.
    if let Some((bet, _, _)) = candidates
        .iter()
        .filter(|(_, _, side)| *side == 0)
        .min_by_key(|(_, forward, _)| *forward)
    {
        return *bet;
    }
    if y >= 6 && dx != 0 {
        return selected;
    }
    candidates
        .into_iter()
        .min_by_key(|(_, forward, transverse)| (*forward, *transverse))
        .map_or(selected, |(bet, _, _)| bet)
}
pub struct App {
    run_round: Option<crate::economy::run_session::RunRound>,
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected: Bet,
    pub chip: usize,
    pub bet_menu: Option<KeyboardMenu<Bet>>,
    pub chip_menu: Option<KeyboardMenu<usize>>,
    pub help: bool,
    pub book_menu: Option<KeyboardMenu<Bet>>,
    pub message: String,
    pub reduced_motion: bool,
    pub quitting: bool,
    pub menu_requested: bool,
    pub hits: Vec<(Rect, Bet)>,
    pub effects: EffectManager<(&'static str, usize)>,
    pub result_area: Rect,
    pub replay: Option<CaptureFixture>,
    pub completed: Option<CompletedMeta>,
    pub results: ResultView,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    replay_used: bool,
    spin: Option<Spin>,
    last_visible: BTreeMap<u8, u16>,
    wallet: Option<Wallet>,
    pending_balances: Option<CreditBalances>,
    pending_round: Option<u64>,
    completed_balances: Option<CreditBalances>,
    /// An accepted or uncertain right blocks new wagers until durable recovery succeeds.
    recovering: bool,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            run_round: None,
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed),
            selected: Bet::Straight(17),
            chip: 0,
            bet_menu: None,
            chip_menu: None,
            help: false,
            book_menu: None,
            message: "Arrows move focus · Enter bets · b then type a target".into(),
            reduced_motion,
            quitting: false,
            menu_requested: false,
            hits: vec![],
            effects: EffectManager::default(),
            result_area: Rect::default(),
            replay: None,
            completed: None,
            results: ResultView::default(),
            refusal: None,
            replay_used: false,
            spin: None,
            last_visible: BTreeMap::new(),
            wallet: None,
            pending_balances: None,
            pending_round: None,
            completed_balances: None,
            recovering: false,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and Space commits through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.wallet = Some(wallet);
        self.recover_book();
        self.sync_balance();
        self
    }
    /// Refreshes the balance view from the wallet. While a drawn round is unrevealed the
    /// CHIPS paid at the draw stay hidden, so the view shows the wallet as it stood after
    /// acceptance.
    fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        let held = if self.run_round.is_some() {
            0
        } else {
            self.presentation_hold()
        };
        self.table.balance = wallet.available().0 - held;
    }
    fn presentation_hold(&self) -> i64 {
        match &self.spin {
            Some(spin) if !spin.settled => spin.paid_now,
            None if self.recovering => 0,
            Some(_) | None => self.table.active(),
        }
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        let bet = self
            .bet_menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or(self.selected, |entry| entry.value);
        let projected = self
            .table
            .preview_place(bet, CHIPS[self.chip])
            .map_err(|reason| {
                PreviewError::Quote(crate::economy::quote::QuoteError::InvalidBook(
                    crate::economy::quote::validate::InvalidBook::Rule(reason),
                ))
            })?;
        let increment = projected.get(&bet).copied().unwrap_or(0)
            - self.table.stakes.get(&bet).copied().unwrap_or(0);
        self.preview_quote(bet, increment)
    }
    pub(super) fn placement_label(&self) -> String {
        self.highlighted_quote().map_or_else(
            |_| format!("chip {}", money(CHIPS[self.chip])),
            |quote| {
                format!(
                    "adds {} · chip {}",
                    money(quote.terms.stake.0),
                    money(CHIPS[self.chip])
                )
            },
        )
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.bet_menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let projected = self.table.preview_place(entry.value, CHIPS[self.chip]);
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            projected.map(|book| economy::request(&book)),
            &economy::rules(),
        )
    }
    /// The quote of one bet-menu entry at `chip` cents, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the entry fails the table rules or cannot be priced.
    pub fn preview_quote(&self, entry: Bet, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request([(&entry, &chip)]);
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    /// The quote of the whole book on the table, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, the book is empty, or it cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = economy::request(&self.table.stakes);
        Ok(wallet.preview(&request, &economy::rules())?)
    }
    pub fn capture_replay(fixture: CaptureFixture, reduced: bool) -> Result<Self, String> {
        fixture.validate()?;
        let mut a = Self::new(0, reduced);
        a.table.balance = fixture.initial_balance_cents;
        a.selected = fixture.bets[0].bet;
        a.chip = CHIPS
            .iter()
            .position(|c| *c == fixture.bets[0].stake_cents)
            .ok_or("Captured chip is unavailable")?;
        a.replay = Some(fixture);
        a.message = "CAPTURE REPLAY · place original bets, then Space".into();
        Ok(a)
    }
    pub fn busy(&self) -> bool {
        self.spin.is_some() || self.recovering
    }
    pub(super) fn balance_label(&self) -> String {
        if self
            .wallet
            .as_ref()
            .is_some_and(|wallet| wallet.economy().requires_reopen())
        {
            "Balance unavailable · reopen required".into()
        } else {
            format!("Balance {}", money(self.table.balance))
        }
    }
    fn accepts_table_pointer(&self) -> bool {
        !self.busy()
            && !self.quote_inspector.is_open()
            && self.bet_menu.is_none()
            && self.chip_menu.is_none()
            && !self.help
            && self.book_menu.is_none()
            && !self.results.open
    }
    pub fn elapsed_ms(&self) -> u128 {
        self.spin.as_ref().map_or(0, |s| s.elapsed.as_millis())
    }
    pub fn status(&self) -> &'static str {
        if self.recovering {
            return "RECOVERY REQUIRED";
        }
        match self.spin.as_ref() {
            None => "BETTING READY",
            Some(s) if s.elapsed.as_millis() < 600 => "BETS LOCKED",
            Some(s) if s.elapsed.as_millis() < s.times().chain => "YELLOW LIGHTNING",
            Some(s) if s.elapsed.as_millis() < s.times().double => "CHAIN LIGHTNING",
            Some(s) if s.elapsed.as_millis() < s.times().wheel => "DOUBLE STRIKE",
            Some(s) if s.elapsed.as_millis() < s.times().number => "WHEEL IN MOTION",
            Some(s) if !s.settled => "NUMBER REVEALED",
            Some(_) => "ROUND SETTLED",
        }
    }
    pub fn public_number(&self) -> Option<u8> {
        match &self.spin {
            Some(s) if s.elapsed.as_millis() >= s.times().number => Some(s.round.number),
            Some(_) => None,
            None => self.table.history.last().map(|r| r.number),
        }
    }
    pub fn visible_lightning(&self) -> Vec<Lightning> {
        let Some(s) = &self.spin else {
            return self
                .table
                .history
                .last()
                .map_or(vec![], |r| r.lightning.clone());
        };
        let ms = s.elapsed.as_millis();
        let times = s.times();
        let chain_targets = s.round.chains.iter().map(|c| c.to).collect::<BTreeSet<_>>();
        let mut base_index = 0;
        let mut visible = vec![];
        for l in &s.round.lightning {
            let threshold =
                if let Some(index) = s.round.chains.iter().position(|c| c.to == l.number) {
                    times.chain + index as u128 * 180
                } else {
                    let t = 600 + base_index * 180;
                    base_index += 1;
                    t
                };
            if ms < threshold {
                continue;
            }
            let mut shown = l.clone();
            if let Some(index) = s.round.doubles.iter().position(|d| d.number == l.number) {
                if ms < times.double + index as u128 * 180 {
                    shown.multiplier = s.round.doubles[index].first;
                }
            }
            if !chain_targets.contains(&l.number) || ms >= times.chain {
                visible.push(shown);
            }
        }
        visible
    }
    pub fn public_chains(&self) -> Vec<(u8, u8)> {
        self.spin.as_ref().map_or_else(
            || {
                self.table.history.last().map_or(vec![], |r| {
                    r.chains.iter().map(|c| (c.from, c.to)).collect()
                })
            },
            |s| {
                s.round
                    .chains
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| s.elapsed.as_millis() >= s.times().chain + *i as u128 * 180)
                    .map(|(_, c)| (c.from, c.to))
                    .collect()
            },
        )
    }
    pub fn public_doubles(&self) -> Vec<(u8, u16, u16)> {
        self.spin.as_ref().map_or_else(
            || {
                self.table.history.last().map_or(vec![], |r| {
                    r.doubles
                        .iter()
                        .map(|d| (d.number, d.first, d.second))
                        .collect()
                })
            },
            |s| {
                s.round
                    .doubles
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| s.elapsed.as_millis() >= s.times().double + *i as u128 * 180)
                    .map(|(_, d)| (d.number, d.first, d.second))
                    .collect()
            },
        )
    }
    fn report(&mut self, result: Result<(), String>, ok: &str) {
        self.message = match result {
            Ok(()) => ok.into(),
            Err(e) => e,
        };
    }
    pub fn place(&mut self, bet: Bet) {
        if self.busy() {
            return;
        }
        self.sync_balance();
        self.selected = bet;
        let before = self.table.active();
        let r = self.table.place(bet, CHIPS[self.chip]);
        if r.is_ok() {
            self.pulse(bet);
            self.message = format!(
                "{} · chip {} · stake {}",
                bet.label(),
                money(self.table.active() - before),
                money(*self.table.stakes.get(&bet).unwrap())
            );
        } else {
            self.report(r, "");
        }
    }
    fn pulse(&mut self, bet: Bet) {
        if self.reduced_motion {
            return;
        }
        if let Some((rect, _)) = self.hits.iter().find(|(_, b)| *b == bet) {
            self.effects.add_unique_effect(
                (
                    "chip",
                    Bet::roster().iter().position(|b| *b == bet).unwrap_or(0),
                ),
                fx::fade_from_fg(GOLD, (300, Interpolation::SineOut)).with_area(*rect),
            );
        }
    }
    /// Space: commits the book, draws and settles it in this call; the reveal only projects.
    pub fn start_spin(&mut self) {
        if self.recovering {
            self.recover_book();
            return;
        }
        if self.busy() {
            return;
        }
        self.sync_balance();
        if self.table.active() == 0 {
            let r = self.table.rebet();
            self.report(r, "Previous book restored · Space spins");
            return;
        }
        self.pending_balances = None;
        self.pending_round = None;
        let drawn = if self.replay.is_some() {
            self.replay_round().map(|round| (round, 0))
        } else {
            self.draw_round()
        };
        let Some((round, paid_now)) = drawn else {
            return;
        };
        self.begin_reveal(round, paid_now);
    }
    fn begin_reveal(&mut self, round: Round, paid_now: i64) {
        self.effects = EffectManager::default();
        self.last_visible.clear();
        self.spin = Some(Spin {
            round,
            elapsed: Duration::ZERO,
            settled: false,
            paid_now,
        });
        self.message =
            "Committed local book · lightning and result remain hidden until reveal".into();
        self.sync_balance();
        if self.reduced_motion {
            self.finish();
        }
    }
    /// The captured round, when the book and wallet match the capture; draws no chance and
    /// emits nothing.
    fn replay_round(&mut self) -> Option<Round> {
        let f = self.replay.as_ref()?;
        if self.replay_used {
            self.message = "Capture replay complete".into();
            return None;
        }
        if f.bets.len() != self.table.stakes.len()
            || f.bets
                .iter()
                .any(|b| self.table.stakes.get(&b.bet) != Some(&b.stake_cents))
        {
            self.message = "Replay requires the original wager book".into();
            return None;
        }
        if self.table.balance != f.after_place_balance_cents {
            self.message = "Replay requires the captured wallet balance".into();
            return None;
        }
        let round = f.round.clone();
        self.replay_used = true;
        Some(round)
    }
    /// Draws the round from the AUTHORED v1 law. At a wallet the book is validated, quoted,
    /// accepted, drawn, settled and finalized here; a refusal leaves every chip on the table
    /// as a reservation.
    fn draw_round(&mut self) -> Option<(Round, i64)> {
        let Some(wallet) = self.wallet.clone() else {
            return Some((self.table.demonstration_round(), 0));
        };
        let request = economy::request(&self.table.stakes);
        match crate::economy::adapter::run_control::play(
            &wallet,
            self.run_round.take(),
            request,
            NativeInputs::FreshIndependent,
        ) {
            Ok(NativePlay::Settled(receipt)) => self.native_outcome(receipt),
            Ok(NativePlay::Refused(reason)) => {
                self.refuse(refusal_text(reason));
                None
            }
            Err(error) => {
                self.recovering = match wallet.native_recovery(GameId::XxxtremeLightningRoulette) {
                    Ok(
                        NativeRecovery::None
                        | NativeRecovery::Recoverable {
                            stage: NativeRecoveryStage::Finalized,
                            ..
                        },
                    ) => false,
                    Ok(
                        NativeRecovery::Recoverable {
                            stage: NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled,
                            ..
                        }
                        | NativeRecovery::OpaqueUnresolved { .. },
                    )
                    | Err(_) => true,
                };
                let next = if self.recovering {
                    "recovery required · Space retries; reopen after journal errors"
                } else {
                    "chips stay on the table"
                };
                self.refuse(format!("Economy error: {error} · {next}"));
                None
            }
        }
    }
    fn native_outcome(&mut self, receipt: NativeReceipt) -> Option<(Round, i64)> {
        let outcome = match receipt.outcome {
            NativeRound::Xxxtreme(round) => round,
            NativeRound::American(_) | NativeRound::Dream(_) | NativeRound::Mega(_) => {
                self.recovering = true;
                self.refuse("Recovery returned another game's outcome · reopen the journal".into());
                return None;
            }
        };
        if let Some(wallet) = &self.wallet {
            match wallet.native_receipt_balances(receipt.book) {
                Ok(balances) => {
                    self.pending_balances = Some(CreditBalances {
                        before_credit: balances.before_credit.0,
                        after_credit: balances.after_credit.0,
                    });
                }
                Err(error) => {
                    self.recovering = true;
                    self.refuse(format!(
                        "Book {} receipt unavailable: {error} · reopen the journal",
                        receipt.book.0
                    ));
                    return None;
                }
            }
        }
        self.pending_round = Some(receipt.round);
        self.recovering = false;
        self.refusal = None;
        Some((outcome, receipt.payout.paid_now.0))
    }
    fn recover_book(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let recovery = match wallet.native_recovery(GameId::XxxtremeLightningRoulette) {
            Ok(recovery) => recovery,
            Err(error) => {
                self.recovering = true;
                self.refuse(format!(
                    "Recovery unavailable: {error} · reopen the durable journal"
                ));
                return;
            }
        };
        match recovery {
            NativeRecovery::None => self.recovering = false,
            NativeRecovery::OpaqueUnresolved { book } => {
                self.recovering = true;
                self.refuse(format!(
                    concat!(
                        "Book {} has unresolved legacy chance · ",
                        "accepted right stays locked · recovery unavailable"
                    ),
                    book.0
                ));
            }
            NativeRecovery::Recoverable {
                book,
                request,
                stage,
            } => {
                self.restore_native_book(&wallet, book, &request, stage);
            }
        }
    }
    fn restore_native_book(
        &mut self,
        wallet: &Wallet,
        book: BookId,
        request: &QuoteRequest,
        stage: NativeRecoveryStage,
    ) {
        self.recovering = true;
        let roster = Bet::roster();
        let mut stakes = BTreeMap::<Bet, i64>::new();
        for leg in &request.legs {
            let Some(bet) = roster
                .iter()
                .find(|bet| economy::wager(**bet) == (leg.family.as_str(), leg.target))
            else {
                self.refuse("Recovery wager is unavailable · accepted right stays locked".into());
                return;
            };
            let total = stakes.entry(*bet).or_default();
            let Some(sum) = total.checked_add(leg.stake.0) else {
                self.refuse("Recovery stake overflow · accepted right stays locked".into());
                return;
            };
            *total = sum;
        }
        self.table.stakes = stakes;
        let receipt = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_native_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_draw(book)
            }
        };
        let receipt = match receipt {
            Ok(receipt) => receipt,
            Err(error) => {
                self.refuse(format!(
                    "Book {} recovery failed: {error} · Space retries",
                    book.0
                ));
                return;
            }
        };
        if let Some((round, paid_now)) = self.native_outcome(receipt) {
            self.begin_reveal(round, paid_now);
            if stage == NativeRecoveryStage::Finalized {
                self.finish();
            }
        }
    }
    pub fn finish(&mut self) {
        if let Some(s) = self.spin.take() {
            if !s.settled {
                let r = self.settle(s.round);
                if let Err(e) = r {
                    self.message = e;
                    return;
                }
            }
            self.message = format!(
                "RESULT {} · returned {} · net {} · BETTING READY",
                self.table.history.last().unwrap().number,
                money(self.table.results.iter().map(|r| r.gross).sum()),
                money(self.table.results.iter().map(|r| r.net).sum())
            );
            if !self.reduced_motion {
                self.effects.add_unique_effect(
                    ("result", 0),
                    fx::fade_from_fg(GOLD, (650, Interpolation::SineOut))
                        .with_area(self.result_area),
                );
            }
            self.sync_balance();
        }
    }
    pub fn tick(&mut self, elapsed: Duration) {
        let mut settle = None;
        if let Some(s) = &mut self.spin {
            s.elapsed += elapsed;
            if s.elapsed.as_millis() >= s.times().settlement && !s.settled {
                s.settled = true;
                settle = Some(s.round.clone());
            }
        }
        if let Some(round) = settle {
            let r = self.settle(round);
            self.report(r, "Settlement recorded · controls restore next");
        }
        if self
            .spin
            .as_ref()
            .is_some_and(|s| s.elapsed.as_millis() >= s.times().ready)
        {
            self.finish();
        }
        self.sync_balance();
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
        let Some(menu) = &mut self.bet_menu else {
            return false;
        };
        match menu.handle(key) {
            MenuAction::Select(b) => {
                self.bet_menu = None;
                self.place(b);
            }
            MenuAction::Cancel => self.bet_menu = None,
            MenuAction::Highlight(b) => self.selected = b,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        let key = if self.bet_menu.is_none()
            && self.chip_menu.is_none()
            && self.book_menu.is_none()
            && !self.help
        {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if key.kind == KeyEventKind::Release
            || (key.kind == KeyEventKind::Repeat && key.code == KeyCode::Enter)
        {
            return;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quitting = true;
            return;
        }
        if key.code == KeyCode::Char('q') && self.bet_menu.is_none() && self.chip_menu.is_none() {
            self.quitting = true;
            return;
        }
        if key.code == KeyCode::F(1) {
            self.menu_requested = true;
            return;
        }
        if self.results.handle(key, self.table.results.len()) {
            return;
        }
        if let Some(menu) = &mut self.book_menu {
            if matches!(menu.handle(key), MenuAction::Cancel) {
                self.book_menu = None;
            }
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if let Some(menu) = &mut self.chip_menu {
            match menu.handle(key) {
                MenuAction::Select(i) => {
                    self.chip = i;
                    self.chip_menu = None;
                }
                MenuAction::Cancel => self.chip_menu = None,
                _ => {}
            }
            return;
        }
        if self.help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                self.help = false;
            }
            return;
        }
        if self.recovering {
            if key.code == KeyCode::Char(' ') {
                self.recover_book();
            }
            return;
        }
        if self.busy() {
            if key.code == KeyCode::Char(' ') {
                self.finish();
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quitting = true,
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('b') => {
                let roster = Bet::roster();
                let cursor = roster.iter().position(|b| *b == self.selected).unwrap_or(0);
                let entries = roster
                    .into_iter()
                    .map(|b| {
                        let entry = MenuEntry::new(
                            b,
                            format!("{} · {}:1", b.label(), b.profit_ratio()),
                            b.mnemonic(),
                        );
                        match self.table.eligibility(
                            b,
                            CHIPS[self.chip]
                                .min(b.limit() - self.table.stakes.get(&b).copied().unwrap_or(0)),
                        ) {
                            Ok(()) => entry,
                            Err(e) => entry.disabled(crate::presentation::restate_amounts(&e)),
                        }
                    })
                    .collect();
                self.bet_menu = Some(KeyboardMenu::new(entries).with_selected_index(cursor));
            }
            KeyCode::Char('i') => {
                let entries = CHIPS
                    .iter()
                    .enumerate()
                    .map(|(i, c)| {
                        let e = MenuEntry::new(i, money(*c), (i + 1).to_string());
                        if *c > self.table.balance {
                            e.disabled("Insufficient balance")
                        } else {
                            e
                        }
                    })
                    .collect();
                self.chip_menu = Some(KeyboardMenu::new(entries).with_selected_index(self.chip));
            }
            KeyCode::Char(c) if ('1'..='7').contains(&c) => {
                let i = (c as u8 - b'1') as usize;
                if CHIPS[i] <= self.table.balance {
                    self.chip = i;
                }
            }
            KeyCode::Enter => self.place(self.selected),
            KeyCode::Char(' ') => self.start_spin(),
            KeyCode::Char('u') | KeyCode::Backspace => {
                let r = self.table.undo();
                self.report(r, "Previous edit undone");
            }
            KeyCode::Char('x') => {
                self.table.clear();
                self.message = "Book cleared · stakes returned".into();
            }
            KeyCode::Char('d') => {
                let r = self.table.double();
                self.report(r, "Book doubled within limits");
            }
            KeyCode::Char('r') => {
                let r = self.table.rebet();
                self.report(r, "Previous book restored");
            }
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('V') => self.results.open(),
            KeyCode::Char('v') if self.table.active() == 0 && self.completed.is_some() => {
                self.results.open();
            }
            KeyCode::Char('v') => {
                let entries = self
                    .table
                    .stakes
                    .iter()
                    .map(|(b, s)| {
                        MenuEntry::new(*b, format!("{} · {}", b.label(), money(*s)), b.mnemonic())
                            .disabled("Inspect only; Esc closes")
                    })
                    .collect();
                self.book_menu = Some(KeyboardMenu::new(entries));
            }
            KeyCode::Left | KeyCode::Up | KeyCode::Right | KeyCode::Down => {
                self.selected = navigate_bet(self.selected, key.code);
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let roster = Bet::roster();
                let i = roster.iter().position(|b| *b == self.selected).unwrap_or(0);
                let next = if key.code == KeyCode::BackTab {
                    (i + roster.len() - 1) % roster.len()
                } else {
                    (i + 1) % roster.len()
                };
                self.selected = roster[next];
            }
            _ => {}
        }
    }
    fn settle(&mut self, round: Round) -> Result<(), String> {
        self.table.settle(round)?;
        let number = self
            .pending_round
            .take()
            .unwrap_or_else(|| self.completed.map_or(1, |m| m.round + 1));
        self.completed_balances = self.pending_balances.take();
        let balance_after = self
            .completed_balances
            .map_or(self.table.balance, |balances| balances.after_credit);
        self.completed = Some(CompletedMeta::next(self.completed, number, balance_after));
        let winners: Vec<_> = self
            .table
            .results
            .iter()
            .filter(|r| r.gross > 0)
            .map(|r| r.bet)
            .collect();
        for bet in winners {
            self.pulse(bet);
        }
        Ok(())
    }
    pub fn result_rows(&self) -> Vec<ResultRow> {
        self.table
            .results
            .iter()
            .map(|r| ResultRow {
                label: r.bet.label(),
                stake: r.stake,
                fee: 0,
                gross: r.gross,
                net: r.net,
                kind: if r.gross > 0 {
                    ResultKind::Win
                } else {
                    ResultKind::Loss
                },
                matched_multiplier: r.boosted.then_some(r.gross / r.stake),
            })
            .collect()
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if !self.quote_inspector.is_open() {
            App::tick(self, elapsed);
        }
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            let preview = self.highlighted_quote();
            self.quote_inspector.render_table(
                frame,
                &preview,
                self.wallet.as_ref(),
                &economy::rules(),
            );
            return;
        }
        self.sync_balance();
        ui::render(frame, self);
        let shown = self
            .visible_lightning()
            .into_iter()
            .map(|l| (l.number, l.multiplier))
            .collect::<BTreeMap<_, _>>();
        for (&number, &multiplier) in &shown {
            if self.last_visible.get(&number) != Some(&multiplier) {
                self.pulse(Bet::Straight(number));
            }
        }
        self.last_visible = shown;
        let area = frame.area();
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
        if self.results.open {
            let rows = self.result_rows();
            if let Some(balances) = self.completed_balances {
                crate::results::render_overlay_with_balances(
                    frame,
                    self.completed,
                    &rows,
                    self.results.selected,
                    "XXXTREME LIGHTNING ROULETTE",
                    balances,
                );
            } else {
                crate::results::render_overlay(
                    frame,
                    self.completed,
                    &rows,
                    self.results.selected,
                    "XXXTREME LIGHTNING ROULETTE",
                );
            }
        }
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key)
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, event: MouseEvent) {
        if self.accepts_table_pointer() && event.kind == MouseEventKind::Down(MouseButton::Left) {
            if let Some((_, bet)) = self
                .hits
                .iter()
                .find(|(rect, _)| rect.contains((event.column, event.row).into()))
            {
                self.place(*bet);
            }
        }
    }
    fn resized(&mut self) {
        self.hits.clear();
        self.effects = EffectManager::default();
    }
    fn quitting(&self) -> bool {
        self.quitting
    }
    fn menu_requested(&self) -> bool {
        self.menu_requested
    }
    fn take_menu_request(&mut self) -> bool {
        std::mem::take(&mut self.menu_requested)
    }
}
