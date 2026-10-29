//! The tournament ledger (spec "The tournament ledger"): one throwaway development ledger per
//! tournament, sized by a development-only house donation so the economy's capacity rules
//! never bind inside the tournament's caps, on its own economic clock, with a reserved house
//! identity on the genesis account and the entrants seated in registration order. Also the
//! risk measure (spec "Measuring risk"), which reads the ledger's own quote service.
use super::score;
use crate::{
    backend::{local::LocalLedger, BackendError, IdentityId},
    game::GameRegistry,
    protocol::Refusal,
};
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime, EPOCH_SECONDS},
    quote::{
        types::{Moments, QuoteRequest},
        validate::ValidateBook,
    },
    ratio::Ratio,
    units::Cents,
};

/// The pace gap: the next round opens this long after the last reveal (F33).
pub const PACE_GAP_MS: u64 = 1_500;

/// Genesis is this many seconds before the day boundary D (Q124).
pub const GENESIS_BEFORE_D: i64 = 120;
/// The clock moves to D + this to run the first daily close.
pub const CLOSE_AFTER_D: i64 = 30;
/// T0 maps to D + this on the economic clock.
pub const T0_AFTER_D: i64 = 60;

/// The reserved house identity that takes the genesis player account and never plays (F45).
pub const HOUSE: IdentityId = IdentityId(u32::MAX);

/// What sizing needs to know of a game in tournaments: its shortest Turbo
/// commit-to-last-reveal interval `r_g` (its stated reveal floor), the most books one commit
/// makes (`k_g`), and the target whose book carries the most max profit per unit of risk.
#[derive(Clone, Copy, Debug)]
pub struct GameSizing {
    pub game: &'static str,
    pub turbo_floor_ms: u64,
    pub books_per_commit: u64,
    pub widest: &'static str,
}

/// The games in tournaments and their sizing facts. American Roulette's Turbo Result window
/// opens at 7.3 s (`american_roulette/module.rs` `TURBO_RESULT_MS`); its widest target is a
/// straight.
pub const SIZING: [GameSizing; 1] = [GameSizing {
    game: "american-roulette",
    turbo_floor_ms: 7_300,
    books_per_commit: 1,
    widest: "straight-0",
}];

/// The sizing of one tournament ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sizing {
    /// K at genesis.
    pub k: i64,
    /// `K_T` = max(K, ⌈12.5 · N · `max_g(B_g` · `k_g` · `M_g`)⌉).
    pub k_t: i64,
    /// `K_T` − K, donated before D.
    pub donation: i64,
    /// B: the most commits one entrant can make in the window under the pace gate.
    pub commits: u64,
    /// M: the largest max profit of a book the gate admits.
    pub max_profit: i64,
}

/// `B_g` = ⌈window / (`r_g` + pace gap)⌉.
#[must_use]
pub fn commits(duration_ms: u64, turbo_floor_ms: u64) -> u64 {
    duration_ms.div_ceil(turbo_floor_ms + PACE_GAP_MS)
}

/// `K_T` = max(K, ⌈12.5 · N · B · k · M⌉) (12.5 = 1.25 headroom × A2's 10%).
#[must_use]
pub fn k_t(k: i64, entrants: usize, per_entrant: i128) -> i64 {
    let need = (25 * entrants as i128 * per_entrant + 1) / 2;
    k.max(i64::try_from(need).unwrap_or(i64::MAX))
}

/// A book's risk, ⌈SD⌉ in atomic points: from the quote's exact moments (or their certified
/// bound); without moments, the sum of its legs' risks each quoted alone (Minkowski); a
/// single leg without moments by the two-point bound.
///
/// # Errors
/// The book (or a leg) cannot be priced.
pub fn risk(
    ledger: &LocalLedger,
    book: &QuoteRequest,
    rules: &dyn ValidateBook,
) -> Result<i64, BackendError> {
    let quote = ledger.quote_terms(book, rules)?;
    let terms = &quote.terms;
    if let Moments::Exact { variance, .. } = &terms.moments {
        return Ok(score::risk(variance.value()));
    }
    if book.legs.len() > 1 {
        return book.legs.iter().try_fold(0_i64, |sum, leg| {
            let alone = QuoteRequest {
                legs: vec![leg.clone()],
                ..book.clone()
            };
            Ok(sum.saturating_add(risk(ledger, &alone, rules)?))
        });
    }
    let cost = terms
        .pricing
        .cost()
        .ok_or_else(|| BackendError("an unpriced book has no risk".into()))?;
    let outlay = terms.stake.0 + terms.fees.0 + terms.max_contingent_stake.0;
    score::two_point(terms.max_profit.0, outlay, cost)
        .map(score::risk)
        .map_err(BackendError)
}

/// Table rules that admit any book shape: sizing measures the economy's law at stakes off the
/// felt's step, which only the table's own rules would refuse.
struct AnyStake;

impl ValidateBook for AnyStake {
    fn validate_book(
        &self,
        _request: &QuoteRequest,
    ) -> Result<(), craps_terminal::economy::quote::validate::InvalidBook> {
        Ok(())
    }
}

/// The largest stake, a multiple of `quantum` up to `ceiling`, at which the one-leg `book`
/// has risk at most `room` (and the table's rules accept it), and that stake's quote's max
/// profit; (0, 0) when none fits. Risk grows with the stake, so the search is a bisection.
#[must_use]
pub fn largest_stake(
    ledger: &LocalLedger,
    book: &QuoteRequest,
    rules: &dyn ValidateBook,
    room: i64,
    quantum: i64,
    ceiling: i64,
) -> (i64, i64) {
    let quantum = quantum.max(1);
    let at = |units: i64| -> Option<i64> {
        let mut one = book.clone();
        if let Some(leg) = one.legs.first_mut() {
            leg.stake = Cents(units * quantum);
        }
        (risk(ledger, &one, rules).ok()? <= room)
            .then(|| ledger.quote_terms(&one, rules).ok())
            .flatten()
            .map(|quote| quote.terms.max_profit.0)
    };
    let (mut low, mut high) = (0_i64, ceiling / quantum);
    while low < high {
        let mid = low + (high - low + 1) / 2;
        if at(mid).is_some() {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    (
        low * quantum,
        if low > 0 { at(low).unwrap_or(0) } else { 0 },
    )
}

/// A sized ledger with its seats, ready for T0.
pub struct Built {
    pub ledger: LocalLedger,
    pub clock: ScriptedClock,
    /// The day boundary D on the economic clock (Unix seconds).
    pub day: i64,
    pub sizing: Sizing,
    /// Each entrant's seat, in registration order, counting in points.
    pub seats: Vec<LocalLedger>,
}

/// Creates the tournament ledger at the scheduled start `slot_ms` for `entrants` (in
/// registration order): genesis 120 s before the next day boundary D after the slot, the
/// donation `K_T` − K, the house identity on the genesis account, each entrant on an account
/// opened with the opening deposit, then the first daily close at D + 30 s and the clock at
/// D + 60 s, where T0 maps.
///
/// # Errors
/// The economy refused a step, or a seat does not start at `s0`.
pub fn build(
    seed: [u8; 32],
    slot_ms: u64,
    entrants: &[IdentityId],
    games: &[String],
    sigma_max: i64,
    duration_ms: u64,
    s0: i64,
) -> Result<Built, BackendError> {
    let slot_s = i64::try_from(slot_ms / 1_000).unwrap_or(0);
    let day = (slot_s.div_euclid(EPOCH_SECONDS) + 1) * EPOCH_SECONDS;
    let clock = ScriptedClock::at(UnixTime(day - GENESIS_BEFORE_D));
    let mut ledger = LocalLedger::development(clock.clone(), seed)?;
    let k = ledger.house_capacity()?;
    let registry = GameRegistry::standard();
    let mut per_entrant: i128 = 0;
    let mut largest_m = 0;
    let mut largest_b = 0;
    for sizing in SIZING.iter().filter(|s| games.iter().any(|g| g == s.game)) {
        let table = registry
            .open(sizing.game)
            .map_err(|refusal| BackendError(refusal.reason))?;
        let sample = table
            .target_quote(sizing.widest)
            .map_err(|refusal| BackendError(refusal.reason))?
            .alone;
        let (_, m) = largest_stake(&ledger, &sample, &AnyStake, sigma_max, 1, 10 * s0);
        let b = commits(duration_ms, sizing.turbo_floor_ms);
        per_entrant =
            per_entrant.max(i128::from(b) * i128::from(sizing.books_per_commit) * i128::from(m));
        largest_m = largest_m.max(m);
        largest_b = largest_b.max(b);
    }
    let k_t = k_t(k, entrants.len(), per_entrant);
    let donation = k_t - k;
    if donation > 0 {
        ledger = ledger.with_house_donation(Cents(donation))?;
    }
    // The genesis player account goes to the house identity, which never plays.
    drop(ledger.seat_for(HOUSE)?);
    let seats = entrants
        .iter()
        .map(|identity| ledger.seat_for(*identity).map(LocalLedger::for_tournament))
        .collect::<Result<Vec<_>, _>>()?;
    clock.set(UnixTime(day + CLOSE_AFTER_D));
    ledger.catch_up()?;
    clock.set(UnixTime(day + T0_AFTER_D));
    ledger.catch_up()?;
    for (seat, identity) in seats.iter().zip(entrants) {
        let spendable = seat.spendable(*identity)?;
        if spendable != s0 {
            return Err(BackendError(format!(
                "seat {} starts at {spendable}, not {s0}",
                identity.0
            )));
        }
    }
    Ok(Built {
        ledger,
        clock,
        day,
        sizing: Sizing {
            k,
            k_t,
            donation,
            commits: largest_b,
            max_profit: largest_m,
        },
        seats,
    })
}

/// A refusal value for an economy error answering an entrant's command (F22: never a fault).
#[must_use]
pub fn refusal(error: &BackendError) -> Refusal {
    Refusal::new("backend_error", error.to_string(), None)
}

/// The exact ratio `text` (`n/d`), if it is one.
#[must_use]
pub fn ratio(text: &str) -> Option<Ratio> {
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn american_roulette_sizes_as_the_spec_states() {
        assert_eq!(commits(600_000, 7_300), 69);
        assert_eq!(k_t(32_900_000, 48, 69 * 60_725), 2_514_015_000);
        assert_eq!(k_t(32_900_000, 5, 69 * 60_725), 261_876_563);
        assert_eq!(k_t(32_900_000, 0, 0), 32_900_000);
    }

    #[test]
    fn a_tournament_ledger_seats_every_entrant_at_s0_after_the_house() {
        let built = build(
            [9; 32],
            1_792_678_500_000,
            &[IdentityId(2), IdentityId(1), IdentityId(3)],
            &["american-roulette".to_owned()],
            10_000,
            600_000,
            100_000,
        )
        .unwrap_or_else(|e| unreachable!("{e}"));
        assert_eq!(built.sizing.k, 32_900_000);
        assert_eq!(
            built.sizing.max_profit, 60_725,
            "a straight of 17.35 at the cap"
        );
        assert_eq!(built.sizing.commits, 69);
        assert_eq!(built.sizing.k_t, k_t(32_900_000, 3, 69 * 60_725));
        assert_eq!(built.seats.len(), 3);
        assert_eq!(built.day % EPOCH_SECONDS, 0);
        // The genesis player account went to the house identity: identity 1, seated second,
        // plays an account of its own (F45).
        let genesis = built.ledger.account_of(crate::backend::local::DEVELOPMENT);
        assert!(genesis.is_some());
        let mut accounts = Vec::new();
        for (seat, id) in built.seats.iter().zip([2, 1, 3]) {
            assert_eq!(seat.spendable(IdentityId(id)).ok(), Some(100_000));
            let account = seat.account_of(IdentityId(id));
            assert!(
                account.is_some() && account != genesis,
                "{id} on the genesis account"
            );
            accounts.push(account);
        }
        accounts.dedup();
        assert_eq!(accounts.len(), 3, "one account per entrant");
    }
}
