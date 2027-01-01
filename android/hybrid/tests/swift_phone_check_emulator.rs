//! Builds a standalone release Android APK (`dev.exact.appcode`) written in Swift (`app.swift`)
//! with direct functions (`Table`/record/`Void`/`String`/`DirectError`) called from `app.ts`, a
//! local SwiftPM package (`AndroidPhoneKit`) containing Swift + C++, Android Bionic POSIX APIs +
//! `import Foundation`, concurrent HTTP, 4,096-row `Table<T>`, Step 5a services (`timers`,
//! `life`, `secrets` + hardware keys, `files` + `blocking` + `watch`, `background`), Step 5b
//! networking (`http_stream`, `http_upload`, `http_transfer`, `websocket`, `tcp_udp`), and Step
//! 5c services (`packages`, `platform`, `streams`, `refresh`). Leaves the verified release APK in
//! `target/phone-check/android-swift/`, verifies all 20 `PHONE <check> OK:` lines on a freshly
//! created and deleted arm64-v8a Android emulator, and runs all 12 `app-library/fixtures/net_rules.rs`
//! rules plus the full `exact-library-swift-fixture` suite natively on the same Android emulator.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn sdk_root() -> PathBuf {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = std::env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return p;
            }
        }
    }
    PathBuf::from(std::env::var_os("HOME").expect("HOME")).join("Library/Android/sdk")
}

fn adb_bin() -> PathBuf {
    let bin = sdk_root().join("platform-tools/adb");
    if bin.is_file() {
        bin
    } else {
        PathBuf::from("adb")
    }
}

fn adb(serial: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(adb_bin())
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .expect("invoke adb");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn pick_free_emulator_port() -> u16 {
    let out = Command::new(adb_bin())
        .arg("devices")
        .output()
        .expect("adb devices");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut port = 5576u16;
    while port <= 5598 {
        if !text.contains(&format!("emulator-{port}")) {
            return port;
        }
        port += 2;
    }
    panic!("no free Android emulator port in 5576..=5598:\n{text}");
}

struct OwnedEmulator {
    name: String,
    serial: String,
    avd_ini: PathBuf,
    avd_dir: PathBuf,
    child: Option<Child>,
}

impl OwnedEmulator {
    fn boot_fresh() -> Self {
        let sdk = sdk_root();
        let emu_bin = sdk.join("emulator/emulator");
        assert!(emu_bin.is_file(), "missing {}", emu_bin.display());
        let sys_rel = "system-images/android-36.1/google_apis_playstore/arm64-v8a/";
        assert!(
            sdk.join(sys_rel).is_dir(),
            "missing {}",
            sdk.join(sys_rel).display()
        );

        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        let avd_root = home.join(".android/avd");
        fs::create_dir_all(&avd_root).unwrap();
        let name = format!("exact_swift_phone_{}", std::process::id());
        let avd_ini = avd_root.join(format!("{name}.ini"));
        let avd_dir = avd_root.join(format!("{name}.avd"));
        fs::create_dir_all(&avd_dir).unwrap();

        fs::write(
            &avd_ini,
            format!(
                "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/{name}.avd\ntarget=android-36.1\n",
                avd_dir.display()
            ),
        )
        .unwrap();
        fs::write(
            avd_dir.join("config.ini"),
            format!(
                "AvdId={name}\n\
                 PlayStore.enabled=true\n\
                 abi.type=arm64-v8a\n\
                 avd.ini.displayname={name}\n\
                 avd.ini.encoding=UTF-8\n\
                 disk.dataPartition.size=2G\n\
                 fastboot.forceColdBoot=yes\n\
                 fastboot.forceFastBoot=no\n\
                 hw.accelerometer=yes\n\
                 hw.arc=false\n\
                 hw.audioInput=no\n\
                 hw.battery=yes\n\
                 hw.camera.back=emulated\n\
                 hw.camera.front=emulated\n\
                 hw.cpu.arch=arm64\n\
                 hw.cpu.ncore=2\n\
                 hw.dPad=no\n\
                 hw.device.manufacturer=Generic\n\
                 hw.device.name=medium_phone\n\
                 hw.gps=yes\n\
                 hw.gpu.enabled=yes\n\
                 hw.gpu.mode=swiftshader_indirect\n\
                 hw.initialOrientation=portrait\n\
                 hw.keyboard=yes\n\
                 hw.lcd.density=420\n\
                 hw.lcd.height=2400\n\
                 hw.lcd.width=1080\n\
                 hw.mainKeys=no\n\
                 hw.ramSize=2048\n\
                 hw.sdCard=yes\n\
                 hw.trackBall=no\n\
                 image.sysdir.1={sys_rel}\n\
                 sdcard.size=256M\n\
                 showDeviceFrame=no\n\
                 tag.display=Google Play\n\
                 tag.id=google_apis_playstore\n\
                 target=android-36.1\n\
                 vm.heapSize=336\n"
            ),
        )
        .unwrap();

        let port = pick_free_emulator_port();
        let serial = format!("emulator-{port}");
        let child = Command::new(&emu_bin)
            .args([
                "-avd",
                &name,
                "-port",
                &port.to_string(),
                "-no-window",
                "-no-audio",
                "-no-boot-anim",
                "-no-snapshot",
                "-no-snapshot-save",
                "-gpu",
                "swiftshader_indirect",
            ])
            .env("ANDROID_HOME", &sdk)
            .env("ANDROID_SDK_ROOT", &sdk)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn Android emulator");

        let mut owned = Self {
            name,
            serial,
            avd_ini,
            avd_dir,
            child: Some(child),
        };
        owned.wait_boot(Duration::from_secs(240));
        owned
    }

    fn wait_boot(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    panic!("emulator {} exited prematurely with {status}", self.name);
                }
            }
            let (ok, out, _) = adb(&self.serial, &["shell", "getprop", "sys.boot_completed"]);
            if ok && out.trim() == "1" {
                let (pm_ok, pm_out, _) = adb(&self.serial, &["shell", "pm", "path", "android"]);
                if pm_ok && pm_out.contains("package:") {
                    let _ = adb(
                        &self.serial,
                        &["shell", "input", "keyevent", "KEYCODE_WAKEUP"],
                    );
                    let _ = adb(&self.serial, &["shell", "wm", "dismiss-keyguard"]);
                    return;
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
        panic!("timed out waiting for {} ({})", self.name, self.serial);
    }
}

impl Drop for OwnedEmulator {
    fn drop(&mut self) {
        let _ = adb(&self.serial, &["emu", "kill"]);
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(15);
            while Instant::now() < deadline {
                if child.try_wait().ok().flatten().is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.avd_ini);
        let _ = fs::remove_dir_all(&self.avd_dir);
    }
}

fn find_cached_gradle_bin() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let dists = home.join(".gradle/wrapper/dists");
    let entries = fs::read_dir(&dists).ok()?;
    for e in entries.flatten() {
        for hash in fs::read_dir(e.path()).into_iter().flatten().flatten() {
            for inner in fs::read_dir(hash.path()).into_iter().flatten().flatten() {
                let bin = inner.path().join("bin");
                if bin.join("gradle").is_file() {
                    return Some(bin);
                }
            }
        }
    }
    None
}

fn parse_cargo_test_executables(stdout: &str) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    for line in stdout.lines() {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if v.get("reason").and_then(|r| r.as_str()) != Some("compiler-artifact") {
            continue;
        }
        let Some(name) = v.pointer("/target/name").and_then(|n| n.as_str()) else {
            continue;
        };
        let Some(exe) = v.get("executable").and_then(|e| e.as_str()) else {
            continue;
        };
        out.insert(name.to_owned(), PathBuf::from(exe));
    }
    out
}

const CONTRACT: &str = r#"type Order = {
  price: number,
  quantity: number,
  active: bool,
  name: string,
}

type DirectSummary = {
  amount: number,
  count: number,
}

type Price = {
  amount: number,
  currency: string,
}

type ProbeLine = {
  id: string,
  line: string,
}

component App:
  state streamIds: string[] = ["a", "bb"]
  resource directCheck = checkDirect(50) as shape string else empty()
  resource auto = runAuto(directCheck) as shape ProbeLine[] else empty()
  resource livePrice = streamPrice() as shape Price
  resource liveTicks = streamTicks() as shape number
  resource liveRows = streamRows() as shape Order[] else empty()
  resource liveBytes = streamBytes() as shape string else empty()
  resource liveCounts = streamCount(id) for id in streamIds as shape number
  resource liveSilent = streamSilent() as shape number
  resource streamsCheck = checkStreams(`${livePrice.amount}:${livePrice.currency}|${liveTicks}|${liveRows.length}|${liveBytes}|${liveCounts.join(",")}|${failed(liveSilent)}`) as shape string else empty()
  resource refreshVal = readRefresh() as shape string else empty()
  resource done = reportAllDone(auto.length, streamsCheck, refreshVal) as shape string else empty()
  mutation bgRefreshOut as shape string
  mutation bgProcessOut as shape string
  action runBgRefresh:
    send bgRefreshOut = bgRefresh()
  action runBgProcess:
    send bgProcessOut = bgProcess()
  view:
    scroll width="100%" height="100%":
      column gap=8 padding=16:
        text "Exact Swift App Code Android Phone Check"
        text done
        for row in auto key=row.id:
          text row.line
"#;

const APP_TS: &str = r#"import { summarizeDirect, pingDirect, greetDirect, checkDirectErr } from "exact:app";
import { table } from "exact:table";

export function checkDirect(least: number): string {
  const orders = table.Order([
    { price: 20, quantity: 3, active: true, name: "cheap" },
    { price: 55, quantity: 2, active: true, name: "alpha" },
    { price: 80, quantity: 1, active: false, name: "off" },
    { price: 60, quantity: 3, active: true, name: "beta" },
  ]);
  const out = summarizeDirect(orders, least);
  const voidVal = pingDirect(3);
  const g1 = greetDirect("héllo");
  const g2 = greetDirect("");
  let caught = false;
  try {
    checkDirectErr(-1);
  } catch {
    caught = true;
  }
  if (
    out.amount !== 290 ||
    out.count !== 2 ||
    voidVal !== undefined ||
    g1 !== "hi:héllo" ||
    g2 !== "" ||
    !caught
  ) {
    return `WRONG: amount=${out.amount} count=${out.count} void=${typeof voidVal} g1=${g1} g2len=${g2.length} caught=${caught}`;
  }
  return `amount=${out.amount} count=${out.count} void=ok greet=${g1} err=${caught}`;
}
"#;

const APP_JSON: &str = r#"{
  "name": "PhoneCheckSwift",
  "app": {
    "id": "dev.exact.appcode",
    "name": "PhoneCheckSwift"
  },
  "host": {
    "android": { "minSdkVersion": 29 }
  },
  "packages": ["@exact/device"],
  "permissions": {
    "android.permission.ACCESS_NETWORK_STATE": "Read network connectivity state for device package checks."
  },
  "grants": [
    "net.fetch http://127.0.0.1:18423",
    "net.websocket ws://127.0.0.1:18425",
    "secret.keep phone_secret",
    "secret.keep enclave_key",
    "secret.keep peer_key",
    "background.sync"
  ],
  "background_tasks": [
    { "id": "refresh", "kind": "refresh", "handler": "bgRefresh" },
    { "id": "process", "kind": "processing", "handler": "bgProcess" }
  ],
  "code": {
    "swift": {
      "packages": [
        { "path": "Packages/AndroidPhoneKit" }
      ]
    }
  }
}"#;

const APP_SWIFT: &str = include_str!("fixtures/swift_phone_check.swift");

#[test]
#[ignore = "builds standalone release Swift Android APK (dev.exact.appcode) in target/phone-check/android-swift and verifies all 20 checks plus all 12 net_rules and fixture tests on a fresh emulator"]
fn swift_standalone_release_phone_check_and_net_rules_on_android_emulator() {
    let root = repo_root();
    let status = Command::new("cargo")
        .args([
            "build",
            "--offline",
            "--manifest-path",
            root.join("Cargo.toml").to_str().unwrap(),
            "--profile",
            "host-dev",
            "--bins",
            "-p",
            "exact-android-tool",
            "-p",
            "contract",
            "-p",
            "exact-core-link",
            "-p",
            "exact-js-ts-build",
        ])
        .status()
        .expect("build host-dev tools");
    assert!(status.success(), "building host-dev tools failed");

    let dir = tempfile::tempdir().unwrap();
    let app_dir = dir.path().join("phone-check-swift");
    let work_dir = dir.path().join("work");
    let pkg_dir = app_dir.join("Packages/AndroidPhoneKit");
    fs::create_dir_all(app_dir.join("assets")).unwrap();
    fs::create_dir_all(&work_dir).unwrap();
    fs::create_dir_all(pkg_dir.join("Sources/AndroidPhoneCxx/include")).unwrap();
    fs::create_dir_all(pkg_dir.join("Sources/AndroidPhoneKit")).unwrap();

    fs::write(
        pkg_dir.join("Package.swift"),
        r#"// swift-tools-version: 6.0
import PackageDescription
let package = Package(
  name: "AndroidPhoneKit",
  products: [.library(name: "AndroidPhoneKit", targets: ["AndroidPhoneKit"])],
  targets: [
    .target(name: "AndroidPhoneCxx", publicHeadersPath: "include"),
    .target(name: "AndroidPhoneKit", dependencies: ["AndroidPhoneCxx"]),
  ]
)
"#,
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/AndroidPhoneCxx/include/android_phone_cxx.h"),
        "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint android_phone_cxx_sum(void);\n#ifdef __cplusplus\n}\n#endif\n",
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/AndroidPhoneCxx/android_phone_cxx.cpp"),
        "#include \"android_phone_cxx.h\"\n#include <vector>\nextern \"C\" int android_phone_cxx_sum(void) { std::vector<int> v = {600, 11}; return v[0] + v[1]; }\n",
    )
    .unwrap();
    fs::write(
        pkg_dir.join("Sources/AndroidPhoneKit/AndroidPhoneKit.swift"),
        "import AndroidPhoneCxx\npublic func androidPhoneKitSummary() -> String { \"swift+cxx=\\(android_phone_cxx_sum())\" }\n",
    )
    .unwrap();

    fs::write(
        app_dir.join("assets/probe.txt"),
        "exact-phone-check-asset-v1\n",
    )
    .unwrap();
    fs::write(app_dir.join("app.json"), APP_JSON).unwrap();
    fs::write(app_dir.join("app.contract"), CONTRACT).unwrap();
    fs::write(app_dir.join("app.ts"), APP_TS).unwrap();
    fs::write(app_dir.join("app.swift"), APP_SWIFT).unwrap();

    let cache = dir.path().join("cache");
    let ts_tools_dir = cache.join("exact/ts-tools");
    fs::create_dir_all(ts_tools_dir.join("bin")).unwrap();
    let cached_ts_tools =
        PathBuf::from(std::env::var_os("HOME").expect("HOME")).join(".cache/exact/ts-tools");
    if let Ok(entries) = fs::read_dir(&cached_ts_tools) {
        for entry in entries.flatten() {
            let dst = ts_tools_dir.join(entry.file_name());
            if !dst.exists() {
                #[cfg(unix)]
                let _ = std::os::unix::fs::symlink(entry.path(), &dst);
            }
        }
    }
    fs::copy(
        root.join("target/host-dev/exact-ts-build"),
        ts_tools_dir.join("bin/exact-ts-build"),
    )
    .expect("stage exact-ts-build");

    // 1. Build & verify release APK directly into target/phone-check/android-swift/PhoneCheckSwift.apk.
    let out_dir = root.join("target/phone-check/android-swift");
    fs::create_dir_all(&out_dir).unwrap();
    let out_apk = out_dir.join("PhoneCheckSwift.apk");
    let extra_gradle = find_cached_gradle_bin();
    let mut build_cmd = Command::new(root.join("android/hybrid/build.sh"));
    build_cmd
        .arg(&app_dir)
        .args([
            "--abis",
            "arm64-v8a",
            "--profile",
            "release",
            "--core",
            "--out",
        ])
        .arg(&out_apk)
        .env("EXACT_APP_CODE_WORK", &work_dir)
        .env("XDG_CACHE_HOME", &cache);
    if let Some(p) = extra_gradle.as_deref() {
        let cur = std::env::var("PATH").unwrap_or_default();
        build_cmd.env("PATH", format!("{}:{cur}", p.display()));
    }
    let build_out = build_cmd.output().expect("run android/hybrid/build.sh");
    assert!(
        build_out.status.success(),
        "release Swift Android APK build failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr),
    );
    assert!(out_apk.is_file(), "missing {}", out_apk.display());
    eprintln!(
        "staged release Swift Android APK at {} ({} bytes)",
        out_apk.display(),
        fs::metadata(&out_apk).unwrap().len()
    );

    // 2. Build the aarch64-linux-android Swift fixture tests (all 12 net_rules + swift + swift_5bc).
    let sdk = sdk_root();
    let mut ndk_bins: Vec<PathBuf> = fs::read_dir(sdk.join("ndk"))
        .unwrap()
        .flatten()
        .map(|e| e.path().join("toolchains/llvm/prebuilt/darwin-x86_64/bin"))
        .filter(|p| p.join("aarch64-linux-android29-clang").is_file())
        .collect();
    ndk_bins.sort();
    let ndk_bin = ndk_bins.pop().expect("Android NDK clang");
    let clang29 = ndk_bin.join("aarch64-linux-android29-clang");
    let ar = ndk_bin.join("llvm-ar");
    let fixture_build = Command::new("cargo")
        .args([
            "test",
            "--offline",
            "--no-run",
            "--message-format=json",
            "--target",
            "aarch64-linux-android",
            "-p",
            "exact-library-swift-fixture",
            "--test",
            "swift_net_rules",
            "--test",
            "swift",
            "--test",
            "swift_5bc",
        ])
        .current_dir(&root)
        .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &clang29)
        .env("CC_aarch64_linux_android", &clang29)
        .env("AR_aarch64_linux_android", &ar)
        .output()
        .expect("build Android Swift fixture tests");
    assert!(
        fixture_build.status.success(),
        "Android Swift fixture build failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&fixture_build.stdout),
        String::from_utf8_lossy(&fixture_build.stderr),
    );
    let bins = parse_cargo_test_executables(&String::from_utf8_lossy(&fixture_build.stdout));
    let net_rules_bin = bins
        .get("swift_net_rules")
        .expect("missing swift_net_rules executable")
        .clone();
    let swift_5bc_bin = bins
        .get("swift_5bc")
        .expect("missing swift_5bc executable")
        .clone();
    let swift_bin = bins.get("swift").expect("missing swift executable").clone();

    // 3. Boot ONE fresh Android emulator, run PhoneCheckSwift.apk + all Android Swift fixture tests.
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
    let pkg_id = "dev.exact.appcode";
    let emu = OwnedEmulator::boot_fresh();

    // 3a. Run the 12 net_rules, 2 swift_5bc, and 40 swift tests natively on Android Bionic.
    for (label, bin) in [
        ("swift_net_rules", &net_rules_bin),
        ("swift_5bc", &swift_5bc_bin),
        ("swift", &swift_bin),
    ] {
        let remote = format!("/data/local/tmp/exact_{label}");
        let (pok, pout, perr) = adb(&emu.serial, &["push", bin.to_str().unwrap(), &remote]);
        assert!(pok, "adb push {label} failed:\n{pout}\n{perr}");
        let _ = adb(&emu.serial, &["shell", "chmod", "+x", &remote]);
        let (rok, rout, rerr) = adb(&emu.serial, &["shell", &remote]);
        let _ = adb(&emu.serial, &["shell", "rm", "-f", &remote]);
        println!("=== Android {label} ===\n{rout}");
        assert!(
            rok && rout.contains("test result: ok.") && !rout.contains(" 0 passed"),
            "Android {label} failed:\nstdout:\n{rout}\nstderr:\n{rerr}"
        );
    }

    // 3b. Install and run the standalone release PhoneCheckSwift.apk.
    let _ = adb(&emu.serial, &["uninstall", pkg_id]);
    let (ok, out, err) = adb(&emu.serial, &["install", "-r", out_apk.to_str().unwrap()]);
    assert!(ok, "adb install failed:\n{out}\n{err}");
    let _ = adb(&emu.serial, &["logcat", "-c"]);
    let activity = format!("{pkg_id}/exact.android.ExactActivity");
    let (sok, sout, serr) = adb(
        &emu.serial,
        &["shell", "am", "start", "-W", "-n", &activity],
    );
    assert!(sok, "am start failed:\n{sout}\n{serr}");

    let deadline = Instant::now() + Duration::from_secs(90);
    let mut results: BTreeMap<String, String> = BTreeMap::new();
    let mut done = false;
    while Instant::now() < deadline {
        let (_, log, _) = adb(
            &emu.serial,
            &["logcat", "-d", "-s", "EXACT_PHONE:I", "AndroidRuntime:E"],
        );
        if log.contains("FATAL EXCEPTION") {
            panic!("Swift phone-check crashed on emulator:\n{log}");
        }
        for line in log.lines() {
            if let Some(pos) = line.find("PHONE ") {
                let clean = line[pos..].trim().to_owned();
                let parts: Vec<&str> = clean.split_whitespace().collect();
                if parts.len() >= 3 {
                    if parts[1] == "ALL_DONE" {
                        done = true;
                    } else {
                        results.insert(parts[1].to_owned(), clean);
                    }
                }
            }
        }
        if done {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }
    let all_ok = done
        && expected_checks.iter().all(|check| {
            results
                .get(*check)
                .is_some_and(|line| line.starts_with(&format!("PHONE {check} OK:")))
        });
    if !all_ok {
        let (_, errs, _) = adb(&emu.serial, &["logcat", "-d", "*:W"]);
        for line in errs.lines() {
            if line.contains(pkg_id)
                || line.contains("EXACT_PHONE")
                || line.contains("DEBUG")
                || line.contains("FATAL")
            {
                eprintln!("[logcat:W] {line}");
            }
        }
    }
    let _ = adb(&emu.serial, &["shell", "am", "force-stop", pkg_id]);
    let _ = adb(&emu.serial, &["uninstall", pkg_id]);

    for check in expected_checks {
        if let Some(line) = results.get(check) {
            println!("{line}");
        }
    }
    assert!(done, "did not observe PHONE ALL_DONE; got: {results:?}");
    for check in expected_checks {
        let line = results
            .get(check)
            .unwrap_or_else(|| panic!("missing PHONE {check} line; got: {results:?}"));
        assert!(
            line.starts_with(&format!("PHONE {check} OK:")),
            "check {check} failed on Android emulator: {line}"
        );
    }
}
