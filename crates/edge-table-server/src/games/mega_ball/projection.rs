//! Gilt Ball's projection (MB-12; spec stories 59–60; grill Q14, Q142–Q146, F35). The economy
//! decides what projects and the Table Server's `project` serves it unchanged: one card is an
//! independent draw (`run_projection::method_slot`, `IndependentDraws`); several cards share
//! one draw and its round cap, so the economy reserves their method (EXACT MOMENTS, CM-62) and
//! refuses `projection_method_reserved`. This module adds no rule. It holds Gilt Ball's own
//! words for that refusal (the economy's message prints the game's code name, Q14) and the
//! one-card book at the table's price that the table offers instead, as a different book.
//!
//! The texts and the one-card book's form are the browser package's JSON
//! (`web/src/games/mega-ball/projection/`), so the table and the browser say the same thing.
use craps_terminal::{
    economy::{quote::types::QuoteRequest, run_projection::ProjectionError},
    mega_ball::economy,
};
use serde::Deserialize;
use std::sync::LazyLock;

/// Gilt Ball's projection texts; `{price}` and `{count}` are filled in.
#[derive(Debug, Deserialize)]
struct Texts {
    reserved: String,
    alternative: String,
    different: String,
}

static TEXTS: LazyLock<Texts> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../../web/src/games/mega-ball/projection/texts.json"
    ))
    .unwrap_or_else(|e| unreachable!("projection texts: {e}"))
});

/// The browser package's one-card book (stake 0), checked against [`one_card`] by the tests.
pub const ONE_CARD_BOOK: &str =
    include_str!("../../../../../web/src/games/mega-ball/projection/one-card-book.json");

/// The rule the economy's refusal of a reserved method carries.
#[must_use]
pub fn reserved_rule() -> &'static str {
    ProjectionError::MethodReserved {
        game: craps_terminal::economy::quote::types::GameId::MegaBall,
        method: craps_terminal::economy::run_projection::MethodKind::ExactMoments,
    }
    .refusal_reason()
}

/// Gilt Ball's reason for a `project` refusal carrying `rule`, where it has its own; `None`
/// where the server's words stand.
#[must_use]
pub fn reason(rule: &str) -> Option<String> {
    (rule == reserved_rule()).then(|| TEXTS.reserved.clone())
}

/// A price in cents as the table prints it: `20` is `0.20`.
fn price_text(price: i64) -> String {
    format!("{}.{:02}", price / 100, price % 100)
}

/// The one-card book at `price`: the economy's own purchase of one card.
#[must_use]
pub fn one_card(price: i64) -> QuoteRequest {
    economy::request(1, price)
}

/// The alternative's action: "Project one card at 0.20".
#[must_use]
pub fn alternative_action(price: i64) -> String {
    TEXTS.alternative.replace("{price}", &price_text(price))
}

/// The alternative projection's label, naming it a different book than the `cards` held.
#[must_use]
pub fn different_book(price: i64, cards: usize) -> String {
    TEXTS
        .different
        .replace("{price}", &price_text(price))
        .replace("{count}", &cards.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn the_package_one_card_book_is_the_economys_purchase_of_one_card() {
        let mut template: Value =
            serde_json::from_str(ONE_CARD_BOOK).unwrap_or_else(|e| unreachable!("{e}"));
        template["legs"][0]["stake"] = json!(20);
        assert_eq!(json!(one_card(20)), template);
    }

    #[test]
    fn the_alternative_is_worded_at_the_tables_price_as_a_different_book() {
        assert_eq!(alternative_action(20), "Project one card at 0.20");
        assert_eq!(
            different_book(20, 10),
            "A different book: one card at 0.20, not your 10 cards"
        );
        assert_eq!(reason("projection_busy"), None);
    }
}
