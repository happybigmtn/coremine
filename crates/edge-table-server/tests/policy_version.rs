//! CM-07: the Table Server's local ledger is a COREMINE instance, so it runs EDGE-2.
use craps_terminal::economy::{
    clock::{ScriptedClock, UnixTime},
    journal::events::{EconomicEvent, PolicyActivated},
    quote::policy::{Policy, Profile},
};
use edge_table_server::backend::local::LocalLedger;

#[test]
fn the_local_ledger_activates_edge2_at_genesis() {
    let ledger = LocalLedger::development(ScriptedClock::at(UnixTime(1_792_000_000)), [5; 32])
        .unwrap_or_else(|e| unreachable!("ledger: {e}"));
    let genesis = ledger
        .journal()
        .into_iter()
        .find_map(|envelope| match envelope.event {
            EconomicEvent::PolicyActivated(PolicyActivated {
                policy_hash,
                genesis: Some(_),
                ..
            }) => Some(policy_hash),
            _ => None,
        });
    let edge2 = Policy::edge2(Profile::Testnet)
        .hash()
        .unwrap_or_else(|e| unreachable!("hash: {e}"));
    assert_eq!(genesis, Some(edge2));
}
