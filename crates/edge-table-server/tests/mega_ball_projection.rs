//! Gilt Ball's projection (MB-12) over MCP through the real binary: one card is an independent
//! draw and `project` answers it; several cards share one draw and its round cap, so the economy
//! reserves their method and the table gives Gilt Ball's own reason, naming no mark, with a
//! one-card book at the same price as the alternative.
// slot-boundary: marks test (its MARKS list holds the reference's marks, ADR 0008)
mod support;

use edge_table_server::games::mega_ball::projection;
use serde_json::{json, Value};
use support::{serve_with, state_dir, Client};

const GAME: &str = "mega-ball";

/// The reference's marks no Gilt Ball string may carry (ADR 0008; seam grill Q177).
const MARKS: [&str; 7] = [
    "mega ball",
    "megaball",
    "evolution",
    "first person",
    "lightning",
    "xxxtreme",
    "dream catcher",
];

fn marks_in(text: &str) -> Vec<&'static str> {
    let lower = text.to_lowercase();
    MARKS.into_iter().filter(|m| lower.contains(m)).collect()
}

fn book(cards: usize, price: i64) -> Value {
    json!({
        "game": GAME,
        "legs": vec![json!({"family": "CardPurchase", "target": null, "stake": price}); cards],
        "table": {"kind": "stateless"},
    })
}

fn started(name: &str) -> (support::Server, Client) {
    let dir = state_dir(name);
    let server = serve_with(
        &dir,
        &[
            "--house-donation",
            "1000000000",
            "--projection-cpu-ms",
            "60000",
        ],
    );
    let client = Client::connect(&server);
    (server, client)
}

#[test]
fn a_one_card_table_book_projects_and_a_ten_card_book_gets_gilt_balls_reason() {
    let (_server, mut client) = started("mb12-project");
    client.call("open_table", &json!({"game": GAME}));
    client.call("select_chip", &json!({"value": 1}));
    let bought = client.call("place", &json!({"target": "cards", "chips": 1}));
    assert_eq!(bought["state"]["book"], json!({"card-1": 1}), "{bought}");

    // One card, the table's own book: an independent-draw projection.
    let one = client.call("project", &json!({"runs": 100}));
    let projection = &one["ok"]["projection"];
    assert_eq!(projection["game"], GAME, "{one}");
    assert_eq!(projection["runs"], 100);
    assert!(projection["points"]
        .as_array()
        .is_some_and(|p| !p.is_empty()));

    // Ten cards share one draw: the economy reserves the method.
    let ten = client.call("project", &json!({"runs": 100, "book": book(10, 20)}));
    let rule = ten["refused"]["rule"].as_str().unwrap_or_default();
    assert_eq!(rule, "projection_method_reserved", "{ten}");

    // The table's reason for that refusal is Gilt Ball's, and names no mark.
    let reason = projection::reason(rule).unwrap_or_default();
    assert_eq!(
        reason,
        "Projection covers one card: several cards share one draw and its round cap."
    );
    assert_eq!(marks_in(&reason), Vec::<&str>::new());

    // Over MCP the refusal still carries the economy's own message, which prints the game's
    // code name: the core's `project` has no hook for a table's words yet. Seam change filed in
    // MB-12's Comments (a `GameModule` projection-reason hook); this assertion flips with it.
    let raw = ten["refused"]["reason"].as_str().unwrap_or_default();
    assert_eq!(marks_in(raw), ["megaball"], "{raw}");
}

/// The one-card alternative: the economy's own one-card book at the table's price projects,
/// and its wording names it a different book than the cards held.
#[test]
fn the_one_card_alternative_projects_at_the_tables_price() {
    let (_server, mut client) = started("mb12-alternative");
    let alternative = json!(projection::one_card(20));
    assert_eq!(alternative, book(1, 20));
    let reply = client.call("project", &json!({"runs": 100, "book": alternative}));
    assert_eq!(reply["ok"]["projection"]["game"], GAME, "{reply}");
    assert_eq!(reply["ok"]["projection"]["total_stake"], 2_000);
    assert_eq!(
        projection::alternative_action(20),
        "Project one card at 0.20"
    );
    for text in [
        projection::alternative_action(20),
        projection::different_book(20, 10),
    ] {
        assert_eq!(marks_in(&text), Vec::<&str>::new(), "{text}");
    }
}

/// The lobby's line is S1's (seam grill Q175, "available for one card"): checked here, not
/// built. The assumptions label's mark is the economics lane's (CR-MB4) and is recorded, open.
#[test]
fn the_lobby_offers_projection_for_one_card_and_the_label_mark_is_cr_mb4s() {
    let (_server, mut client) = started("mb12-lobby");
    let tables = client.call("list_tables", &json!({}));
    let listing = tables["ok"]["tables"]
        .as_array()
        .and_then(|t| t.iter().find(|t| t["game"] == GAME).cloned())
        .unwrap_or_else(|| unreachable!("{tables}"));
    assert_eq!(
        listing["projection"],
        json!({"available": true, "reason": "For one card"})
    );

    let one = client.call("project", &json!({"runs": 10, "book": book(1, 1)}));
    let label = one["ok"]["projection"]["assumptions"]
        .as_str()
        .unwrap_or_default();
    // CR-MB4 (open): the economy's label still names the reference's studio.
    assert_eq!(marks_in(label), ["evolution"], "{label}");
}
