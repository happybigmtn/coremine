//! MB-47, Gilt Ball (Codex review codex-cfdff726, finding 1): a page that holds a round ends at that
//! round's last event, its `credited` or refusal and what the closing command emitted with
//! it. A later command's events (a rebet, a purchase, an edit) start the next page, so the
//! next purchase's cards never show with the previous draw.
mod paging;

use edge_table_server::server::Command;
use paging::{call, emitted, kinds, pages, table};

/// Gilt Ball: draw A, then the next purchase (its `book_changed` and `game_state`), then draw
/// B. A behind reader's first round page ends at A's `credited` (with what A's commit emitted
/// after it); B's purchase is on B's page, so A's reveal shows A's own cards to its Result.
#[test]
fn a_gilt_ball_page_ends_at_its_draws_credit_and_the_next_purchase_starts_the_next() {
    let mut server = table("mega-ball");
    call(&mut server, "browser", Command::State);
    call(&mut server, "test", Command::SelectChip { value: 1 });
    let placed = call(
        &mut server,
        "test",
        Command::Place {
            target: "cards".into(),
            chips: 1,
        },
    );
    assert!(placed.get("ok").is_some(), "{placed}");
    let draw_a = emitted(&mut server, Command::Commit { quote_id: None });
    let purchase_b = emitted(&mut server, Command::Rebet);
    assert!(!purchase_b.is_empty(), "the rebet bought B's cards");
    let draw_b = emitted(&mut server, Command::Commit { quote_id: None });
    assert!(!draw_b.is_empty());

    let read = pages(&mut server, "browser");
    let a_page = read
        .iter()
        .find(|page| page.iter().any(|e| e["kind"] == "committed"))
        .unwrap_or_else(|| unreachable!("a page with A: {read:?}"));
    let seqs: Vec<u64> = a_page.iter().filter_map(|e| e["seq"].as_u64()).collect();
    assert_eq!(
        seqs.last(),
        draw_a.last(),
        "A's page ends with A's last event: {:?}",
        kinds(a_page)
    );
    assert!(
        seqs.iter().all(|seq| !purchase_b.contains(seq)),
        "B's purchase is not on A's page: {:?}",
        kinds(a_page)
    );
    let b_page = read
        .iter()
        .find(|page| {
            page.iter()
                .any(|e| e["seq"].as_u64() == purchase_b.first().copied())
        })
        .unwrap_or_else(|| unreachable!("a page with B's purchase"));
    assert!(
        b_page
            .iter()
            .any(|e| e["seq"].as_u64() == draw_b.first().copied()),
        "B's purchase leads B's page: {:?}",
        kinds(b_page)
    );
}
