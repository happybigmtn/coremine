fn main() {
    println!("cargo::rerun-if-env-changed=COREMINE_TEST_SBF_DIR");
    let configured_dir = std::env::var_os("COREMINE_TEST_SBF_DIR");
    let (sbf_dir, artifact_dir) = match configured_dir {
        Some(path) => {
            let path = std::path::PathBuf::from(path);
            assert!(path.is_absolute(), "COREMINE_TEST_SBF_DIR must be absolute");
            let path = path
                .canonicalize()
                .expect("COREMINE_TEST_SBF_DIR must exist");
            (path.clone(), path)
        }
        None => (
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/deploy"),
            std::path::PathBuf::from("target/deploy"),
        ),
    };
    println!(
        "cargo::rustc-env=COREMINE_EMBEDDED_SBF_DIR={}",
        sbf_dir.display()
    );
    println!(
        "cargo::rustc-env=COREMINE_ARTIFACT_DIR={}",
        artifact_dir.display()
    );
    for file in [
        "solana.so",
        "coremine_token_gate.so",
        "coremine_advance_proxy.so",
    ] {
        println!("cargo::rerun-if-changed={}", sbf_dir.join(file).display());
    }

    // Detect legacy fixtures so native_lifecycle.rs can report when they are absent.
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
