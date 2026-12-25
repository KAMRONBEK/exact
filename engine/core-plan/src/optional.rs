//! Which engines carry the optional features. The build script and its test share this rule.

/// A mobile app that uses an optional feature links an engine of its own, so the shared mobile
/// engines leave such a feature out. Tools and desktop hosts carry it.
pub(crate) fn opens_any_plan(core_product: bool, target_os: &str) -> bool {
    !core_product && !matches!(target_os, "ios" | "android")
}

#[cfg(test)]
mod tests {
    use super::opens_any_plan;

    #[test]
    fn shared_mobile_engines_leave_optional_features_out() {
        for os in ["ios", "android"] {
            assert!(!opens_any_plan(false, os), "{os}");
        }
        for os in ["macos", "linux", "windows"] {
            assert!(opens_any_plan(false, os), "{os}");
            assert!(!opens_any_plan(true, os), "{os}");
        }
        // The build script applies the rule to this build.
        if opens_any_plan(cfg!(exact_core_product), std::env::consts::OS) {
            assert!(cfg!(exact_list_selection));
        }
    }
}
