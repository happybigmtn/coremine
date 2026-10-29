//! Public Journal reference for the onchain B8 schedule, directly in 10^-6 CHIP atomics.

use std::{collections::BTreeMap, error::Error, io};

use craps_terminal::economy::{
    journal::{
        events::{
            Accepted, CapitalEvent, CapitalKind, EconomicEvent, Finalized, Settled, Transfer,
            TransferSource,
        },
        ledger::Genesis,
        ApplyOutcome, Journal,
    },
    quote::{
        policy::{Policy, Profile},
        types::{Atom, GameId, Leg, QuoteRequest, TableState, Target},
        QuoteService,
    },
    ratio::Ratio,
    units::{AccountId, AtomicPerChip, BookId, Cents, DrawKey, EventId, Multiplier, Tranche},
};
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Step {
    Fund {
        amount: i64,
    },
    Deposit {
        account: u32,
        amount: i64,
    },
    Accept {
        account: u32,
        book: u64,
        stake: i64,
        full: bool,
    },
    Settle {
        book: u64,
        gross: i64,
        hour: u64,
    },
    Finalize {
        book: u64,
    },
    Hour {
        hour: u64,
    },
    Close,
    Snapshot {
        accounts: Vec<u32>,
    },
}

struct Reference {
    journal: Journal,
    service: QuoteService,
    credits: BTreeMap<u64, Ratio>,
    events: Vec<Value>,
    snapshots: Vec<Value>,
}

impl Reference {
    fn emit(&mut self, event: EconomicEvent) -> Result<(), Box<dyn Error>> {
        let id = EventId::new(format!("t41:{}", self.events.len()))?;
        let envelope = self.journal.writer().emit(id, event)?;
        let wire = serde_json::to_value(&envelope)?;
        match self.journal.apply(envelope) {
            ApplyOutcome::Applied { .. } => {
                self.events.push(wire);
                Ok(())
            }
            result @ (ApplyOutcome::Duplicate
            | ApplyOutcome::Buffered
            | ApplyOutcome::Quarantined(_)) => {
                Err(format!("public Journal refused event: {result:?}").into())
            }
        }
    }

    fn accept(
        &mut self,
        account: u32,
        book: u64,
        stake: i64,
        full: bool,
    ) -> Result<(), Box<dyn Error>> {
        let legs = if full {
            (0..38)
                .map(|pocket| {
                    Leg::new(
                        "Straight",
                        Target::One(if pocket == 37 {
                            Atom::DoubleZero
                        } else {
                            Atom::Number(pocket)
                        }),
                        Cents(stake),
                    )
                })
                .collect()
        } else {
            vec![Leg::new("Red", Target::None, Cents(stake))]
        };
        let quote = self.service.quote(&QuoteRequest {
            game: GameId::AmericanRoulette,
            legs,
            table: TableState::Stateless,
        })?;
        self.credits.insert(book, quote.terms.credit);
        self.emit(EconomicEvent::Accepted(Box::new(Accepted {
            draw_plan: None,
            dragon_continuation: None,
            baccarat_continuation: None,
            boosted_continuation: None,
            blackjack_continuation: None,
            book: BookId(book),
            account: AccountId(account),
            table: GameId::AmericanRoulette,
            run: None,
            quote,
            multiplier: Multiplier::ONE,
            epoch: self.journal.state().clock.open_epoch,
            draw_key: DrawKey::new(format!("wallet:{account}:{book}"))?,
            margins: vec![],
        })))
    }

    fn snapshot(&mut self, accounts: &[u32]) -> Result<(), Box<dyn Error>> {
        let views = accounts
            .iter()
            .map(|account| {
                let view = self.journal.edge(AccountId(*account))?;
                Ok(
                    json!({"account": account, "earned": view.earned.0, "eligible": view.eligible.0,
                "claimable": view.claimable.0}),
                )
            })
            .collect::<Result<Vec<Value>, Box<dyn Error>>>()?;
        let state = self.journal.state();
        self.snapshots.push(json!({"epoch":state.clock.open_epoch.0,
            "index":state.clock.index.to_string(), "supply":state.supply.eligible()?.0,
            "house":state.custody.house_cash.0, "retained":state.custody.retained.0,
            "target":state.model.target()?,
            "accounts": views}));
        Ok(())
    }

    fn apply(&mut self, step: Step) -> Result<(), Box<dyn Error>> {
        let event = match step {
            Step::Fund { amount } => EconomicEvent::CapitalEvent(CapitalEvent {
                kind: CapitalKind::GenesisFloor,
                amount: Cents(amount),
                counterparty: AccountId(1_000),
            }),
            Step::Deposit { account, amount } => EconomicEvent::Deposited(Transfer {
                account: AccountId(account),
                amount: Cents(amount),
                source: TransferSource::Faucet,
            }),
            Step::Accept {
                account,
                book,
                stake,
                full,
            } => return self.accept(account, book, stake, full),
            Step::Settle { book, gross, hour } => EconomicEvent::Settled(Settled {
                book: BookId(book),
                gross: Cents(gross),
                paid_now: Cents(gross),
                queued: Cents::ZERO,
                tranche: Tranche(hour),
                earned_carry: None,
            }),
            Step::Finalize { book } => EconomicEvent::Finalized(Finalized {
                book: BookId(book),
                epoch: self.journal.state().clock.open_epoch,
                units: *self.credits.get(&book).ok_or("unknown finalized book")?,
            }),
            Step::Hour { hour } => {
                EconomicEvent::HourClosed(self.journal.state().hour_closed(Tranche(hour))?)
            }
            Step::Close => EconomicEvent::EpochClosed(self.journal.state().epoch_closed()?),
            Step::Snapshot { accounts } => return self.snapshot(&accounts),
        };
        self.emit(event)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut policy = Policy::edge1(Profile::Mainnet);
    policy.atomic_per_chip = AtomicPerChip::new(1_000_000)?;
    let mut reference = Reference {
        journal: Journal::at_atomic_scale(Genesis::of(&policy)?, 1_000_000)?,
        service: QuoteService::embedded(policy)?,
        credits: BTreeMap::new(),
        events: vec![],
        snapshots: vec![],
    };
    let steps: Vec<Step> = serde_json::from_reader(io::stdin().lock())?;
    for step in steps {
        reference.apply(step)?;
    }
    serde_json::to_writer(
        io::stdout().lock(),
        &json!({"atomic_per_chip":1_000_000,
        "snapshots":reference.snapshots,"events":reference.events}),
    )?;
    Ok(())
}
