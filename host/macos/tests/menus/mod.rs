use super::{build_window_fixture, exercise_window, run_window, workspace_root, WindowMode};

#[test]
#[ignore = "builds a macOS app and checks the live AppKit menu bar offscreen"]
fn menu_commands_follow_the_key_window() {
    let ws = workspace_root();
    let out = ws.join("target/macos-menu-window");
    let _home = exercise_window(
        &ws.join("host/macos/tests/menus"),
        &out,
        "MenuCommands",
        include_str!("MenuWindow.swift"),
        false,
    );
    assert!(links_hide_others(&out, "MenuCommands"));
}

#[test]
#[ignore = "exercises native menu bar extras and the primary window while it is hidden"]
fn status_items_follow_the_primary_window() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("status.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Extras","id":"org.example.extras"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-extras-window"),
        "Extras",
        include_str!("StatusWindow.swift"),
        false,
    );
}

/// Presses the alert's own buttons on a window.
#[test]
#[ignore = "opens alerts with and without a picture on an AppKit window"]
fn an_alert_shows_its_picture_and_the_next_one_the_app_icon() {
    let ws = workspace_root();
    for (name, worker) in [("Icons", true), ("IconsDirect", false)] {
        let app = tempfile::tempdir().unwrap();
        let assets = app.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(
            app.path().join("app.contract"),
            include_str!("alert-icon.contract"),
        )
        .unwrap();
        let picture = ws.join("apple/tool/tests/list/measurement/card.png");
        std::fs::copy(picture, assets.join("cover.png")).unwrap();
        let back = ws.join("apple/tool/tests/list/row_recycle/assets/alternate.png");
        std::fs::copy(back, assets.join("back.png")).unwrap();
        std::fs::write(
            app.path().join("app.json"),
            serde_json::json!({
                "app": {"name": name, "id": format!("org.example.{}", name.to_lowercase())},
                "host": {"macos": {"workerEngine": worker}}
            })
            .to_string(),
        )
        .unwrap();
        exercise_window(
            app.path(),
            &ws.join(format!("target/macos-{}", name.to_lowercase())),
            name,
            &format!(
                "private let expectsWorker = {worker}\n{}",
                include_str!("AlertIconWindow.swift")
            ),
            false,
        );
    }
}

#[test]
#[ignore = "launches an accessory with its first window kept by an off-main status menu"]
fn accessory_status_window_on_worker() {
    accessory_window(true, false);
}

#[test]
#[ignore = "launches an accessory with no item and later removes the last way back"]
fn accessory_status_window_on_main() {
    accessory_window(false, false);
}

#[test]
#[ignore = "follows open and minimized windows in a status app"]
fn automatic_status_window() {
    accessory_window(true, true);
}

#[test]
#[ignore = "shows nonactivating panels from a kept accessory window"]
fn route_panels() {
    let app = tempfile::tempdir().unwrap();
    let source = include_str!("Panel.contract").to_owned()
        + &include_str!("accessory.contract").replace("component App:", "component Accessory:");
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Meter","id":"org.example.meter"},"packages":["local/desktop-window"],
        "host":{"macos":{"activationPolicy":"accessory","window":{"keepRunning":true}}}}"#,
    )
    .unwrap();
    let ws = workspace_root();
    let module = "modules/desktop-window";
    let dest = app.path().join(module);
    std::fs::create_dir_all(dest.join("macos")).unwrap();
    let src = ws.join("host/macos/tests/package").join(module);
    for file in [
        "module.contract",
        "macos/DesktopWindow.swift",
        "macos/PanelEdge.swift",
    ] {
        std::fs::copy(src.join(file), dest.join(file)).unwrap();
    }
    let (plan, _) = exact_macos::build::compile_app_plan(app.path()).unwrap();
    let origin = exact_macos::admit_plan(&plan, app.path(), true).unwrap_err();
    let refusal = origin
        .iter()
        .find(|r| r.key.as_deref() == Some("host.macos.route-panel"))
        .unwrap();
    assert_eq!(refusal.sites.len(), 2);
    assert!(refusal.guidance.as_deref().unwrap().contains("standalone"));
    exercise_window(
        app.path(),
        &ws.join("target/macos-meter"),
        "Meter",
        concat!(
            include_str!("../package/modules/desktop-window/macos/PanelEdge.swift"),
            include_str!("Meter.swift")
        ),
        false,
    );
}

fn links_hide_others(out: &std::path::Path, name: &str) -> bool {
    let shipped = std::fs::read(out.join(format!("{name}.app/Contents/MacOS/{name}"))).unwrap();
    let name = b"hideOtherApplications:";
    shipped.windows(name.len()).any(|bytes| bytes == name)
}

fn accessory_window(worker: bool, automatic: bool) {
    let app = tempfile::tempdir().unwrap();
    let name = if worker { "Agenda" } else { "Notes" };
    let mut source = include_str!("accessory.contract").to_owned();
    if automatic {
        source =
            format!("routes nav:\n  home \"/\"\n  settings \"/settings\" window=reuse\n\n{source}");
    } else if !worker {
        source = source
            .replace("state show = true", "state show = false")
            .replace(
                "column width=",
                "column -exact-menu-remove=\"minimize status-quit\" width=",
            );
    }
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "lang":"ja", "app":{"name":name,"id":"org.example.accessory"},
            "host":{"macos":{"activationPolicy":if automatic {"automatic"} else {"accessory"}, "workerEngine":worker,
                "window":{"keepRunning":true}}}
        })
        .to_string(),
    )
    .unwrap();
    let out = workspace_root().join(if automatic {
        "target/macos-automatic".to_owned()
    } else {
        format!("target/macos-accessory-{worker}")
    });
    let mut exercise =
        include_str!("AccessoryWindow.swift").replace("expectsWorker", &worker.to_string());
    if automatic {
        exercise.push_str(include_str!("AutomaticWindow.swift"));
    } else {
        exercise.push_str("\nfunc exerciseAutomatic(_ app: ExactMacAppDelegate, _ window: ExactWindow) { fatalError() }\n");
    }
    exercise_window(app.path(), &out, name, &exercise, automatic);
    assert_eq!(links_hide_others(&out, name), automatic);
}

#[test]
#[ignore = "checks the same bundled picture in native AppKit menus offscreen"]
fn pictures_in_native_menus() {
    let app = tempfile::tempdir().unwrap();
    let ws = workspace_root();
    let assets = app.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::copy(
        ws.join("apps/apple-images/assets/sample.png"),
        assets.join("mark.png"),
    )
    .unwrap();
    std::fs::copy(assets.join("mark.png"), assets.join("missing.png")).unwrap();
    std::fs::write(
        assets.join("mark.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="20"><rect width="10" height="20" fill="blue"/></svg>"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"fn mark() -> string = "assets/mark.svg"
component App:
  state source = "assets/mark.png"
  action choose(value: string):
    source = value
  view:
    column:
      button "Symbol" press=choose("symbol:star") testId="symbol"
      button "PNG" press=choose("assets/mark.png") testId="png"
      button "SVG" press=choose(mark()) testId="svg"
      button "Missing" press=choose("assets/missing.png") testId="missing"
      button "Network" press=choose("https://example.invalid/mark.png") testId="network"
      button "Choices" -exact-menu="status" popovertarget="marks" testId="choices"
      button "Pick" -exact-menu="menu(Message)" popovertarget="marks" testId="pick"
      button "Open" popovertarget="marks" testId="open"
      button "Hold" contextPopover="marks"
      column id="marks" role="menu" popover="auto" testId="marks":
        button press=choose("assets/mark.png") popovertarget="marks" popovertargetaction="hide":
          image source alt="Mark"
          text "Choose"
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Marks","id":"org.example.marks"}}"#,
    )
    .unwrap();
    let home = build_window_fixture(
        app.path(),
        &ws.join("target/macos-menu-pictures"),
        "Marks",
        include_str!("MenuPictures.swift"),
        WindowMode::Offscreen,
    );
    let resources = home.path().join("Marks.app/Contents/Resources/assets");
    std::fs::remove_file(resources.join("missing.png")).unwrap();
    std::fs::remove_file(resources.join("mark.svg")).unwrap();
    run_window(&home, "Marks", ["--exact-background"]);
}

#[test]
#[ignore = "loads a bundled image and a vector into native status items without a dialog"]
fn status_icons_follow_the_source_image() {
    let app = tempfile::tempdir().unwrap();
    std::fs::create_dir(app.path().join("assets")).unwrap();
    std::fs::copy(
        workspace_root().join("apps/apple-images/assets/sample.png"),
        app.path().join("assets/sample.png"),
    )
    .unwrap();
    std::fs::write(app.path().join("app.contract"), r#"component App:
  state visible = true
  action toggle:
    visible = !visible
  view:
    column width="100%" height="100%":
      button -exact-menu="status" press=toggle aria-label="Shape" testId="shape":
        svg width=16 height=16 viewBox="0 0 16 16":
          path d="M2 2H14V10H2Z"
      button -exact-menu="status" press=toggle aria-label="Red" testId="red":
        svg width=16 height=16 viewBox="0 0 16 16" color="red":
          path d="M2 2H14V10H2Z"
      button -exact-menu="status" press=toggle aria-label="Photo" testId="photo" display=(visible ? "flex" : "none"):
        image "assets/sample.png" width=16 height=16
"#).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Icons","id":"org.example.icons"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-icons-window"),
        "Icons",
        include_str!("IconWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "presses the buttons of made game controllers in an offscreen AppKit window"]
fn a_controller_button_presses_the_button_that_names_it() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"use gamepadShortcuts from "local/gamepad"
component App:
  resource shortcuts = gamepadShortcuts() as shape string[] else empty()
  derive keys = shortcuts.slice(0, 16)
  state log = "-"
  state first = true
  action add(text: string):
    log = log + text
  action down(key: string):
    if key == "GamepadRightShoulder":
      log = log + "+"
  action up(key: string):
    if key == "GamepadRightShoulder":
      log = log + "-"
  action replace(key: string):
    first = false
    log = log + "R"
  view:
    column width=400 height=400:
      text (pending(shortcuts) ? "waiting" : keys.includes("GamepadA") ? (keys.includes("GamepadB") ? "AB" : "A") : "-") testId="hints"
      button "Release" aria-keyshortcuts="GamepadLeftTrigger" keyup=add press=add("P")
      button "Capture" aria-keyshortcuts="GamepadMenu" keycapture=add press=add("P")
      button "Hint" aria-keyshortcuts="GamepadRightShoulder" keydown=down keyup=up press=add("P")
      if first:
        button "First" aria-keyshortcuts="GamepadY" keydown=replace keyup=add press=add("P")
      else:
        button "Second" aria-keyshortcuts="GamepadY" keydown=add keyup=add press=add("P")
      button "Good" aria-keyshortcuts="3 GamepadA" press=add("G")
      button "Again" aria-keyshortcuts="GamepadX GamepadDPadLeft" press=add("A")
      button "Undo grade" -exact-menu="edit" aria-keyshortcuts="GamepadLeftShoulder Meta+U" press=add("U")
      button "Later" aria-keyshortcuts="GamepadRightTrigger" disabled=true press=add("L")
      input aria-label="Note" testId="note" keydown=add
      button "Options" testId="options" command="show-modal" commandfor="dialog"
      dialog id="dialog" aria-label="Options":
        button "Next deck" aria-keyshortcuts="GamepadB" press=add("D")
      text(log, testId="log")
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Pads","id":"org.example.pads"},"packages":["local/gamepad"]}"#,
    )
    .unwrap();
    for (file, text) in exact_module_schema::local::install::files("gamepad").unwrap() {
        let path = app.path().join("modules/gamepad").join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-pads-window"),
        "Pads",
        include_str!("PadWindow.swift"),
        false,
    );
}

/// Opens real sheets, popovers and alerts over an offscreen window and sends keys to them.
fn dialog_keys_window(name: &str, worker: bool, contract: &str, exercise: &str) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), contract).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "app":{"name":name,"id":"org.example.keys"},
            "host":{"macos":{"workerEngine":worker}}
        })
        .to_string(),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join(format!("target/macos-{name}-{worker}")),
        name,
        &format!("{}\n{exercise}", include_str!("DialogKeys.swift")),
        false,
    );
}

#[test]
#[ignore = "sends keys to AppKit sheets, popovers and alerts"]
fn a_key_reaches_only_the_dialog_in_front() {
    for worker in [false, true] {
        dialog_keys_window(
            "DialogKeys",
            worker,
            include_str!("dialog_keys.contract"),
            include_str!("DialogKeysWindow.swift"),
        );
    }
}

#[test]
#[ignore = "sends keys to a page, its inspector and its sheets"]
fn a_key_reaches_only_the_page_in_front() {
    dialog_keys_window(
        "RouteKeys",
        false,
        include_str!("route_keys.contract"),
        include_str!("RouteKeysWindow.swift"),
    );
}

#[test]
#[ignore = "presses the commands of the AppKit menu bar offscreen"]
fn option_reveals_a_second_command_in_the_menu_bar() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("placement.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Placement","id":"org.example.placement"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-placement-window"),
        "Placement",
        include_str!("PlacementWindow.swift"),
        false,
    );
}

#[test]
fn menu_names_and_sections_keep_the_existing_placement_rules() {
    let source = include_str!("app.contract");
    contract::compile(source).expect("named menu with sections and a Dock command");
    for invalid in [
        "message",
        "menu()",
        "menu(  )",
        "menu(File)",
        "menu(Broken",
        "menu(Foo)edit",
        "menu(A) menu(B)",
        "file menu(Message)",
        "status menu(Message)",
        "separator",
        "separator none",
        "separator dock",
        "file separator separator",
        "dock dock menu(Message)",
        "dock search",
        "icon dock",
        "icon search",
        "search file",
    ] {
        let bad = source.replace("separator menu(Message)", invalid);
        assert!(contract::compile(&bad).is_err(), "admitted {invalid}");
    }
}

#[test]
fn dock_callback_follows_the_placement_token() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    for (placement, dock) in [
        ("dock", true),
        ("icon", true),
        ("separator menu(Move icon here) icon", true),
        ("menu(Move icon here)", false),
        ("file dock", true),
        ("dock menu(Move To…)", true),
        ("menu(Move To…) dock", true),
        ("menu(Move dock here)", false),
        ("menu(dock)", false),
        ("menu(My alternate command)", false),
        ("menu(Read only here)", false),
        ("status", false),
        ("menu(status)", false),
        ("menu(Show status)", false),
        ("file", false),
        ("none", false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  state marked = false
  action mark:
    marked = !marked
  view:
    button -exact-menu="{placement}" aria-keyshortcuts="Meta+K" press=mark:
      text "Mark"
"#
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Menu"), true);
        let (_, links) = emit_links(&selected);
        assert!(
            !selected.menu_only && !selected.menu_alternates,
            "{placement}"
        );
        assert_eq!(links.contains("applicationDockMenu"), dock, "{placement}");
        assert_eq!(
            links.contains("NSStatusBar.system"),
            placement == "status",
            "{placement}"
        );
    }
}

#[test]
fn expanded_tracking_only_links_for_status_panels() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    for (source, expected) in [
        (include_str!("popover.contract"), true),
        (include_str!("accessory.contract"), false),
    ] {
        let plan = contract::compile(source).unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Tray"), true);
        let (_, links) = emit_links(&selected);
        assert_eq!(
            links.contains("NSStatusItemExpandedInterfaceDelegate"),
            expected
        );
    }
}

#[test]
fn only_a_reusable_host_reads_the_accessory_setting_at_launch() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    let plan = contract::compile("component App:\n  view:\n    text \"Panel\"\n").unwrap();
    for (policy, release, value, automatic) in [
        ("regular", true, "false", "false"),
        ("accessory", true, "true", "false"),
        ("automatic", true, "true", "true"),
        (
            "automatic",
            false,
            "Bundle.main.object(",
            "Bundle.main.object(",
        ),
    ] {
        let config = MacosAppConfig::parse_json(
            &serde_json::json!({"host":{"macos":{"activationPolicy":policy}}}).to_string(),
            "Panel",
        )
        .unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, release));
        assert!(links.contains(&format!("let macAccessory = {value}")));
        assert!(links.contains(&format!("let macAutomatic = {automatic}")));
        assert_eq!(
            links.contains("activationWindowChanged"),
            policy == "automatic"
        );
    }
}

#[test]
fn only_an_app_with_text_to_select_links_the_services_menu() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };
    for (view, services) in [
        ("text \"Panel\"", false),
        ("text \"Panel\" user-select=\"text\"", true),
        ("input value=\"\" aria-label=\"Search\"", true),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Panel"), true);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("NSApp.servicesMenu"), services, "{view}");
    }
}

#[test]
fn standard_menu_settings_work_without_an_authored_command() {
    use exact_macos::{build::select_for_plan, MacosAppConfig};
    for attr in [
        r#"-exact-menu-remove="minimize""#,
        r#"-exact-menu-keys="close-window=none""#,
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column {attr}:\n      text \"Panel\"\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Panel"), true);
        assert!(selected.native_hints && selected.menus, "{attr}");
        assert!(!selected.shortcuts);
    }
}

#[test]
#[ignore = "stamps three menu configurations into the same cached macOS development host"]
fn cached_window_menus_follow_the_current_plan() {
    let ws = workspace_root();
    let cache = ws.join("target/macos-menu-dev");
    let app = tempfile::tempdir().unwrap();
    for (attr, keys, removed) in [
        (
            r#"-exact-menu-keys="close-window=Control+Meta+&""#,
            true,
            false,
        ),
        (r#"-exact-menu-remove="minimize""#, false, true),
        ("", false, false),
    ] {
        std::fs::write(
            app.path().join("app.contract"),
            format!("component App:\n  view:\n    column {attr}:\n      text \"Window\"\n"),
        )
        .unwrap();
        let window = if keys {
            serde_json::json!({"keepRunning": true})
        } else if removed {
            serde_json::json!({"keepRunning": false})
        } else {
            serde_json::json!({})
        };
        std::fs::write(
            app.path().join("app.json"),
            serde_json::json!({
                "app":{"name":"Window","id":"org.example.window"},
                "host":{"macos":{"window":window,
                    "activationPolicy": if removed { "accessory" } else { "regular" }}}
            })
            .to_string(),
        )
        .unwrap();
        let host = exact_macos::build::build_or_stamp_dev_host(app.path(), &cache).unwrap();
        let plist = std::fs::read_to_string(host.bundle.join("Contents/Info.plist")).unwrap();
        assert_eq!(plist.contains("<key>LSUIElement</key>"), removed);
        assert_eq!(plist.contains("<key>keepRunning</key>"), keys);
        assert_eq!(plist.contains("<key>ExactMenuKeys</key>"), keys);
        assert_eq!(plist.contains("close-window=Control+Meta+&amp;"), keys);
        assert_eq!(plist.contains("<key>ExactMenuRemove</key>"), removed);
        assert_eq!(plist.contains("<string>minimize</string>"), removed);
        let probe = super::run_with_probe(&host.executable, &cache.join("menu.json"));
        assert!(super::probe_texts(&probe).contains(&"Window"));
        assert_eq!(probe["window_count"], 1);
        assert_eq!(probe["window_width"], 900);
        assert_eq!(probe["window_height"], 640);
    }
}

#[test]
fn a_title_selects_tooltips_independently_of_menus() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        MacosAppConfig,
    };

    for (attr, help) in [(r#" title="Save this note""#, true), ("", false)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    text \"Save\"{attr}\n"
        ))
        .unwrap();
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("title"), true);
        assert!(!selected.menus);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("SceneTable.advisorytitle"), help);
        assert!(!links.contains("ExactSceneMenuCommand"));
        assert!(!links.contains("applicationDockMenu"));
    }
}

#[test]
fn menu_shortcut_hooks_follow_projected_buttons_and_command_arrows() {
    use exact_macos::{build::select_for_plan, links::emit_links, MacosAppConfig};
    let config = MacosAppConfig::defaults_for("Links");
    let keys = r#"aria-keyshortcuts="Meta+Shift+S""#;
    let arrow = r#"aria-keyshortcuts="Meta+Shift+ArrowDown""#;
    for (header, body, style, bar, needed) in [
        ("", arrow, "", "auto", true),
        (keys, "", "", "auto", true),
        ("", keys, "", "auto", false),
        ("", "", "", "auto", false),
        (keys, "", r#"appearance="none""#, "auto", false),
        (keys, "", "", "none", false),
    ] {
        let source = format!(
            r#"routes nav:
  home "/"

component App:
  state n = 0
  action share:
    n = n + 1
  view:
    main navigationKey=`${{top(nav).id}}`:
      column navigationKey=`${{top(nav).id}}` navigationBar="{bar}":
        header {style}:
          h1 "Notes"
          button "Share" {header} press=share
        button "Body" -exact-menu="file" {body} press=share
"#
        );
        let plan = contract::compile(&source).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        assert!(selected.menus && selected.nav_chrome);
        let (_, links) = emit_links(&selected);
        assert_eq!(links.contains("func macBarShortcut("), needed);
        assert_eq!(links.contains("func macEditorArrow("), needed);
    }
}

#[test]
fn links_select_window_support_only_when_the_target_can_open_a_window() {
    use exact_macos::{build::select_for_plan, MacosAppConfig};
    let app = include_str!("links/app.contract");
    let config = MacosAppConfig::defaults_for("Links");
    let plain = app
        .replace(r#" window="tab""#, "")
        .replace(r#" window="separate""#, "")
        .replace(r#" target="_blank""#, "")
        .replace(r#" target="compose""#, "")
        .replace(r#" target="cover""#, "")
        .replace(r#" target="settings""#, "");
    let local = "/preferences";
    for (href, target, windows, named) in [
        (local, "", true, true),
        (local, r#" target="settings""#, true, true),
        (local, r#" target="compose""#, true, true),
        (local, r#" target="_top""#, false, false),
        ("https://example.org/", "", false, false),
        (local, r#" target="_self""#, false, false),
        (local, r#" target="_blank""#, true, false),
        (
            local,
            r#" target=(top(nav).name == "home" ? "_blank" : "_self")"#,
            true,
            true,
        ),
        (local, r#" window="new""#, true, false),
        (local, r#" window="tab""#, true, false),
        (local, r#" window="separate""#, true, false),
        (local, r#" window="reuse""#, true, false),
        (local, r#" window="auto""#, true, false),
        ("https://example.org/", r#" target="_blank""#, false, false),
    ] {
        let source = plain
            .replacen(r#"href="/preferences""#, &format!(r#"href="{href}""#), 1)
            .replacen(
                " aria-keyshortcuts",
                &format!("{target} aria-keyshortcuts"),
                1,
            );
        let plan = contract::compile(&source).unwrap();
        assert!(plan.route_windows.is_empty());
        let selected = select_for_plan(&plan, &config, true);
        let found = (selected.multi_window, selected.named_windows);
        assert_eq!(found, (windows, named), "{href} {target:?}");
        let (header, swift) = exact_macos::links::emit_links(&selected);
        assert_eq!(swift.contains("saveFrame(of: self)"), named);
        assert_eq!(header.contains("exact_app_for_window("), windows);
    }
    let no_names = app
        .replace("name: string", "platform: string")
        .replace("page.name", "page.platform");
    let plan = contract::compile(&no_names).unwrap();
    let selected = select_for_plan(&plan, &config, true);
    assert!(selected.multi_window);
    let (header, _) = exact_macos::links::emit_links(&selected);
    assert!(!header.contains("exact_app_for_window("));
    for (shortcut, windows) in [
        ("Meta+P", false),
        ("Meta+Shift+,", false),
        ("Meta+P Meta+,", true),
    ] {
        let plan = contract::compile(&plain.replace("Meta+,", shortcut)).unwrap();
        assert_eq!(
            select_for_plan(&plan, &config, true).multi_window,
            windows,
            "{shortcut}"
        );
    }
}

#[test]
fn only_a_japanese_app_or_the_shared_host_links_menu_titles() {
    use exact_macos::{
        build::{emit_links, select_for_plan},
        plist::render_info_plist,
        select::dynamic_dev_selection,
        MacosAppConfig, DEFAULT_MIN_OS,
    };
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let mut config = MacosAppConfig::defaults_for("Titles");
    for (lang, linked) in [("en", false), ("fr", false), ("ja", true), ("ja-JP", true)] {
        config.lang = lang.to_owned();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("ExactMenuTitles"), linked, "{lang}");
        let plist = render_info_plist(&config).unwrap();
        assert_eq!(plist.contains("<string>編集</string>"), linked, "{lang}");
        assert_eq!(plist.contains("<string>戻る</string>"), linked, "{lang}");
        assert!(plist.contains(&format!("<string>{lang}</string>")));
    }
    // Several strings tables bring the titles of each, whatever the first one is.
    let app = tempfile::tempdir().unwrap();
    let strings = app.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  state count = 0 persist\n  view:\n    text t(\"hi\")\n",
    )
    .unwrap();
    config.lang = "en".to_owned();
    for (table, linked) in [("en", false), ("fr", false), ("ja", true)] {
        std::fs::write(strings.join(format!("{table}.json")), r#"{"hi":"Hi"}"#).unwrap();
        let (plan, _) = exact_macos::build::compile_app_plan(app.path()).unwrap();
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("ExactMenuTables"), linked, "{table}");
        assert!(!links.contains("ExactLanguageChoice"));
    }
    let shared = dynamic_dev_selection(DEFAULT_MIN_OS);
    let (_, links) = emit_links(&shared);
    assert!(links.contains("ExactMenuTitles") && links.contains("ExactLanguageChoice"));
}

#[test]
#[ignore = "launches one app in several languages and reads its AppKit menu bar"]
fn the_standard_menus_speak_the_language_of_the_app() {
    let app = tempfile::tempdir().unwrap();
    let strings = app.path().join("strings");
    std::fs::create_dir(&strings).unwrap();
    std::fs::write(strings.join("en.json"), r#"{"mark":"Mark"}"#).unwrap();
    std::fs::write(strings.join("ja.json"), r#"{"mark":"既読"}"#).unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state marked = 0
  action mark:
    marked = marked + 1
  action english:
    setLocale("en")
  view:
    column width=400 height=300:
      text t("mark") testId="shown"
      button t("mark") -exact-menu="edit" press=mark
      button "English" press=english testId="english"
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Languages","id":"org.example.languages"}}"#,
    )
    .unwrap();
    let home = build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-language-window"),
        "Languages",
        include_str!("LanguagesWindow.swift"),
        WindowMode::Offscreen,
    );
    let launch = |languages, shown, step, extra: &[&str]| {
        let args = ["-AppleLanguages", languages, "-Shown", shown, "-Step", step];
        let args = std::iter::once("--exact-background")
            .chain(args)
            .chain(extra.iter().copied());
        run_window(&home, "Languages", args);
    };
    // Finnish and French have no table. The probe keeps its choice apart from the app's.
    launch("(ja-JP)", "ja", "", &[]);
    launch("(en-GB, ja-JP)", "en", "", &[]);
    launch("(fr-FR, ja-JP)", "ja", "", &[]);
    launch("(fi-FI)", "en", "", &[]);
    let probe = [
        "--exact-probe",
        "report.json",
        "--exact-settings-dir",
        "settings",
    ];
    launch("(ja-JP)", "ja", "english", &probe);
    launch("(ja-JP)", "en", "", &probe);
    launch("(ja-JP)", "ja", "english", &[]);
    launch("(ja-JP)", "en", "malformed", &[]);
    launch("(ja-JP)", "ja", "", &[]);
}

#[test]
#[ignore = "reads Japanese standard menus across two offscreen AppKit windows"]
fn a_japanese_app_keeps_one_edit_menu_across_windows() {
    let ws = workspace_root();
    let _home = exercise_window(
        &ws.join("host/macos/tests/menus/localized"),
        &ws.join("target/macos-localized-menus"),
        "LocalMenus",
        include_str!("localized/LocalizedMenu.swift"),
        false,
    );
}

#[test]
#[ignore = "exercises link activation and target reuse in offscreen AppKit windows"]
fn settings_link_opens_and_reuses_its_own_window() {
    let ws = workspace_root();
    let home = build_window_fixture(
        &ws.join("host/macos/tests/menus/links"),
        &ws.join("target/macos-link-window"),
        "Links",
        include_str!("links/LinkWindow.swift"),
        WindowMode::Visible,
    );
    run_window(&home, "Links", ["--exact-background"]);
    for preference in ["manual", "always"] {
        run_window(&home, "Links", ["-AppleWindowTabbingMode", preference]);
    }
}

#[test]
#[ignore = "reopens named AppKit windows and changes the page under a hidden title"]
fn hidden_title_survives_reopening_and_toolbar_changes() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("links/app.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "app": {"name": "Hidden", "id": "org.example.hidden"},
            "host": {"macos": {"workerEngine": false, "window": {
                "hiddenTitle": true,
                "named": {"compose": {"idealWidth": 50000, "idealHeight": 480}},
                "background": {"light": "#f8fafc", "dark": "#0f172a"}
            }}}
        })
        .to_string(),
    )
    .unwrap();
    let home = super::build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-hidden-title"),
        "Hidden",
        include_str!("links/HiddenTitle.swift"),
        super::WindowMode::Offscreen,
    );
    let run = |appearance| {
        super::run_window(
            &home,
            "Hidden",
            ["--exact-background", "--exact-appearance", appearance],
        )
    };
    run("light");
    assert!(std::process::Command::new("/usr/bin/plutil")
        .args(["-insert", "ExactWindow.compactToolbar", "-bool", "YES"])
        .arg(home.path().join("Hidden.app/Contents/Info.plist"))
        .status()
        .unwrap()
        .success());
    run("dark");
}

#[test]
#[ignore = "presents an AppKit status popover on a logged-in Mac"]
fn status_popover_follows_its_button() {
    status_popover_window(false);
}

#[test]
#[ignore = "presents an AppKit status popover on a logged-in Mac with a worker session"]
fn status_popover_on_worker() {
    status_popover_window(true);
}

fn status_popover_window(worker: bool) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("popover.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "app":{"name":"Panel","id":"org.example.panel"},
            "grants":["clipboard.write"],
            "host":{"macos":{"activationPolicy":"accessory","workerEngine":worker}}
        })
        .to_string(),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join(format!("target/macos-status-popover-{worker}")),
        "Panel",
        &include_str!("PopoverWindow.swift").replace("expectsWorker", &worker.to_string()),
        true,
    );
}

#[test]
#[ignore = "runs a release AppKit window with a direct session"]
fn popover_commands_on_main() {
    popover_window(false);
}

#[test]
#[ignore = "runs a release AppKit window with a worker session"]
fn popover_commands_on_worker() {
    popover_window(true);
}

fn popover_window(worker: bool) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("popover_commands.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        serde_json::json!({
            "app":{"name":"Popover","id":"org.example.popover"},
            "host":{"macos":{"workerEngine":worker}}
        })
        .to_string(),
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join(format!("target/macos-popover-{worker}")),
        "Popover",
        &include_str!("PopoverCommandsWindow.swift").replace("expectsWorker", &worker.to_string()),
        false,
    );
}

#[test]
#[ignore = "presents tooltip popovers in a release AppKit window"]
fn interestfor_window() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("interest.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Hints","id":"org.example.hints"},"web_tooltips":{"hover_delay_ms":200}}"#,
    ).unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-interest-window"),
        "Hints",
        include_str!("InterestWindow.swift"),
        true,
    );
}

/// Measures an app's popovers in a visible window, then in an offscreen one.
fn measure_popovers(name: &str, id: &str, contract: &str, swift: &str) {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(app.path().join("app.contract"), contract).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        format!(r#"{{"app":{{"name":"{name}","id":"org.example.{id}"}}}}"#),
    )
    .unwrap();
    let target = workspace_root().join(format!("target/macos-{id}"));
    let home = exercise_window(app.path(), &target, name, swift, true);
    let frames = home.path().join("frames.txt");
    eprintln!("{}", std::fs::read_to_string(&frames).unwrap());
    super::run_window(&home, name, ["--exact-background"]);
    eprintln!("{}", std::fs::read_to_string(frames).unwrap());
}

#[test]
#[ignore = "measures native popover frames in a visible AppKit window"]
fn popover_position_area() {
    measure_popovers(
        "PopoverSides",
        "definition",
        include_str!("sides.contract"),
        include_str!("SidesWindow.swift"),
    );
}

#[test]
#[ignore = "measures native popover frames in a visible AppKit window"]
fn a_popover_stands_at_its_named_box() {
    measure_popovers(
        "Anchors",
        "anchors",
        include_str!("anchors.contract"),
        include_str!("AnchorsWindow.swift"),
    );
}

#[test]
#[ignore = "checks deferred context menus in offscreen AppKit windows"]
fn deferred_context_menus() {
    for worker in [false, true] {
        super::mail::exercise_list_fixture(
            worker,
            "ContextMenus",
            include_str!("context.contract"),
            include_str!("ContextWindow.swift"),
        );
    }
}

#[test]
#[ignore = "clicks a toolbar button in offscreen AppKit windows"]
fn a_toolbar_button_acts_on_a_click_and_opens_its_menu_on_a_right_click() {
    for worker in [false, true] {
        super::mail::exercise_list_fixture(
            worker,
            "ToolbarMenu",
            include_str!("toolbar.contract"),
            include_str!("ToolbarWindow.swift"),
        );
    }
}

/// An app whose module draws an empty view.
fn exercise_module(contract: &str, target: &str, swift: &str, visible: bool) {
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    std::fs::write(dir.join("app.contract"), contract).unwrap();
    std::fs::write(
        dir.join("app.json"),
        r#"{"app":{"name":"Presenter","id":"org.example.presenter"},"modules":["sample-menu"]}"#,
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("modules/apple")).unwrap();
    std::fs::write(
        dir.join("modules/apple/Presenter.swift"),
        include_str!("Presenter.swift"),
    )
    .unwrap();
    let out = workspace_root().join("target").join(target);
    exercise_window(dir, &out, "Presenter", swift, visible);
}

#[test]
#[ignore = "builds a macOS menu presenter and checks selection in an offscreen window"]
fn loaded_module_can_present_menus() {
    exercise_module(
        include_str!("presenter.contract"),
        "macos-presenter",
        include_str!("PresenterWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "opens a window, two dialogs and a popover and tabs out of the fields of a module"]
fn tab_leaves_a_module_for_the_control_beside_it() {
    exercise_module(
        include_str!("module-tab.contract"),
        "macos-module-tab",
        include_str!("ModuleTabWindow.swift"),
        true,
    );
}

#[test]
#[ignore = "opens a second window of an app with a menu bar item offscreen"]
fn a_status_button_takes_no_room_in_any_window() {
    let app = tempfile::tempdir().unwrap();
    let source = r#"routes nav:
  home "/"
  other "/other" window=new

component App:
  action another:
    openWindow(path("other"))
  view:
    column gap=8:
      text "First" height=20
      button "Item" press=another -exact-menu="status" width=30 height=30 testId="item"
      text "Next" height=20 testId="next"
"#;
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Room","id":"org.example.room"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-status-room"),
        "Room",
        include_str!("RoomWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "validates a window command, shortcut and submenu in two offscreen AppKit windows"]
fn toolbar_commands_follow_the_key_window_and_its_dialogs() {
    dialog_keys_window(
        "ToolbarCommands",
        false,
        include_str!("toolbar-inspector.contract"),
        include_str!("ToolbarInspectorMenu.swift"),
    );
}

#[test]
#[ignore = "exercises the Message submenu in the AppKit menu bar offscreen"]
fn message_submenu() {
    dialog_keys_window(
        "MessageMenu",
        false,
        include_str!("message.contract"),
        include_str!("MessageWindow.swift"),
    );
}

#[test]
fn message_submenu_links_require_a_placed_menu_opener() {
    use exact_macos::{build::select_for_plan, links::emit_links, MacosAppConfig};
    let guide = include_str!("../../../../docs/site/pages/platforms/macos.md");
    let source = guide
        .split_once("## Add commands to the menu bar")
        .unwrap()
        .1
        .split_once("```contract app.contract\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0;
    let links_for = |source: &str| {
        let plan = contract::compile(source).unwrap();
        let config = MacosAppConfig::defaults_for("Message");
        emit_links(&select_for_plan(&plan, &config, true)).1
    };
    for (change, selected) in [
        (source.to_owned(), true),
        (source.replace("separator menu(Message)", "file"), true),
        (source.replace("separator menu(Message)", "none"), false),
        (
            source.replace("popovertarget=\"folders\"", "press=move(\"in\")"),
            false,
        ),
        (
            source.replace(
                "popovertarget=\"folders\"",
                "popovertarget=\"folders\" popovertargetaction=\"hide\"",
            ),
            false,
        ),
        (
            source.replace("role=\"menu\" id=\"folders\"", "id=\"folders\""),
            false,
        ),
    ] {
        let links = links_for(&change);
        assert_eq!(links.contains("class MacBarSubmenu"), selected, "{change}");
        assert_eq!(
            links.contains("func macSubmenuKeys(_ item:"),
            selected,
            "{change}"
        );
    }
    let page = include_str!("page.contract");
    assert!(links_for(page).contains("func beginPageMenu("));
    assert!(!links_for(&page.replace("role=\"menu\"", "")).contains("func beginPageMenu("));
    // A styled button and one with children are boxes, not the platform's own button.
    for button in [
        r#"button "Sort" popovertarget="sort" appearance="none""#,
        "button popovertarget=\"sort\":\n        row:\n          text \"Sort\"",
    ] {
        for (panel, selected) in [
            (r#"popover="auto""#, true),
            (r#"popover="hint""#, true),
            (r#"popover="manual""#, false),
            (r#"popover="manual" closedby="any""#, true),
            (r#"popover="auto" closedby="none""#, false),
        ] {
            let source = format!(
                "component App:\n  state picked = false\n  action pick:\n    picked = true\n  view:\n    column:\n      {button}\n      column id=\"sort\" {panel} role=\"menu\":\n        button \"Name\" press=pick\n"
            );
            assert_eq!(
                links_for(&source).contains("func beginPageMenu("),
                selected,
                "{source}"
            );
        }
    }
    let both = source.replace(
        r#"popovertarget="folders""#,
        r#"popovertarget="folders" commandfor="message-menu" command="hide-popover""#,
    );
    let unrelated = source
        .replace(r#"popovertarget="folders""#, r#"press=move("in")"#)
        .replace(r#"role="group""#, "")
        .replace("text moved", r#"text moved role="group""#);
    assert!(links_for(&both).contains("class MacBarSubmenu"));
    assert!(!links_for(&unrelated).contains("NSMenuItem.sectionHeader"));
}

#[test]
#[ignore = "checks a popover's local rectangle in an AppKit window"]
fn popover_source_rect() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("rect.contract"),
    )
    .unwrap();
    for (worker, output) in [(false, "popover-rect"), (true, "popover-rect-worker")] {
        std::fs::write(
            app.path().join("app.json"),
            serde_json::json!({
                "app":{"name":"WordPopover","id":"org.example.wordpopover"},
                "host":{"macos":{"workerEngine":worker}}
            })
            .to_string(),
        )
        .unwrap();
        let home = build_window_fixture(
            app.path(),
            &workspace_root().join(format!("target/macos-{output}")),
            "WordPopover",
            include_str!("RectWindow.swift"),
            WindowMode::Visible,
        );
        run_window(&home, "WordPopover", ["--exact-background"]);
        run_window(&home, "WordPopover", []);
    }
}

#[test]
#[ignore = "tracks a page menu in an AppKit window"]
fn page_menu() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        include_str!("page.contract"),
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"name":"PageMenu","app":{"id":"com.example.repro","name":"PageMenu"}}"#,
    )
    .unwrap();
    let home = build_window_fixture(
        app.path(),
        &workspace_root().join("target/macos-page-menu"),
        "PageMenu",
        include_str!("PageMenuWindow.swift"),
        WindowMode::Visible,
    );
    run_window(&home, "PageMenu", ["--exact-background"]);
    let result = super::launch_window(home.path(), "PageMenu", []);
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    let warnings: Vec<_> = stderr
        .lines()
        .filter_map(|line| line.strip_prefix("exact-macos: using a popover because "))
        .collect();
    assert_eq!(
        warnings,
        [
            r#"Card Options → Autoplay has multiple images. Use role="menuitemcheckbox" and aria-checked for the checkmark."#,
            "Blocked → Closed cannot open its menu.",
            "Details → Keep this explanation is custom content. Use a button for a menu item.",
        ],
        "{stderr}"
    );
}

#[test]
#[ignore = "opens a live AppKit window and dispatches menu key equivalents"]
fn directional_shortcuts_follow_the_page() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"component App:
  state rtl = true
  state log = ""
  action move:
    log = log + "L"
  action back:
    log = log + "B"
    rtl = !rtl
  view:
    column direction=(rtl ? "rtl" : "ltr"):
      button "Move Left" -exact-menu="edit" aria-keyshortcuts="Physical+Mod+[" title=formatShortcut("Physical+Mod+[") press=move
      button "Go Back" -exact-menu="edit" aria-keyshortcuts="Mod+Alt+[" title=formatShortcut("Mod+Alt+[") press=back
      text log testId="log"
"#,
    ).unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Directions","id":"org.example.directions"}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-directions-window"),
        "Directions",
        r#"extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    let window = self.window!
    window.becomeKey()
    let bar = NSApp.mainMenu!
    let edit = bar.item(withTitle: "Edit")!.submenu!
    let handler = host.menuHostStorage as! MacMenuHost
    func key(_ glyph: String, _ flags: NSEvent.ModifierFlags) -> NSEvent {
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
        windowNumber: window.windowNumber, context: nil, characters: glyph,
        charactersIgnoringModifiers: glyph, isARepeat: false, keyCode: glyph == "[" ? 33 : 30)!
    }
    for (glyph, log) in [("]", "LB"), ("[", "LBLB")] {
      let left = edit.item(withTitle: "Move Left")!
      let back = edit.item(withTitle: "Go Back")!
      precondition(left.keyEquivalent == "[" && left.toolTip == "⌘[")
      precondition(!left.allowsAutomaticKeyEquivalentMirroring && left.allowsAutomaticKeyEquivalentLocalization)
      precondition(back.keyEquivalent == glyph && back.toolTip == "⌥⌘" + glyph)
      precondition(bar.performKeyEquivalent(with: key("[", .command)))
      precondition(handler.dispatchKeyEquivalent(key(glyph, [.command, .option])))
      precondition(host.snapshot!.text(host.testIds.first { $0.value == "log" }!.key) == log)
    }
  }
}
"#,
        false,
    );
}

#[test]
#[ignore = "zooms a resizable AppKit window offscreen"]
fn zoom_uses_the_ideal_content_size() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        "component App:\n  view:\n    text \"Document\"\n",
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Zoom","id":"org.example.zoom"},"host":{"macos":{"window":{
            "width":600,"height":500,"idealWidth":900,"idealHeight":700
        }}}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-ideal-window"),
        "Zoom",
        include_str!("IdealWindow.swift"),
        false,
    );
}

#[test]
#[ignore = "zooms pages below and behind a sidebar toolbar in offscreen AppKit windows"]
fn zoom_accounts_for_the_sidebar_toolbar() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  library "/" split Library minWidth=600 default=all:
    all "/all" Document

component App:
  state cover = false
  action toggle:
    cover = !cover
  view:
    main viewport-fit=(cover ? "cover" : "auto") width="100%" height="100%":
      outlet
      button "Cover" testId="cover" press=toggle

component Library:
  view:
    link "Draft" href="/all" target="draft"

component Document:
  view:
    link "New" href="/all" target="_blank"
"#,
    )
    .unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"SidebarZoom","id":"org.example.sidebarzoom"},
        "host":{"macos":{"workerEngine":false,"window":{
            "width":800,"height":500,"idealWidth":900,"idealHeight":700
        }}}}"#,
    )
    .unwrap();
    exercise_window(
        app.path(),
        &workspace_root().join("target/macos-sidebar-zoom"),
        "SidebarZoom",
        include_str!("SidebarZoom.swift"),
        false,
    );
}
