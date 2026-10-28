// Detect the legacy-ba87 test fixtures so native_lifecycle.rs can fail with a
// clear message instead of an include_bytes! compile error when they are absent.
fn main() {
    println!("cargo::rustc-check-cfg=cfg(legacy_ba87)");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/legacy-ba87");
    let files = ["solana.so", "coremine_token_gate.so", "coremine.json"];
    for f in files {
        println!("cargo::rerun-if-changed={}", dir.join(f).display());
    }
    println!("cargo::rerun-if-changed={}", dir.display());
    if files.iter().all(|f| dir.join(f).is_file()) {
        println!("cargo::rustc-cfg=legacy_ba87");
    }
}
