//! Early Cargo gate for production update-store inputs (LLP 1030 D3a, LLP 1030.000).
//!
//! Stays idle during ordinary Cargo builds (including `--all-features`) so
//! store-"0" builds, custom build scripts and host-crate reuse (`fresh: true`)
//! never register `rerun-if-env-changed` for trust, receipt, genesis, analysis
//! or App Store variables. Exact activates enforcement only when a shell
//! declares this crate and the current build's manifest embeds an updater
//! store: by passing `EXACT_UPDATE_TRUST_GATE=<target_os>` (or `1` for
//! `CARGO_CFG_TARGET_OS`) to Cargo from the app's workspace, or by running this
//! same source as `exact-update-trust-gate-check --check <target_os>` in the
//! linked Apple TypeScript baker's environment. Mac App Store builds
//! (`EXACT_APPSTORE=1` on `macos`, LLP 1030.005 D3) validate
//! `EXACT_UPDATE_TRUST` without requiring a receipt or genesis.

#[path = "../../update/trust/src/lib.rs"]
#[allow(dead_code)]
mod exact_update_trust;

use std::process::ExitCode;

#[allow(dead_code)]
fn main() -> ExitCode {
    run()
}

pub(crate) fn run() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        return match args.as_slice() {
            [flag, target_os] if flag == "--check" => check_direct(target_os),
            _ => {
                eprintln!("usage: exact-update-trust-gate-check --check <target_os>");
                ExitCode::from(2)
            }
        };
    }

    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../update/trust/src/lib.rs");
    println!("cargo::rustc-check-cfg=cfg(exact_update_trust_refused)");
    println!("cargo::rerun-if-env-changed=EXACT_UPDATE_TRUST_GATE");
    let gate = std::env::var_os("EXACT_UPDATE_TRUST_GATE");
    let cfg_target_os = std::env::var("CARGO_CFG_TARGET_OS").ok();
    let Some(target_os) =
        exact_update_trust::gate_target_os(gate.as_deref(), cfg_target_os.as_deref())
    else {
        return ExitCode::SUCCESS;
    };
    for name in exact_update_trust::ENV_VARS {
        println!("cargo::rerun-if-env-changed={name}");
    }
    if target_os == Some("macos") {
        println!("cargo::rerun-if-env-changed=EXACT_APPSTORE");
    }
    if let Err(error) = check_env(target_os) {
        debug_assert!(
            !error.contains(['\n', '\r']),
            "cargo::rustc-env values must stay on one line"
        );
        println!("cargo::rustc-cfg=exact_update_trust_refused");
        println!("cargo::rustc-env=EXACT_UPDATE_TRUST_ERROR={error}");
    }
    ExitCode::SUCCESS
}

fn check_env(target_os: Option<&str>) -> Result<(), &'static str> {
    exact_update_trust::check_gate_inputs(
        target_os,
        std::env::var_os("EXACT_APPSTORE").as_deref(),
        std::env::var_os("EXACT_UPDATE_TRUST").as_deref(),
        std::env::var_os("EXACT_BAKE_ANALYSIS").as_deref(),
        std::env::var_os("EXACT_UPDATE_RECEIPT").as_deref(),
        std::env::var_os("EXACT_UPDATE_GENESIS").as_deref(),
    )
}

fn check_direct(target_os: &str) -> ExitCode {
    match check_env(Some(target_os)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("exact-update-trust-gate: {error}");
            ExitCode::from(1)
        }
    }
}
