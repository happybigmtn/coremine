//! Checks actual journal prefixes. This observer never draws or settles a game.
use super::{observe::total, AgentError};
use crate::economy::{
    admission::{decide, Verdict},
    journal::{
        events::{CapitalKind, EconomicEvent, Envelope, HaltReason},
        ledger::{BookStatus, Genesis, LedgerState},
        ApplyOutcome, Journal,
    },
    owner::BookRequest,
    quote::{types::QuoteRequest, QuoteService},
    units::Cents,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct InvariantReport {
    pub events: u64,
    pub checks: BTreeMap<u8, u64>,
    pub exercised: BTreeMap<String, u64>,
}
pub(super) struct Monitor {
    pub journal: Journal,
    pub report: InvariantReport,
}
impl Monitor {
    pub fn new(genesis: Genesis) -> Self {
        Self {
            journal: Journal::new(genesis),
            report: InvariantReport::default(),
        }
    }
    pub fn consume(&mut self, rows: &[Envelope], quotes: &QuoteService) -> Result<(), AgentError> {
        for row in rows {
            self.event(row, quotes)?;
        }
        Ok(())
    }
    fn event(&mut self, row: &Envelope, quotes: &QuoteService) -> Result<(), AgentError> {
        let before = self.journal.state().clone();
        let outcome = self.journal.apply(row.clone());
        if !matches!(outcome, ApplyOutcome::Applied { .. }) {
            return Err(AgentError::Invariant {
                rule: 14,
                seq: row.seq.0,
                detail: format!("public replay refused {outcome:?}"),
            });
        }
        let after = self.journal.state();
        let checks = [
            conservation(after),
            principal(&before, after, &row.event),
            queue(&before, after, &row.event),
            seniority(&before, &row.event)?,
            super::accounting::distributions(&before, after, &row.event)?,
            supply(after)? && super::accounting::credits(after)?,
            freezing(&before, after),
            admission(&before, &row.event, quotes)?,
            super::accounting::boost(&before, after, &row.event)?,
            cost(&before, after, &row.event),
            super::accounting::half_rule(&before, after, &row.event)?,
            authority(&before, &row.event),
            odds(&row.event, quotes) && super::acceptance::authored_odds(quotes)?,
            bounds(&before, &row.event),
        ];
        for (index, okay) in checks.into_iter().enumerate() {
            let rule = u8::try_from(index + 1)
                .map_err(|_| AgentError::Config("invariant index".into()))?;
            if !okay {
                return Err(AgentError::Invariant {
                    rule,
                    seq: row.seq.0,
                    detail: row.event.kind().into(),
                });
            }
            *self.report.checks.entry(rule).or_default() += 1;
        }
        if !atomic(&mut self.journal, row)? {
            return Err(AgentError::Invariant {
                rule: 14,
                seq: row.seq.0,
                detail: "duplicate or rejected transition changed the public prefix".into(),
            });
        }
        self.report.events += 1;
        *self
            .report
            .exercised
            .entry(row.event.kind().into())
            .or_default() += 1;
        Ok(())
    }
}
fn conservation(s: &LedgerState) -> bool {
    i128::from(s.custody.external_in.0) - i128::from(s.custody.external_out.0) == total(s)
}
fn principal(before: &LedgerState, after: &LedgerState, event: &EconomicEvent) -> bool {
    if let EconomicEvent::Settled(e) = event {
        let b = &before.books[&e.book];
        let principal = b.stake.0 + b.added_stake.0;
        let required = e.gross.0.min(principal);
        return e.paid_now.0 >= required
            && e.queued.0 <= (e.gross.0 - principal).max(0)
            && before.accounts[&b.account].locked.0 - after.accounts[&b.account].locked.0
                == principal + b.fees.0;
    }
    true
}
fn queue(before: &LedgerState, s: &LedgerState, event: &EconomicEvent) -> bool {
    for (&w, t) in &s.tranches {
        let entries = s.accounts.values().filter_map(|a| a.queued.get(&w));
        let owed = entries.clone().map(|e| i128::from(e.owed.0)).sum::<i128>();
        let claimed = entries.map(|e| i128::from(e.claimed.0)).sum::<i128>();
        if owed != i128::from(t.owed.0)
            || claimed != i128::from(t.claimed.0)
            || t.claimed > t.paid
            || t.paid > t.owed
        {
            return false;
        }
        if !s.is_sealed(w) && t.claimed.0 != 0 {
            return false;
        }
    }
    if let EconomicEvent::QueuePaid(e) = event {
        let head = before
            .tranches
            .iter()
            .find(|(w, t)| !before.is_sealed(**w) || t.paid < t.owed)
            .map(|(w, _)| *w);
        return head == Some(e.tranche);
    }
    true
}
fn seniority(s: &LedgerState, e: &EconomicEvent) -> Result<bool, AgentError> {
    let debt = s.queue_debt()?.0;
    if let EconomicEvent::EpochClosed(c) = e {
        return Ok(debt == 0 || c.distributable.0 == 0);
    }
    if let EconomicEvent::Swept(_) = e {
        let a = s.custody.advances;
        return Ok(debt == 0
            && a.fund.0 + a.treasury.0 + a.standby.0 + a.operator_queue.0 == 0
            && s.notes.values().all(|x| x.0 == 0));
    }
    if let EconomicEvent::CapitalEvent(c) = e {
        let repays = matches!(
            c.kind,
            CapitalKind::NoteRepay { .. }
                | CapitalKind::FundRepay
                | CapitalKind::TreasuryRepay
                | CapitalKind::StandbyRepay
                | CapitalKind::OperatorQueueRepay
        );
        if repays && debt > 0 {
            return Ok(false);
        }
        return Ok(repayment_order(s, &c.kind));
    }
    Ok(true)
}
fn repayment_order(s: &LedgerState, kind: &CapitalKind) -> bool {
    let a = s.custody.advances;
    let notes = s.notes.values().any(|x| x.0 > 0);
    if matches!(kind, CapitalKind::OperatorQueueRepay)
        && (notes || a.fund.0 > 0 || a.treasury.0 > 0 || a.standby.0 > 0)
    {
        return false;
    }
    if matches!(kind, CapitalKind::FundRepay) && notes {
        return false;
    }
    if matches!(kind, CapitalKind::TreasuryRepay) && (notes || a.fund.0 > 0) {
        return false;
    }
    if matches!(kind, CapitalKind::StandbyRepay) && (notes || a.fund.0 > 0 || a.treasury.0 > 0) {
        return false;
    }
    true
}

fn supply(s: &LedgerState) -> Result<bool, AgentError> {
    for (&id, account) in &s.accounts {
        if account
            .accumulator
            .whole()
            .map_err(crate::economy::journal::ledger::DomainError::from)?
            != account.issued
        {
            return Ok(false);
        }
        let pending = s
            .books
            .values()
            .filter(|b| {
                b.account == id
                    && matches!(b.status, BookStatus::Accepted | BookStatus::Settled { .. })
            })
            .map(|b| b.credit_floor.0)
            .sum::<u128>();
        if pending != account.pending_credit.0 {
            return Ok(false);
        }
    }
    let eligible = s
        .accounts
        .keys()
        .map(|&id| s.edge_view(id, None).map(|v| i128::from(v.eligible.0)))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<i128>();
    let global = i128::from(s.supply.eligible()?.0);
    let accounts = i128::try_from(s.accounts.len())
        .map_err(|_| AgentError::Config("account count overflow".into()))?;
    Ok(eligible <= global && global - eligible < accounts.max(1))
}
fn freezing(before: &LedgerState, s: &LedgerState) -> bool {
    before.books.iter().all(|(id, b)| {
        s.books.get(id).is_some_and(|a| {
            (
                a.quote_id,
                a.stake,
                a.fees,
                a.raw_cost,
                a.credit,
                a.multiplier,
                a.epoch,
                a.max_profit,
            ) == (
                b.quote_id,
                b.stake,
                b.fees,
                b.raw_cost,
                b.credit,
                b.multiplier,
                b.epoch,
                b.max_profit,
            )
        })
    })
}
fn admission(
    s: &LedgerState,
    event: &EconomicEvent,
    quotes: &QuoteService,
) -> Result<bool, AgentError> {
    let EconomicEvent::Accepted(e) = event else {
        return Ok(true);
    };
    let request = QuoteRequest::from_terms(&e.quote.terms)
        .map_err(crate::economy::owner::EconomyError::from)?;
    let book = BookRequest {
        account: e.account,
        request,
        quote: e.quote.clone(),
        draw_key: e.draw_key.clone(),
        run: e.run,
    };
    let rules = super::acceptance::rules(&book.request)?;
    let verdict = decide(s, quotes, &book, Some(rules.as_ref()))
        .map_err(crate::economy::owner::EconomyError::from)?;
    Ok(matches!(verdict,Verdict::Accept(margins) if margins==e.margins))
}
fn cost(before: &LedgerState, s: &LedgerState, e: &EconomicEvent) -> bool {
    !matches!(e, EconomicEvent::CostPaid(_)) || before.custody.house_cash == s.custody.house_cash
}
fn authority(s: &LedgerState, e: &EconomicEvent) -> bool {
    if let EconomicEvent::AdmissionHalted(a) = e {
        return match a.reason {
            HaltReason::Security => {
                a.until
                    .is_some_and(|until| until.0 == s.current_hour().0 + 72)
                    && (s.genesis.profile != crate::economy::quote::policy::Profile::Mainnet
                        || !s.halts.faults.is_empty())
            }
            HaltReason::StopAdmission | HaltReason::Policy => {
                s.genesis.profile != crate::economy::quote::policy::Profile::Mainnet
                    && s.queue_debt().is_ok_and(|d| d == Cents::ZERO)
            }
        };
    }
    if let EconomicEvent::PolicyActivated(p) = e {
        if p.genesis.is_some() {
            return s.clock.genesis.is_none();
        }
        return s.versions.0.get(&p.effective_epoch).is_some_and(|v| {
            v.effective_epoch == p.effective_epoch
                && v.effective_epoch.0 >= v.published_epoch.0 + 30
        });
    }
    s.winddown.donor_paid <= s.model.donated_floor
}
fn odds(e: &EconomicEvent, quotes: &QuoteService) -> bool {
    if let EconomicEvent::Accepted(a) = e {
        return quotes.verify(&a.quote).is_ok();
    }
    true
}
fn bounds(s: &LedgerState, e: &EconomicEvent) -> bool {
    if let EconomicEvent::Settled(x) = e {
        let b = &s.books[&x.book];
        let principal = b.stake.0 + b.added_stake.0;
        return x.gross.0 >= 0
            && x.gross.0 - principal <= b.max_profit.0
            && x.paid_now.0 + x.queued.0 == x.gross.0;
    }
    true
}

/// Audits an exported journal independently of its declared receipt and without drawing.
/// # Errors
/// Invalid configuration, malformed/invalid journal prefix or any of invariants 1–14.
pub fn audit(evidence: &super::Evidence) -> Result<InvariantReport, AgentError> {
    let economy =
        crate::economy::owner::Economy::genesis(crate::economy::clock::ScriptedClock::at(
            crate::economy::clock::UnixTime(evidence.config.genesis),
        ))?;
    evidence.config.validate()?;
    let genesis = Genesis::of(economy.quotes().policy())?;
    let mut monitor = Monitor::new(genesis);
    monitor.consume(&evidence.economy, economy.quotes())?;
    Ok(monitor.report)
}
fn atomic(journal: &mut Journal, row: &Envelope) -> Result<bool, AgentError> {
    use crate::economy::{
        hash::Digest,
        journal::{
            events::{EconomicEvent, Settled},
            QuarantineReason,
        },
        units::{Cents, EventId},
    };
    let before = journal.state().clone();
    let head = journal.head();
    if journal.apply(row.clone()) != ApplyOutcome::Duplicate
        || journal.state() != &before
        || journal.head() != head
    {
        return Ok(false);
    }
    let rejected = if let EconomicEvent::Accepted(a) = &row.event {
        let event = EconomicEvent::Settled(Settled {
            book: a.book,
            gross: Cents(i64::MAX),
            paid_now: Cents(i64::MAX),
            queued: Cents::ZERO,
            tranche: before.current_hour(),
            earned_carry: None,
        });
        let id = EventId::new(format!("agent-audit-invalid-{}", row.seq.0))
            .map_err(crate::economy::owner::EconomyError::from)?;
        let bad = journal.writer().emit(id, event)?;
        matches!(
            journal.apply(bad),
            ApplyOutcome::Quarantined(QuarantineReason::Rejected { .. })
        )
    } else {
        let mut bad = row.clone();
        bad.payload_hash = Digest::of_bytes(b"agent-audit-wrong-hash");
        matches!(
            journal.apply(bad),
            ApplyOutcome::Quarantined(QuarantineReason::PayloadHashMismatch { .. })
        )
    };
    Ok(rejected && journal.state() == &before && journal.head() == head)
}
