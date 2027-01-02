#[test]
fn native_tabs_accept_bundled_png_icons() {
    let source = r#"routes nav
  tab home "/"
  tab saved "/saved"
component App
  action pick(name: string)
    nav = select(nav, name)
  view
    row role="tablist"
      button role="tab" press=pick("home")
        image "symbol:house" alt=""
        text "Home"
      button role="tab" press=pick("saved")
        image "symbol:star" alt=""
        text "Saved"
"#;
    let mixed = contract::compile(&source.replace("tablist", "Tablist")).unwrap();
    assert!(!exact_core_link::native_tabs(&mixed, true).bar);
    let button = source.replacen("role=\"tab\"", "role=\"tab button\"", 1);
    let remote = button.replace("symbol:house", "https://example.org/home.png");
    let remote = exact_core_link::native_tabs(&contract::compile(&remote).unwrap(), true);
    assert!(remote.bar && remote.remote_icons);
    let rail = "tablist\" aria-orientation=\"vertical";
    let rail = contract::compile(&source.replace("tablist", rail)).unwrap();
    assert!(!exact_core_link::plan_uses_native_tab_bar(&rail));
    for (icon, native) in [
        ("symbol:house", true),
        ("assets/icons/home.png", true),
        ("assets/icons/home.jpg", false),
        ("assets/../home.png", false),
        ("./assets/home.png", false),
        ("assets//home.png", false),
        ("https://example.org/home.png?v=4&s=64", true),
        ("http://example.org/home.png", false),
    ] {
        let plan = contract::compile(&source.replace("symbol:house", icon)).unwrap();
        let tabs = exact_core_link::native_tabs(&plan, true);
        assert_eq!(tabs.bar, native, "{icon}");
        assert_eq!(tabs.remote_icons, icon.starts_with("https:"));
        let local = exact_core_link::plan_uses_native_tab_bar(&plan);
        assert_eq!(local, native && !tabs.remote_icons);
    }
    for (icon, remote) in [
        ("\"symbol:house.fill\"", false),
        ("\"https://example.org/me.png\"", true),
        ("nav.tab", true),
    ] {
        let icon = format!("(nav.tab == \"home\" ? {icon} : \"symbol:house\")");
        let plan = contract::compile(&source.replace("\"symbol:house\"", &icon)).unwrap();
        let tabs = exact_core_link::native_tabs(&plan, true);
        assert!(tabs.bar && exact_core_link::plan_uses_native_tab_bar(&plan));
        assert_eq!(tabs.remote_icons, remote, "{icon}");
    }
}

#[test]
fn sidebar_tabs_follow_the_placement() {
    let app = |placement: &str| {
        let source = format!(
            r#"component App:
  state wide = false
  action widen:
    wide = true
  view:
    row role="tablist" {placement}:
      button "Widen" press=widen
"#
        );
        exact_core_link::plan_uses_sidebar_tabs(&contract::compile(&source).unwrap())
    };
    assert!(app(r#"toolbarPlacement="sidebar-adaptable""#));
    assert!(app(r#"toolbarPlacement=(wide ? "sidebar-adaptable" : "")"#));
    assert!(!app(r#"toolbarPlacement="bottom""#));
    assert!(!app(""));
}
