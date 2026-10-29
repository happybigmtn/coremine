use craps_terminal::mine::{Mine, MineProfile, MineSourceLayout};
use std::path::PathBuf;

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn controller_reports_r2_source_without_executing_the_worker() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mine = Mine::open(MineProfile {
        checkout: root.clone(),
        node: None,
        config: root.join("no-such-config"),
        wallet: String::new(),
        symbol: String::new(),
        run_directory: root.join("no-such-run-directory"),
        layout: MineSourceLayout::default(),
    });
    assert_eq!(
        mine.diagnose_source(MineSourceLayout::EdgeMonorepo)
            .unwrap(),
        root.join("components/coremine/solana-r2")
    );
    assert!(!mine.started_alive());
    assert!(mine.status().is_none());
}

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
#[test]
fn controller_refuses_source_on_unsupported_abi_without_executing() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mine = Mine::open(MineProfile {
        checkout: root.clone(),
        node: None,
        config: root.join("no-such-config"),
        wallet: String::new(),
        symbol: String::new(),
        run_directory: root.join("no-such-run-directory"),
        layout: MineSourceLayout::default(),
    });
    for layout in [
        MineSourceLayout::LegacyCheckout,
        MineSourceLayout::EdgeMonorepo,
    ] {
        assert_eq!(
            mine.diagnose_source(layout).unwrap_err().reason,
            "source_unverified"
        );
    }
    assert!(!mine.started_alive());
    assert!(mine.status().is_none());
}
