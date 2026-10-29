//! The type barrier between analytics and pricing (ECONOMY §3.1, ADR 0005).
use serde::{Serialize, Serializer};
use std::{cmp::Ordering, fmt};

/// A figure of a Run Projection: readable, comparable, printable and serialized exactly as
/// the value it wraps, but never usable where a price, a cost or a limit is expected.
///
/// There is deliberately no way to take the inner value back out: no `From`, `Into`,
/// `Deref`, `AsRef` or accessor. So a projection can never become a Run quote, and none
/// of its figures can stand in a [`RunQuote`](crate::economy::run_pricing::RunQuote)'s
/// cost, stake or liability. Committed Runs are priced only by `run_pricing`.
///
/// The projection's figures compare with plain values, so callers can check or bracket
/// them:
///
/// ```
/// use craps_terminal::economy::{
///     quote::{policy::{Policy, Profile}, types::{GameId, Leg, QuoteRequest, TableState, Target}, QuoteService},
///     ratio::Ratio,
///     run_projection::{project, ProjectionBudget, ProjectionRequest},
///     units::Cents,
/// };
/// let service = QuoteService::embedded(Policy::edge1(Profile::Testnet)).unwrap();
/// let request = ProjectionRequest {
///     book: QuoteRequest {
///         game: GameId::AmericanRoulette,
///         legs: vec![Leg::new("Red", Target::None, Cents(100))],
///         table: TableState::Stateless,
///     },
///     runs: 10,
/// };
/// let projection = project(&service, &request, ProjectionBudget::STANDARD).unwrap();
/// assert!(projection.mean < Ratio::ZERO);
/// assert_eq!(projection.expected_cost, Ratio::new(1_000, 19).unwrap());
/// ```
///
/// The scaffolding of the compile-fail examples below compiles (stable rustdoc does not
/// check their error codes, so this twin shows each fails only at the forbidden line):
///
/// ```
/// use craps_terminal::economy::{ratio::Ratio, run_pricing::RunQuote, run_projection::RunProjection};
/// fn price(projection: RunProjection, quote: RunQuote) -> RunQuote {
///     drop(projection);
///     quote
/// }
/// fn cost(projection: &RunProjection) -> bool {
///     projection.expected_cost > Ratio::ZERO
/// }
/// ```
///
/// A projection cannot be converted into a Run quote:
///
/// ```compile_fail,E0277
/// use craps_terminal::economy::{run_pricing::RunQuote, run_projection::RunProjection};
/// fn price(projection: RunProjection) -> RunQuote {
///     projection.into()
/// }
/// ```
///
/// nor can one of its figures be used as a Run quote's cost:
///
/// ```compile_fail,E0308
/// use craps_terminal::economy::{ratio::Ratio, run_projection::RunProjection};
/// fn cost(projection: &RunProjection) -> Ratio {
///     projection.expected_cost
/// }
/// ```
///
/// or unwrapped into one:
///
/// ```compile_fail,E0277
/// use craps_terminal::economy::{ratio::Ratio, run_projection::RunProjection};
/// fn cost(projection: &RunProjection) -> Ratio {
///     Ratio::from(projection.expected_cost)
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Analytic<T>(T);

impl<T> Analytic<T> {
    pub(super) const fn new(value: T) -> Self {
        Self(value)
    }
}

impl<T: PartialEq> PartialEq<T> for Analytic<T> {
    fn eq(&self, other: &T) -> bool {
        self.0 == *other
    }
}

impl<T: PartialOrd> PartialOrd<T> for Analytic<T> {
    fn partial_cmp(&self, other: &T) -> Option<Ordering> {
        self.0.partial_cmp(other)
    }
}

impl<T: fmt::Debug> fmt::Debug for Analytic<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Analytic({:?})", self.0)
    }
}

impl<T: fmt::Display> fmt::Display for Analytic<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl<T: Serialize> Serialize for Analytic<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}
