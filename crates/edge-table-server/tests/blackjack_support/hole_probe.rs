//! BJ-23: the hidden-card probe shared by the served (`blackjack_skeleton.rs`) and
//! in-process (`blackjack_decisions.rs`) Blackjack journeys (grill Q100, S4).
//!
//! A probe follows one round's public events in order. Until the dealer's hole card is
//! turned:
//! - every `dealt` of the dealer's index 1 carries no card;
//! - the hole card's face may appear only as many times as the event prefix has put another
//!   physical card of that face on the table (a face-up `dealt`, or a `turned` other than
//!   the hole), so a later dealer draw of the same face cannot excuse an earlier leak;
//! - a split's first `dealt` (a new hand's index 0 carrying the card at index 1 of a hand on
//!   the same spot) moves the parent's second card and adds no physical card (BJ-26, G7);
//! - a card is any object carrying `rank` and `suit`, whatever else it carries.
#![allow(dead_code)]

use edge_table_server::cards::PublicCard;
use serde_json::Value;
use std::collections::BTreeMap;

/// One round's probe for `hole`, fed the round's events in order.
pub struct HoleProbe {
    hole: PublicCard,
    /// Physical cards of the hole's face the event prefix has shown face up.
    public: usize,
    turned: bool,
    /// The face-up card at each `(hand, index)` the events so far have dealt.
    slots: BTreeMap<(String, u64), PublicCard>,
    /// Split moves recognised before the turn.
    moves: usize,
}

impl HoleProbe {
    pub fn new(hole: PublicCard) -> Self {
        Self {
            hole,
            public: 0,
            turned: false,
            slots: BTreeMap::new(),
            moves: 0,
        }
    }

    /// How many split moves the probe recognised before the turn.
    pub fn moves(&self) -> usize {
        self.moves
    }

    /// Whether the hole card has been turned.
    pub fn turned(&self) -> bool {
        self.turned
    }

    /// Takes the next public event.
    ///
    /// # Errors
    /// The leak, described, when `event` shows the hole before its turn.
    pub fn event(&mut self, event: &Value) -> Result<(), String> {
        if self.turned {
            return Ok(());
        }
        let kind = &event["kind"];
        let hole_slot = event["spot"] == "dealer" && event["index"] == 1;
        if *kind == "turned" && hole_slot {
            self.turned = true;
            return Ok(());
        }
        if *kind == "dealt" && hole_slot && !event["card"].is_null() {
            return Err(format!("the hole was dealt face up: {event}"));
        }
        let moved = *kind == "dealt" && self.is_split_move(event);
        self.moves += usize::from(moved);
        if (*kind == "dealt" || *kind == "turned") && !moved && self.is_hole_face(&event["card"]) {
            self.public += 1;
        }
        if *kind == "dealt" {
            self.place(event);
        }
        if *kind == "game_state" {
            self.snapshot(&event["state"])?;
        }
        self.within_allowance(event)
    }

    /// Checks a snapshot taken after the events fed so far.
    ///
    /// # Errors
    /// The leak, described, when `state` shows the hole before its turn.
    pub fn snapshot(&self, state: &Value) -> Result<(), String> {
        if self.turned {
            return Ok(());
        }
        if !state["cards"]["dealer"][1].is_null() {
            return Err(format!(
                "the hole's slot is filled before its turn: {state}"
            ));
        }
        self.within_allowance(state)
    }

    /// Whether `dealt` is a split's move: the first card of a hand not yet seen, equal to
    /// the card at index 1 of a hand on the same spot (`hand-<spot>/<created>`).
    fn is_split_move(&self, dealt: &Value) -> bool {
        let (Some(spot), Some(0)) = (dealt["spot"].as_str(), dealt["index"].as_u64()) else {
            return false;
        };
        let Some((seat, _)) = spot.split_once('/') else {
            return false;
        };
        let Ok(card) = serde_json::from_value::<PublicCard>(dealt["card"].clone()) else {
            return false;
        };
        let seen = self.slots.keys().any(|(hand, _)| hand == spot);
        !seen
            && self.slots.iter().any(|((hand, index), at)| {
                *index == 1 && *at == card && hand.split_once('/').is_some_and(|(s, _)| s == seat)
            })
    }

    fn place(&mut self, dealt: &Value) {
        let (Some(spot), Some(index)) = (dealt["spot"].as_str(), dealt["index"].as_u64()) else {
            return;
        };
        if let Ok(card) = serde_json::from_value::<PublicCard>(dealt["card"].clone()) {
            self.slots.insert((spot.to_owned(), index), card);
        }
    }

    fn is_hole_face(&self, value: &Value) -> bool {
        serde_json::from_value::<PublicCard>(value.clone()).is_ok_and(|card| card == self.hole)
    }

    fn within_allowance(&self, value: &Value) -> Result<(), String> {
        let shown = shown_like(value, self.hole);
        if shown > self.public {
            return Err(format!(
                "the hole's face shows {shown} times where {} public cards allow it: {value}",
                self.public
            ));
        }
        Ok(())
    }
}

/// Every object in `value` that carries `rank` and `suit`, however deep and whatever else
/// it carries.
pub fn cards_in(value: &Value, out: &mut Vec<PublicCard>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("rank") && map.contains_key("suit") {
                let face = serde_json::json!({"rank": map["rank"], "suit": map["suit"]});
                if let Ok(card) = serde_json::from_value(face) {
                    out.push(card);
                }
            }
            map.values().for_each(|v| cards_in(v, out));
        }
        Value::Array(items) => items.iter().for_each(|v| cards_in(v, out)),
        _ => {}
    }
}

/// How many cards equal to `card` `value` shows, however deep.
pub fn shown_like(value: &Value, card: PublicCard) -> usize {
    let mut shown = Vec::new();
    cards_in(value, &mut shown);
    shown.into_iter().filter(|seen| *seen == card).count()
}
