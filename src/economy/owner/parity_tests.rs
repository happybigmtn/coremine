//! Test-only shared-log driver. No input override exists in the production owner.
use super::{Backing, BookRequest, Commitment, Economy};
use crate::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::{events::TransferSource, ledger::AccountView, ApplyOutcome, Journal},
    quote::types::{Atom, GameId, Leg, QuoteRequest, TableState, Target},
    units::{AccountId, BookId, Cents, DrawKey, Edge, Epoch, SubAtomic, Tranche},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::BTreeMap, fs, path::PathBuf};

const ORIGIN: i64 = 1_792_108_800;
const SCALE: u128 = 1_000_000_000_000_000_000;

#[derive(Clone, Debug, Deserialize, Serialize)]
struct BoundaryOverride {
    fixture: String,
    hour: Tranche,
    field: OverrideField,
    original: SubAtomic,
    injected: SubAtomic,
    tolerance: String,
    reason: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum OverrideField {
    MuSlow,
}

thread_local! {
    static OVERRIDES: RefCell<Vec<BoundaryOverride>> = const { RefCell::new(Vec::new()) };
}

#[derive(Debug, Deserialize)]
struct Scenario {
    name: String,
    checkpoint: Checkpoint,
    actions: Vec<Action>,
}

#[derive(Debug, Deserialize)]
struct Checkpoint {
    cash: i64,
    achieved: i64,
    target: i64,
    #[serde(default)]
    retained: i64,
    #[serde(default)]
    carry: i64,
    #[serde(default)]
    standby: i64,
    #[serde(default)]
    epoch: u32,
    #[serde(default)]
    holdings: Vec<(u32, i64)>,
    #[serde(default)]
    available: Vec<(u32, i64)>,
    start_hour: Option<u64>,
    fund: Option<i64>,
    treasury: Option<i64>,
    #[serde(default)]
    cost: i64,
    #[serde(default)]
    notes_exhausted: bool,
    #[serde(default)]
    notes: Vec<NoteSeed>,
    #[serde(default)]
    accumulators: Vec<(u32, SubAtomic)>,
    #[serde(default)]
    mean_seed: i64,
    posted_multiplier: Option<u16>,
    episode_onset: Option<u32>,
    #[serde(default)]
    episode_peak: i64,
}

#[derive(Debug, Deserialize)]
struct NoteSeed {
    provider: u32,
    original: i64,
    outstanding: i64,
    coupon: crate::economy::ratio::Ratio,
    principal_hours: i64,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    Tick {
        hour: u64,
    },
    Claim {
        account: u32,
        amount: i64,
    },
    Donate {
        amount: i64,
    },
    Accept {
        tag: String,
        account: u32,
        family: Family,
        stake: i64,
        draw: String,
        #[serde(default)]
        admit: bool,
    },
    Settle {
        tag: String,
        gross: i64,
    },
    Void {
        tag: String,
    },
    Deposit {
        account: u32,
        amount: i64,
        source: TransferSource,
    },
    Withdraw {
        account: u32,
        amount: i64,
    },
    Inspect {
        account: u32,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
enum Family {
    Red,
    Straight,
    Pass,
}

fn fixture(s: &Scenario) -> (Economy, ScriptedClock) {
    let clock = ScriptedClock::at(UnixTime(ORIGIN));
    let cost = s.checkpoint.cost;
    let mut economy = Economy::genesis(clock.clone())
        .unwrap()
        .with_costs(move |_| Cents(cost));
    let mut state = economy.state().clone();
    let c = &s.checkpoint;
    state.clock.open_epoch = Epoch(c.epoch);
    state.custody.house_cash = Cents(c.cash);
    state.custody.queue_fund = Cents(c.fund.unwrap_or(6_000_000));
    state.custody.treasury = Cents(c.treasury.unwrap_or(1_944_000));
    state.custody.retained = Cents(c.retained);
    state.custody.holder_carry =
        crate::economy::units::SubCents(u128::try_from(c.carry).unwrap() * SCALE);
    state.custody.distribution_credits = Cents(c.carry);
    state.custody.advances.standby = Cents(c.standby);
    state.model.achieved = Cents(c.achieved);
    state.model.buffer = crate_money(Cents(c.target));
    for &(id, units) in &c.holdings {
        let mut view = AccountView::default();
        view.holding.eligible = Edge(units);
        view.accumulator = SubAtomic(u128::try_from(units).unwrap() * SCALE);
        view.issued = Edge(units);
        state.accounts.insert(AccountId(id), view);
        state.supply.activated.0 += u128::try_from(units).unwrap() * SCALE;
    }
    for &(id, credit) in &c.accumulators {
        let view = state.accounts.get_mut(&AccountId(id)).unwrap();
        state.supply.activated.0 += credit.0 - view.accumulator.0;
        view.accumulator = credit;
    }
    for &(id, amount) in &c.available {
        state.accounts.entry(AccountId(id)).or_default().available = Cents(amount);
    }
    let next = c.start_hour.unwrap_or(u64::from(c.epoch) * 24 + 23);
    seed_history(&mut state, next, c.target, c.mean_seed);
    seed_boost(&mut state, c);
    if c.notes_exhausted {
        seed_exhausted_notes(&mut state);
    }
    seed_notes(&mut state, &c.notes);
    let owned: i64 = state.accounts.values().map(|a| a.available.0).sum();
    state.custody.external_in =
        Cents(c.cash + c.carry + state.custody.queue_fund.0 + state.custody.treasury.0 + owned);
    let mut checkpoint = serde_json::to_value(economy.journal()).unwrap();
    checkpoint["state"] = serde_json::to_value(state).unwrap();
    economy.backing = Backing::Memory(serde_json::from_value(checkpoint).unwrap());
    clock.set(UnixTime(ORIGIN + i64::try_from(next).unwrap() * 3600));
    (economy, clock)
}

fn seed_notes(state: &mut crate::economy::journal::ledger::LedgerState, seeds: &[NoteSeed]) {
    use crate::economy::{journal::recap::NoteTerms, units::NoteId};
    for (index, seed) in seeds.iter().enumerate() {
        let id = NoteId(u64::try_from(index).unwrap() + 1);
        state.recap.deposited.0 += seed.original;
        state.notes.insert(id, Cents(seed.outstanding));
        state.recap.notes.insert(
            id,
            NoteTerms {
                lender: AccountId(seed.provider),
                hour: Tranche(0),
                original: Cents(seed.original),
                principal_hours: Cents(seed.principal_hours),
                coupon: seed.coupon,
            },
        );
    }
}

fn seed_exhausted_notes(state: &mut crate::economy::journal::ledger::LedgerState) {
    use crate::economy::{journal::recap::NoteTerms, ratio::Ratio, units::NoteId};
    state.recap.deposited = Cents(10_000_000);
    state.notes.insert(NoteId(1), Cents::ZERO);
    state.recap.notes.insert(
        NoteId(1),
        NoteTerms {
            lender: super::OPERATOR,
            hour: Tranche(0),
            original: Cents(10_000_000),
            principal_hours: Cents::ZERO,
            coupon: Ratio::ZERO,
        },
    );
}

fn seed_boost(state: &mut crate::economy::journal::ledger::LedgerState, c: &Checkpoint) {
    use crate::economy::{
        journal::boost::{Episode, EpisodePhase},
        units::Multiplier,
    };
    if let Some(multiplier) = c.posted_multiplier {
        state.clock.posted_multiplier = Multiplier(multiplier);
    }
    if let Some(onset) = c.episode_onset {
        state.boost.episode = Some(Episode {
            onset: Epoch(onset),
            stall_hours: Some(0),
            peak_deficit: Cents(c.episode_peak),
            allocated: SubAtomic::ZERO,
            phase: EpisodePhase::Underwater,
        });
    }
}

fn seed_history(
    state: &mut crate::economy::journal::ledger::LedgerState,
    next: u64,
    target: i64,
    mean: i64,
) {
    if next == 0 {
        return;
    }
    let hour = next - 1;
    let mut inputs = serde_json::to_value(&state.inputs).unwrap();
    inputs["hours"] = json!(next);
    let mut p7 = i128::try_from(SCALE).unwrap();
    let mut p90 = p7;
    for _ in 0..next {
        p7 = p7 * edge_math::D_168.raw() / i128::try_from(SCALE).unwrap();
        p90 = p90 * edge_math::D_2160.raw() / i128::try_from(SCALE).unwrap();
    }
    inputs["power_168"] = json!(p7);
    inputs["power_2160"] = json!(p90);
    for field in ["e7", "e90", "p"] {
        inputs[field] = json!(i128::from(mean) * i128::try_from(SCALE).unwrap());
    }
    inputs["smoothing"]["stars"] = json!([[hour, target]]);
    state.inputs = serde_json::from_value(inputs).unwrap();
    state.clock.last_hour = Some(state.hour_closed(Tranche(hour)).unwrap());
}

fn request(family: Family, stake: i64) -> QuoteRequest {
    let (game, name, target, table) = match family {
        Family::Red => (
            GameId::AmericanRoulette,
            "Red",
            Target::None,
            TableState::Stateless,
        ),
        Family::Straight => (
            GameId::AmericanRoulette,
            "Straight",
            Target::One(Atom::Number(17)),
            TableState::Stateless,
        ),
        Family::Pass => (
            GameId::Craps,
            "Pass",
            Target::None,
            TableState::Craps { point: None },
        ),
    };
    QuoteRequest {
        game,
        legs: vec![Leg::new(name, target, Cents(stake))],
        table,
    }
}

fn accept(
    e: &mut Economy,
    account: u32,
    family: Family,
    stake: i64,
    draw: &str,
    admit: bool,
) -> Commitment {
    let request = request(family, stake);
    let quote = e.quotes().quote(&request).unwrap();
    let book = BookRequest {
        account: AccountId(account),
        request,
        quote,
        draw_key: DrawKey::new(draw).unwrap(),
        run: None,
    };
    if admit {
        e.commit(book).unwrap()
    } else {
        e.commit_forced(book).unwrap()
    }
}

fn act(
    e: &mut Economy,
    clock: &ScriptedClock,
    books: &mut BTreeMap<String, BookId>,
    action: &Action,
) {
    match action {
        Action::Tick { hour } => {
            clock.set(UnixTime(ORIGIN + i64::try_from(*hour).unwrap() * 3600));
            e.tick().unwrap();
        }
        Action::Claim { account, amount } => e.claim(AccountId(*account), Cents(*amount)).unwrap(),
        Action::Donate { amount } => e.donate(Cents(*amount)).unwrap(),
        Action::Accept {
            tag,
            account,
            family,
            stake,
            draw,
            admit,
        } => record_book(
            books,
            tag,
            accept(e, *account, *family, *stake, draw, *admit),
        ),
        Action::Settle { tag, gross } => {
            e.settle(books[tag], Cents(*gross)).unwrap();
        }
        Action::Void { tag } => {
            e.void(books[tag]).unwrap();
        }
        Action::Deposit {
            account,
            amount,
            source,
        } => e
            .deposit(AccountId(*account), Cents(*amount), *source)
            .unwrap(),
        Action::Withdraw { account, amount } => e
            .withdraw(
                AccountId(*account),
                Cents(*amount),
                TransferSource::External,
            )
            .unwrap(),
        Action::Inspect { account } => inspect(e, *account),
    }
}

fn inspect(e: &Economy, account: u32) {
    let before = e.state().clone();
    let _view = e.queue_view(AccountId(account)).unwrap();
    let _edge = e.edge(AccountId(account)).unwrap();
    // W4 is disabled in EDGE-1. Query the real read API without inventing a
    // successful conversion command; the shared fixture labels this adaptation.
    assert!(!include_str!("mod.rs").contains("pub fn convert_claim"));
    assert_eq!(e.state(), &before);
}

fn record_book(books: &mut BTreeMap<String, BookId>, tag: &str, commitment: Commitment) {
    match commitment {
        Commitment::Accepted(id) => {
            assert!(books.insert(tag.to_owned(), id).is_none());
        }
        Commitment::Refused(_) => {}
    }
}

fn pull_claims(e: &mut Economy) {
    let mut pending = Vec::new();
    for (&id, view) in &e.state().accounts {
        for &hour in view.queued.keys() {
            if hour.0 < e.state().clock.last_hour.map_or(0, |h| h.hour.0 + 1) {
                pending.push((id, hour));
            }
        }
    }
    for (id, hour) in pending {
        e.pull(id, hour).unwrap();
    }
}

fn verdict(events: &[crate::economy::journal::events::Envelope]) -> Value {
    use crate::economy::journal::events::EconomicEvent;
    for envelope in events {
        if let EconomicEvent::Accepted(_) = &envelope.event {
            return json!("accepted");
        }
        if let EconomicEvent::Refused(e) = &envelope.event {
            return serde_json::to_value(e.reason).unwrap();
        }
    }
    Value::Null
}

fn snapshot(e: &Economy) -> Value {
    let s = e.state();
    json!({
        "cash": s.custody.house_cash, "retained": s.custody.retained,
        "treasury": s.custody.treasury, "fund": s.custody.queue_fund,
        "achieved": s.model.achieved, "anchor": s.model.anchor,
        "distribution": s.custody.distribution_credits,
        "carry": s.custody.holder_carry, "index": s.clock.index,
        "standby": s.custody.advances.standby,
        "fund_advance": s.custody.advances.fund,
        "treasury_advance": s.custody.advances.treasury,
        "operator_subsidy": s.treasury.subsidies,
        "supply": s.supply.eligible().unwrap(),
        "notes": s.notes.values().map(|n| n.0).sum::<i64>(),
        "note_terms": note_terms(s),
        "queue": s.queue_debt().unwrap(),
        "queue_pool": s.tranches.values().map(|t| t.paid.0 - t.claimed.0).sum::<i64>(),
        "tranches": tranche_views(s),
        "accounts": s.accounts.iter().filter(|(id,_)| id.0 > 1).map(|(id,a)|
            (id.0.to_string(), account_view(s, a)))
            .collect::<serde_json::Map<String,Value>>()
    })
}

fn account_view(s: &crate::economy::journal::ledger::LedgerState, a: &AccountView) -> Value {
    let mut a = a.clone();
    s.settle_account(&mut a).unwrap();
    json!({"available":a.available,"claimable":a.holding.claimable().unwrap(),"locked":a.locked,
        "earned":a.issued,"eligible":a.holding.eligible,"credit":a.accumulator,
        "accrual":a.holding.accrued.0 - u128::try_from(a.holding.claimed.0).unwrap() * SCALE})
}

fn note_terms(s: &crate::economy::journal::ledger::LedgerState) -> Vec<Value> {
    s.recap
        .notes
        .iter()
        .filter(|(id, n)| s.notes[id].0 > 0 || n.coupon.is_positive())
        .map(|(id, n)| {
            json!({"provider":n.lender,"original":n.original,"outstanding":s.notes[id],
            "principal_hours":n.principal_hours,"coupon":n.coupon})
        })
        .collect()
}

fn tranche_views(s: &crate::economy::journal::ledger::LedgerState) -> Value {
    let entries = s
        .tranches
        .iter()
        .filter(|(_, t)| t.claimed < t.owed)
        .map(|(hour, t)| {
            let accounts = s
                .accounts
                .iter()
                .filter_map(|(id, a)| {
                    a.queued
                        .get(hour)
                        .map(|entry| (id.0.to_string(), json!(entry)))
                })
                .collect::<serde_json::Map<String, Value>>();
            (
                hour.0.to_string(),
                json!({"owed":t.owed,"paid":t.paid,"claimed":t.claimed,
            "sealed":s.is_sealed(*hour),"entries":accounts}),
            )
        })
        .collect::<serde_json::Map<String, Value>>();
    json!(entries)
}

#[test]
fn export_shared_logs() {
    let Ok(root) = std::env::var("EDGE_PARITY_ROOT") else {
        return;
    };
    let root = PathBuf::from(root);
    let plan: Vec<Scenario> =
        serde_json::from_slice(&fs::read(root.join("scenarios.json")).unwrap()).unwrap();
    let mut lines = Vec::new();
    let overrides = load_overrides();
    for scenario in plan {
        eprintln!("parity fixture {}", scenario.name);
        OVERRIDES.with(|active| {
            *active.borrow_mut() = overrides
                .iter()
                .filter(|patch| patch.fixture == scenario.name)
                .cloned()
                .collect();
        });
        let (mut economy, clock) = fixture(&scenario);
        let mut replay: Journal = economy.journal().clone();
        let mut start = economy.log().len();
        let mut books = BTreeMap::new();
        let initial_external = (
            economy.state().custody.external_in.0,
            economy.state().custody.external_out.0,
        );
        for (step, action) in scenario.actions.iter().enumerate() {
            let before = snapshot(&economy);
            act(&mut economy, &clock, &mut books, action);
            pull_claims(&mut economy);
            let events = &economy.log()[start..];
            replay = replay_events(replay, events);
            assert_eq!(replay.state(), economy.state());
            let decision = verdict(events);
            check_refused(&before, &economy, &decision);
            lines.push(
                serde_json::to_string(&json!({"fixture":scenario.name,"step":step,
                "action":action,"events":events,"ledger":snapshot(&economy),"verdict":decision,
                "external_delta":[economy.state().custody.external_in.0-initial_external.0,
                    economy.state().custody.external_out.0-initial_external.1],
                "consumed_overrides":consumed(events),"state":{"model":economy.state().model}}))
                .unwrap(),
            );
            start = economy.log().len();
        }
    }
    fs::write(root.join("rust.jsonl"), lines.join("\n") + "\n").unwrap();
}

fn replay_events(
    mut journal: Journal,
    events: &[crate::economy::journal::events::Envelope],
) -> Journal {
    for event in events {
        assert!(matches!(
            journal.apply(event.clone()),
            ApplyOutcome::Applied { .. }
        ));
        if let crate::economy::journal::events::EconomicEvent::HourClosed(closed) = event.event {
            journal = patched_journal(journal, closed.hour);
        }
    }
    journal
}

fn check_refused(before: &Value, economy: &Economy, decision: &Value) {
    if decision.is_string() && decision != &json!("accepted") {
        assert_eq!(before, &snapshot(economy));
    }
}

fn load_overrides() -> Vec<BoundaryOverride> {
    std::env::var("EDGE_PARITY_OVERRIDES").map_or_else(
        |_| Vec::new(),
        |path| serde_json::from_slice(&fs::read(path).unwrap()).unwrap(),
    )
}

fn at_hour(hour: Tranche) -> Vec<BoundaryOverride> {
    OVERRIDES.with(|active| {
        active
            .borrow()
            .iter()
            .filter(|patch| patch.hour == hour)
            .cloned()
            .collect()
    })
}

fn patched_journal(journal: Journal, hour: Tranche) -> Journal {
    let patches = at_hour(hour);
    if patches.is_empty() {
        return journal;
    }
    let mut checkpoint = serde_json::to_value(journal).unwrap();
    for patch in patches {
        let field = match patch.field {
            OverrideField::MuSlow => "mu_slow",
        };
        assert_eq!(checkpoint["state"]["model"][field], json!(patch.original));
        checkpoint["state"]["model"][field] = json!(patch.injected);
    }
    serde_json::from_value(checkpoint).unwrap()
}

fn consumed(events: &[crate::economy::journal::events::Envelope]) -> Vec<BoundaryOverride> {
    let mut patches = Vec::new();
    for event in events {
        if let crate::economy::journal::events::EconomicEvent::HourClosed(closed) = event.event {
            patches.extend(at_hour(closed.hour));
        }
    }
    patches
}

/// Only this cfg(test) module can consume the independent oracle schedule. Native
/// `HourClosed` events are retained; rows explicitly disclose the inputs close consumes.
pub(super) fn after_hour(economy: &mut Economy, hour: Tranche) {
    if !at_hour(hour).is_empty() {
        economy.backing = Backing::Memory(patched_journal(economy.journal().clone(), hour));
    }
}

fn crate_money(value: Cents) -> crate::economy::wide::ModelMoney {
    crate::economy::wide::ModelMoney::try_from(value).expect("nonnegative model fixture")
}
