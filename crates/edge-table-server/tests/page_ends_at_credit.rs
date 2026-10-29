//! MB-47 (Codex review codex-cfdff726, finding 1): a page that holds a round ends at that
//! round's last event, its `credited` or refusal and what the closing command emitted with
//! it. A later command's events (a rebet, a purchase, an edit) start the next page, so the
//! next purchase's cards never show with the previous draw.
mod paging;

use edge_table_server::server::Command;
use paging::{call, emitted, kinds, pages, table};

/// American Roulette: the rebet after round A starts the next page, before B's spin.
#[test]
fn a_roulette_page_ends_at_its_spins_credit() {
    let mut server = table("american-roulette");
    call(&mut server, "browser", Command::State);
    call(&mut server, "test", Command::SelectChip { value: 100 });
    call(
        &mut server,
        "test",
        Command::Place {
            target: "red".into(),
            chips: 1,
        },
    );
    let spin_a = emitted(&mut server, Command::Commit { quote_id: None });
    let rebet = emitted(&mut server, Command::Rebet);
    emitted(&mut server, Command::Commit { quote_id: None });
    let read = pages(&mut server, "browser");
    let a_page = read
        .iter()
        .find(|page| page.iter().any(|e| e["kind"] == "committed"))
        .unwrap_or_else(|| unreachable!("a page with A: {read:?}"));
    let seqs: Vec<u64> = a_page.iter().filter_map(|e| e["seq"].as_u64()).collect();
    assert_eq!(seqs.last(), spin_a.last(), "{:?}", kinds(a_page));
    assert!(
        seqs.iter().all(|seq| !rebet.contains(seq)),
        "{:?}",
        kinds(a_page)
    );
}
