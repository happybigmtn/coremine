use super::*;
use std::{os::unix::fs::PermissionsExt, time::Instant};

pub(super) struct Fixture(pub(super) PathBuf);
impl Fixture {
    pub(super) fn new() -> Self {
        static ID: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "coremine-diagnostic-{}-{}",
            std::process::id(),
            ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        Self(root)
    }
    fn profile(&self) -> MineProfile {
        MineProfile {
            checkout: self.0.clone(),
            node: None,
            config: self.0.join("missing-config"),
            wallet: String::new(),
            symbol: String::new(),
            run_directory: self.0.join("run"),
            layout: MineSourceLayout::default(),
        }
    }
    pub(super) fn legacy(&self) {
        let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("components/coremine/solana-r2");
        let reference = std::env::var_os("COREMINE_R2_REFERENCE")
            .map(PathBuf::from)
            .unwrap_or_else(|| package.clone());
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../components/coremine/solana-r2/UPSTREAM-MANIFEST.json"
        ))
        .unwrap();
        for item in manifest["imported_unchanged"].as_array().unwrap() {
            let rel = item["path"]
                .as_str()
                .unwrap()
                .strip_prefix("solana/")
                .unwrap();
            let dest = self.0.join("solana").join(rel);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            let original = reference.join(rel);
            // The independently recovered fixture lacks tsconfig; use the identical imported blob.
            let source = if rel == "tsconfig.json" && !original.exists() {
                package.join(rel)
            } else {
                original
            };
            fs::copy(source, dest).unwrap();
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn diagnostic_selects_monorepo_and_recovered_legacy_without_selecting_runtime() {
    let fixture = Fixture::new();
    fixture.legacy();
    let mut legacy = Mine::open(fixture.profile());
    let dir = legacy
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .unwrap();
    assert_eq!(dir, fixture.0.join("solana"));
    let mut profile = fixture.profile();
    profile.checkout = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut mono = Mine::open(profile);
    let r2 = mono
        .diagnose_source(MineSourceLayout::EdgeMonorepo)
        .unwrap();
    assert_eq!(
        r2,
        Path::new(env!("CARGO_MANIFEST_DIR")).join("components/coremine/solana-r2")
    );
    assert_eq!(
        legacy.run(MineCommand::Stop).unwrap().1.get_current_dir(),
        Some(fixture.0.join("solana").as_path())
    );
    assert_eq!(
        mono.run(MineCommand::Stop).unwrap().1.get_current_dir(),
        Some(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("solana")
                .as_path()
        )
    );
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn every_manifest_file_is_checked_individually() {
    let fixture = Fixture::new();
    fixture.legacy();
    let mine = Mine::open(fixture.profile());
    let manifest: serde_json::Value = serde_json::from_str(include_str!(
        "../../components/coremine/solana-r2/UPSTREAM-MANIFEST.json"
    ))
    .unwrap();
    let records = manifest["imported_unchanged"].as_array().unwrap();
    assert_eq!(records.len(), 22);
    for record in records {
        let rel = record["path"]
            .as_str()
            .unwrap()
            .strip_prefix("solana/")
            .unwrap();
        let file = fixture.0.join("solana").join(rel);
        let original = fs::read(&file).unwrap();
        fs::write(&file, [original.as_slice(), b"\nmutation"].concat()).unwrap();
        assert_eq!(
            mine.diagnose_source(MineSourceLayout::LegacyCheckout)
                .unwrap_err()
                .reason,
            "source_unverified",
            "{rel}"
        );
        fs::write(&file, original).unwrap();
    }
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_ok());
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn diagnostic_rejects_r3_changed_source_wrong_idl_and_pin() {
    let fixture = Fixture::new();
    fixture.legacy();
    let mut mine = Mine::open(fixture.profile());
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_ok());
    let worker = fixture.0.join("solana/client/worker.ts");
    let original = fs::read(&worker).unwrap();
    let r3 =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("components/coremine/solana/client/worker.ts");
    fs::copy(r3, &worker).unwrap();
    assert_eq!(
        mine.diagnose_source(MineSourceLayout::LegacyCheckout)
            .unwrap_err()
            .reason,
        "source_unverified"
    );
    fs::write(&worker, [original.as_slice(), b"\n// changed"].concat()).unwrap();
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_err());
    fs::write(&worker, original).unwrap();
    let idl = fixture.0.join("solana/idl/coremine.json");
    let original_idl = fs::read(&idl).unwrap();
    let r3_idl =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("components/coremine/solana/idl/coremine.json");
    fs::copy(r3_idl, &idl).unwrap();
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_err());
    fs::write(&idl, b"{}").unwrap();
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_err());
    fs::write(&idl, original_idl).unwrap();
    mine.pin.commit.push('0');
    assert_eq!(
        mine.diagnose_source(MineSourceLayout::LegacyCheckout)
            .unwrap_err()
            .reason,
        "source_pin_mismatch"
    );
}

#[test]
fn failed_diagnostic_does_not_disable_stop_or_tracked_child_recovery() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.0.join("solana")).unwrap();
    let node = fixture.0.join("fake-node");
    fs::write(&node, "#!/bin/sh\nprintf '%s\\n' '{\"version\":1,\"status\":\"stopped\",\"reason\":\"not_running\"}'\n").unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o700)).unwrap();
    let mut profile = fixture.profile();
    profile.node = Some(node);
    let mut mine = Mine::open(profile);
    assert!(mine
        .diagnose_source(MineSourceLayout::LegacyCheckout)
        .is_err());
    let child = Arc::new(Mutex::new(Command::new("sleep").arg("30").spawn().unwrap()));
    struct Cleanup(Arc<Mutex<Child>>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let mut child = self.0.lock().unwrap();
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let _cleanup = Cleanup(child.clone());
    mine.child = Some(child.clone());
    mine.started_alive = true;
    mine.request(MineCommand::Stop).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        mine.poll();
        if child.lock().unwrap().try_wait().unwrap().is_some()
            && mine.result(MineCommand::Stop).is_some()
            && mine.status().is_some()
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "stop or status recovery timed out"
        );
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        mine.result(MineCommand::Stop).unwrap().reason.as_deref(),
        Some("not_running")
    );
    assert_eq!(mine.status().unwrap().state, WorkerState::Stopped);
}

// Run each hostile input in a separate test process; even a stuck FIFO is killable.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn adversarial_case(case: &str) {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    fixture.legacy();
    let target = fixture.0.join("solana/client/worker.ts");
    match case {
        "fifo" => {
            fs::remove_file(&target).unwrap();
            assert!(Command::new("mkfifo")
                .arg(&target)
                .status()
                .unwrap()
                .success());
        }
        "oversized" => {
            let f = fs::OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&target)
                .unwrap();
            f.set_len(64 * 1024 * 1024).unwrap();
        }
        "symlink" => {
            let backup = fixture.0.join("outside-worker.ts");
            fs::rename(&target, &backup).unwrap();
            symlink(&backup, &target).unwrap();
        }
        "directory" => {
            fs::remove_file(&target).unwrap();
            fs::create_dir(&target).unwrap();
        }
        "device" => {
            fs::remove_file(&target).unwrap();
            symlink("/dev/zero", &target).unwrap();
        }
        "parent_symlink" => {
            let client = fixture.0.join("solana/client");
            let backup = fixture.0.join("outside-client");
            fs::rename(&client, &backup).unwrap();
            symlink(&backup, &client).unwrap();
        }
        _ => panic!("unknown case"),
    }
    let result = Mine::open(fixture.profile()).diagnose_source(MineSourceLayout::LegacyCheckout);
    assert_eq!(result.unwrap_err().reason, "source_unverified");
    if case == "oversized" {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let peak_kib: u64 = status
            .lines()
            .find(|line| line.starts_with("VmHWM:"))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert!(peak_kib < 32 * 1024, "unbounded read: peak {peak_kib} KiB");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn bounded_case(case: &str, test_name: &str) {
    if std::env::var("COREMINE_HOSTILE_CHILD").as_deref() == Ok(case) {
        adversarial_case(case);
        return;
    }
    let executable = std::env::current_exe().unwrap();
    let mut cmd = if case == "oversized" {
        let mut cmd = Command::new("prlimit");
        cmd.arg("--as=268435456").arg("--").arg(&executable);
        cmd
    } else {
        Command::new(executable)
    };
    let mut child = cmd
        .arg("--exact")
        .arg(test_name)
        .arg("--nocapture")
        .env("COREMINE_HOSTILE_CHILD", case)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "hostile {case} child failed: {status}");
            break;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("hostile {case} child timed out");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_fifo() {
    bounded_case("fifo", "mine::locator_tests::hostile_fifo");
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_oversized() {
    bounded_case("oversized", "mine::locator_tests::hostile_oversized");
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_final_symlink() {
    bounded_case("symlink", "mine::locator_tests::hostile_final_symlink");
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_parent_symlink() {
    bounded_case(
        "parent_symlink",
        "mine::locator_tests::hostile_parent_symlink",
    );
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_directory() {
    bounded_case("directory", "mine::locator_tests::hostile_directory");
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn hostile_device() {
    bounded_case("device", "mine::locator_tests::hostile_device");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn embedded_manifest_duplicate_probe() {
    let fixture = Fixture::new();
    fixture.legacy();
    let result = Mine::open(fixture.profile()).diagnose_source(MineSourceLayout::LegacyCheckout);
    if std::env::var_os("COREMINE_DUPLICATE_MUTANT").is_some() {
        assert_eq!(result.unwrap_err().reason, "source_manifest_invalid");
    } else {
        assert!(result.is_ok());
    }
}
