//! The table's refusals (Baccarat grill Q12, Q27, Q31, Q76, Q77): one code for each of the
//! rule crate's messages, in EDGE's words. The crate's own text ("demo balance", "Super 6")
//! never reaches a player; an unmapped message fails the property test, not the player.
use crate::protocol::Refusal;
use craps_terminal::baccarat::rules::Bet;

/// The refusal code of each crate message (Q76).
const CODES: [(&str, &str); 18] = [
    ("Insufficient demo balance", "insufficient_balance"),
    ("Super 6 requires No Commission", "mode_required"),
    ("Place a main wager first", "main_first"),
    (
        "Side wager has no remaining main-wager allowance",
        "side_allowance",
    ),
    (
        "Remove dependent side wagers before reducing the main wager",
        "side_dependent",
    ),
    (
        "No valid wager · preview retained · add or clear bets",
        "no_valid_wager",
    ),
    ("All wager targets are at their maximum", "double_none"),
    ("No wager can be increased", "double_none"),
    ("Place a chip first", "empty_book"),
    ("No previous wager", "no_previous_book"),
    ("Previous wagers are unavailable", "previous_unavailable"),
    ("Choose a positive chip amount", "table_rule"),
    ("Bet target is unavailable in this shoe", "table_rule"),
    ("Invalid supplied bet limits", "table_rule"),
    ("Invalid supplied main-wager coefficient", "table_rule"),
    ("Stake overflow", "table_rule"),
    ("Coefficient overflow", "table_rule"),
    ("The shoe cannot deal a coup", "table_rule"),
];

/// The refusal code of a crate message: its own code, `target_limit` for a `… maximum is …`
/// refusal, else `table_rule`.
#[must_use]
pub fn code(message: &str) -> &'static str {
    if let Some((_, code)) = CODES.iter().find(|(text, _)| *text == message) {
        code
    } else if message.contains(" maximum is ") {
        "target_limit"
    } else {
        "table_rule"
    }
}

/// EDGE's words for a code, where the table words it (Q27, Q76); `None` keeps the
/// message's own.
fn words(code: &str) -> Option<&'static str> {
    Some(match code {
        "insufficient_balance" => "Insufficient balance",
        "mode_required" => "Banker Six is played without commission",
        "main_first" => "Place Player, Banker or Tie first",
        "side_allowance" => "No room left: a side bet may take up to half your main stake",
        "no_valid_wager" => "No valid wager · preview retained",
        "double_none" => "Nothing on the felt can grow",
        "empty_book" => "Place a chip first",
        "no_previous_book" => "No previous book to place",
        "previous_unavailable" => "The previous book cannot be placed now",
        _ => return None,
    })
}

/// The protocol's refusal of a crate message, in EDGE's words, with the target's maximum
/// as the live limit of a `… maximum is …` refusal.
#[must_use]
pub fn refusal(message: &str, bet: Option<Bet>) -> Refusal {
    match code(message) {
        "target_limit" => {
            let reason = bet.map_or_else(
                || "A bet is at its maximum".to_owned(),
                |bet| format!("{} is at its maximum", name(bet)),
            );
            Refusal::new("target_limit", reason, bet.map(|bet| bet.limits().1))
        }
        code => Refusal::new(code, words(code).unwrap_or("The table refused that"), None),
    }
}

/// The refusal of a main stake's removal that would strand `sides`, naming them (Q31).
#[must_use]
pub fn side_dependent(sides: &[Bet]) -> Refusal {
    let names: Vec<&str> = sides.iter().map(|bet| name(*bet)).collect();
    let (list, verb) = match names.as_slice() {
        [one] => ((*one).to_owned(), "it rests"),
        [rest @ .., last] => (format!("{} and {last}", rest.join(", ")), "they rest"),
        [] => ("the side bets".to_owned(), "they rest"),
    };
    Refusal::new(
        "side_dependent",
        format!("Remove {list} first: {verb} on your main stake"),
        None,
    )
}

/// EDGE's name of a target (Q13: the felt and every word say Banker Six).
#[must_use]
pub fn name(bet: Bet) -> &'static str {
    match bet {
        Bet::SuperSix => "Banker Six",
        bet => bet.name(),
    }
}

/// Whether `message` is one the table maps by name (a test drives the crate's refusals
/// through this).
#[must_use]
pub fn is_mapped(message: &str) -> bool {
    CODES.iter().any(|(text, _)| *text == message) || message.contains(" maximum is ")
}

/// The warning code of a crate clip warning (Q77).
#[must_use]
pub fn warning(text: &str) -> &'static str {
    if text == "Main-wager allowance reached" {
        "allowance_reached"
    } else if text.starts_with("Maximum ") {
        "maximum_reached"
    } else if text.starts_with("Preview only") {
        "below_minimum"
    } else {
        "table_warning"
    }
}
