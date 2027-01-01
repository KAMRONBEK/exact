use super::*;

#[test]
#[ignore = "builds Product Tabs and exercises its controls in AppKit offscreen"]
fn selecting_a_product_section_in_appkit() {
    let ws = workspace_root();
    let out = ws.join("target/macos-tab-window");
    let home = exercise_window(
        &ws.join("apps/product-tabs"),
        &out,
        "Product",
        include_str!("TabWindow.swift"),
        false,
    );
    fs::copy(home.path().join("tabs.png"), out.join("tabs.png")).unwrap();
}

#[test]
#[ignore = "drives symbol segments, an optional date and a pulled list in AppKit offscreen"]
fn choices_dates_and_refresh_use_the_controls_of_appkit() {
    let out = workspace_root().join("target/macos-choices-window");
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/choices"),
        &out,
        "Choices",
        include_str!("ChoicesWindow.swift"),
        false,
    );
    for name in ["choices.png", "mirrored.png", "dated.png"] {
        fs::copy(home.path().join(name), out.join(name)).unwrap();
    }
}

#[test]
#[ignore = "drives the sidebar of a Mac window with symbol tabs in AppKit"]
fn the_root_tabs_are_a_sidebar_of_the_window() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/sidebar");
    let exercise = concat!(
        include_str!("SidebarChecks.swift"),
        include_str!("SidebarWindow.swift")
    );
    let out = workspace_root().join("target/macos-sidebar-window");
    let home = exercise_window(
        &app,
        &out,
        "Sidebar",
        &exercise.replace("expectsWorker", "false"),
        true,
    );
    fs::copy(home.path().join("tabs.png"), out.join("tabs.png")).unwrap();

    // A virtual list selects worker delivery in a release window.
    let worker = tempfile::tempdir().unwrap();
    let root = worker.path();
    fs::create_dir_all(root.join("assets/icons")).unwrap();
    for file in ["app.json", "assets/icons/review.png"] {
        fs::copy(app.join(file), root.join(file)).unwrap();
    }
    fs::write(
        root.join("app.contract"),
        concat!(
            include_str!("sidebar/app.contract"),
            r#"
      list virtualized=true listStyle="none" width=320 height=80:
        for i in range(30) key=i:
          row height=40:
            text `Entry ${i}`
"#,
        ),
    )
    .unwrap();
    exercise_window(
        root,
        &workspace_root().join("target/macos-sidebar-worker"),
        "Sidebar",
        &exercise.replace("expectsWorker", "true"),
        true,
    );
}

#[test]
#[ignore = "opens menus of sidebar tabs and drops a card on them in AppKit offscreen"]
fn a_sidebar_tab_opens_its_menu_and_takes_a_drop() {
    exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/sidebar-targets"),
        &workspace_root().join("target/macos-sidebar-targets"),
        "Targets",
        concat!(
            include_str!("../FileDrag.swift"),
            include_str!("SidebarChecks.swift"),
            include_str!("SidebarTargets.swift")
        ),
        false,
    );
}

#[test]
#[ignore = "launches a Mac app with two sidebars twice in AppKit"]
fn each_window_finds_its_sidebar_as_it_was() {
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/sidebar-windows"),
        &workspace_root().join("target/macos-sidebar-windows"),
        "Sidebars",
        concat!(
            include_str!("SidebarChecks.swift"),
            include_str!("SidebarWindows.swift")
        ),
        true,
    );
    run_window(&home, "Sidebars", Some("again"));
}

#[test]
#[ignore = "drives a custom aside projected into the native Mac sidebar in AppKit"]
fn a_custom_aside_lives_in_the_native_sidebar_of_the_window() {
    let ws = workspace_root();
    let out = ws.join("target/macos-custom-sidebar-window");
    let demo = ws.join("apps/custom-sidebar");
    let app = tempfile::tempdir().unwrap();
    fs::copy(demo.join("app.json"), app.path().join("app.json")).unwrap();
    let source = fs::read_to_string(demo.join("app.contract")).unwrap();
    let source = source
        .replace("component CustomSidebarDemo:", "type Size = { width: number }\ncomponent CustomSidebarDemo:\n  resource size = exactViewport() as shape Size")
        .replace("pressed = pressed", "pressed = pressed + 1")
        .replace(
            "      aside ",
            r#"      column position="absolute" width=size.width height=1 testId="window-width"
      button press=noop testId="advance":
        text "Next"
      aside toolbarPlacement="sidebar" display=(pressed == 3 ? "flex" : "none") width=180:
        button press=noop testId="other":
          text "Other"
      aside "#,
        )
        .replace(
            r#"display="flex""#,
            r#"display=(pressed == 1 ? "none" : "flex")"#,
        )
        .replace(
            "  view:\n    row width=\"100%\" height=\"100%\" viewport-fit=\"cover\":\n",
            r#"  action pick:
    search = "picked"
  view:
    row width="100%" height="100%" viewport-fit="cover":
      column id="options" popover="auto" role="menu":
        button "Pick" press=pick popovertarget="options" popovertargetaction="hide"
"#,
        )
        .replace(
            r#"testId="nav-Library""#,
            r#"contextPopover="options" testId="nav-Library""#,
        );
    fs::write(app.path().join("app.contract"), source).unwrap();
    let home = exercise_window(
        app.path(),
        &out,
        "CustomSidebar",
        concat!(
            include_str!("SidebarChecks.swift"),
            include_str!("CustomSidebarWindow.swift")
        ),
        true,
    );
    fs::copy(
        home.path().join("custom-sidebar.png"),
        out.join("custom-sidebar.png"),
    )
    .unwrap();
}

#[test]
#[ignore = "drives section disclosure and actions in an AppKit window"]
fn sidebar_sections_follow_the_deck() {
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/sections"),
        &workspace_root().join("target/macos-sidebar-sections"),
        "Sections",
        concat!(
            include_str!("SidebarChecks.swift"),
            include_str!("Sections.swift")
        ),
        true,
    );
    run_window(&home, "Sections", Some("again"));
}

#[test]
#[ignore = "builds the deck sidebar in an offscreen AppKit window"]
fn sidebar_content_scrolls_above_account() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Decks","id":"org.exact.decks"}}"#,
    )
    .unwrap();
    fs::write(
        app.path().join("app.contract"),
        include_str!("decks.contract"),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-sidebar-content"),
        "Decks",
        concat!(
            include_str!("SidebarChecks.swift"),
            include_str!("SidebarContent.swift")
        ),
        false,
    );
}

#[test]
#[ignore = "drives a development app through two segmented control fallbacks"]
fn required_segments_warn_once_per_fallback() {
    check_segment_warnings(false);
}

#[test]
#[ignore = "drives a collection app through two segmented control fallbacks"]
fn required_segments_warn_in_origin_windows() {
    check_segment_warnings(true);
}

fn check_segment_warnings(origin: bool) {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.segments","name":"Segments"}}"#,
    )
    .unwrap();
    let source = r#"component App:
  state small = false
  state grid = false
  action resize:
    small = !small
  action choose:
    grid = !grid
  view:
    column:
      row role="radiogroup" aria-label="View" requires="segmented-control":
        button "List" role="radio" aria-checked=(!grid) press=choose
        button "Grid" role="radio" aria-checked=grid press=choose -exact-control-size=(small ? "small" : "regular")
      button "Resize" testId="resize" press=resize
      button "Choose" testId="choose" press=choose
"#;
    let (source, cache) = if origin {
        let list = "list virtualized=true height=100 estimated-item-height=40:\n        for c in clips:\n          row height=40:\n            text c.id";
        let body = source.replace("column:", &format!("column:\n      {list}"));
        let app = format!("type Clip = {{ id: string, sort: number }}\ncollection clips: Clip key id origin:\n  order (sort desc)\n\n{body}");
        (app, "target/macos-segments-origin")
    } else {
        (source.to_owned(), "target/macos-segments-dev")
    };
    fs::write(app.join("app.contract"), source).unwrap();
    let cache = workspace_root().join(cache);
    let host = if origin {
        build_app(
            app,
            &MacosBuildOptions {
                out_dir: Some(cache),
                ..Default::default()
            },
        )
    } else {
        exact_macos::build::build_or_stamp_dev_host(app, &cache)
    }
    .unwrap();
    let log = app.join("stderr");
    let probe = run_probe(
        Command::new(&host.executable)
            .arg("--exact-origin-dir")
            .arg(app.join("origin"))
            .stderr(fs::File::create(&log).unwrap()),
        &app.join("probe.json"),
        Some("press:resize;press:choose;press:resize;press:resize"),
    );
    assert_eq!(probe["script"]["steps"], 4, "{probe}");
    let warnings = fs::read_to_string(log).unwrap();
    assert_eq!(
        warnings.matches("View requires segmented-control").count(),
        2,
        "{warnings}"
    );
}
