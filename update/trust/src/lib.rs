//! Production update-trust input admission (LLP 1030 D3a, LLP 1030.000).
//!
//! Shared by `exact-bake` and `exact-update-trust-gate`'s build script so Cargo
//! refuses missing production inputs before compiling host or bake dependencies,
//! with the exact same rule and wording.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::ffi::OsStr;
use std::path::PathBuf;

/// Environment variables that affect production update-input admission.
pub const ENV_VARS: [&str; 4] = [
    "EXACT_UPDATE_TRUST",
    "EXACT_UPDATE_RECEIPT",
    "EXACT_UPDATE_GENESIS",
    "EXACT_BAKE_ANALYSIS",
];

/// Refusal when a production build with an updater store omits receipt, genesis, and analysis.
pub const MISSING_PRODUCTION_INPUT_ERR: &str = "production embedding requires EXACT_UPDATE_RECEIPT naming its authenticated publisher receipt; a new stream must explicitly set EXACT_UPDATE_GENESIS=1 (developer builds use EXACT_UPDATE_TRUST=development)";

/// Refusal when `EXACT_UPDATE_RECEIPT` is explicitly set to an empty path.
pub const EMPTY_RECEIPT_ERR: &str = "EXACT_UPDATE_RECEIPT is empty; pass its authenticated publisher receipt path or unset it to use EXACT_UPDATE_GENESIS=1 (developer builds use EXACT_UPDATE_TRUST=development)";

/// Refusal when `EXACT_UPDATE_TRUST` is neither `"production"` nor `"development"`.
pub const INVALID_TRUST_ERR: &str = "EXACT_UPDATE_TRUST must be production or development";

/// Refusal when `EXACT_UPDATE_TRUST` is not valid UTF-8.
pub const NON_UTF8_TRUST_ERR: &str = "EXACT_UPDATE_TRUST is not UTF-8";

/// Resolved update trust policy (`EXACT_UPDATE_TRUST`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// Development trust (default when `EXACT_UPDATE_TRUST` is unset).
    Development,
    /// Production trust (`EXACT_UPDATE_TRUST=production`).
    Production,
}

impl Trust {
    /// Wire and compatibility-record spelling.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Development => "development",
            Self::Production => "production",
        }
    }

    /// Parse `EXACT_UPDATE_TRUST` from a raw environment value; absent means `Development`.
    pub fn parse_env(raw: Option<&OsStr>) -> Result<Self, &'static str> {
        match raw {
            None => Ok(Self::Development),
            Some(raw) => Self::parse_str(raw.to_str().ok_or(NON_UTF8_TRUST_ERR)?),
        }
    }

    /// Parse a UTF-8 trust string (`"production"` or `"development"`).
    pub fn parse_str(value: &str) -> Result<Self, &'static str> {
        match value {
            "production" => Ok(Self::Production),
            "development" => Ok(Self::Development),
            _ => Err(INVALID_TRUST_ERR),
        }
    }
}

/// How a build with an updater store proves its embedded provenance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProductionInput {
    /// Development build: local genesis without a production stream receipt.
    Development,
    /// Analysis bake (`EXACT_BAKE_ANALYSIS=1`): non-launchable cohort probe.
    Analysis,
    /// Authenticated publisher receipt path (`EXACT_UPDATE_RECEIPT`).
    Receipt(PathBuf),
    /// Explicit new-stream genesis (`EXACT_UPDATE_GENESIS=1`).
    Genesis,
}

/// Check environment-level admission for a build that embeds an updater store.
/// Receipt file reading and signature verification stay in `exact-bake`.
pub fn check_production_inputs(
    trust: Option<&OsStr>,
    analysis: Option<&OsStr>,
    receipt: Option<&OsStr>,
    genesis: Option<&OsStr>,
) -> Result<ProductionInput, &'static str> {
    match Trust::parse_env(trust)? {
        Trust::Development => Ok(ProductionInput::Development),
        Trust::Production if analysis == Some(OsStr::new("1")) => Ok(ProductionInput::Analysis),
        Trust::Production => match receipt {
            Some(path) if path.is_empty() => Err(EMPTY_RECEIPT_ERR),
            Some(path) => Ok(ProductionInput::Receipt(PathBuf::from(path))),
            None if genesis == Some(OsStr::new("1")) => Ok(ProductionInput::Genesis),
            None => Err(MISSING_PRODUCTION_INPUT_ERR),
        },
    }
}

/// Whether `EXACT_APPSTORE=1` strips the update store on macOS (`bake/src/compat.rs`
/// `store_level_of`, LLP 1030.005 D3).
pub fn is_mac_appstore(target_os: Option<&str>, appstore: Option<&OsStr>) -> bool {
    target_os == Some("macos") && appstore == Some(OsStr::new("1"))
}

/// Resolve the target OS when `EXACT_UPDATE_TRUST_GATE` activates early
/// admission, or `None` when the gate must stay idle.
///
/// `"1"` activates admission for Cargo's `CARGO_CFG_TARGET_OS`; naming a target
/// OS (`"android"`, `"linux"`, `"macos"`, `"ios"`, `"tvos"`, `"watchos"`,
/// `"windows"`) activates admission for that OS even when the gate compiles for
/// the host tuple.
pub fn gate_target_os<'a>(
    gate: Option<&'a OsStr>,
    cargo_cfg_target_os: Option<&'a str>,
) -> Option<Option<&'a str>> {
    match gate.and_then(OsStr::to_str) {
        Some("1") => Some(cargo_cfg_target_os),
        Some(os @ ("android" | "linux" | "macos" | "ios" | "tvos" | "watchos" | "windows")) => {
            Some(Some(os))
        }
        _ => None,
    }
}

/// Check production update-store inputs for a target build-script gate.
///
/// Mac App Store builds (`EXACT_APPSTORE=1` on `macos`) embed no update store, so
/// they validate `EXACT_UPDATE_TRUST` without requiring a receipt or genesis.
pub fn check_gate_inputs(
    target_os: Option<&str>,
    appstore: Option<&OsStr>,
    trust: Option<&OsStr>,
    analysis: Option<&OsStr>,
    receipt: Option<&OsStr>,
    genesis: Option<&OsStr>,
) -> Result<(), &'static str> {
    if is_mac_appstore(target_os, appstore) {
        Trust::parse_env(trust)?;
        return Ok(());
    }
    check_production_inputs(trust, analysis, receipt, genesis).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(value: &str) -> Option<&OsStr> {
        Some(OsStr::new(value))
    }

    #[test]
    fn development_and_unset_trust_pass_without_production_inputs() {
        assert_eq!(
            check_production_inputs(None, None, None, None),
            Ok(ProductionInput::Development)
        );
        assert_eq!(
            check_production_inputs(os("development"), None, None, None),
            Ok(ProductionInput::Development)
        );
        assert_eq!(Trust::Development.as_str(), "development");
        assert_eq!(Trust::Production.as_str(), "production");
    }

    #[test]
    fn production_admits_analysis_receipt_or_genesis_in_bake_precedence_order() {
        assert_eq!(
            check_production_inputs(os("production"), os("1"), None, None),
            Ok(ProductionInput::Analysis)
        );
        assert_eq!(
            check_production_inputs(os("production"), os("1"), os("/tmp/r.json"), os("1")),
            Ok(ProductionInput::Analysis)
        );
        assert_eq!(
            check_production_inputs(os("production"), None, os("/tmp/r.json"), None),
            Ok(ProductionInput::Receipt(PathBuf::from("/tmp/r.json")))
        );
        assert_eq!(
            check_production_inputs(os("production"), None, os("/tmp/r.json"), os("1")),
            Ok(ProductionInput::Receipt(PathBuf::from("/tmp/r.json")))
        );
        assert_eq!(
            check_production_inputs(os("production"), None, None, os("1")),
            Ok(ProductionInput::Genesis)
        );
        assert_eq!(
            check_production_inputs(os("production"), os("1"), os(""), None),
            Ok(ProductionInput::Analysis)
        );
        assert_eq!(
            check_production_inputs(os("development"), None, os(""), None),
            Ok(ProductionInput::Development)
        );
    }

    #[test]
    fn explicitly_empty_receipt_is_rejected_even_with_genesis() {
        for (analysis, genesis) in [
            (None, None),
            (None, os("1")),
            (os("0"), os("0")),
            (os("0"), os("1")),
        ] {
            assert_eq!(
                check_production_inputs(os("production"), analysis, os(""), genesis),
                Err(EMPTY_RECEIPT_ERR),
                "analysis={analysis:?} genesis={genesis:?}"
            );
        }
    }

    #[test]
    fn production_without_receipt_genesis_or_analysis_fails_with_exact_wording() {
        for (analysis, receipt, genesis) in [
            (None, None, None),
            (os("0"), None, None),
            (os("true"), None, os("true")),
            (os(""), None, os("0")),
            (None, None, os("")),
        ] {
            assert_eq!(
                check_production_inputs(os("production"), analysis, receipt, genesis),
                Err(MISSING_PRODUCTION_INPUT_ERR)
            );
        }
    }

    #[test]
    fn invalid_trust_matches_compat_error() {
        for bad in ["staging", "", "dev", "PRODUCTION", "Development"] {
            assert_eq!(
                check_production_inputs(os(bad), None, None, os("1")),
                Err(INVALID_TRUST_ERR),
                "{bad:?}"
            );
            assert_eq!(Trust::parse_str(bad), Err(INVALID_TRUST_ERR), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_trust_is_refused_and_raw_receipt_path_is_kept() {
        use std::os::unix::ffi::OsStrExt;
        let raw = OsStr::from_bytes(b"prod\xff");
        assert_eq!(
            check_production_inputs(Some(raw), None, None, os("1")),
            Err(NON_UTF8_TRUST_ERR)
        );
        assert_eq!(
            check_production_inputs(os("production"), None, Some(raw), None),
            Ok(ProductionInput::Receipt(PathBuf::from(raw)))
        );
    }

    #[test]
    fn mac_appstore_skips_receipt_only_on_macos_and_still_validates_trust() {
        assert!(is_mac_appstore(Some("macos"), os("1")));
        assert!(!is_mac_appstore(Some("macos"), os("0")));
        assert!(!is_mac_appstore(Some("macos"), None));
        assert!(!is_mac_appstore(Some("ios"), os("1")));
        assert!(!is_mac_appstore(Some("android"), os("1")));

        assert_eq!(
            check_gate_inputs(Some("macos"), os("1"), os("production"), None, None, None),
            Ok(())
        );
        assert_eq!(
            check_gate_inputs(Some("macos"), os("1"), os("staging"), None, None, None),
            Err(INVALID_TRUST_ERR)
        );
        for target_os in [
            Some("ios"),
            Some("tvos"),
            Some("watchos"),
            Some("android"),
            Some("linux"),
            None,
        ] {
            assert_eq!(
                check_gate_inputs(target_os, os("1"), os("production"), None, None, None),
                Err(MISSING_PRODUCTION_INPUT_ERR),
                "{target_os:?}"
            );
        }
        assert_eq!(
            check_gate_inputs(Some("macos"), os("1"), os("production"), None, os(""), None),
            Ok(())
        );
        assert_eq!(
            check_gate_inputs(
                Some("ios"),
                os("1"),
                os("production"),
                None,
                os(""),
                os("1")
            ),
            Err(EMPTY_RECEIPT_ERR)
        );
        assert_eq!(
            check_gate_inputs(Some("macos"), os("0"), os("production"), None, None, None),
            Err(MISSING_PRODUCTION_INPUT_ERR)
        );
        assert_eq!(
            check_gate_inputs(Some("macos"), None, os("production"), None, None, None),
            Err(MISSING_PRODUCTION_INPUT_ERR)
        );
    }

    #[test]
    fn gate_target_os_activates_for_one_or_named_target_os_only() {
        assert_eq!(gate_target_os(None, Some("linux")), None);
        assert_eq!(gate_target_os(os(""), Some("linux")), None);
        assert_eq!(gate_target_os(os("0"), Some("linux")), None);
        assert_eq!(gate_target_os(os("yes"), Some("linux")), None);
        assert_eq!(gate_target_os(os("1"), Some("linux")), Some(Some("linux")));
        assert_eq!(gate_target_os(os("1"), None), Some(None));
        for target in [
            "android", "linux", "macos", "ios", "tvos", "watchos", "windows",
        ] {
            assert_eq!(
                gate_target_os(os(target), Some("macos")),
                Some(Some(target)),
                "{target}"
            );
        }
    }
}
