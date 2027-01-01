//! Builds standalone release iOS apps (`dev.exact.appcode`) from Kotlin/Native `app.kt` —
//! both for the iOS Simulator (`target/phone-check/ios-kotlin/PhoneCheckKotlin.app`) and unsigned
//! for physical iPhones (`--sdk device --unsigned --release`,
//! `target/phone-check/ios-kotlin-device/PhoneCheckKotlin.app`) — exercising all 20 capabilities
//! (IBSL tables, concurrent HTTP, direct functions from `app.ts`, local `cinterop` C library,
//! Apple `UIKit`/`Foundation` frameworks, Step 5a `timers`/`life`/`secret`/`enclave`/`files`/
//! `background`, Step 5b `http_stream`/`http_upload`/`http_transfer`/`websocket`/`tcp_udp`, and
//! Step 5c `packages`/`platform`/`streams`/`refresh`). Verifies all 20 `PHONE <check> OK:` lines
//! on a freshly created and deleted iOS Simulator (LLP 1279 step 6e).

#![cfg(target_os = "macos")]

use exact_apple_tool::{build, simulator::Simulator};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const APP_KT: &str = include_str!("fixtures/kotlin_phone_check.kt");

const APP_JSON: &str = include_str!("../../../app-library/phone-check-swift/app.kotlin.json");

const APP_CONTRACT: &str = include_str!("../../../app-library/phone-check-swift/app.contract");
const APP_TS: &str = include_str!("../../../app-library/phone-check-swift/app.ts");

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn copy_bundle(src: &Path, dst: &Path) {
    if dst.exists() {
        fs::remove_dir_all(dst).expect("remove previous bundle");
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).expect("create parent dir");
    }
    let status = Command::new("/usr/bin/ditto")
        .arg(src)
        .arg(dst)
        .status()
        .expect("run ditto");
    assert!(
        status.success(),
        "ditto {} -> {} failed",
        src.display(),
        dst.display()
    );
}

#[test]
#[ignore = "builds standalone release Kotlin/Native iOS Simulator + unsigned Device apps (dev.exact.appcode) in target/phone-check/ and verifies all 20 checks on a fresh Simulator"]
fn kotlin_standalone_release_phone_check_on_ios_simulator() {
    if exact_library_build::check_kotlin_native_tools(&[]).is_err() {
        eprintln!("skipped: EXACT_KOTLIN_NATIVE_HOME (Kotlin/Native 2.5.0) is not configured");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("phone-check-kotlin");
    fs::create_dir_all(app.join("clib")).unwrap();
    fs::create_dir_all(app.join("assets")).unwrap();
    fs::write(app.join("app.json"), APP_JSON).unwrap();
    fs::write(app.join("app.contract"), APP_CONTRACT).unwrap();
    fs::write(app.join("app.ts"), APP_TS).unwrap();
    fs::write(app.join("app.kt"), APP_KT).unwrap();
    fs::write(app.join("assets/welcome.txt"), "hello-from-asset\n").unwrap();
    fs::write(
        app.join("clib/phone_calc.h"),
        "int phone_calc_weighted(int a, int b);\n",
    )
    .unwrap();
    fs::write(
        app.join("clib/phone_calc.c"),
        "#include \"phone_calc.h\"\nint phone_calc_weighted(int a, int b) { return a * 10 + b; }\n",
    )
    .unwrap();

    let sim_product = build::build_simulator_app("phone-check-kotlin", &app.join("app.contract"))
        .expect("build standalone release iOS Simulator app for Kotlin/Native");
    let dev_product = build::build_path(
        build::Options {
            simulator: false,
            development: false,
            reference: false,
        },
        "phone-check-kotlin-device",
        &app.join("app.contract"),
        true,
    )
    .expect("build standalone unsigned release iOS device app for Kotlin/Native");

    let dest_sim = repo_root().join("target/phone-check/ios-kotlin/PhoneCheckKotlin.app");
    copy_bundle(&sim_product.bundle, &dest_sim);
    let plutil_sim = Command::new("/usr/bin/plutil")
        .args(["-lint", "-s"])
        .arg(dest_sim.join("Info.plist"))
        .status()
        .expect("run plutil -lint (simulator)");
    assert!(plutil_sim.success(), "Simulator Info.plist failed plutil");
    eprintln!(
        "staged release Kotlin/Native iOS Simulator bundle at {} ({} bytes exec)",
        dest_sim.display(),
        sim_product.executable_bytes
    );

    let dest_dev = repo_root().join("target/phone-check/ios-kotlin-device/PhoneCheckKotlin.app");
    copy_bundle(&dev_product.bundle, &dest_dev);
    if let Some(ent) = dev_product
        .bundle
        .parent()
        .map(|p| p.join("entitlements.plist"))
        .filter(|p| p.is_file())
    {
        fs::copy(
            &ent,
            repo_root().join("target/phone-check/ios-kotlin-device/entitlements.plist"),
        )
        .expect("copy device entitlements.plist");
    }
    let plutil_dev = Command::new("/usr/bin/plutil")
        .args(["-lint", "-s"])
        .arg(dest_dev.join("Info.plist"))
        .status()
        .expect("run plutil -lint (device)");
    assert!(plutil_dev.success(), "Device Info.plist failed plutil");
    let exec_name = dev_product
        .executable
        .file_name()
        .expect("device executable filename");
    let otool = Command::new("xcrun")
        .args(["otool", "-l"])
        .arg(dest_dev.join(exec_name))
        .output()
        .expect("otool -l device binary");
    let otool_text = String::from_utf8_lossy(&otool.stdout);
    assert!(
        otool.status.success()
            && (otool_text.contains("platform 2") || otool_text.contains("platform IOS")),
        "expected iOS device platform (2/IOS) in {}:\n{otool_text}",
        dest_dev.display()
    );
    eprintln!(
        "staged unsigned release Kotlin/Native iOS Device bundle at {} ({} bytes exec)",
        dest_dev.display(),
        dev_product.executable_bytes
    );

    let expected_checks = [
        "tables",
        "concurrent",
        "direct",
        "package",
        "framework",
        "timers",
        "life",
        "secret",
        "enclave",
        "files",
        "background",
        "http_stream",
        "http_upload",
        "http_transfer",
        "websocket",
        "tcp_udp",
        "packages",
        "platform",
        "streams",
        "refresh",
    ];
    // A first boot can still be migrating its disk when SpringBoard starts.
    let mut device = Simulator::fresh_named(&format!("kotlin-phone-check-{}", std::process::id()))
        .expect("finish booting a fresh Simulator before timing the app");
    let results = {
        let mut results: BTreeMap<String, String> = BTreeMap::new();
        let install = Command::new("xcrun")
            .args(["simctl", "install", &device.id, dest_sim.to_str().unwrap()])
            .output()
            .expect("simctl install");
        assert!(
            install.status.success(),
            "simctl install failed:\n{}",
            String::from_utf8_lossy(&install.stderr)
        );

        let mut child = Command::new("xcrun")
            .args([
                "simctl",
                "launch",
                "--console-pty",
                &device.id,
                "dev.exact.appcode",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("simctl launch dev.exact.appcode");

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, rx) = mpsc::channel::<String>();
        let tx2 = tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = tx2.send(line);
            }
        });

        let deadline = Instant::now() + Duration::from_secs(120);
        let mut all_lines = Vec::new();
        let mut done = false;
        while Instant::now() < deadline {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(line) => {
                    if let Some(pos) = line.find("PHONE ") {
                        let clean = line[pos..].trim().to_owned();
                        println!("{clean}");
                        let parts: Vec<&str> = clean.split_whitespace().collect();
                        if parts.len() >= 3 {
                            if parts[1] == "ALL_DONE" {
                                done = true;
                                break;
                            }
                            results.insert(parts[1].to_owned(), clean.clone());
                        }
                    }
                    all_lines.push(line);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let _ = Command::new("xcrun")
            .args(["simctl", "terminate", &device.id, "dev.exact.appcode"])
            .status();
        let _ = child.kill();
        let _ = child.wait();

        assert!(
            done,
            "did not observe PHONE ALL_DONE on Simulator; captured:\n{}",
            all_lines.join("\n")
        );
        results
    };
    device.delete().expect("delete the Kotlin phone Simulator");

    for check in expected_checks {
        let line = results
            .get(check)
            .unwrap_or_else(|| panic!("missing PHONE {check} line; got: {results:?}"));
        assert!(
            line.starts_with(&format!("PHONE {check} OK:")),
            "check {check} failed on iOS Simulator: {line}"
        );
    }
}
