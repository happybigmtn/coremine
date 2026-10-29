//! The first-play guide's arithmetic (LJ-12; grill Q197, Q200, G11, G12): every worked amount
//! and charge in `web/src/games/lightning-blackjack/guide.json` is recomputed through the rule
//! crate (`Boost::addition`, `Variant::gross`, the fee row) and the slot's own table, and every
//! rule a line states is played out on a dealt hand. The copy is the package's; the checks are
//! the slot's `guide.rs`. Changing any amount, charge or stated rule in the copy fails here.
use edge_table_server::games::lightning_blackjack::guide::{tokens, verify};
use serde_json::Value;
use std::{fs, path::Path};

fn guide() -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../web/src/games/lightning-blackjack/guide.json");
    let text =
        fs::read_to_string(&path).unwrap_or_else(|e| unreachable!("{}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| unreachable!("guide.json: {e}"))
}

/// Every copy string of the guide with its JSON pointer: page lines, figure texts, about rows.
fn copy_strings(value: &Value, at: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::String(text)
            if !at.contains("/check")
                && !at.ends_with("/kind")
                && !at.ends_with("/points_at")
                && !at.ends_with("/suit")
                && !at.ends_with("/rule")
                && !at.starts_with("/about_this_file") =>
        {
            out.push((at.to_owned(), text.clone()));
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(i, item)| copy_strings(item, &format!("{at}/{i}"), out)),
        Value::Object(fields) => fields
            .iter()
            .for_each(|(k, v)| copy_strings(v, &format!("{at}/{k}"), out)),
        _ => {}
    }
}

/// `text` with its first `token` replaced by `to`: a charge spelled in words (`6 times`, which
/// `tokens` reads as `×6`) is replaced in words.
fn swap(text: &str, token: &str, to: &str) -> String {
    if text.contains(token) {
        return text.replacen(token, to, 1);
    }
    match (token.strip_prefix('×'), to.strip_prefix('×')) {
        (Some(from), Some(to)) => {
            text.replacen(&format!("{from} times"), &format!("{to} times"), 1)
        }
        _ => unreachable!("{token} is not in '{text}'"),
    }
}

#[test]
fn every_worked_amount_and_stated_rule_is_the_tables() {
    assert_eq!(verify(&guide()), Vec::<String>::new());
}

#[test]
fn the_guide_has_four_pages_each_pointing_at_its_table_object() {
    let guide = guide();
    let pages: Vec<(&str, &str)> = guide["pages"]
        .as_array()
        .unwrap_or_else(|| unreachable!("pages"))
        .iter()
        .map(|p| {
            (
                p["title"].as_str().unwrap_or(""),
                p["points_at"].as_str().unwrap_or(""),
            )
        })
        .collect();
    assert_eq!(pages.len(), 4);
    assert_eq!(
        pages.iter().map(|p| p.1).collect::<Vec<_>>(),
        ["fee-line", "battery", "keeper", "spot"]
    );
}

#[test]
fn changing_any_worked_amount_or_charge_fails() {
    let original = guide();
    let mut strings = vec![];
    copy_strings(&original, "", &mut strings);
    let mut mutated = 0;
    for (pointer, text) in strings {
        for token in tokens(&text) {
            let bumped = if let Some(m) = token.strip_prefix('×') {
                format!("×{}", m.parse::<u32>().unwrap_or(0) + 1)
            } else {
                // 5.00 -> 6.00, 5,000.00 -> 6,000.00: the first digit up by one (9 -> 1 more digit).
                let first = token
                    .chars()
                    .next()
                    .and_then(|c| c.to_digit(10))
                    .unwrap_or(0);
                format!("{}{}", first + 1, &token[1..])
            };
            let mut copy = original.clone();
            let target = copy
                .pointer_mut(&pointer)
                .unwrap_or_else(|| unreachable!("{pointer}"));
            *target = Value::String(swap(&text, &token, &bumped));
            assert_ne!(
                verify(&copy),
                Vec::<String>::new(),
                "{pointer}: {token} -> {bumped} passed"
            );
            mutated += 1;
        }
    }
    assert!(
        mutated >= 40,
        "only {mutated} amounts and charges in the copy"
    );
}

#[test]
fn changing_a_stated_rule_fails() {
    let original = guide();
    let mut strings = vec![];
    copy_strings(&original, "", &mut strings);
    for (from, to) in [
        (
            "insurance does not change the jars or your kept charge",
            "insurance changes the jars and your kept charge",
        ),
        ("and has no fee", "and has a fee"),
        (
            "A 21 after a split counts as 21, not Natural.",
            "A 21 after a split counts as Natural.",
        ),
        (
            "A loss, a bust or a push keeps nothing.",
            "A loss or a bust keeps nothing; a push keeps its jar.",
        ),
        ("and no fee", "and its own fee"),
        (
            "A double covers twice, each split hand once",
            "A double covers once, each split hand once",
        ),
        ("the seventh daily close", "the tenth daily close"),
        (
            "insurance pays the same as taking even money",
            "insurance pays more than taking even money",
        ),
        ("never boosts insurance", "boosts insurance too"),
        (
            "With a natural and no kept charge,",
            "With a natural, kept charge or not,",
        ),
        ("the better winning hand’s jar", "the first hand's jar"),
    ] {
        let mut hits = 0;
        for (pointer, text) in &strings {
            if !text.contains(from) {
                continue;
            }
            hits += 1;
            let mut copy = original.clone();
            *copy
                .pointer_mut(pointer)
                .unwrap_or_else(|| unreachable!("{pointer}")) =
                Value::String(text.replace(from, to));
            assert_ne!(
                verify(&copy),
                Vec::<String>::new(),
                "{pointer}: '{from}' -> '{to}' passed"
            );
        }
        assert!(hits > 0, "the copy no longer says '{from}'");
    }
}

#[test]
fn a_line_without_a_check_or_with_an_unknown_one_fails() {
    let mut copy = guide();
    copy["pages"][0]["lines"][0]["check"] = Value::Null;
    assert_ne!(verify(&copy), Vec::<String>::new());
    let mut copy = guide();
    copy["pages"][1]["lines"][0]["check"]["claim"] = Value::String("believed".into());
    assert_ne!(verify(&copy), Vec::<String>::new());
}

#[test]
fn the_copy_makes_no_reference_or_observed_claim() {
    for word in [
        "observed",
        "Lightning",
        "Evolution",
        "reference",
        "as seen",
        "recorded",
    ] {
        let mut copy = guide();
        copy["pages"][3]["lines"][2]["text"] = Value::String(format!(
            "The next hand spends the charge, whatever its result ({word})."
        ));
        assert_ne!(verify(&copy), Vec::<String>::new(), "'{word}' passed");
    }
}

/// LJ-25 (Codex 19411c10 B1): insurance on a natural nets the same as even money only when no
/// kept charge covers the Main. A charge pays a covered natural in place of 3:2
/// (`src/blackjack/economy.rs` `Boost::addition`) and never boosts insurance, so a 5.00 Main
/// fully covered at ×6, with its 5.00 fee and 2.50 insurance, returns 12.50 on a dealer natural
/// and 35.00 otherwise (the review's worked example). The About row works that case; a copy
/// equating the two without the qualification fails.
#[test]
fn insurance_on_a_natural_is_even_money_only_without_a_kept_charge() {
    let original = guide();
    let rows = original["about"]
        .as_array()
        .unwrap_or_else(|| unreachable!("about rows"));
    let at = rows
        .iter()
        .position(|row| row["rule"] == "insurance")
        .unwrap_or_else(|| unreachable!("an insurance row"));
    let text = rows[at]["text"].as_str().unwrap_or_default();
    assert_eq!(
        tokens(text),
        ["5.00", "12.50", "×6", "12.50", "35.00"],
        "{text}"
    );
    let mut unqualified = original.clone();
    unqualified["about"][at]["text"] = Value::String(
        "Insurance pays 2:1 when the dealer has a natural. With a natural, insurance pays the \
         same as taking even money."
            .into(),
    );
    assert_ne!(verify(&unqualified), Vec::<String>::new());
    // Swapping the covered case's two returns fails as well.
    let mut swapped = original.clone();
    swapped["about"][at]["text"] = Value::String(
        text.replacen("12.50 if", "35.00 if", 1)
            .replacen("35.00 if not", "12.50 if not", 1),
    );
    assert_ne!(verify(&swapped), Vec::<String>::new());
}

/// LJ-26 (Codex eda4d14d B2): a figure's amount is checked by the role it plays, not by being
/// present somewhere on its page. Substituting any worked amount or charge of a page's copy with
/// another of the same kind found on that page (the Main chip's 5.00 by the 10.00 paid) fails.
#[test]
fn substituting_an_amount_with_another_on_its_page_fails() {
    let original = guide();
    let mut strings = vec![];
    copy_strings(&original, "", &mut strings);
    let mut substituted = 0;
    let pages = original["pages"].as_array().map_or(0, Vec::len);
    for p in 0..pages {
        let prefix = format!("/pages/{p}/");
        let on_page: Vec<&(String, String)> = strings
            .iter()
            .filter(|(at, _)| at.starts_with(&prefix))
            .collect();
        let mut present: Vec<String> = on_page.iter().flat_map(|(_, t)| tokens(t)).collect();
        present.sort();
        present.dedup();
        for (pointer, text) in &on_page {
            for token in tokens(text) {
                for other in present
                    .iter()
                    .filter(|o| **o != token && o.starts_with('×') == token.starts_with('×'))
                {
                    let mut copy = original.clone();
                    *copy
                        .pointer_mut(pointer)
                        .unwrap_or_else(|| unreachable!("{pointer}")) =
                        Value::String(swap(text, &token, other));
                    assert_ne!(
                        verify(&copy),
                        Vec::<String>::new(),
                        "{pointer}: {token} -> {other} passed"
                    );
                    substituted += 1;
                }
            }
        }
    }
    assert!(substituted >= 40, "only {substituted} substitutions");
}

/// The ticket's own example: the first page's Main chip shows 10.00 where it stakes 5.00.
#[test]
fn the_main_chip_showing_the_hands_total_fails() {
    let mut copy = guide();
    copy["pages"][0]["figure"]["groups"][0]["items"][0]["amount"] = Value::String("10.00".into());
    assert_ne!(verify(&copy), Vec::<String>::new());
}

/// Every illustration names a role for each amount and charge it shows; an unknown role, a
/// figure amount without one, a role list of the wrong length, a role naming no figure string
/// or an illustration without its check fails.
#[test]
fn every_illustration_amount_carries_a_known_role() {
    let original = guide();
    for (p, page) in original["pages"]
        .as_array()
        .unwrap_or_else(|| unreachable!("pages"))
        .iter()
        .enumerate()
    {
        let roles = page["illustration"]["roles"]
            .as_object()
            .unwrap_or_else(|| unreachable!("page {p} has no illustration roles"));
        assert!(!roles.is_empty(), "page {p}");
        for pointer in roles.keys() {
            let mut unknown = original.clone();
            unknown["pages"][p]["illustration"]["roles"][pointer][0] =
                Value::String("bonus".into());
            assert_ne!(
                verify(&unknown),
                Vec::<String>::new(),
                "{p}{pointer}: unknown"
            );
            let mut missing = original.clone();
            missing["pages"][p]["illustration"]["roles"]
                .as_object_mut()
                .unwrap_or_else(|| unreachable!("roles"))
                .remove(pointer);
            assert_ne!(
                verify(&missing),
                Vec::<String>::new(),
                "{p}{pointer}: missing"
            );
            let mut short = original.clone();
            short["pages"][p]["illustration"]["roles"][pointer]
                .as_array_mut()
                .unwrap_or_else(|| unreachable!("role list"))
                .push(Value::String("main".into()));
            assert_ne!(verify(&short), Vec::<String>::new(), "{p}{pointer}: count");
        }
        let mut stray = original.clone();
        stray["pages"][p]["illustration"]["roles"]["/groups/9/caption"] =
            Value::Array(vec![Value::String("main".into())]);
        assert_ne!(
            verify(&stray),
            Vec::<String>::new(),
            "page {p}: stray pointer"
        );
        let mut unchecked = original.clone();
        unchecked["pages"][p]["illustration"]["check"] = Value::Null;
        assert_ne!(
            verify(&unchecked),
            Vec::<String>::new(),
            "page {p}: no check"
        );
    }
}

/// LJ-26 review (figure labels): a figure's `label` is its aria-label, what a screen reader
/// announces, and it spells charges in words ("6 times"). A spelled charge is a charge: it reads
/// as `×6`, carries a role, and changing it in any label fails.
#[test]
fn changing_a_spelled_charge_in_a_figure_label_fails() {
    let original = guide();
    let mut changed = 0;
    for (p, page) in original["pages"]
        .as_array()
        .unwrap_or_else(|| unreachable!("pages"))
        .iter()
        .enumerate()
    {
        let label = page["figure"]["label"].as_str().unwrap_or_default();
        for n in 1..=LIGHTNING_SPELLED_MAX {
            let spelled = format!("{n} times");
            if !label.contains(&spelled) {
                continue;
            }
            assert!(
                tokens(label).contains(&format!("×{n}")),
                "page {p}: '{spelled}' is not read as a charge"
            );
            for other in [n + 1, n + 2] {
                let mut copy = original.clone();
                copy["pages"][p]["figure"]["label"] =
                    Value::String(label.replacen(&spelled, &format!("{other} times"), 1));
                assert_ne!(
                    verify(&copy),
                    Vec::<String>::new(),
                    "page {p} label: '{spelled}' -> '{other} times' passed"
                );
                changed += 1;
            }
        }
    }
    assert!(changed >= 6, "only {changed} spelled charges changed");
}

/// The largest charge a label could spell.
const LIGHTNING_SPELLED_MAX: u32 = 25;
