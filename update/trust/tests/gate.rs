//! Integration tests for `exact-update-trust-gate`'s Cargo build-script gate.

mod common;

use common::{IsolatedCargoHome, Json, JsonParser, TempDir};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("update/trust is two levels below repo root")
        .to_path_buf()
}

fn gate_dir() -> PathBuf {
    // Naming `tools/update-trust-gate` lets `scripts/affected.mjs` select this test on gate edits.
    repo_root().join("tools/update-trust-gate")
}

fn write_fixture_workspace(root: &Path) {
    let gate = gate_dir();
    let gate_toml = serde_path(&gate);
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"store-a\", \"store-zero\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(root.join("store-a/src")).unwrap();
    std::fs::write(
        root.join("store-a/Cargo.toml"),
        format!(
            "[package]\nname = \"store-a\"\nversion = \"0.1.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\n\n[build-dependencies]\nexact-update-trust-gate = {{ path = {gate_toml} }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("store-a/build.rs"),
        "extern crate exact_update_trust_gate as _;\nfn main() {}\n",
    )
    .unwrap();
    std::fs::write(root.join("store-a/src/lib.rs"), "").unwrap();

    std::fs::create_dir_all(root.join("store-zero/src")).unwrap();
    std::fs::write(
        root.join("store-zero/Cargo.toml"),
        "[package]\nname = \"store-zero\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(root.join("store-zero/src/lib.rs"), "").unwrap();
}

fn serde_path(path: &Path) -> String {
    let raw = path.to_str().expect("UTF-8 manifest path");
    format!("\"{}\"", raw.replace('\\', "\\\\").replace('"', "\\\""))
}

fn cargo_check(
    workspace: &Path,
    target_dir: &Path,
    build_dir: &Path,
    pkg: &str,
    envs: &[(&str, &str)],
) -> Output {
    let lock = workspace.join("Cargo.lock");
    cargo_cmd(
        workspace,
        target_dir,
        build_dir,
        Some(&lock),
        &["check", "--offline", "-p", pkg],
        envs,
    )
}

fn cargo_cmd(
    workspace: &Path,
    target_dir: &Path,
    build_dir: &Path,
    lockfile: Option<&Path>,
    args: &[&str],
    envs: &[(&str, &str)],
) -> Output {
    let cargo_home = IsolatedCargoHome::new();
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args(args)
        .current_dir(workspace)
        .env("CARGO_HOME", cargo_home.path())
        .env("CARGO_TARGET_DIR", target_dir)
        .env("CARGO_BUILD_BUILD_DIR", build_dir)
        .env("CARGO_BUILD_TARGET", "host-tuple")
        .env_remove("CARGO_RESOLVER_LOCKFILE_PATH");
    if let Some(lock) = lockfile {
        cmd.env("CARGO_RESOLVER_LOCKFILE_PATH", lock);
    }
    for name in [
        "EXACT_UPDATE_TRUST",
        "EXACT_UPDATE_TRUST_GATE",
        "EXACT_UPDATE_RECEIPT",
        "EXACT_UPDATE_GENESIS",
        "EXACT_BAKE_ANALYSIS",
        "EXACT_APPSTORE",
        "SDKROOT",
        "RUSTFLAGS",
        "CARGO_BUILD_RUSTFLAGS",
    ] {
        cmd.env_remove(name);
    }
    cmd.env("CARGO_ENCODED_RUSTFLAGS", "");
    for (k, v) in envs {
        cmd.env(k, v);
    }
    cmd.output().expect("spawn cargo")
}

fn find_build_script_binary(build_dir: &Path) -> PathBuf {
    let build_root = build_dir.join("debug/build");
    let entries = std::fs::read_dir(&build_root).expect("read debug/build");
    let mut stack: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("exact-update-trust-gate"))
        })
        .collect();
    while let Some(dir) = stack.pop() {
        let Ok(children) = std::fs::read_dir(&dir) else {
            continue;
        };
        for child in children.flatten() {
            let path = child.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "build-script-build"
                || name == "build_script_build"
                || name == "build-script-build.exe"
                || name == "build_script_build.exe"
            {
                return path;
            }
        }
    }
    panic!(
        "could not locate compiled exact-update-trust-gate build script under {}",
        build_root.display()
    );
}

#[test]
fn gate_enforces_production_inputs_and_skips_gate_tests_and_store_zero() {
    let dir = TempDir::new("env");
    write_fixture_workspace(&dir);
    let target = dir.join("target");
    let build_dir = dir.join("build");
    let fixture_lock = dir.join("Cargo.lock");
    let gate_lock = gate_dir().join("Cargo.lock");
    let gate_manifest = gate_dir().join("Cargo.toml");
    let gate_manifest = gate_manifest.to_str().expect("UTF-8 gate manifest");

    // Standalone unit tests of the gate crate pass under production trust even with
    // EXACT_UPDATE_TRUST_GATE=1, and `--all-targets` passes under production trust when idle.
    for (args, envs) in [
        (
            &[
                "test",
                "--offline",
                "--locked",
                "--manifest-path",
                gate_manifest,
            ][..],
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            &[
                "test",
                "--offline",
                "--locked",
                "--all-targets",
                "--manifest-path",
                gate_manifest,
            ][..],
            &[("EXACT_UPDATE_TRUST", "production")][..],
        ),
    ] {
        let gate_test = cargo_cmd(&dir, &target, &build_dir, Some(&gate_lock), args, envs);
        assert!(
            gate_test.status.success(),
            "cargo {} must pass under production trust:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&gate_test.stderr)
        );
    }

    // Without EXACT_UPDATE_TRUST_GATE=1, ordinary Cargo checks (including `--all-features`) never
    // demand a receipt even under production trust.
    for extra in [&[][..], &["--all-features"][..]] {
        let mut args = vec!["check", "--offline", "-p", "store-a"];
        args.extend_from_slice(extra);
        let idle = cargo_cmd(
            &dir,
            &target,
            &build_dir,
            Some(&fixture_lock),
            &args,
            &[("EXACT_UPDATE_TRUST", "production")],
        );
        assert!(
            idle.status.success(),
            "cargo {} without EXACT_UPDATE_TRUST_GATE must stay idle:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&idle.stderr)
        );
    }

    // With EXACT_UPDATE_TRUST_GATE=1, checking a dependent or the standalone gate's `--lib` target
    // refuses missing production inputs in exact-update-trust-gate.
    let gate_scratch_dir = target.join("gate");
    std::fs::create_dir_all(&gate_scratch_dir).unwrap();
    let gate_scratch_lock = gate_scratch_dir.join("Cargo.lock");
    for (label, out) in [
        (
            "dependent",
            cargo_check(
                &dir,
                &target,
                &build_dir,
                "store-a",
                &[
                    ("EXACT_UPDATE_TRUST", "production"),
                    ("EXACT_UPDATE_TRUST_GATE", "1"),
                ],
            ),
        ),
        (
            "gate --lib",
            cargo_cmd(
                &dir,
                &target,
                &build_dir,
                Some(&gate_scratch_lock),
                &[
                    "check",
                    "--offline",
                    "--manifest-path",
                    gate_manifest,
                    "--lib",
                ],
                &[
                    ("EXACT_UPDATE_TRUST", "production"),
                    ("EXACT_UPDATE_TRUST_GATE", "android"),
                ],
            ),
        ),
    ] {
        assert!(
            !out.status.success(),
            "{label}: expected failure without receipt or genesis"
        );
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            stderr.contains("exact-update-trust-gate"),
            "{label}: {stderr}"
        );
        assert!(
            stderr.contains(
                "production embedding requires EXACT_UPDATE_RECEIPT naming its authenticated publisher receipt; a new stream must explicitly set EXACT_UPDATE_GENESIS=1 (developer builds use EXACT_UPDATE_TRUST=development)"
            ),
            "{label}: {stderr}"
        );
    }

    // Re-running standalone tests after a refusal in the same directories still passes.
    let gate_test_after = cargo_cmd(
        &dir,
        &target,
        &build_dir,
        Some(&gate_lock),
        &[
            "test",
            "--offline",
            "--locked",
            "--manifest-path",
            gate_manifest,
        ],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(
        gate_test_after.status.success(),
        "standalone --all-targets test must still pass after refusal:\n{}",
        String::from_utf8_lossy(&gate_test_after.stderr)
    );

    // Explicitly empty EXACT_UPDATE_RECEIPT="" fails even when EXACT_UPDATE_GENESIS=1 is set,
    // preserving receipt precedence over genesis.
    for (label, envs) in [
        (
            "empty-receipt",
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_RECEIPT", ""),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            "empty-receipt-with-genesis",
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_RECEIPT", ""),
                ("EXACT_UPDATE_GENESIS", "1"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
    ] {
        let empty_receipt = cargo_check(&dir, &target, &build_dir, "store-a", envs);
        assert!(
            !empty_receipt.status.success(),
            "{label}: expected failure for empty receipt"
        );
        let stderr = String::from_utf8_lossy(&empty_receipt.stderr);
        assert!(
            stderr.contains(exact_update_trust::EMPTY_RECEIPT_ERR),
            "{label}: {stderr}"
        );
    }

    // Invalid EXACT_UPDATE_TRUST fails with exact-bake's wording.
    let invalid = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-a",
        &[
            ("EXACT_UPDATE_TRUST", "staging"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(!invalid.status.success());
    let stderr = String::from_utf8_lossy(&invalid.stderr);
    assert!(
        stderr.contains("EXACT_UPDATE_TRUST must be production or development"),
        "{stderr}"
    );

    // Passing inputs: genesis, receipt path (authentication stays in bake), analysis, dev, unset.
    for (label, envs) in [
        (
            "genesis",
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
                ("EXACT_UPDATE_GENESIS", "1"),
            ][..],
        ),
        (
            "receipt",
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
                ("EXACT_UPDATE_RECEIPT", "/nonexistent/receipt.json"),
            ][..],
        ),
        (
            "analysis",
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
                ("EXACT_BAKE_ANALYSIS", "1"),
            ][..],
        ),
        (
            "development",
            &[
                ("EXACT_UPDATE_TRUST", "development"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        ("unset", &[("EXACT_UPDATE_TRUST_GATE", "1")][..]),
    ] {
        let out = cargo_check(&dir, &target, &build_dir, "store-a", envs);
        assert!(
            out.status.success(),
            "{label} should pass gate:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // Re-running in the same warm target dir after removing genesis must re-run build.rs and fail.
    let rerun_missing = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-a",
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(
        !rerun_missing.status.success(),
        "rerun-if-env-changed must re-trigger failure after genesis is removed"
    );

    // Updater-free crate without the gate is never refused.
    let zero = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-zero",
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(
        zero.status.success(),
        "store-zero must pass under production trust:\n{}",
        String::from_utf8_lossy(&zero.stderr)
    );
}

#[test]
fn gate_honors_cargo_config_env_with_single_decision_path() {
    let dir = TempDir::new("config");
    write_fixture_workspace(&dir);
    let target = dir.join("target");
    let build_dir = dir.join("build");
    let config_dir = dir.join(".cargo");
    std::fs::create_dir_all(&config_dir).unwrap();

    // Production trust supplied only by .cargo/config.toml [env] refuses missing inputs.
    std::fs::write(
        config_dir.join("config.toml"),
        "[env]\nEXACT_UPDATE_TRUST = \"production\"\n",
    )
    .unwrap();
    let refused = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-a",
        &[("EXACT_UPDATE_TRUST_GATE", "1")],
    );
    assert!(!refused.status.success());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(
        stderr.contains("production embedding requires EXACT_UPDATE_RECEIPT"),
        "{stderr}"
    );

    // Updater-free crate passes even when .cargo/config.toml sets production trust.
    let zero = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-zero",
        &[("EXACT_UPDATE_TRUST_GATE", "1")],
    );
    assert!(
        zero.status.success(),
        "store-zero must pass with config.toml production trust:\n{}",
        String::from_utf8_lossy(&zero.stderr)
    );

    // Genesis supplied by .cargo/config.toml [env] passes even when shell omits it.
    std::fs::write(
        config_dir.join("config.toml"),
        "[env]\nEXACT_UPDATE_TRUST = \"production\"\nEXACT_UPDATE_GENESIS = \"1\"\n",
    )
    .unwrap();
    let admitted = cargo_check(
        &dir,
        &target,
        &build_dir,
        "store-a",
        &[("EXACT_UPDATE_TRUST_GATE", "1")],
    );
    assert!(
        admitted.status.success(),
        "config.toml genesis must pass:\n{}",
        String::from_utf8_lossy(&admitted.stderr)
    );
}

#[test]
fn gate_build_script_skips_mac_appstore_only_on_macos() {
    let dir = TempDir::new("appstore");
    write_fixture_workspace(&dir);
    let target = dir.join("target");
    let build_dir = dir.join("build");

    // Compile the build script binary once via a passing check into a fixture-owned build dir.
    let built = cargo_check(&dir, &target, &build_dir, "store-a", &[]);
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let script = find_build_script_binary(&build_dir);

    let run = |args: &[&str], envs: &[(&str, &str)]| {
        let mut cmd = Command::new(&script);
        cmd.args(args);
        for name in [
            "CARGO_PRIMARY_PACKAGE",
            "CARGO_CFG_TARGET_OS",
            "EXACT_APPSTORE",
            "EXACT_UPDATE_TRUST",
            "EXACT_UPDATE_TRUST_GATE",
            "EXACT_UPDATE_RECEIPT",
            "EXACT_UPDATE_GENESIS",
            "EXACT_BAKE_ANALYSIS",
        ] {
            cmd.env_remove(name);
        }
        for (k, v) in envs {
            cmd.env(k, v);
        }
        cmd.output().expect("run build script")
    };

    // Idle mode (EXACT_UPDATE_TRUST_GATE unset): registers no trust/receipt/genesis/analysis/appstore
    // watches so normal host builds stay fresh across analysis -> receipt transitions.
    let idle = run(
        &[],
        &[
            ("CARGO_CFG_TARGET_OS", "macos"),
            ("EXACT_UPDATE_TRUST", "production"),
        ],
    );
    assert!(idle.status.success());
    let idle_out = String::from_utf8_lossy(&idle.stdout);
    let idle_lines: Vec<&str> = idle_out.lines().collect();
    assert_eq!(
        idle_lines,
        vec![
            "cargo::rerun-if-changed=build.rs",
            "cargo::rerun-if-changed=../../update/trust/src/lib.rs",
            "cargo::rustc-check-cfg=cfg(exact_update_trust_refused)",
            "cargo::rerun-if-env-changed=EXACT_UPDATE_TRUST_GATE",
        ],
        "idle build script must register no trust/receipt/genesis/analysis/appstore watches:\n{idle_out}"
    );

    // Naming a target OS in EXACT_UPDATE_TRUST_GATE overrides host CARGO_CFG_TARGET_OS (needed
    // when cross-building iOS/watchOS on a macOS host with EXACT_APPSTORE=1).
    let ios_on_mac = run(
        &[],
        &[
            ("CARGO_CFG_TARGET_OS", "macos"),
            ("EXACT_APPSTORE", "1"),
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "ios"),
        ],
    );
    assert!(ios_on_mac.status.success());
    let ios_on_mac_out = String::from_utf8_lossy(&ios_on_mac.stdout);
    assert!(
        ios_on_mac_out.contains("cargo::rustc-cfg=exact_update_trust_refused"),
        "EXACT_UPDATE_TRUST_GATE=ios must refuse EXACT_APPSTORE=1 even on macOS host:\n{ios_on_mac_out}"
    );
    let mac_on_linux = run(
        &[],
        &[
            ("CARGO_CFG_TARGET_OS", "linux"),
            ("EXACT_APPSTORE", "1"),
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "macos"),
        ],
    );
    assert!(mac_on_linux.status.success());
    let mac_on_linux_out = String::from_utf8_lossy(&mac_on_linux.stdout);
    assert!(
        !mac_on_linux_out.contains("cargo::rustc-cfg=exact_update_trust_refused"),
        "EXACT_UPDATE_TRUST_GATE=macos must skip receipt under EXACT_APPSTORE=1:\n{mac_on_linux_out}"
    );

    // Mac App Store build on macOS watches EXACT_APPSTORE and emits no refusal cfg.
    let mas = run(
        &[],
        &[
            ("CARGO_CFG_TARGET_OS", "macos"),
            ("EXACT_APPSTORE", "1"),
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(
        mas.status.success(),
        "build script must exit 0:\n{}",
        String::from_utf8_lossy(&mas.stderr)
    );
    let stdout = String::from_utf8_lossy(&mas.stdout);
    assert!(
        stdout.contains("cargo::rustc-check-cfg=cfg(exact_update_trust_refused)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("cargo::rerun-if-env-changed=EXACT_APPSTORE"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("cargo::rustc-cfg=exact_update_trust_refused"),
        "EXACT_APPSTORE=1 on macos must not refuse:\n{stdout}"
    );

    // Invalid trust still refuses on Mac App Store builds with exact-bake's wording.
    let mas_bad_trust = run(
        &[],
        &[
            ("CARGO_CFG_TARGET_OS", "macos"),
            ("EXACT_APPSTORE", "1"),
            ("EXACT_UPDATE_TRUST", "staging"),
            ("EXACT_UPDATE_TRUST_GATE", "1"),
        ],
    );
    assert!(mas_bad_trust.status.success());
    let stdout = String::from_utf8_lossy(&mas_bad_trust.stdout);
    assert!(
        stdout.contains("cargo::rustc-cfg=exact_update_trust_refused"),
        "{stdout}"
    );
    assert!(
        stdout.contains("cargo::rustc-env=EXACT_UPDATE_TRUST_ERROR=EXACT_UPDATE_TRUST must be production or development"),
        "{stdout}"
    );

    // Non-macOS targets and non-1 EXACT_APPSTORE still require receipt or genesis.
    for (label, envs) in [
        (
            "macos-no-appstore",
            &[
                ("CARGO_CFG_TARGET_OS", "macos"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            "macos-appstore-0",
            &[
                ("CARGO_CFG_TARGET_OS", "macos"),
                ("EXACT_APPSTORE", "0"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            "ios-appstore-1",
            &[
                ("CARGO_CFG_TARGET_OS", "ios"),
                ("EXACT_APPSTORE", "1"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            "android-appstore-1",
            &[
                ("CARGO_CFG_TARGET_OS", "android"),
                ("EXACT_APPSTORE", "1"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
    ] {
        let out = run(&[], envs);
        assert!(out.status.success(), "{label}: build script must exit 0");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("cargo::rustc-cfg=exact_update_trust_refused"),
            "{label}: expected refusal cfg:\n{stdout}"
        );
        assert!(
            stdout.contains("cargo::rustc-env=EXACT_UPDATE_TRUST_ERROR=production embedding requires EXACT_UPDATE_RECEIPT"),
            "{label}: {stdout}"
        );
    }

    // Explicitly empty EXACT_UPDATE_RECEIPT="" refuses with EMPTY_RECEIPT_ERR even with genesis.
    for (label, envs) in [
        (
            "android-empty-receipt",
            &[
                ("CARGO_CFG_TARGET_OS", "android"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_RECEIPT", ""),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
        (
            "android-empty-receipt-with-genesis",
            &[
                ("CARGO_CFG_TARGET_OS", "android"),
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_UPDATE_RECEIPT", ""),
                ("EXACT_UPDATE_GENESIS", "1"),
                ("EXACT_UPDATE_TRUST_GATE", "1"),
            ][..],
        ),
    ] {
        let out = run(&[], envs);
        assert!(out.status.success(), "{label}: build script must exit 0");
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            stdout.contains("cargo::rustc-cfg=exact_update_trust_refused"),
            "{label}: expected refusal cfg:\n{stdout}"
        );
        assert!(
            stdout.contains(&format!(
                "cargo::rustc-env=EXACT_UPDATE_TRUST_ERROR={}",
                exact_update_trust::EMPTY_RECEIPT_ERR
            )),
            "{label}: {stdout}"
        );
    }

    // Direct `--check <target_os>` mode (linked Apple TypeScript bakes running outside Cargo).
    let direct_missing = run(
        &["--check", "macos"],
        &[("EXACT_UPDATE_TRUST", "production")],
    );
    assert_eq!(direct_missing.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&direct_missing.stderr).contains(
            "exact-update-trust-gate: production embedding requires EXACT_UPDATE_RECEIPT"
        ),
        "{}",
        String::from_utf8_lossy(&direct_missing.stderr)
    );
    for envs in [
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_RECEIPT", ""),
        ][..],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_RECEIPT", ""),
            ("EXACT_UPDATE_GENESIS", "1"),
        ][..],
    ] {
        let direct_empty = run(&["--check", "macos"], envs);
        assert_eq!(direct_empty.status.code(), Some(1));
        assert!(
            String::from_utf8_lossy(&direct_empty.stderr).contains(&format!(
                "exact-update-trust-gate: {}",
                exact_update_trust::EMPTY_RECEIPT_ERR
            )),
            "{}",
            String::from_utf8_lossy(&direct_empty.stderr)
        );
    }
    assert!(run(
        &["--check", "macos"],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_GENESIS", "1"),
        ],
    )
    .status
    .success());
    assert!(run(
        &["--check", "macos"],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_APPSTORE", "1"),
        ],
    )
    .status
    .success());
    assert_eq!(
        run(
            &["--check", "ios"],
            &[
                ("EXACT_UPDATE_TRUST", "production"),
                ("EXACT_APPSTORE", "1"),
            ],
        )
        .status
        .code(),
        Some(1)
    );
    assert_eq!(run(&["--unknown"], &[]).status.code(), Some(2));

    #[cfg(unix)]
    {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let mut cmd = Command::new(&script);
        for name in [
            "CARGO_PRIMARY_PACKAGE",
            "EXACT_APPSTORE",
            "EXACT_UPDATE_RECEIPT",
            "EXACT_UPDATE_GENESIS",
            "EXACT_BAKE_ANALYSIS",
        ] {
            cmd.env_remove(name);
        }
        cmd.env("CARGO_CFG_TARGET_OS", "android");
        cmd.env("EXACT_UPDATE_TRUST_GATE", "1");
        cmd.env("EXACT_UPDATE_TRUST", OsStr::from_bytes(b"prod\xff"));
        let non_utf8 = cmd.output().expect("run build script with non-UTF-8 trust");
        assert!(non_utf8.status.success());
        let stdout = String::from_utf8_lossy(&non_utf8.stdout);
        assert!(
            stdout.contains("cargo::rustc-cfg=exact_update_trust_refused"),
            "{stdout}"
        );
        assert!(
            stdout.contains(
                "cargo::rustc-env=EXACT_UPDATE_TRUST_ERROR=EXACT_UPDATE_TRUST is not UTF-8"
            ),
            "{stdout}"
        );
    }
}

#[test]
fn workspace_dependency_placement_matches_store_enabled_targets_only() {
    let root = repo_root();
    let canonical_root = std::fs::canonicalize(&root).expect("canonical repo root");
    let canonical_gate = std::fs::canonicalize(gate_dir()).expect("canonical gate dir");
    let cargo_home = IsolatedCargoHome::new();
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .env("CARGO_HOME", cargo_home.path())
        .env("CARGO_RESOLVER_LOCKFILE_PATH", root.join("Cargo.lock"))
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("cargo metadata --no-deps --locked");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).expect("UTF-8 metadata");
    let meta = JsonParser::parse(&stdout);
    let packages = meta
        .field("packages")
        .and_then(Json::as_array)
        .expect("metadata packages");

    let mut gate_dependents = BTreeSet::new();
    let mut saw_trust = false;
    let mut saw_linux_update = false;
    let mut seen_packages = BTreeSet::new();
    for pkg in packages {
        let name = pkg.field("name").and_then(Json::as_str).expect("pkg name");
        seen_packages.insert(name.to_owned());
        let deps = pkg
            .field("dependencies")
            .and_then(Json::as_array)
            .expect("pkg dependencies");
        if name == "exact-update-trust" {
            saw_trust = true;
            assert!(
                deps.is_empty(),
                "exact-update-trust must have zero dependencies: {deps:?}"
            );
        }
        assert_ne!(
            name, "exact-update-trust-gate",
            "exact-update-trust-gate must stay a standalone workspace excluded from root members"
        );
        if name == "exact-painted-update" {
            let dep_names: Vec<_> = deps
                .iter()
                .filter_map(|d| d.field("name").and_then(Json::as_str))
                .collect();
            assert!(
                !dep_names.contains(&"exact-update-trust-gate"),
                "exact-painted-update must stay ungated so authored build.rs scripts that set EXACT_UPDATE_GENESIS are never refused: {dep_names:?}"
            );
        }
        if name == "exact-linux-update" {
            saw_linux_update = true;
            let dep_names: Vec<_> = deps
                .iter()
                .filter_map(|d| d.field("name").and_then(Json::as_str))
                .collect();
            assert!(
                dep_names.contains(&"exact-painted-update"),
                "exact-linux-update must use ungated exact-painted-update: {dep_names:?}"
            );
        }
        for dep in deps {
            if dep.field("name").and_then(Json::as_str) != Some("exact-update-trust-gate") {
                continue;
            }
            assert_eq!(
                dep.field("kind").and_then(Json::as_str),
                Some("build"),
                "{name}: exact-update-trust-gate must live in [build-dependencies] only"
            );
            assert_eq!(
                dep.field("uses_default_features").and_then(Json::as_bool),
                Some(true),
                "{name}: exact-update-trust-gate dependency must keep default settings"
            );
            assert_eq!(
                dep.field("optional").and_then(Json::as_bool),
                Some(false),
                "{name}: exact-update-trust-gate dependency must be non-optional"
            );
            assert_eq!(
                dep.field("target").and_then(Json::as_str),
                None,
                "{name}: exact-update-trust-gate build dependency must be unconditional"
            );
            let dep_path = dep
                .field("path")
                .and_then(Json::as_str)
                .expect("exact-update-trust-gate path");
            assert_eq!(
                std::fs::canonicalize(dep_path).expect("canonical gate dep path"),
                canonical_gate,
                "{name}: exact-update-trust-gate must point at tools/update-trust-gate"
            );
            let manifest_path = std::fs::canonicalize(
                pkg.field("manifest_path")
                    .and_then(Json::as_str)
                    .expect("manifest_path"),
            )
            .expect("canonical manifest_path");
            let rel = manifest_path
                .strip_prefix(&canonical_root)
                .expect("workspace member inside repo root");
            let comps: Vec<_> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            assert!(
                comps.len() == 4
                    && comps[0] == "apps"
                    && matches!(comps[2].as_str(), "apple" | "linux" | "android" | "ios" | "macos")
                    && comps[3] == "Cargo.toml",
                "{name} ({}) is not an eligible native app shell under apps/<app>/<shell>/Cargo.toml",
                rel.display()
            );
            assert!(
                canonical_root
                    .join("apps")
                    .join(&comps[1])
                    .join("app.json")
                    .is_file(),
                "{name}: owning app must carry app.json"
            );
            let has_build_script =
                pkg.field("targets")
                    .and_then(Json::as_array)
                    .is_some_and(|targets| {
                        targets.iter().any(|t| {
                            t.field("kind").and_then(Json::as_array).is_some_and(|k| {
                                k.iter().any(|v| v.as_str() == Some("custom-build"))
                            })
                        })
                    });
            assert!(has_build_script, "{name}: gated shell must have a build.rs");
            gate_dependents.insert(name.to_owned());
        }
    }
    assert!(saw_trust, "workspace must include exact-update-trust");
    assert!(
        saw_linux_update,
        "workspace must include exact-linux-update"
    );

    // Inspect the standalone tools/update-trust-gate workspace: zero dependencies, no Cargo features.
    let gate_out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
        ])
        .arg(gate_dir().join("Cargo.toml"))
        .env("CARGO_HOME", cargo_home.path())
        .env(
            "CARGO_RESOLVER_LOCKFILE_PATH",
            gate_dir().join("Cargo.lock"),
        )
        .env_remove("CARGO_BUILD_TARGET")
        .output()
        .expect("cargo metadata for tools/update-trust-gate");
    assert!(
        gate_out.status.success(),
        "{}",
        String::from_utf8_lossy(&gate_out.stderr)
    );
    let gate_stdout = String::from_utf8(gate_out.stdout).expect("UTF-8 gate metadata");
    let gate_meta = JsonParser::parse(&gate_stdout);
    let gate_pkgs = gate_meta
        .field("packages")
        .and_then(Json::as_array)
        .expect("gate packages");
    assert_eq!(gate_pkgs.len(), 1);
    let gate_pkg = &gate_pkgs[0];
    assert_eq!(
        gate_pkg.field("name").and_then(Json::as_str),
        Some("exact-update-trust-gate")
    );
    assert!(
        gate_pkg
            .field("dependencies")
            .and_then(Json::as_array)
            .is_some_and(|d| d.is_empty()),
        "exact-update-trust-gate must have zero Cargo dependencies"
    );
    assert!(
        matches!(gate_pkg.field("features"), Some(Json::Object(map)) if map.is_empty()),
        "exact-update-trust-gate must declare no Cargo features so --all-features never enforces"
    );

    // Eligible store-enabled shells declare the gate; ineligible web, data, store-"0", and shared
    // host/bake crates do not, without locking the workspace to a fixed list of gated apps.
    for eligible in ["caltrain-apple", "caltrain-linux"] {
        assert!(
            gate_dependents.contains(eligible),
            "eligible store-enabled shell {eligible} must build-depend on exact-update-trust-gate: {gate_dependents:?}"
        );
    }
    for ineligible in [
        "caltrain-web",
        "caltrain-data",
        "fieldnotes-apple",
        "fieldnotes-linux",
        "fieldnotes-web",
        "exact-painted-update",
        "exact-apple-update",
        "exact-linux-update",
        "exact-bake",
    ] {
        assert!(
            seen_packages.contains(ineligible),
            "expected workspace fixture package {ineligible}"
        );
        assert!(
            !gate_dependents.contains(ineligible),
            "ineligible package {ineligible} must not depend on exact-update-trust-gate"
        );
    }
}

#[test]
fn external_workspace_gate_honors_config_lockfile_patch_and_edition_2015() {
    let dir = TempDir::new("external-lockfile");
    let gate = serde_path(&gate_dir());
    let gate_manifest = gate_dir().join("Cargo.toml");
    let gate_manifest = gate_manifest.to_str().expect("UTF-8 gate manifest");
    let custom_lock = dir.join("locks/Cargo.lock");
    std::fs::create_dir_all(dir.join("locks")).unwrap();
    std::fs::create_dir_all(dir.join("patched/src")).unwrap();
    std::fs::write(
        dir.join("patched/Cargo.toml"),
        "[package]\nname = \"local-patched\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("patched/src/lib.rs"),
        "pub fn ok() -> bool { true }\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("vendor/local-patched/src")).unwrap();
    std::fs::write(
        dir.join("vendor/local-patched/Cargo.toml"),
        "[package]\nname = \"local-patched\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("vendor/local-patched/src/lib.rs"),
        "pub fn ok() -> bool { false }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("vendor/local-patched/.cargo-checksum.json"),
        "{\"files\":{}}\n",
    )
    .unwrap();

    let lock_toml = serde_path(&custom_lock);
    std::fs::create_dir_all(dir.join(".cargo")).unwrap();
    std::fs::write(
        dir.join(".cargo/config.toml"),
        format!(
            "[resolver]\nlockfile-path = {lock_toml}\n\n\
             [source.crates-io]\nreplace-with = \"vendored-sources\"\n\
             [source.vendored-sources]\ndirectory = \"vendor\"\n\n\
             [patch.crates-io]\nlocal-patched = {{ path = \"patched\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"shell\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("shell/src")).unwrap();
    std::fs::write(
        dir.join("shell/Cargo.toml"),
        format!(
            "[package]\nname = \"shell\"\nversion = \"0.1.0\"\nedition = \"2015\"\nbuild = \"build.rs\"\n\n\
             [dependencies]\nlocal-patched = \"0.1.0\"\n\n\
             [build-dependencies]\nexact-update-trust-gate = {{ path = {gate} }}\n\n\
             [lints.rust]\nunused_crate_dependencies = \"deny\"\nunused_extern_crates = \"deny\"\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("shell/build.rs"),
        "extern crate exact_update_trust_gate as _;\nfn main() {}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("shell/src/lib.rs"),
        "extern crate local_patched;\npub fn ok() -> bool { self::local_patched::ok() }\n",
    )
    .unwrap();

    let target = dir.join("target");
    let build_dir = dir.join("build");
    let genlock = cargo_cmd(
        &dir,
        &target,
        &build_dir,
        None,
        &["generate-lockfile", "--offline"],
        &[],
    );
    assert!(
        genlock.status.success(),
        "{}",
        String::from_utf8_lossy(&genlock.stderr)
    );
    assert!(
        custom_lock.is_file(),
        "fixture .cargo/config.toml lockfile-path must be used"
    );
    let custom_lock_before = std::fs::read_to_string(&custom_lock).unwrap();

    // Ordinary Cargo checks (including `--all-features`) on a Rust 2015 shell with
    // unused_crate_dependencies = "deny" pass without a receipt when EXACT_UPDATE_TRUST_GATE is unset.
    for extra in [&[][..], &["--all-features"][..]] {
        let mut args = vec!["check", "--locked", "--offline", "-p", "shell"];
        args.extend_from_slice(extra);
        let idle = cargo_cmd(
            &dir,
            &target,
            &build_dir,
            None,
            &args,
            &[("EXACT_UPDATE_TRUST", "production")],
        );
        assert!(
            idle.status.success(),
            "cargo {} must stay idle without EXACT_UPDATE_TRUST_GATE:\n{}",
            args.join(" "),
            String::from_utf8_lossy(&idle.stderr)
        );
    }

    // Running the standalone gate from the app's workspace tolerates [patch.crates-io], honors
    // .cargo/config.toml [env], leaves the app's lockfile untouched, refuses missing inputs,
    // and passes with genesis.
    let gate_target = target.join("update-trust-gate");
    std::fs::create_dir_all(&gate_target).unwrap();
    let gate_lock = gate_target.join("Cargo.lock");
    let refused = cargo_cmd(
        &dir,
        &gate_target,
        &build_dir.join("update-trust-gate"),
        Some(&gate_lock),
        &[
            "check",
            "--offline",
            "--manifest-path",
            gate_manifest,
            "--lib",
        ],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "android"),
        ],
    );
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("production embedding requires EXACT_UPDATE_RECEIPT"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&custom_lock).unwrap(),
        custom_lock_before,
        "gate check must never modify the app's Cargo.lock"
    );

    let admitted = cargo_cmd(
        &dir,
        &gate_target,
        &build_dir.join("update-trust-gate"),
        Some(&gate_lock),
        &[
            "check",
            "--offline",
            "--manifest-path",
            gate_manifest,
            "--lib",
        ],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "android"),
            ("EXACT_UPDATE_GENESIS", "1"),
        ],
    );
    assert!(
        admitted.status.success(),
        "gate check with genesis and [patch.crates-io] must pass:\n{}",
        String::from_utf8_lossy(&admitted.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&custom_lock).unwrap(),
        custom_lock_before
    );
}

#[test]
fn vendored_git_patch_passes_when_gate_lockfile_is_seeded_from_app_lock() {
    let dir = TempDir::new("vendored-git-patch");
    let gate = serde_path(&gate_dir());
    let gate_manifest = gate_dir().join("Cargo.toml");
    let gate_manifest = gate_manifest.to_str().expect("UTF-8 gate manifest");
    let git_url = "https://example.invalid/vendored-git.git";
    let git_rev = "599b3e4dc6a9509a9674b6abd56eae7b3aa690d7";

    for (subdir, retval) in [
        ("vendor-git/vendored-git", "true"),
        ("vendor-crates/vendored-git", "false"),
    ] {
        std::fs::create_dir_all(dir.join(subdir).join("src")).unwrap();
        std::fs::write(
            dir.join(subdir).join("Cargo.toml"),
            "[package]\nname = \"vendored-git\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join(subdir).join("src/lib.rs"),
            format!("pub fn ok() -> bool {{ {retval} }}\n"),
        )
        .unwrap();
        std::fs::write(
            dir.join(subdir).join(".cargo-checksum.json"),
            "{\"files\":{}}\n",
        )
        .unwrap();
    }

    std::fs::create_dir_all(dir.join(".cargo")).unwrap();
    std::fs::write(
        dir.join(".cargo/config.toml"),
        format!(
            "[source.crates-io]\nreplace-with = \"vendored-crates\"\n\
             [source.vendored-crates]\ndirectory = \"vendor-crates\"\n\n\
             [source.\"git+{git_url}\"]\ngit = \"{git_url}\"\nreplace-with = \"vendored-git-src\"\n\
             [source.vendored-git-src]\ndirectory = \"vendor-git\"\n\n\
             [patch.crates-io]\nvendored-git = {{ git = \"{git_url}\" }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[workspace]\nmembers = [\"shell\"]\nresolver = \"2\"\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("shell/src")).unwrap();
    std::fs::write(
        dir.join("shell/Cargo.toml"),
        format!(
            "[package]\nname = \"shell\"\nversion = \"0.1.0\"\nedition = \"2021\"\nbuild = \"build.rs\"\n\n\
             [dependencies]\nvendored-git = \"0.1.0\"\n\n\
             [build-dependencies]\nexact-update-trust-gate = {{ path = {gate} }}\n"
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("shell/build.rs"),
        "extern crate exact_update_trust_gate as _;\nfn main() {}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("shell/src/lib.rs"),
        "pub fn ok() -> bool { vendored_git::ok() }\n",
    )
    .unwrap();
    let app_lock = dir.join("Cargo.lock");
    let app_lock_text = format!(
        "version = 4\n\n\
         [[package]]\nname = \"exact-update-trust-gate\"\nversion = \"0.1.0\"\n\n\
         [[package]]\nname = \"shell\"\nversion = \"0.1.0\"\ndependencies = [\n \"exact-update-trust-gate\",\n \"vendored-git\",\n]\n\n\
         [[package]]\nname = \"vendored-git\"\nversion = \"0.1.0\"\nsource = \"git+{git_url}#{git_rev}\"\n"
    );
    std::fs::write(&app_lock, &app_lock_text).unwrap();

    let target = dir.join("target");
    let build_dir = dir.join("build");
    let app_check = cargo_cmd(
        &dir,
        &target,
        &build_dir,
        Some(&app_lock),
        &["check", "--offline", "--locked", "-p", "shell"],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_GENESIS", "1"),
        ],
    );
    assert!(
        app_check.status.success(),
        "locked offline app check must pass:\n{}",
        String::from_utf8_lossy(&app_check.stderr)
    );

    let gate_target = target.join("update-trust-gate");
    std::fs::create_dir_all(&gate_target).unwrap();
    let seeded_lock = gate_target.join("Cargo.lock");
    std::fs::write(&seeded_lock, &app_lock_text).unwrap();
    let admitted = cargo_cmd(
        &dir,
        &gate_target,
        &build_dir.join("update-trust-gate"),
        Some(&seeded_lock),
        &[
            "check",
            "--offline",
            "--manifest-path",
            gate_manifest,
            "--lib",
        ],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "android"),
            ("EXACT_UPDATE_GENESIS", "1"),
        ],
    );
    assert!(
        admitted.status.success(),
        "seeded gate lockfile must pass with vendored Git [patch.crates-io]:\n{}",
        String::from_utf8_lossy(&admitted.stderr)
    );
    let refused = cargo_cmd(
        &dir,
        &gate_target,
        &build_dir.join("update-trust-gate"),
        Some(&seeded_lock),
        &[
            "check",
            "--offline",
            "--manifest-path",
            gate_manifest,
            "--lib",
        ],
        &[
            ("EXACT_UPDATE_TRUST", "production"),
            ("EXACT_UPDATE_TRUST_GATE", "android"),
        ],
    );
    assert!(!refused.status.success());
    assert!(
        String::from_utf8_lossy(&refused.stderr)
            .contains("production embedding requires EXACT_UPDATE_RECEIPT"),
        "{}",
        String::from_utf8_lossy(&refused.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(&app_lock).unwrap(),
        app_lock_text,
        "gate check must never touch the app's Cargo.lock"
    );
}
