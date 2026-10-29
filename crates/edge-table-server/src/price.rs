//! A table's price as the lobby prints it (S23; brand guide §7, "The math on the table"): the
//! house edge most of the table's bets carry, on the tile's price tag, and the quote line's
//! terms naming each bet whose edge differs (`house edge on every bet but one · the
//! five-number bet 7.89%`).
//!
//! The figures are read from the economy's exact law rows (`quote::registry`), never typed:
//! a game lists its bets with the law row each is quoted from, and the price follows any
//! change to those rows. The browser holds no price; it prints these strings.
use craps_terminal::economy::{
    quote::registry::{Registry, RegistryError},
    ratio::Ratio,
};
use serde::Serialize;
use std::sync::OnceLock;

/// The price a lobby tile prints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TablePrice {
    /// The edge most of the table's bets carry, in percent to two places, floored as the
    /// quote UI prints a rate (`5.26%`). The price tag shows this.
    pub edge: String,
    /// The rest of the quote line after the edge: `house edge on every bet`, or with each
    /// exception (`house edge on every bet but one · the five-number bet 7.89%`).
    pub terms: String,
}

/// Why a table's price cannot be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PriceError {
    /// The game listed no bets.
    NoBets,
    /// The economy's registry did not load.
    Registry(String),
    /// A bet names a law row the registry does not have.
    UnknownRow(String),
    /// A bet's law row states no edge (an unpriced row).
    Unpriced(String),
}

/// One bet of a table and the law row it is quoted from.
#[derive(Clone, Copy, Debug)]
pub struct PricedBet<'a> {
    /// The bet's plain name, as the quote line prints an exception (`five-number`).
    pub name: &'a str,
    /// The law row's ID in the economy's registry (`american-roulette.five`).
    pub row: &'a str,
}

fn registry() -> Result<&'static Registry, PriceError> {
    static REGISTRY: OnceLock<Result<Registry, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| Registry::embedded().map_err(|e: RegistryError| e.to_string()))
        .as_ref()
        .map_err(|e| PriceError::Registry(e.clone()))
}

/// `rate` in percent to two places, floored (`1/19` is `5.26%`).
fn percent(rate: Ratio) -> Option<String> {
    let hundred = rate.checked_mul(Ratio::integer(100)).ok()?;
    let negative = hundred.numer() < 0;
    let magnitude = if negative {
        hundred.checked_neg().ok()?
    } else {
        hundred
    };
    let (raw, _) = magnitude.floor_shifted(2).ok()?;
    let sign = if negative { "-" } else { "" };
    Some(format!("{sign}{}.{:02}%", raw / 100, raw % 100))
}

fn count(n: usize) -> String {
    const WORDS: [&str; 9] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    n.checked_sub(1)
        .and_then(|i| WORDS.get(i))
        .map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

impl TablePrice {
    /// The price of a table whose bets are `bets`, from the embedded registry.
    ///
    /// # Errors
    /// See [`PriceError`].
    pub fn of(bets: &[PricedBet<'_>]) -> Result<Self, PriceError> {
        Self::from_registry(registry()?, bets)
    }

    /// The price of a table whose bets are `bets`, from `registry`. The headline edge is the
    /// one most bets carry (on a tie, the higher); every other bet is an exception, in the
    /// order listed.
    ///
    /// # Errors
    /// See [`PriceError`].
    pub fn from_registry(registry: &Registry, bets: &[PricedBet<'_>]) -> Result<Self, PriceError> {
        let mut edges = Vec::with_capacity(bets.len());
        for bet in bets {
            let row = registry
                .row(bet.row)
                .ok_or_else(|| PriceError::UnknownRow(bet.row.into()))?;
            let edge = row
                .edge
                .ok_or_else(|| PriceError::Unpriced(bet.row.into()))?;
            edges.push((bet.name, edge));
        }
        let headline = edges
            .iter()
            .map(|(_, edge)| *edge)
            .max_by_key(|edge| (edges.iter().filter(|(_, e)| e == edge).count(), *edge))
            .ok_or(PriceError::NoBets)?;
        let show = |rate| percent(rate).ok_or_else(|| PriceError::Unpriced(format!("{rate}")));
        let exceptions = edges
            .iter()
            .filter(|(_, edge)| *edge != headline)
            .map(|(name, edge)| Ok(format!(" · the {name} bet {}", show(*edge)?)))
            .collect::<Result<Vec<_>, PriceError>>()?;
        let terms = if exceptions.is_empty() {
            "house edge on every bet".to_owned()
        } else {
            format!(
                "house edge on every bet but {}{}",
                count(exceptions.len()),
                exceptions.concat()
            )
        };
        Ok(Self {
            edge: show(headline)?,
            terms,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // `TablePrice::of` over real law rows is tested in `tests/lobby.rs`, the registry's own
    // test, since those rows name games (the slot boundary).
    #[test]
    fn percent_floors_to_two_places() {
        let p = |n, d| Ratio::new(n, d).ok().and_then(percent);
        assert_eq!(p(1, 19).as_deref(), Some("5.26%"));
        assert_eq!(p(3, 38).as_deref(), Some("7.89%"));
        assert_eq!(p(1, 37).as_deref(), Some("2.70%"));
        assert_eq!(p(0, 1).as_deref(), Some("0.00%"));
        assert_eq!(p(-54, 1369).as_deref(), Some("-3.94%"));
    }
}
