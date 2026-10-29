//! Gilt Ball's listing does not offer Runs its table cannot execute (Codex review codex-139aff31):
//! the economy prices Mega Ball Runs, but the table-drawn table commits none (`TableInfo.runs` is
//! `None`) until its own Runs ticket (MB-13) lands, so the lobby and `list_tables` say so.
use edge_table_server::game::GameRegistry;

#[test]
fn the_ball_draw_listing_offers_no_runs_until_the_table_executes_them() {
    let registry = GameRegistry::standard();
    let listing = registry
        .listing("mega-ball")
        .unwrap_or_else(|| unreachable!("the slot lists its game"));
    assert!(!listing.runs.available, "{:?}", listing.runs);
    let reason = listing.runs.reason.as_deref().unwrap_or_default();
    assert!(!reason.is_empty(), "an unavailable listing says why");
    // The lobby prints the reason alone beside "Projection available", and the shell's Runs line
    // reads reasons in the economy's family ("Runs unavailable · ..."), so it names what is missing.
    assert!(
        reason.starts_with("Runs unavailable · "),
        "the reason says what is not offered, in the economy's family: {reason}"
    );
    assert!(
        !reason.to_lowercase().contains("mega"),
        "the reason names no reference mark: {reason}"
    );
}
