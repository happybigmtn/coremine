#[path = "run_controls.rs"]
mod run_controls;
use super::{
    capture::CaptureFixture,
    economy,
    rules::{neighbours, Bet, Pocket, Round, Table, CHIPS, WHEEL},
    ui,
};
use crate::{
    economy::{
        adapter::{
            refusal_text, NativePlay, NativeReceipt, NativeRecovery, NativeRecoveryStage,
            PreviewError, Wallet,
        },
        quote::{
            types::{GameId, Quote, QuoteRequest},
            validate::InvalidBook,
            QuoteError,
        },
        run_draw::{NativeInputs, NativeRound},
        units::{BookId, Cents},
    },
    navigation::{chip_menu_for_at, KeyboardMenu, MenuAction, MenuEntry},
    presentation::{money, GOLD, WHITE},
    results::{CompletedMeta, CreditBalances, ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};
use ratatui::{layout::Rect, Frame};
use std::time::Duration;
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
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BetChoice {
    Wager(Bet),
    Neighbours(Pocket, u8),
}
pub struct App {
    run_round: Option<crate::economy::run_session::RunRound>,
    pub(super) account: crate::economy::account_provider::AccountHost,
    pub(super) quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected: Bet,
    pub chip: usize,
    pub bet_menu: Option<KeyboardMenu<BetChoice>>,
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
    pub selected_neighbours: Option<(Pocket, u8)>,
    pub neighbour_count: u8,
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    pub(super) completed_credit: Option<String>,
    drawn_book: Option<BookId>,
    pending_balances: Option<CreditBalances>,
    pending_round: Option<u64>,
    completed_balances: Option<CreditBalances>,
    replay_cursor: usize,
    spin: Option<Spin>,
    wallet: Option<Wallet>,
    /// An accepted or uncertain right blocks new wagers until durable recovery succeeds.
    recovering: bool,
}

fn recovered_stakes(
    request: &QuoteRequest,
) -> Result<std::collections::BTreeMap<Bet, i64>, String> {
    let roster = Bet::roster();
    let mut stakes = std::collections::BTreeMap::<Bet, i64>::new();
    for leg in &request.legs {
        let Some(bet) = roster
            .iter()
            .find(|bet| economy::wager(**bet) == (leg.family.as_str(), leg.target))
        else {
            return Err("Recovery wager is unavailable · accepted right stays locked".into());
        };
        let total = stakes.entry(*bet).or_default();
        *total = total
            .checked_add(leg.stake.0)
            .ok_or("Recovery stake overflow")?;
    }
    Ok(stakes)
}

const BALANCE_UNAVAILABLE: &str = "Balance unavailable · reopen required";

impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            run_round: None,
            account: crate::economy::account_provider::AccountHost::default(),
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed),
            selected: Bet::Straight(Pocket::Number(17)),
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
            selected_neighbours: None,
            neighbour_count: 2,
            refusal: None,
            completed_credit: None,
            drawn_book: None,
            pending_balances: None,
            pending_round: None,
            completed_balances: None,
            replay_cursor: 0,
            spin: None,
            wallet: None,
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
        let entry = self
            .bet_menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map_or_else(|| self.selected_choice(), |entry| entry.value);
        let projected = self
            .projected_choice(entry)
            .map_err(|error| QuoteError::InvalidBook(InvalidBook::Rule(error)))?;
        let increment = projected
            .into_iter()
            .filter_map(|(bet, stake)| {
                let added = stake - self.table.stakes.get(&bet).copied().unwrap_or(0);
                (added > 0).then_some((bet, added))
            })
            .collect::<std::collections::BTreeMap<_, _>>();
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        Ok(wallet.preview(&economy::request(&increment), &economy::rules())?)
    }

    fn projected_choice(
        &self,
        choice: BetChoice,
    ) -> Result<std::collections::BTreeMap<Bet, i64>, String> {
        let chip = CHIPS[self.chip];
        match choice {
            BetChoice::Wager(bet) => self.table.preview_place(bet, chip),
            BetChoice::Neighbours(center, count) => {
                neighbours(center, count).and_then(|bets| self.table.preview_bundle(&bets, chip))
            }
        }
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

    fn selected_choice(&self) -> BetChoice {
        self.selected_neighbours
            .map_or(BetChoice::Wager(self.selected), |(center, count)| {
                BetChoice::Neighbours(center, count)
            })
    }

    /// Capacity is checked against the complete projected book, separately from row pricing.
    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let wallet = self.wallet.as_ref()?;
        let entry = self.bet_menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        let projected = match self.projected_choice(entry.value) {
            Ok(projected) => projected,
            Err(error) => return Some(format!("Refused before deal: {error}")),
        };
        let request = economy::request(&projected);
        let result = wallet
            .preview(&request, &economy::rules())
            .map_err(crate::economy::owner::EconomyError::from)
            .and_then(|quote| wallet.preflight(&quote, &economy::rules()));
        match result {
            Ok(verdict) => crate::economy::quote_ui::refusal(&verdict),
            Err(error) => Some(format!("Refused before deal: {error}")),
        }
    }

    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }

    /// The quote of one bet-menu entry at `chip` cents, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the entry fails the table rules or cannot be priced.
    pub fn preview_quote(&self, entry: BetChoice, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let bets = match entry {
            BetChoice::Wager(bet) => vec![bet],
            BetChoice::Neighbours(center, count) => neighbours(center, count)
                .map_err(|error| QuoteError::InvalidBook(InvalidBook::Rule(error)))?,
        };
        let request = economy::request(bets.iter().map(|bet| (bet, &chip)));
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
    fn accepts_table_pointer(&self) -> bool {
        !self.busy()
            && !self.account.is_open()
            && !self.quote_inspector.is_open()
            && self.bet_menu.is_none()
            && self.chip_menu.is_none()
            && !self.help
            && self.book_menu.is_none()
            && !self.results.open
    }
    pub(super) fn has_account(&self) -> bool {
        self.wallet.is_some()
    }
    /// The balance as an amount, or `None` while the economy must be reopened.
    fn balance_amount(&self) -> Option<String> {
        let reopen = self
            .wallet
            .as_ref()
            .is_some_and(|wallet| wallet.economy().requires_reopen());
        (!reopen).then(|| money(self.table.balance))
    }
    /// The balance alone, or why it cannot be shown.
    pub(super) fn balance_text(&self) -> String {
        self.balance_amount()
            .unwrap_or_else(|| BALANCE_UNAVAILABLE.into())
    }
    pub(super) fn balance_label(&self, label: &str) -> String {
        self.balance_amount().map_or_else(
            || BALANCE_UNAVAILABLE.into(),
            |amount| format!("{label} {amount}"),
        )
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
            Some(s) if s.elapsed.as_millis() < 2300 => "WHEEL IN MOTION",
            Some(s) if !s.settled => "NUMBER REVEALED",
            Some(_) => "ROUND SETTLED",
        }
    }
    pub fn public_number(&self) -> Option<Pocket> {
        match &self.spin {
            Some(s) if s.elapsed.as_millis() >= 2300 => Some(s.round.number),
            Some(_) => None,
            None => self.table.history.last().map(|r| r.number),
        }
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
        self.selected_neighbours = None;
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
    pub fn place_neighbours(&mut self, center: Pocket, count: u8) {
        if self.busy() {
            return;
        }
        self.sync_balance();
        let bets = match neighbours(center, count) {
            Ok(bets) => bets,
            Err(error) => {
                self.message = error;
                return;
            }
        };
        match self.table.place_bundle(&bets, CHIPS[self.chip]) {
            Ok(()) => {
                self.selected = Bet::Straight(center);
                self.selected_neighbours = Some((center, count));
                let length = bets.len() as i64;
                for bet in bets {
                    self.pulse(bet);
                }
                self.message = format!(
                    "Neighbours {} · {} each side · {} × {} = {}",
                    center.label(),
                    count,
                    length,
                    money(CHIPS[self.chip]),
                    money(CHIPS[self.chip] * length),
                );
            }
            Err(error) => self.message = error,
        }
    }
    pub fn selected_numbers(&self) -> Vec<Pocket> {
        self.selected_neighbours.map_or_else(
            || self.selected.numbers(),
            |(center, count)| {
                neighbours(center, count)
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(Bet::numbers)
                    .collect()
            },
        )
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
                fx::fade_from_fg(WHITE, (300, Interpolation::SineOut)).with_area(*rect),
            );
        }
    }
    fn restore_previous_book(&mut self, message: &str) {
        let result = self.table.rebet();
        if result.is_ok() {
            let targets: Vec<_> = self.table.stakes.keys().copied().collect();
            for target in targets {
                self.pulse(target);
            }
        }
        self.report(result, message);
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
            self.restore_previous_book("Previous book restored · Space spins");
            return;
        }
        self.hide_account_credit();
        self.drawn_book = None;
        self.pending_balances = None;
        self.pending_round = None;
        let drawn = if self.replay.is_some() {
            self.replay_round().map(|round| (round, 0))
        } else {
            self.draw_round()
        };
        let Some((round, paid_now)) = drawn else {
            self.account.reveal_credit();
            return;
        };
        self.begin_reveal(round, paid_now);
    }
    fn begin_reveal(&mut self, round: Round, paid_now: i64) {
        self.effects = EffectManager::default();
        self.spin = Some(Spin {
            round,
            elapsed: Duration::ZERO,
            settled: false,
            paid_now,
        });
        self.message = "Committed local book · result remains hidden until reveal".into();
        self.sync_balance();
        if self.reduced_motion {
            self.finish();
        }
    }
    fn hide_account_credit(&mut self) {
        if let Some(wallet) = &self.wallet {
            self.account.hide_credit(wallet);
        }
    }

    /// The next captured round, when the book and wallet match the capture; draws no chance
    /// and emits nothing.
    fn replay_round(&mut self) -> Option<Round> {
        let f = self.replay.as_ref()?;
        let next = if self.replay_cursor == 0 {
            Some(f)
        } else {
            f.subsequent_rounds.get(self.replay_cursor - 1)
        };
        let Some(f) = next else {
            self.message = "Capture replay complete".into();
            return None;
        };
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
        self.replay_cursor += 1;
        Some(round)
    }
    /// Draws the round. At a wallet the book is validated, quoted, accepted, drawn, settled
    /// and finalized here; a refusal leaves every chip on the table as a reservation.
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
                self.recovering = match wallet.native_recovery(GameId::AmericanRoulette) {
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
            NativeRound::American(round) => round,
            NativeRound::Xxxtreme(_) | NativeRound::Dream(_) | NativeRound::Mega(_) => {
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
        self.drawn_book = Some(receipt.book);
        self.pending_round = Some(receipt.round);
        self.recovering = false;
        self.refusal = None;
        Some((outcome, receipt.payout.paid_now.0))
    }
    fn recover_book(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let recovery = match wallet.native_recovery(GameId::AmericanRoulette) {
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
        let stakes = match recovered_stakes(request) {
            Ok(stakes) => stakes,
            Err(error) => {
                self.refuse(error);
                return;
            }
        };
        self.table.stakes = stakes;
        if stage != NativeRecoveryStage::Finalized {
            self.hide_account_credit();
        }
        let restored = match stage {
            NativeRecoveryStage::Finalized => wallet.finalized_native_receipt(book),
            NativeRecoveryStage::Accepted | NativeRecoveryStage::Settled => {
                wallet.resume_draw(book)
            }
        };
        let receipt = match restored {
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
            // A completed historical receipt is already public; do not fabricate a
            // pre-credit account prefix from the current post-credit snapshot.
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
            let number = self.table.history.last().unwrap().number;
            self.message = format!(
                "RESULT {} {} · returned {} · net {} · BETTING READY",
                number.label(),
                number.colour(),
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
            if s.elapsed.as_millis() >= 2800 && !s.settled {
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
            .is_some_and(|s| s.elapsed.as_millis() >= 3400)
        {
            self.finish();
        }
        self.sync_balance();
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if let Some(wallet) = &self.wallet {
            if self.account.key(key, wallet) {
                self.sync_balance();
                return;
            }
        }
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
            MenuAction::Select(choice) => {
                self.bet_menu = None;
                match choice {
                    BetChoice::Wager(bet) => self.place(bet),
                    BetChoice::Neighbours(center, count) => self.place_neighbours(center, count),
                }
            }
            MenuAction::Cancel => self.bet_menu = None,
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
        if self.bet_menu.is_some() && matches!(key.code, KeyCode::Char('+') | KeyCode::Char('-')) {
            let menu = self.bet_menu.as_ref().unwrap();
            let cursor = menu.selected_index().unwrap_or(0);
            let input = menu.input().to_owned();
            self.neighbour_count = if key.code == KeyCode::Char('+') {
                (self.neighbour_count + 1).min(9)
            } else {
                self.neighbour_count.saturating_sub(1)
            };
            self.open_bet_menu(Some(cursor));
            // Rebuild costs/eligibility while retaining the highlighted target.
            for character in input.chars() {
                self.bet_menu
                    .as_mut()
                    .unwrap()
                    .handle(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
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
            KeyCode::Char('b') => self.open_bet_menu(None),
            KeyCode::Char('i') => {
                let entries = chip_menu_for_at(&CHIPS, self.chip)
                    .entries()
                    .iter()
                    .cloned()
                    .map(|e| {
                        if CHIPS[e.value] > self.table.balance {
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
            KeyCode::Enter => {
                if let Some((center, count)) = self.selected_neighbours {
                    self.place_neighbours(center, count);
                } else {
                    self.place(self.selected);
                }
            }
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
                self.restore_previous_book("Previous book restored · Space spins");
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
                self.selected = super::grid::navigate_bet(self.selected, key.code);
                self.selected_neighbours = None;
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let roster = Bet::roster();
                let i = roster.iter().position(|b| *b == self.selected).unwrap_or(0);
                let backwards =
                    key.code == KeyCode::BackTab || key.modifiers.contains(KeyModifiers::SHIFT);
                let next = if backwards {
                    (i + roster.len() - 1) % roster.len()
                } else {
                    (i + 1) % roster.len()
                };
                self.selected = roster[next];
                self.selected_neighbours = None;
            }
            _ => {}
        }
    }
    fn open_bet_menu(&mut self, requested_cursor: Option<usize>) {
        let roster = Bet::roster();
        let cursor = requested_cursor.unwrap_or_else(|| {
            self.selected_neighbours.map_or_else(
                || roster.iter().position(|b| *b == self.selected).unwrap_or(0),
                |(center, _)| {
                    roster.len()
                        + WHEEL
                            .iter()
                            .position(|number| *number == center)
                            .unwrap_or(0)
                },
            )
        });
        let mut entries: Vec<_> = roster
            .into_iter()
            .map(|b| {
                let entry = MenuEntry::new(
                    BetChoice::Wager(b),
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
        entries.extend(WHEEL.into_iter().map(|center| {
            let entry = MenuEntry::new(
                BetChoice::Neighbours(center, self.neighbour_count),
                format!(
                    "Neighbours {} · {} each side · {}",
                    center.label(),
                    self.neighbour_count,
                    money(CHIPS[self.chip] * (1 + 2 * i64::from(self.neighbour_count)))
                ),
                format!("n{}", center.label()),
            );
            match self.table.bundle_eligibility(
                &neighbours(center, self.neighbour_count).unwrap(),
                CHIPS[self.chip],
            ) {
                Ok(()) => entry,
                Err(error) => entry.disabled(crate::presentation::restate_amounts(&error)),
            }
        }));
        self.bet_menu = Some(KeyboardMenu::new(entries).with_selected_index(cursor));
    }
    fn settle(&mut self, round: Round) -> Result<(), String> {
        self.table.settle(round)?;
        self.completed_balances = self.pending_balances.take();
        self.sync_balance();
        self.account.reveal_credit();
        self.completed_credit = self.credit_receipt();
        let number = self
            .pending_round
            .take()
            .unwrap_or_else(|| self.completed.map_or(1, |m| m.round + 1));
        self.completed = Some(CompletedMeta::next(
            self.completed,
            number,
            self.completed_balances
                .map_or(self.table.balance, |balances| balances.after_credit),
        ));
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
    fn credit_receipt(&self) -> Option<String> {
        let wallet = self.wallet.as_ref()?;
        let book = self.drawn_book?;
        Some(
            crate::economy::account_ui::finalized_credit(&wallet.economy(), wallet.account(), book)
                .unwrap_or_else(|error| format!("EDGE unavailable: {error}")),
        )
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
                matched_multiplier: None,
            })
            .collect()
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if let Some(wallet) = &self.wallet {
            if let Err(error) = wallet.tick() {
                self.message = format!("Account clock refused: {error}");
            }
        }
        if !self.quote_inspector.is_open() && !self.account.is_open() {
            App::tick(self, elapsed);
        }
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open() || self.account.is_open()
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        if let Some(wallet) = &self.wallet {
            self.account.refresh(wallet);
        }
        self.sync_balance();
        if self.account.is_open() {
            self.account.render_panel(frame, Cents(self.table.balance));
            return;
        }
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
                    "AMERICAN ROULETTE",
                    balances,
                );
            } else {
                crate::results::render_overlay(
                    frame,
                    self.completed,
                    &rows,
                    self.results.selected,
                    "AMERICAN ROULETTE",
                );
            }
            ui::credit_receipt(frame, self);
        }
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key)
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
        self.results.clear_effects();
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
