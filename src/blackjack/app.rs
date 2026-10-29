mod continuation;

use super::{
    capture::CaptureFixture,
    economy::{contingent, Variant},
    rules::{score, Bet, Card, Decision, Phase, Table, CHIPS, SEATS},
    ui,
};
use crate::{
    economy::{
        adapter::{refusal_text, Payable, PreviewError, Wallet},
        owner::Commitment,
        quote::types::Quote,
        units::{BookId, Cents},
    },
    navigation::{chip_menu_for_at, KeyboardMenu, MenuAction, MenuEntry},
    presentation::{GOLD, RED, WHITE},
    results::{CompletedMeta, ResultKind, ResultRow, ResultView},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent};
use ratatui::{layout::Rect, Frame};
use std::time::Duration;
use tachyonfx::{fx, EffectManager, Interpolation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    Bet(usize, Bet),
    Chip(usize),
    Decision(Decision),
}
#[derive(Clone, Debug)]
enum Motion {
    Opening(Duration),
    Card(Duration),
    Dealer(Duration),
    Settlement(Duration),
}
/// The round's book at the wallet: accepted at the deal, settled in the call that fixes its
/// outcome, and projected by the reveal.
#[derive(Clone, Copy, Debug)]
struct RoundBook {
    id: BookId,
    /// The CHIPS paid at settlement, hidden from the balance view until the reveal.
    paid_now: Option<i64>,
}
/// What committing the book at Space did.
enum Commit {
    /// No wallet: a standalone table or a capture replay.
    Detached,
    Accepted(BookId),
    /// Nothing is dealt: a refusal, an economy error or a payable settled instead.
    Stop,
}
pub struct App {
    pub quote_inspector: crate::economy::quote_ui::Inspector,
    pub table: Table,
    pub selected_seat: usize,
    pub selected_bet: Bet,
    pub chip: usize,
    pub menu: Option<KeyboardMenu<MenuTarget>>,
    pub help: bool,
    pub message: String,
    pub reduced_motion: bool,
    pub quitting: bool,
    pub menu_requested: bool,
    pub effects: EffectManager<(&'static str, usize)>,
    pub card_areas: Vec<(usize, usize, usize, Rect)>,
    pub dealer_area: Rect,
    pub natural_areas: Vec<(usize, Rect)>,
    pub replay: Option<CaptureFixture>,
    pub results: ResultView,
    pub completed: Option<CompletedMeta>,
    pub completed_rows: Vec<ResultRow>,
    motion: Option<Motion>,
    opening_visible: usize,
    card_revealed: usize,
    visible_counts: Vec<Vec<usize>>,
    dealer_visible: usize,
    replay_used: bool,
    replay_decision: usize,
    natural_announced: [bool; SEATS],
    natural_cues: [Option<Duration>; SEATS],
    natural_started: [bool; SEATS],
    natural_face_pending: [bool; SEATS],
    /// The status-line text of the last refusal, shown in red while it is the message.
    pub refusal: Option<String>,
    /// The table the cards are dealt at, for its book, rules and Lightning boost.
    pub variant: Variant,
    wallet: Option<Wallet>,
    book: Option<RoundBook>,
    /// A drawn book the economy has not settled; Space settles it before anything else.
    payable: Option<Payable>,
    recovery_required: bool,
    pub(crate) restored_lightning: Option<crate::lightning_blackjack::rules::Lightning>,
}
impl App {
    pub fn new(seed: u64, reduced_motion: bool) -> Self {
        Self {
            quote_inspector: crate::economy::quote_ui::Inspector::default(),
            table: Table::new(seed),
            selected_seat: 2,
            selected_bet: Bet::Main,
            chip: 1,
            menu: None,
            help: false,
            message: "b bets · m3 highlights hand 3 Main · Enter places · Space deals".into(),
            reduced_motion,
            quitting: false,
            menu_requested: false,
            effects: EffectManager::default(),
            card_areas: vec![],
            dealer_area: Rect::default(),
            natural_areas: vec![],
            replay: None,
            results: ResultView::default(),
            completed: None,
            completed_rows: vec![],
            motion: None,
            opening_visible: 0,
            card_revealed: 0,
            visible_counts: vec![vec![]; SEATS],
            dealer_visible: 0,
            replay_used: false,
            replay_decision: 0,
            natural_announced: [false; SEATS],
            natural_cues: [None; SEATS],
            natural_started: [false; SEATS],
            natural_face_pending: [false; SEATS],
            refusal: None,
            variant: Variant::Classic,
            wallet: None,
            book: None,
            payable: None,
            recovery_required: false,
            restored_lightning: None,
        }
    }
    /// Seats this table at the casino's wallet: its balance becomes a view of the player's
    /// available CHIPS minus this table's reservations, and the round's book is committed,
    /// added to and settled through the economy.
    #[must_use]
    pub fn with_wallet(mut self, wallet: Wallet) -> Self {
        self.attach_wallet(wallet);
        self
    }
    /// [`App::with_wallet`] in place, for a table another game wraps.
    pub fn attach_wallet(&mut self, wallet: Wallet) {
        self.wallet = Some(wallet);
        self.restore_owned_hand();
        self.sync_balance();
    }
    /// The wallet this table is seated at, if any.
    #[must_use]
    pub fn wallet(&self) -> Option<&Wallet> {
        self.wallet.as_ref()
    }
    /// The last refusal, while it is still the status line.
    #[must_use]
    pub fn current_refusal(&self) -> Option<&str> {
        self.refusal
            .as_deref()
            .filter(|refusal| *refusal == self.message)
    }
    /// Refreshes the balance view from the wallet: reservations while betting, nothing while
    /// the book is open (its stake is locked), and the CHIPS paid at settlement until the
    /// reveal projects the round.
    pub fn sync_balance(&mut self) {
        let Some(wallet) = &self.wallet else {
            return;
        };
        let held = match self.book {
            Some(RoundBook {
                paid_now: Some(paid),
                ..
            }) => paid,
            Some(RoundBook { paid_now: None, .. }) => 0,
            None => self.variant.reserved(&self.table),
        };
        self.table.balance = wallet.available().0 - held;
    }
    fn refuse(&mut self, text: String) {
        let text = crate::presentation::restate_amounts(&text);
        self.message.clone_from(&text);
        self.refusal = Some(text);
    }
    fn highlighted_quote(&self) -> Result<Quote, PreviewError> {
        let (seat, bet) = match self
            .menu
            .as_ref()
            .and_then(|menu| menu.selected())
            .map(|entry| entry.value)
        {
            Some(MenuTarget::Bet(seat, bet)) => (seat, bet),
            Some(MenuTarget::Chip(_) | MenuTarget::Decision(_)) | None => {
                (self.selected_seat, self.selected_bet)
            }
        };
        self.preview_quote(seat, bet, CHIPS[self.chip])
    }
    pub(super) fn quote_rows(&self) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(&self.highlighted_quote(), self.wallet.as_ref())
    }
    /// Quote rows for a wrapper's real denomination and selected seat.
    #[must_use]
    pub fn precommit_rows(
        &self,
        seat: usize,
        bet: Bet,
        chip: i64,
    ) -> crate::economy::quote_ui::QuoteRows {
        crate::economy::quote_ui::QuoteRows::new(
            &self.preview_quote(seat, bet, chip),
            self.wallet.as_ref(),
        )
    }
    /// Renders the wrapper's actual variant and wallet context without altering either.
    pub fn render_precommit(&mut self, frame: &mut Frame, seat: usize, bet: Bet, chip: i64) {
        let preview = self.preview_quote(seat, bet, chip);
        self.quote_inspector.render_table(
            frame,
            &preview,
            self.wallet.as_ref(),
            &self.variant.rules(),
        );
    }
    /// Checks the canonical native placement and its complete financial candidate read-only.
    #[must_use]
    pub fn placement_refusal(&self, seat: usize, bet: Bet, chip: i64) -> Option<String> {
        let request = self
            .table
            .can_place(seat, bet, chip)
            .map(|()| self.variant.request_with(&self.table, seat, bet, chip));
        crate::economy::quote_ui::candidate_refusal(
            self.wallet.as_ref(),
            request,
            &self.variant.rules(),
        )
    }

    pub(super) fn candidate_refusal(&self) -> Option<String> {
        let entry = self.menu.as_ref()?.selected()?;
        if !entry.enabled {
            return None;
        }
        match entry.value {
            MenuTarget::Bet(seat, bet) => self.placement_refusal(seat, bet, CHIPS[self.chip]),
            MenuTarget::Chip(_) | MenuTarget::Decision(_) => None,
        }
    }

    /// The quote of the book the table would hold after placing `chip` cents on `bet` at
    /// `seat`, without placing or committing anything (a bet-menu row; a side bet is quoted
    /// with its seat's Main, which it needs).
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or that book fails the table rules or cannot be priced.
    pub fn preview_quote(&self, seat: usize, bet: Bet, chip: i64) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = self.variant.request_with(&self.table, seat, bet, chip);
        Ok(wallet.preview(&request, &self.variant.rules())?)
    }
    /// The quote of the whole book on the table, without committing it.
    ///
    /// # Errors
    ///
    /// The table holds no wallet, or the book fails the table rules or cannot be priced.
    pub fn preview_book(&self) -> Result<Quote, PreviewError> {
        let wallet = self.wallet.as_ref().ok_or(PreviewError::Detached)?;
        let request = self.variant.request(&self.table);
        Ok(wallet.preview(&request, &self.variant.rules())?)
    }
    /// Dealer tiles on the table: the two opening cards, then each revealed card and the one
    /// being drawn, so a dealer hand completed at the decision shows no extra face-down card.
    #[must_use]
    pub fn dealer_tiles(&self) -> usize {
        self.table
            .dealer
            .len()
            .min(self.dealer_visible.saturating_add(1).max(2))
    }
    pub fn capture_replay(fixture: CaptureFixture, reduced: bool) -> Result<Self, String> {
        fixture.validate()?;
        let mut app = Self::new(0, reduced);
        app.table.balance = fixture.initial_balance_cents;
        app.selected_seat = fixture.seat;
        let chip = fixture
            .journey
            .as_ref()
            .map_or(fixture.stake_cents, |j| j.chip_cents);
        app.chip = CHIPS
            .iter()
            .position(|c| *c == chip)
            .ok_or("Recorded stake is not a captured chip preset")?;
        app.table.replay_cards(fixture.card_sequence()?)?;
        app.message =
            "CAPTURE REPLAY · place original Main chip, then deal and follow recorded decisions"
                .into();
        app.replay = Some(fixture);
        Ok(app)
    }
    pub fn busy(&self) -> bool {
        if self.recovery_required {
            return true;
        }
        self.motion.is_some()
    }
    pub fn status(&self) -> &'static str {
        match &self.motion {
            Some(Motion::Opening(_)) => "ANTICIPATION · CARDS ARRIVING",
            Some(Motion::Card(_)) => "CARD REVEAL",
            Some(Motion::Dealer(_)) => "DEALER REVEAL",
            Some(Motion::Settlement(_)) => "RESULT · SETTLEMENT",
            None => match self.table.phase {
                Phase::Insurance => "INSURANCE DECISION",
                Phase::Player => "PLAYER DECISION",
                Phase::Settled => "BETTING RESTORED",
                _ => "PLACE YOUR BETS",
            },
        }
    }
    pub fn card_public(&self, seat: usize, hand: usize, card: usize) -> bool {
        self.visible_counts
            .get(seat)
            .and_then(|v| v.get(hand))
            .is_some_and(|n| card < *n)
    }
    pub fn dealer_public(&self, index: usize) -> bool {
        index < self.dealer_visible
    }
    fn opening_order(&self) -> Vec<(usize, usize)> {
        let seats: Vec<_> = self
            .table
            .seats
            .iter()
            .enumerate()
            .filter_map(|(s, h)| (!h.hands.is_empty()).then_some(s))
            .collect();
        let mut order: Vec<_> = seats.iter().map(|s| (*s, 0)).collect();
        order.push((SEATS, 0));
        order.extend(seats.iter().map(|s| (*s, 1)));
        order
    }
    fn publicize_opening(&mut self, count: usize) {
        let order = self.opening_order();
        for (i, (s, card)) in order.iter().enumerate().take(count) {
            if i < self.opening_visible {
                continue;
            }
            if *s == SEATS {
                self.dealer_visible = 1;
                self.pulse(self.dealer_area, i);
            } else {
                self.selected_seat = *s;
                self.visible_counts[*s][0] = *card + 1;
                let face_area = self
                    .card_areas
                    .iter()
                    .find(|(seat, hand, idx, _)| *seat == *s && *hand == 0 && *idx == *card)
                    .map(|(_, _, _, area)| *area);
                if let Some(area) = face_area {
                    self.pulse(area, i);
                }
                if self.natural_public(*s, 0) && !self.natural_announced[*s] {
                    self.natural_announced[*s] = true;
                    self.selected_seat = *s;
                    self.message = format!("BLACKJACK · hand {} · dealer pending", s + 1);
                    if !self.reduced_motion {
                        self.natural_cues[*s] = Some(Duration::from_millis(500));
                        // Compact spotlight geometry exists only after this reveal.
                        self.natural_face_pending[*s] = face_area.is_none();
                    }
                }
            }
        }
        self.opening_visible = count.min(order.len());
    }
    fn pulse(&mut self, area: Rect, id: usize) {
        if !self.reduced_motion {
            self.effects.add_unique_effect(
                ("face", id),
                fx::fade_from_fg(GOLD, (220, Interpolation::SineOut)).with_area(area),
            );
        }
    }
    pub fn place(&mut self, seat: usize, bet: Bet) {
        if self.busy() {
            return;
        }
        self.selected_seat = seat;
        self.selected_bet = bet;
        let result = self.table.place(seat, bet, CHIPS[self.chip]);
        self.message = result.map_or_else(
            |e| e,
            |_| {
                format!(
                    "Hand {} · {} · {} placed",
                    seat + 1,
                    bet.name(),
                    crate::presentation::money(CHIPS[self.chip])
                )
            },
        );
    }
    pub fn start_deal(&mut self) {
        if self.busy() {
            return;
        }
        if let Some(f) = &self.replay {
            if self.replay_used {
                self.message =
                    "Capture replay complete; restart to replay without RNG fallback".into();
                return;
            }
            let original_book = f.journey.as_ref().map_or_else(
                || self.table.seats[f.seat].stakes == [f.stake_cents, 0, 0],
                |j| j.original_book(&self.table),
            );
            if self.table.active() != f.stake_cents
                || !original_book
                || self.table.balance != f.after_place_balance_cents
            {
                self.message = "Replay requires original Main book, stake and wallet".into();
                return;
            }
        }
        let book = match self.commit_book() {
            Commit::Detached => None,
            Commit::Accepted(id) => Some(id),
            Commit::Stop => return,
        };
        match self.table.deal() {
            Err(e) => {
                self.message = e;
                if let Some(id) = book {
                    self.void_book(id);
                }
            }
            Ok(()) => {
                self.book = book.map(|id| RoundBook { id, paid_now: None });
                self.settle_if_final();
                self.replay_used = true;
                self.natural_announced = [false; SEATS];
                self.natural_cues = [None; SEATS];
                self.natural_started = [false; SEATS];
                self.natural_face_pending = [false; SEATS];
                self.opening_visible = 0;
                self.dealer_visible = 0;
                self.visible_counts = self
                    .table
                    .seats
                    .iter()
                    .map(|s| s.hands.iter().map(|_| 0).collect())
                    .collect();
                self.motion = Some(Motion::Opening(Duration::ZERO));
                self.message = "Committed · betting locked · cards arriving".into();
                if self.reduced_motion {
                    self.skip();
                }
            }
        }
    }
    /// At a wallet: settles a pending payable instead of dealing, or validates, quotes and
    /// commits the book on the table. A refusal keeps every chip on the table.
    fn commit_book(&mut self) -> Commit {
        let Some(wallet) = self.wallet.clone() else {
            return Commit::Detached;
        };
        if self.settle_payable(&wallet) {
            return Commit::Stop;
        }
        if let Err(e) = self.table.can_deal() {
            self.message = e;
            return Commit::Stop;
        }
        match self.commit_owned_book(&wallet) {
            Ok(Commitment::Accepted(id)) => Commit::Accepted(id),
            Ok(Commitment::Refused(reason)) => {
                self.refuse(refusal_text(reason));
                Commit::Stop
            }
            Err(error) => {
                self.refuse(format!("Economy error: {error} · chips stay on the table"));
                Commit::Stop
            }
        }
    }
    /// Voids a book accepted for a deal that could not take place (before chance).
    fn void_book(&mut self, id: BookId) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let voided = wallet.economy_mut().void(id);
        if let Err(error) = voided {
            let text = format!("{} · economy error: {error}", self.message);
            self.refuse(text);
        }
    }
    /// Settles a pending payable; true when there was one, so this Space deals nothing.
    fn settle_payable(&mut self, wallet: &Wallet) -> bool {
        let Some(mut payable) = self.payable.take() else {
            return false;
        };
        match wallet.settle_payable(&payable) {
            Ok(payout) => {
                self.message = format!(
                    "Book {} settled · {} paid · {} queued",
                    payable.book.0, payout.paid_now, payout.queued
                );
            }
            Err(error) => {
                payable.error = error;
                self.refuse(payable.text());
                self.payable = Some(payable);
            }
        }
        true
    }
    /// Settles the round's book in the call that fixes its outcome: the deal of a round the
    /// opening cards decide, or the decision that ends the players' turn, which completes
    /// the dealer's hand here. The reveal then only projects what the journal holds.
    fn settle_if_final(&mut self) {
        let Some(wallet) = self.wallet.clone() else {
            return;
        };
        let Some(RoundBook { id, paid_now: None }) = self.book else {
            return;
        };
        if self.table.phase == Phase::Dealer {
            if let Err(e) = self.table.complete_dealer() {
                self.message = e;
                return;
            }
        }
        let Some(results) = self.table.projected_settlements() else {
            return;
        };
        let gross = Cents(self.variant.gross(&results));
        let carry = self.variant.earned(&results, &self.table);
        let paid = match wallet.settle_carrying(id, gross, carry) {
            Ok(payout) => payout.paid_now.0,
            Err(error) => {
                self.payable = Some(Payable {
                    book: id,
                    gross,
                    carry,
                    error,
                });
                0
            }
        };
        self.book = Some(RoundBook {
            id,
            paid_now: Some(paid),
        });
    }
    /// Whether the round's book can take the contingent stake `decision` adds: within its
    /// priced ceiling and the available CHIPS.
    fn contingent_allowed(&self, decision: Decision) -> Result<(), String> {
        let (Some(wallet), Some(book)) = (&self.wallet, self.book) else {
            return Ok(());
        };
        let Some((amount, _)) = contingent(&self.table, decision) else {
            return Ok(());
        };
        let room = wallet.contingent_room(book.id);
        if amount > room.0 {
            return Err(format!(
                "{} {} exceeds the priced contingent stake left ({})",
                decision.name(),
                crate::presentation::money(amount),
                crate::presentation::money(room.0)
            ));
        }
        let available = wallet.available();
        if amount > available.0 {
            return Err(format!(
                "{} {} exceeds the available {}",
                decision.name(),
                crate::presentation::money(amount),
                crate::presentation::money(available.0)
            ));
        }
        Ok(())
    }
    /// Checks `decision` and writes the contingent stake it adds; false (with the reason on
    /// the status line) when it cannot be taken. An economy refusal outranks the table's.
    fn take_contingent(&mut self, decision: Decision) -> bool {
        let checked = match (
            self.contingent_allowed(decision),
            self.table.can_decide(decision),
        ) {
            (Err(reason), _) => Err(reason),
            (Ok(()), Err(e)) => {
                self.message = e;
                return false;
            }
            (Ok(()), Ok(())) => self.add_contingent(decision),
        };
        match checked {
            Ok(()) => true,
            Err(reason) => {
                self.refuse(reason);
                false
            }
        }
    }
    /// Writes the decision's contingent stake to the round's book (`stake_added`).
    fn add_contingent(&mut self, decision: Decision) -> Result<(), String> {
        let (Some(wallet), Some(book)) = (&self.wallet, self.book) else {
            return Ok(());
        };
        if wallet.has_blackjack_right(book.id) {
            return wallet.decide_blackjack(book.id, decision).map_err(|error| {
                format!("Economy error: {error} · {} not taken", decision.name())
            });
        }
        let Some((amount, kind)) = contingent(&self.table, decision) else {
            return Ok(());
        };
        wallet
            .add_stake(book.id, Cents(amount), kind)
            .map_err(|error| format!("Economy error: {error} · {} not taken", decision.name()))
    }
    fn begin_dealer(&mut self) {
        if self.table.phase == Phase::Dealer {
            self.motion = Some(Motion::Dealer(Duration::ZERO));
        }
    }
    fn finish_opening(&mut self) -> Result<(), String> {
        self.table.reveal_opening()?;
        if let Some(fixture) = self.replay.as_ref().filter(|f| f.schema_version == 4) {
            if let Some(offer) = fixture.supplied_offer(self.table.round)? {
                self.table.install_cash_out_offer(offer)?;
            }
        }
        self.prepare_journey_decision()?;
        self.focus_turn();
        Ok(())
    }
    fn focus_turn(&mut self) {
        if let Some((seat, _)) = self.table.turn {
            self.selected_seat = seat;
        }
    }
    fn prepare_journey_decision(&mut self) -> Result<(), String> {
        if let Some(journey) = self.replay.as_ref().and_then(|f| f.journey.as_ref()) {
            if let Some(step) = journey.steps.get(self.replay_decision) {
                step.prepare(&mut self.table)?;
            } else if self.table.phase != Phase::Dealer {
                return Err("Recorded multi-seat decisions exhausted".into());
            }
        }
        Ok(())
    }
    pub fn decision(&mut self, decision: Decision) {
        if self.busy() {
            return;
        }
        if let Some(fixture) = &self.replay {
            if fixture.recorded_decision(self.replay_decision) != Some(decision) {
                self.message = "Capture requires the next recorded decision; alternate decisions need their own evidence".into();
                return;
            }
        }
        if let Err(e) = self.prepare_journey_decision() {
            self.message = e;
            return;
        }
        if !self.take_contingent(decision) {
            return;
        }
        let old_turn = self.table.turn;
        let before_balance = self.table.balance;
        let old_counts: Vec<Vec<usize>> = self
            .table
            .seats
            .iter()
            .map(|s| s.hands.iter().map(|h| h.cards.len()).collect())
            .collect();
        match self.table.decide(decision) {
            Err(e) => self.message = e,
            Ok(()) => {
                self.settle_if_final();
                if let Some(fixture) = &self.replay {
                    if let Some(step) = fixture
                        .journey
                        .as_ref()
                        .and_then(|j| j.steps.get(self.replay_decision))
                    {
                        if let Err(e) = step.verify_after(&self.table) {
                            self.message = e;
                            return;
                        }
                    }
                    self.replay_decision += 1;
                    if decision == Decision::DeclineInsurance {
                        match fixture.supplied_offer(self.table.round).and_then(|offer| {
                            if let Some(offer) = offer {
                                self.table.install_cash_out_offer(offer)?;
                            }
                            Ok(())
                        }) {
                            Ok(()) => {}
                            Err(e) => {
                                self.message = e;
                                return;
                            }
                        }
                    }
                }
                if let Err(e) = self.prepare_journey_decision() {
                    self.message = e;
                    return;
                }
                self.message = if decision == Decision::Double {
                    let (seat, hand) = old_turn.expect("Accepted Double has a focused hand");
                    format!(
                        "Double · added {} · hand {}",
                        crate::presentation::money(before_balance - self.table.balance),
                        crate::presentation::money(self.table.seats[seat].hands[hand].stake)
                    )
                } else if decision == Decision::Split {
                    format!(
                        "Split · added {} · two hands",
                        crate::presentation::money(before_balance - self.table.balance)
                    )
                } else {
                    format!("{} selected", decision.name())
                };
                self.visible_counts = self
                    .table
                    .seats
                    .iter()
                    .enumerate()
                    .map(|(s, seat)| {
                        seat.hands
                            .iter()
                            .enumerate()
                            .map(|(h, hand)| {
                                if decision == Decision::Split
                                    && old_turn.is_some_and(|(seat, at)| {
                                        seat == s && (h == at || h == at + 1)
                                    })
                                {
                                    1
                                } else {
                                    let before = if decision == Decision::Split
                                        && old_turn
                                            .is_some_and(|(seat, at)| seat == s && h > at + 1)
                                    {
                                        h - 1
                                    } else {
                                        h
                                    };
                                    old_counts[s]
                                        .get(before)
                                        .copied()
                                        .unwrap_or(1)
                                        .min(hand.cards.len())
                                }
                            })
                            .collect()
                    })
                    .collect();
                if matches!(decision, Decision::Hit | Decision::Double | Decision::Split) {
                    self.card_revealed = 0;
                    self.motion = Some(Motion::Card(Duration::ZERO));
                } else {
                    self.focus_turn();
                    self.begin_dealer();
                }
                if self.reduced_motion {
                    self.skip();
                }
            }
        }
    }
    fn reveal_all_player(&mut self) {
        self.motion = None;
        let previous = self.visible_counts.clone();
        self.visible_counts = self
            .table
            .seats
            .iter()
            .map(|s| s.hands.iter().map(|h| h.cards.len()).collect())
            .collect();
        let arrivals = self
            .card_areas
            .iter()
            .filter_map(|(seat, hand, card, area)| {
                let before = previous
                    .get(*seat)
                    .and_then(|s| s.get(*hand))
                    .copied()
                    .unwrap_or(0);
                (*card >= before).then_some((*area, *seat * 100 + *hand * 20 + *card))
            })
            .collect::<Vec<_>>();
        for (area, id) in arrivals {
            self.pulse(area, id);
        }
        self.focus_turn();
        self.begin_dealer();
    }
    fn reveal_next_player(&mut self) -> bool {
        for (seat, hands) in self.table.seats.iter().enumerate() {
            for (hand, model) in hands.hands.iter().enumerate() {
                let card = self.visible_counts[seat][hand];
                if card >= model.cards.len() {
                    continue;
                }
                self.visible_counts[seat][hand] += 1;
                self.selected_seat = seat;
                let area = self.card_areas.iter().find_map(|(s, h, c, area)| {
                    (*s == seat && *h == hand && *c == card).then_some(*area)
                });
                if let Some(area) = area {
                    self.pulse(area, seat * 100 + hand * 20 + card);
                }
                return true;
            }
        }
        false
    }
    fn player_cards_visible(&self) -> bool {
        self.table.seats.iter().enumerate().all(|(seat, model)| {
            model
                .hands
                .iter()
                .enumerate()
                .all(|(hand, model)| self.visible_counts[seat][hand] == model.cards.len())
        })
    }
    fn finish_settlement(&mut self) {
        self.settle_if_final();
        match self.table.settle() {
            Err(e) => {
                self.message = e;
                self.motion = None;
            }
            Ok(()) => {
                self.completed = Some(CompletedMeta::next(
                    self.completed,
                    self.table.round as u64,
                    self.table.balance,
                ));
                self.completed_rows = self
                    .table
                    .settlements
                    .iter()
                    .map(|r| ResultRow {
                        label: format!(
                            "H{}{} {}",
                            r.seat + 1,
                            r.hand.map_or(String::new(), |h| format!(".{}", h + 1)),
                            r.label
                        ),
                        stake: r.stake,
                        fee: 0,
                        gross: r.gross,
                        net: r.net,
                        kind: if r.gross == 0 {
                            ResultKind::Loss
                        } else if r.net == 0 {
                            ResultKind::Return
                        } else {
                            ResultKind::Win
                        },
                        matched_multiplier: None,
                    })
                    .collect();
                self.message = format!(
                    "Returned {} · net {} · result shown",
                    crate::presentation::money(self.table.last_gross),
                    crate::presentation::money(self.table.last_net)
                );
                if let Some(journey) = self.replay.as_ref().and_then(|f| f.journey.as_ref()) {
                    if journey.restored_visible_balance_cents != self.table.balance {
                        // The header row keeps the returned amount; this row must fit 64 cells.
                        self.message = format!(
                            "Net {} · source {} disputed",
                            crate::presentation::money(self.table.last_net),
                            crate::presentation::money(journey.restored_visible_balance_cents)
                        );
                    }
                }
                self.book = None;
                if let Some(text) = self.payable.as_ref().map(Payable::text) {
                    self.refuse(text);
                }
                self.motion = Some(Motion::Settlement(Duration::ZERO));
                if !self.reduced_motion {
                    self.effects.add_unique_effect(
                        ("result", 0),
                        fx::fade_from_fg(
                            if self.table.last_net >= 0 { GOLD } else { RED },
                            (700, Interpolation::SineOut),
                        )
                        .with_area(self.dealer_area),
                    );
                }
            }
        }
    }
    pub fn skip(&mut self) {
        match self.motion.take() {
            Some(Motion::Opening(_)) => {
                self.publicize_opening(self.opening_order().len());
                if let Err(e) = self.finish_opening() {
                    self.message = e;
                }
                self.begin_dealer();
            }
            Some(Motion::Card(_)) => self.reveal_all_player(),
            Some(Motion::Dealer(_)) => {
                self.dealer_visible = self.table.dealer.len();
                loop {
                    match self.table.dealer_draw() {
                        Ok(true) => self.dealer_visible = self.table.dealer.len(),
                        Ok(false) => {
                            self.finish_settlement();
                            break;
                        }
                        Err(e) => {
                            self.message = e;
                            self.motion = None;
                            break;
                        }
                    }
                }
            }
            Some(Motion::Settlement(_)) | None => {}
        }
        if self.reduced_motion && self.motion.is_some() {
            self.skip();
        }
    }
    fn open_bets(&mut self) {
        let current = self.selected_seat;
        let mut seats = vec![current];
        seats.extend((0..SEATS).filter(|s| *s != current));
        let entries = seats
            .into_iter()
            .flat_map(|seat| Bet::ALL.into_iter().map(move |bet| (seat, bet)))
            .map(|(seat, bet)| {
                let entry = MenuEntry::new(
                    MenuTarget::Bet(seat, bet),
                    format!("Hand {} · {}", seat + 1, bet.name()),
                    format!("{}{}", bet.mnemonic(), seat + 1),
                );
                match self.table.can_place(seat, bet, CHIPS[self.chip]) {
                    Ok(()) => entry,
                    Err(reason) => entry.disabled(reason),
                }
            })
            .collect::<Vec<_>>();
        let focus = entries
            .iter()
            .position(|e| e.value == MenuTarget::Bet(self.selected_seat, self.selected_bet))
            .unwrap_or(0);
        self.menu = Some(KeyboardMenu::new(entries).with_selected_index(focus));
    }
    fn open_decisions(&mut self) {
        let mut decisions = if self.table.phase == Phase::Insurance {
            vec![Decision::Insure, Decision::DeclineInsurance]
        } else {
            vec![
                Decision::Hit,
                Decision::Stand,
                Decision::Double,
                Decision::Split,
            ]
        };
        if self.table.phase == Phase::Player && self.table.cash_out_offer().is_some() {
            decisions.push(Decision::CashOut);
        }
        self.menu = Some(KeyboardMenu::new(
            decisions
                .iter()
                .map(|d| {
                    let label = if *d == Decision::CashOut {
                        format!(
                            "Cash Out {}",
                            crate::presentation::money(
                                self.table.cash_out_offer().unwrap().gross_cents
                            )
                        )
                    } else {
                        d.name().into()
                    };
                    let e = MenuEntry::new(MenuTarget::Decision(*d), label, d.mnemonic());
                    let available = self
                        .contingent_allowed(*d)
                        .and_then(|()| self.table.can_decide(*d))
                        .and_then(|()| {
                            if self
                                .replay
                                .as_ref()
                                .and_then(|f| f.journey.as_ref())
                                .and_then(|j| j.steps.get(self.replay_decision))
                                .is_some_and(|step| !step.offered(*d))
                            {
                                Err("Unavailable in this captured source state".into())
                            } else {
                                Ok(())
                            }
                        });
                    match available {
                        Ok(()) => e,
                        Err(reason) => e.disabled(reason),
                    }
                })
                .collect(),
        ));
    }
    pub fn handle_key(&mut self, key: KeyEvent) {
        self.sync_balance();
        if self.quote_inspector.handle(key) {
            return;
        }
        self.route_key(key);
        self.sync_balance();
    }
    fn select_menu_target(&mut self, target: MenuTarget) {
        match target {
            MenuTarget::Bet(s, b) => self.place(s, b),
            MenuTarget::Chip(i) => self.chip = i,
            MenuTarget::Decision(d) => self.decision(d),
        }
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
            MenuAction::Highlight(MenuTarget::Bet(s, b)) => {
                self.selected_seat = s;
                self.selected_bet = b;
            }
            MenuAction::Select(target) => {
                self.menu = None;
                self.select_menu_target(target);
            }
            MenuAction::Cancel => self.menu = None,
            _ => {}
        }
        true
    }
    fn route_key(&mut self, key: KeyEvent) {
        let key = if self.menu.is_none()
            && !self.help
            && (self.table.betting() || key.code != KeyCode::Char('h'))
        {
            crate::navigation::normalize_navigation_key(key)
        } else {
            key
        };
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL)
            || key.code == KeyCode::Char('q')
        {
            self.quitting = true;
            return;
        }
        if self.results.handle(key, self.completed_rows.len()) {
            return;
        }
        if key.kind == KeyEventKind::Release
            || key.kind == KeyEventKind::Repeat
                && !((self.menu.is_some())
                    && key.modifiers.is_empty()
                    && matches!(key.code, KeyCode::Char('h' | 'j' | 'k' | 'l')))
                && !matches!(
                    key.code,
                    KeyCode::Up | KeyCode::Down | KeyCode::Left | KeyCode::Right | KeyCode::Tab
                )
        {
            return;
        }
        if self.handle_bet_menu(key) {
            return;
        }
        if self.help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?')) {
                self.help = false;
            }
            return;
        }
        if self.busy() {
            if matches!(key.code, KeyCode::Char(' ') | KeyCode::Enter | KeyCode::Esc) {
                self.skip();
            }
            return;
        }
        match key.code {
            KeyCode::Char('v' | 'V') => self.results.open(),
            KeyCode::Esc => self.menu_requested = true,
            KeyCode::Char('?') => self.help = true,
            KeyCode::Char('b') => {
                if self.table.betting() {
                    self.open_bets();
                } else {
                    self.open_decisions();
                }
            }
            KeyCode::Char('i') if self.table.betting() => {
                self.menu = Some(
                    KeyboardMenu::new(
                        chip_menu_for_at(&CHIPS, self.chip)
                            .entries()
                            .iter()
                            .map(|entry| {
                                MenuEntry::new(
                                    MenuTarget::Chip(entry.value),
                                    &entry.label,
                                    &entry.mnemonic,
                                )
                            })
                            .collect(),
                    )
                    .with_selected_index(self.chip),
                )
            }
            KeyCode::Char(c @ '1'..='6') if self.table.betting() => {
                self.chip = (c as u8 - b'1') as usize
            }
            KeyCode::Left | KeyCode::Up => {
                self.selected_seat = (self.selected_seat + SEATS - 1) % SEATS
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.selected_seat = (self.selected_seat + 1) % SEATS
            }
            KeyCode::Enter if self.table.betting() => {
                self.place(self.selected_seat, self.selected_bet)
            }
            KeyCode::Char(' ') if self.table.betting() => self.start_deal(),
            KeyCode::Char('u') | KeyCode::Backspace if self.table.betting() => {
                let r = self.table.undo();
                if let Err(e) = r {
                    self.message = e;
                }
            }
            KeyCode::Char('x') if self.table.betting() => {
                let r = self.table.clear();
                if let Err(e) = r {
                    self.message = e;
                }
            }
            KeyCode::Char('r') if self.table.betting() => {
                let r = self.table.repeat();
                if let Err(e) = r {
                    self.message = e;
                }
            }
            KeyCode::Char('h' | 'H') => self.decision(Decision::Hit),
            KeyCode::Char('s') => self.decision(Decision::Stand),
            KeyCode::Char('d') => self.decision(Decision::Double),
            KeyCode::Char('p') => self.decision(Decision::Split),
            KeyCode::Char('y') => self.decision(Decision::Insure),
            KeyCode::Char('n') => self.decision(Decision::DeclineInsurance),
            KeyCode::Char('c') => self.decision(Decision::CashOut),
            _ => {}
        }
    }
    pub fn tick_motion(&mut self, elapsed: Duration) {
        for cue in &mut self.natural_cues {
            *cue = cue.and_then(|left| left.checked_sub(elapsed));
        }
        let Some(motion) = &mut self.motion else {
            return;
        };
        let time = match motion {
            Motion::Opening(t) | Motion::Card(t) | Motion::Dealer(t) | Motion::Settlement(t) => {
                *t += elapsed;
                *t
            }
        };
        match motion.clone() {
            Motion::Opening(_) => {
                let count = ((time.as_millis().saturating_sub(500)) / 330) as usize;
                self.publicize_opening(count);
                if count > self.opening_order().len() {
                    self.motion = None;
                    if let Err(e) = self.finish_opening() {
                        self.message = e;
                    }
                    self.begin_dealer();
                }
            }
            Motion::Card(_) => {
                let arrivals = (time.as_millis() / 450) as usize;
                while self.card_revealed < arrivals && self.reveal_next_player() {
                    self.card_revealed += 1;
                }
                if self.player_cards_visible() {
                    self.reveal_all_player();
                }
            }
            Motion::Dealer(_) if time >= Duration::from_millis(550) => {
                if self.dealer_visible < self.table.dealer.len() {
                    self.dealer_visible += 1;
                    self.pulse(self.dealer_area, 99);
                    self.motion = Some(Motion::Dealer(Duration::ZERO));
                } else {
                    match self.table.dealer_draw() {
                        Ok(true) => self.motion = Some(Motion::Dealer(Duration::ZERO)),
                        Ok(false) => self.finish_settlement(),
                        Err(e) => {
                            self.message = e;
                            self.motion = None;
                        }
                    }
                }
            }
            Motion::Settlement(_) if time >= Duration::from_millis(1200) => {
                self.motion = None;
                self.message.push_str(" · betting restored");
            }
            _ => {}
        }
    }
    pub fn public_player_cards(&self, seat: usize, hand: usize) -> Vec<Card> {
        self.table.seats[seat]
            .hands
            .get(hand)
            .map_or_else(Vec::new, |h| {
                h.cards
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| self.card_public(seat, hand, i).then_some(*c))
                    .collect()
            })
    }
    pub fn natural_public(&self, seat: usize, hand: usize) -> bool {
        let public = self.public_player_cards(seat, hand);
        public.len() == 2
            && score(&public).0 == 21
            && self.table.seats[seat]
                .hands
                .get(hand)
                .is_some_and(|h| h.cards.len() == 2 && !h.from_split)
    }
}
impl TerminalGame for App {
    fn tick(&mut self, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            return;
        }
        self.tick_motion(elapsed);
        self.sync_balance();
    }
    fn render(&mut self, frame: &mut Frame, elapsed: Duration) {
        if self.quote_inspector.is_open() {
            let preview = self.highlighted_quote();
            self.quote_inspector.render_table(
                frame,
                &preview,
                self.wallet.as_ref(),
                &self.variant.rules(),
            );
            return;
        }
        self.sync_balance();
        ui::render(frame, self);
        for (seat, area) in &self.natural_areas {
            if self.natural_cues[*seat].is_some_and(|left| !left.is_zero())
                && !self.natural_started[*seat]
            {
                self.natural_started[*seat] = true;
                self.effects.add_unique_effect(
                    ("natural", *seat),
                    fx::fade_from_fg(WHITE, (500, Interpolation::SineOut)).with_area(*area),
                );
                if self.natural_face_pending[*seat] {
                    self.natural_face_pending[*seat] = false;
                    if let Some((_, _, _, face)) = self
                        .card_areas
                        .iter()
                        .find(|(s, h, c, _)| *s == *seat && *h == 0 && *c == 1)
                    {
                        self.effects.add_unique_effect(
                            ("natural-face", *seat),
                            fx::fade_from_fg(GOLD, (220, Interpolation::SineOut)).with_area(*face),
                        );
                    }
                }
            }
        }
        let area = frame.area();
        self.effects
            .process_effects(elapsed.into(), frame.buffer_mut(), area);
        if self.results.open {
            crate::results::render_overlay(
                frame,
                self.completed,
                &self.completed_rows,
                self.results.selected,
                "BLACKJACK",
            );
        }
    }
    fn key(&mut self, key: KeyEvent) {
        self.handle_key(key);
    }
    fn presentation_paused(&self) -> bool {
        self.quote_inspector.is_open()
    }
    fn mouse(&mut self, _event: MouseEvent) {}
    fn resized(&mut self) {
        self.effects = EffectManager::default();
        self.card_areas.clear();
        self.natural_areas.clear();
        self.natural_cues = [None; SEATS];
        self.natural_face_pending = [false; SEATS];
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
