use exact_module_schema::local::install;

#[test]
fn windows_providers_ship_as_typed_app_libraries() {
    for (package, method) in [
        ("global-shortcuts", "globalShortcut"),
        ("screen-capture", "releaseScreens"),
        ("global-pointer", "presses"),
        ("desktop-window", "setAspectRatio"),
        ("screenshots", "saveScreenshot"),
        ("window-capture", "windowCapture"),
    ] {
        let files = install::files(package).unwrap();
        let file = |path| files.iter().find(|(p, _)| p == path).map(|(_, text)| text);
        let entry = file("windows/app.rs").unwrap_or_else(|| panic!("{package} has no app.rs"));
        assert!(
            entry.contains("exact_app::export!(") && entry.contains(method),
            "{package}"
        );
        assert!(file("windows/Cargo.toml").is_some(), "{package}");
        assert!(file("windows/Cargo.lock")
            .unwrap()
            .contains("exact-app-code"));
        assert!(file("windows/lib.rs").is_none() && file("rust/lib.rs").is_none());
    }
}
