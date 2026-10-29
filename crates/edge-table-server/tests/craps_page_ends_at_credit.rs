//! MB-47, Craps (Codex review codex-cfdff726, finding 1): a page that holds a round ends at that
//! round's last event, its `credited` or refusal and what the closing command emitted with
//! it. A later command's events (a rebet, a purchase, an edit) start the next page, so the
//! next purchase's cards never show with the previous draw.
mod paging;

use edge_table_server::server::Command;
use paging::{call, emitted, kinds, pages, table};

/// The games whose round emits more after its `credited` (Craps: the game state and the layout
/// that rides) keep it on the round's page: the page ends at the closing command's last event.
#[test]
fn a_craps_page_keeps_what_its_roll_emitted_after_the_credit() {
    let mut server = table("craps");
    call(&mut server, "browser", Command::State);
    call(&mut server, "test", Command::SelectChip { value: 100 });
    let placed = call(
        &mut server,
        "test",
        Command::Place {
            target: "craps.pass".into(),
            chips: 1,
        },
    );
    assert!(placed.get("ok").is_some(), "{placed}");
    let roll_a = emitted(&mut server, Command::Commit { quote_id: None });
    let roll_b = emitted(&mut server, Command::Commit { quote_id: None });
    assert!(!roll_b.is_empty());
    let read = pages(&mut server, "browser");
    let a_page = read
        .iter()
        .find(|page| page.iter().any(|e| e["kind"] == "committed"))
        .unwrap_or_else(|| unreachable!("a page with A: {read:?}"));
    let seqs: Vec<u64> = a_page.iter().filter_map(|e| e["seq"].as_u64()).collect();
    assert_eq!(seqs.last(), roll_a.last(), "{:?}", kinds(a_page));
    assert!(
        roll_a.iter().all(|seq| seqs.contains(seq)),
        "{:?}",
        kinds(a_page)
    );
}
