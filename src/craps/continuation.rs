//! Source-bound roll intentions share the authoritative financial journal.
use crate::{
    craps::{
        demo::DemoTable,
        economy::{Held, Roll, Seat},
    },
    economy::{
        clock::UnixTime,
        hash::Digest,
        journal::{
            events::EconomicEvent,
            ledger::{BookStatus, DomainError, LedgerState},
        },
        owner::{Economy, EconomyError},
        units::{AccountId, BookId, Cents, DrawKey},
    },
};
use rand::{rngs::StdRng, Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) fn invalid(detail: &'static str) -> DomainError {
    DomainError::ContractState {
        book: BookId(0),
        detail,
    }
}
pub(crate) fn source() -> Result<Digest, DomainError> {
    let files: [&[u8]; 7] = [
        include_bytes!("../../Cargo.lock"),
        include_bytes!("demo.rs"),
        include_bytes!("economy.rs"),
        include_bytes!("continuation.rs"),
        include_bytes!("../economy/owner/craps.rs"),
        include_bytes!("../economy/journal/craps.rs"),
        include_bytes!("../economy/owner/books.rs"),
    ];
    Digest::of_json(&files.map(Digest::of_bytes)).map_err(|_| invalid("Craps source encoding"))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub(crate) seed: u64,
    pub(crate) table: DemoTable,
    #[serde(with = "map_entries")]
    pub(crate) held: BTreeMap<u64, Held>,
    pub(crate) riding: BTreeSet<u64>,
    pub(crate) draw: Option<DrawKey>,
    #[serde(with = "map_entries")]
    pub(crate) payables: BTreeMap<BookId, Cents>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    pub(crate) source: Digest,
    pub(crate) account: AccountId,
    pub(crate) revision: u64,
    pub(crate) at: UnixTime,
    pub(crate) draw: DrawKey,
    pub(crate) before: Snapshot,
    /// The live Run hold on this account when the roll was intended. Runs are owner-held
    /// and unjournaled, so the intention records the exclusion its admission honoured;
    /// `before` stays in ledger cash. Omitted when zero, so earlier intentions keep their bytes.
    #[serde(default, skip_serializing_if = "no_hold")]
    pub(crate) run_hold: Cents,
}
fn no_hold(hold: &Cents) -> bool {
    *hold == Cents::ZERO
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finish {
    pub(crate) account: AccountId,
    pub(crate) revision: u64,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Pending {
    pub(crate) events: Vec<EconomicEvent>,
    pub(crate) cursor: usize,
    pub(crate) after: Snapshot,
    pub(crate) disclosure: Disclosure,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub(crate) source: Digest,
    pub(crate) revision: u64,
    pub(crate) after: Snapshot,
    pub(crate) pending: Option<Pending>,
    pub(crate) disclosure: Disclosure,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
pub(crate) enum Disclosure {
    Drawn {
        layout: DemoTable,
        dice: [u8; 2],
        frozen: i64,
        note: Option<String>,
    },
    Stopped {
        note: String,
    },
}
impl Disclosure {
    fn into_roll(self, after: DemoTable) -> Roll {
        match self {
            Self::Drawn {
                layout,
                dice,
                frozen,
                note,
            } => Roll::Drawn(Box::new(crate::craps::economy::Drawn {
                layout,
                dice,
                next: after,
                frozen,
                note,
            })),
            Self::Stopped { note } => Roll::Stopped {
                layout: after,
                note,
            },
        }
    }
}
impl Snapshot {
    pub(crate) fn of(seat: &Seat, table: DemoTable, seed: u64) -> Self {
        Self {
            seed,
            table,
            held: seat.held.clone(),
            riding: seat.riding.clone(),
            draw: seat.draw.clone(),
            payables: seat.payables.iter().map(|p| (p.book, p.gross)).collect(),
        }
    }
    pub(crate) fn install(&self, seat: &mut Seat) {
        seat.held = self.held.clone();
        seat.riding = self.riding.clone();
        seat.draw = self.draw.clone();
        seat.payables = self
            .payables
            .iter()
            .map(|(book, gross)| crate::economy::adapter::Payable {
                book: *book,
                gross: *gross,
                carry: None,
                error: invalid("preserved Craps draw awaits its exact settlement").into(),
            })
            .collect();
    }
    fn same_roll(&self, previous: &Self) -> bool {
        let a = &self.table;
        let b = &previous.table;
        (self.seed, &self.held, &self.riding, &self.draw)
            == (
                previous.seed,
                &previous.held,
                &previous.riding,
                &previous.draw,
            )
            && (
                a.point,
                a.dice,
                &a.history,
                a.rolls,
                a.last_net,
                a.last_return,
                &a.settlements,
            ) == (
                b.point,
                b.dice,
                &b.history,
                b.rolls,
                b.last_net,
                b.last_return,
                &b.settlements,
            )
    }
    fn check_predecessor(
        &self,
        state: &LedgerState,
        account: AccountId,
    ) -> Result<(), DomainError> {
        if let Some(prior) = state.craps.get(&account) {
            self.check_prior(state, &prior.after, prior.source)?;
        } else {
            self.check_initial(state, account)?;
        }
        Ok(())
    }
    fn check_prior(
        &self,
        state: &LedgerState,
        prior: &Self,
        producer: Digest,
    ) -> Result<(), DomainError> {
        if producer != source()? || !self.same_roll(prior) {
            return Err(invalid("Craps original roll or source differs"));
        }
        self.check_old_wagers(prior)?;
        self.table.check_owned_edits(&prior.table)?;
        self.check_payables(state, prior)
    }
    fn check_payables(&self, state: &LedgerState, prior: &Self) -> Result<(), DomainError> {
        for (book, gross) in &self.payables {
            if prior.payables.get(book) != Some(gross) {
                return Err(invalid("Craps known payoff changed"));
            }
        }
        for book in prior.payables.keys() {
            if !self.payables.contains_key(book) {
                closed(state.book(*book)?.status)?;
            }
        }
        Ok(())
    }
    fn check_old_wagers(&self, prior: &Self) -> Result<(), DomainError> {
        for id in self.held.keys() {
            let before = prior.table.wagers().iter().find(|w| w.id == *id);
            let after = self.table.wagers().iter().find(|w| w.id == *id);
            let (Some(before), Some(after)) = (before, after) else {
                return Err(invalid("Craps locked wager cannot disappear"));
            };
            if (before.bet, before.stake, before.point) != (after.bet, after.stake, after.point) {
                return Err(invalid("Craps accepted wager cannot be replaced"));
            }
        }
        Ok(())
    }
    fn check_initial(&self, state: &LedgerState, account: AccountId) -> Result<(), DomainError> {
        self.check_empty_roll()?;
        if state
            .books
            .values()
            .any(|r| r.account == account && r.table == crate::economy::quote::types::GameId::Craps)
        {
            return Err(invalid(
                "opaque historical Craps books cannot guess their layout",
            ));
        }
        Ok(())
    }
    fn check_empty_roll(&self) -> Result<(), DomainError> {
        let table = &self.table;
        if (
            table.rolls,
            table.point,
            table.dice,
            table.last_return,
            table.last_net,
        ) != (0, None, None, 0, 0)
        {
            return Err(invalid("unbound Craps past roll"));
        }
        self.check_empty_rights()
    }
    fn check_empty_rights(&self) -> Result<(), DomainError> {
        if !self.table.history.is_empty() || !self.table.settlements.is_empty() {
            return Err(invalid("unbound Craps history or payout"));
        }
        if !self.held.is_empty() || !self.riding.is_empty() || !self.payables.is_empty() {
            return Err(invalid("unbound Craps prior rights"));
        }
        Ok(())
    }
    fn check_layout(&self, state: &LedgerState, account: AccountId) -> Result<(), DomainError> {
        self.check_predecessor(state, account)?;
        self.table.check_owned_layout(&self.held)?;
        for (id, held) in &self.held {
            self.check_held(state, account, *id, *held)?;
        }
        self.check_balance(state, account)
    }
    fn check_balance(&self, state: &LedgerState, account: AccountId) -> Result<(), DomainError> {
        let available = state
            .accounts
            .get(&account)
            .ok_or(invalid("Craps account missing"))?
            .available
            .0;
        let reserved = self
            .table
            .total()
            .checked_sub(self.locked()?)
            .ok_or(DomainError::Overflow)?;
        let expected = available
            .checked_sub(reserved)
            .ok_or(DomainError::Overflow)?;
        if expected != self.table.balance() || expected < 0 {
            return Err(invalid("Craps balance differs"));
        }
        Ok(())
    }
    pub(crate) fn locked(&self) -> Result<i64, DomainError> {
        let mut total = 0i64;
        for held in self.held.values() {
            total = total.checked_add(held.stake).ok_or(DomainError::Overflow)?;
            total = total
                .checked_add(held.odds.map_or(0, |(_, v)| v))
                .ok_or(DomainError::Overflow)?;
        }
        Ok(total)
    }
    fn check_held(
        &self,
        state: &LedgerState,
        account: AccountId,
        id: u64,
        held: Held,
    ) -> Result<(), DomainError> {
        let wager = self
            .table
            .wagers()
            .iter()
            .find(|w| w.id == id)
            .ok_or(invalid("locked Craps wager missing"))?;
        let base = state.book(held.book)?;
        if (base.account, base.table, base.status, base.stake.0)
            != (
                account,
                crate::economy::quote::types::GameId::Craps,
                BookStatus::Accepted,
                wager.stake,
            )
        {
            return Err(invalid("Craps held book identity differs"));
        }
        if wager.stake != held.stake {
            return Err(invalid("Craps accepted principal changed"));
        }
        self.check_odds(state, account, wager, held.odds)
    }
    fn check_odds(
        &self,
        state: &LedgerState,
        account: AccountId,
        wager: &crate::craps::demo::Wager,
        odds: Option<(BookId, i64)>,
    ) -> Result<(), DomainError> {
        if let Some((book, odds)) = odds {
            let r = state.book(book)?;
            if (r.account, r.table, r.status, r.stake.0, wager.odds)
                != (
                    account,
                    crate::economy::quote::types::GameId::Craps,
                    BookStatus::Accepted,
                    odds,
                    odds,
                )
            {
                return Err(invalid("Craps held odds book differs"));
            }
        }
        Ok(())
    }
}
fn closed(status: BookStatus) -> Result<(), DomainError> {
    match status {
        BookStatus::Finalized { .. } => Ok(()),
        BookStatus::Accepted | BookStatus::Settled { .. } | BookStatus::Voided { .. } => {
            Err(invalid("Craps known payoff lost"))
        }
    }
}
impl Intent {
    pub(crate) fn validate(&self, state: &LedgerState) -> Result<(), DomainError> {
        if self.source != source()? || state.atomic_per_chip != 100 {
            return Err(invalid("Craps producer or denomination differs"));
        }
        let next = state
            .craps
            .get(&self.account)
            .map_or(Some(1), |r| r.revision.checked_add(1));
        if Some(self.revision) != next {
            return Err(invalid("Craps roll revision differs"));
        }
        self.before.check_layout(state, self.account)
    }
}
fn dice(seed: u64, rolls: usize) -> [u8; 2] {
    let mut rng = StdRng::seed_from_u64(seed);
    for _ in 0..rolls {
        let _: [u8; 2] = [rng.random_range(1..=6), rng.random_range(1..=6)];
    }
    [rng.random_range(1..=6), rng.random_range(1..=6)]
}
pub(crate) fn projection(state: &LedgerState, intent: &Intent) -> Result<Pending, DomainError> {
    if intent.run_hold < Cents::ZERO {
        return Err(invalid("Craps Run hold is negative"));
    }
    let mut owner = Economy::craps_projection(state.clone(), intent.at)
        .map_err(|_| invalid("Craps financial projection unavailable"))?;
    owner.hold_for_craps(intent.account, intent.run_hold);
    let wallet = crate::economy::adapter::Wallet::new(owner)
        .for_account(intent.account)
        .map_err(|_| invalid("Craps projection account"))?;
    let mut seat = Seat::new(wallet);
    intent.before.install(&mut seat);
    let rolled = seat.project_roll(
        &intent.before.table,
        || dice(intent.before.seed, intent.before.table.rolls),
        intent.draw.clone(),
    );
    let (table, disclosure) = match rolled {
        Roll::Drawn(drawn) => (
            drawn.next,
            Disclosure::Drawn {
                layout: drawn.layout,
                dice: drawn.dice,
                frozen: drawn.frozen,
                note: drawn.note,
            },
        ),
        Roll::Stopped { layout, note } => (layout, Disclosure::Stopped { note }),
    };
    let mut after = Snapshot::of(&seat, table, intent.before.seed);
    let ledger_view = seat
        .view(&after.table)
        .checked_add(intent.run_hold.0)
        .ok_or(DomainError::Overflow)?;
    after.table.set_balance(ledger_view);
    let events = seat
        .wallet()
        .economy()
        .history()
        .map_err(|_| invalid("Craps projected events unavailable"))?
        .iter()
        .map(|e| e.event.clone())
        .collect();
    Ok(Pending {
        events,
        cursor: 0,
        after,
        disclosure,
    })
}
impl Seat {
    pub(crate) fn restore(&mut self) -> Result<Option<Snapshot>, EconomyError> {
        let account = self.wallet().account();
        let restored = self.wallet().economy_mut().restore_craps(account)?;
        if let Some(snapshot) = &restored {
            snapshot.install(self);
        }
        Ok(restored)
    }
    pub(crate) fn roll_owned(&mut self, table: &DemoTable, seed: u64) -> Roll {
        let before = Snapshot::of(self, table.clone(), seed);
        let account = self.wallet().account();
        let result = self.wallet().economy_mut().roll_craps(account, before);
        match result {
            Ok((after, disclosure)) => {
                after.install(self);
                disclosure.into_roll(after.table)
            }
            Err(error) => Roll::Stopped {
                layout: table.clone(),
                note: format!("economy error: {error}"),
            },
        }
    }
}

// Numeric JSON object keys fail inside serde's internally tagged event buffer.
// Ordered entry arrays preserve exact key types and reject duplicate identities.
mod map_entries {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    pub(super) fn serialize<S, K, V>(map: &BTreeMap<K, V>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        K: Serialize,
        V: Serialize,
    {
        map.iter().collect::<Vec<_>>().serialize(serializer)
    }

    pub(super) fn deserialize<'de, D, K, V>(deserializer: D) -> Result<BTreeMap<K, V>, D::Error>
    where
        D: Deserializer<'de>,
        K: Ord + Deserialize<'de>,
        V: Deserialize<'de>,
    {
        let entries = Vec::<(K, V)>::deserialize(deserializer)?;
        let expected = entries.len();
        let map: BTreeMap<K, V> = entries.into_iter().collect();
        if map.len() != expected {
            return Err(serde::de::Error::custom(
                "duplicate Craps snapshot identity",
            ));
        }
        Ok(map)
    }
}
