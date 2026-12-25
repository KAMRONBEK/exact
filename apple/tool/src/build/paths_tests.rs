use super::*;

/// The paths `choose` gives for a directory that says it is this SDK.
fn with_sdk<T>(settings: &str, choose: impl FnOnce(&str) -> T) -> T {
    let sdk = tempfile::tempdir().unwrap();
    fs::write(sdk.path().join("SDKSettings.json"), settings).unwrap();
    choose(sdk.path().to_str().unwrap())
}

fn version(version: &str) -> String {
    format!(r#"{{"Version":"{version}"}}"#)
}

#[test]
fn fold_source_matches_the_selected_sdk() {
    for (sdk, file) in [
        ("26.5", "FoldContinuous.swift"),
        ("27.0.2", "FoldContinuous.swift"),
        ("27.1", "FoldHinge.swift"),
        ("27.10.1", "FoldHinge.swift"),
        ("28", "FoldHinge.swift"),
    ] {
        let source = with_sdk(&version(sdk), fold_sdk_source).unwrap();
        assert!(source.is_file() && source.ends_with(file), "{sdk}");
    }
    for bad in ["{", "{}", r#"{"Version":"27.x"}"#] {
        assert!(with_sdk(bad, fold_sdk_source).is_err(), "{bad}");
    }
    assert!(fold_sdk_source("/no such sdk").is_err());
}

#[test]
fn a_reader_joins_only_a_build_that_uses_it_with_an_sdk_that_has_its_names() {
    for (source, first) in [
        ("panes/ReservedRegions", "27.1"),
        ("panes/TabSidebar", "27.0"),
        ("swift/ControllerBar", "27.1"),
        ("tool/tests/navigation/WalkBars", "27.1"),
    ] {
        for (sdk, has) in [("26.4", false), ("27.0", first == "27.0"), ("27.1", true)] {
            for used in [false, true] {
                let mut sources = Vec::new();
                with_sdk(&version(sdk), |sdk| sources.sdk_swift(used, source, sdk)).unwrap();
                assert_eq!(
                    sources.len(),
                    usize::from(used && has),
                    "{source} {sdk} {used}"
                );
                assert!(sources.iter().all(|path| path.is_file()));
            }
        }
    }
}

#[test]
fn a_hatch_names_the_sdk_it_needs() {
    let policy = |arrangement, route_bar| swift_hooks::window_hooks::OwnerPolicy {
        arrangement,
        route_bar,
        ..Default::default()
    };
    for sdk in ["26.4", "27.0", "27.1"] {
        for (panes, bar) in [(false, false), (true, false), (false, true), (true, true)] {
            let admitted = with_sdk(&version(sdk), |sdk| admit_hatches(&policy(panes, bar), sdk));
            let refused = (panes || bar) && sdk != "27.1";
            assert_eq!(admitted.is_err(), refused, "{sdk} {panes} {bar}");
            let Err(error) = admitted else { continue };
            let message = error.to_string();
            assert_eq!(message.contains("`arranged-panes`"), panes, "{message}");
            assert_eq!(message.contains("`navigation-bar`"), bar, "{message}");
            assert!(
                message.contains("iOS 27.1 SDK") && message.contains(sdk),
                "{message}"
            );
        }
    }
}
