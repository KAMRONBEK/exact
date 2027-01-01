//! Which edits the development hosts survive without a native build (LLP 1258.002 D2).
use super::{emit_links, prebuilt::recipe_args, select::dynamic_dev_selection};
use super::{select_for_plan, MacosAppConfig, SelectedPlan};

fn select(state: &str, view: &str) -> SelectedPlan {
    let source = format!(
        "component App:\n  state n = 0{state}\n  action more:\n    n = n + 1\n  view:\n    column:\n      button \"More\" press=more\n      {view}\n"
    );
    let plan = contract::compile(&source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    select_for_plan(&plan, &MacosAppConfig::defaults_for("trial"), false)
}

#[test]
fn only_an_app_with_escape_links_cancel() {
    for (button, expected) in [
        (r#"button "Cancel" press=more"#, false),
        (
            r#"button "Cancel" press=more -exact-accessibility-action="escape""#,
            true,
        ),
    ] {
        let app = select("", button);
        assert_eq!(app.archive_plan.accessibility_actions, expected);
        assert_eq!(
            emit_links(&app).1.contains("accessibilityPerformCancel"),
            expected
        );
    }
}

#[test]
fn seeded_shared_development_host_links_no_playback_controls() {
    let shared = dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(shared.video && !shared.video_controls);
    assert!(!shared.capabilities().contains("video_controls"));
    let work = std::path::Path::new("/work");
    let shared_sources = super::host_sources(&shared, work, false);
    assert!(shared_sources
        .iter()
        .any(|p| p.ends_with("VideoView.swift")));
    assert!(!shared_sources
        .iter()
        .any(|p| p.ends_with("VideoControls.swift")));
    let shared_frameworks = super::frameworks(&shared);
    assert!(shared_frameworks.iter().any(|f| f == "AVFoundation"));
    assert!(!shared_frameworks.iter().any(|f| f == "AVKit"));
    let (_, links) = emit_links(&shared);
    assert!(
        links.contains("func presentMacVideoControls(_ view: SceneVideoView, _ shown: Bool) {}")
    );
    assert!(!links.contains("presentPlaybackControls"));
}

#[test]
fn the_shared_development_host_has_the_services_menu() {
    let shared = dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(emit_links(&shared).1.contains("NSApp.servicesMenu"));
}

#[test]
fn the_shared_host_restores_persisted_state() {
    let app = select(" persist", "text \"Saved {n}\"");
    assert!(app.capabilities().contains("core.root_settings"));
    let host = dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(app.capabilities().is_subset(&host.capabilities()));
    let flags = recipe_args(&host, None).unwrap().join(" ");
    for flag in [
        "exact_core_dynamic",
        "exact_core_product",
        "exact_root_settings",
        "exact_shared_settings",
        "exact_host_appkit",
        "exact_no_scene_colours",
        "exact_bound_path",
        "exact_wall_clock",
        "exact_select_control",
        "exact_live_options",
        "exact_mac_paragraph_menus",
        "exact_mac_selection",
        "exact_mac_focus",
        "exact_focus_pairs",
        "exact_mac_characters",
        "exact_selection_events",
        "exact_composition",
        "exact_field_length",
        "exact_date_input",
        "exact_color_input",
        "exact_file_input",
        "exact_file_folders",
        "exact_file_photos",
        "exact_file_cancel",
        "exact_file_error",
        "exact_interest",
        "exact_text_popover",
        "exact_geometry_observers",
        "exact_advisory",
        "exact_access_options",
        "exact_accessibility_actions",
    ] {
        assert_eq!(
            flags.matches(&format!("'{flag}'")).count(),
            1,
            "{flag} in {flags}"
        );
    }
    for ios in ["key_routes", "section_reorder"] {
        assert!(!flags.contains(&format!("exact_{ios}")), "{flags}");
    }
    assert!(!flags.contains("EXACT_CORE_LINKS"));
}

#[test]
fn seeded_a_dedicated_host_survives_an_edit_that_uses_another_feature() {
    // The shared host does not keep the screen awake and has no text that wraps anywhere.
    edits_keep_the_host("exact_wakelock", |app| app.archive_plan.wakelock = true);
    edits_keep_the_host("tier2-text", |app| {
        (app.tier2, app.archive_plan.tier2) = (true, true)
    });
}

#[test]
fn the_first_compile_of_a_dedicated_host_names_what_the_shared_host_lacks() {
    let core = tempfile::tempdir().unwrap();
    let report = serde_json::json!({"missing": ["core.tier2", "launch", "tier2"]});
    let why = super::compatibility::first_compile(&report, core.path()).unwrap();
    assert!(why.ends_with(": launch, tier2"), "{why}");
    // A new shared slot holds these before its first compile, which must wait for the modules.
    for name in [".used", "imports"] {
        std::fs::create_dir(core.path().join(name)).unwrap();
    }
    assert!(!super::compatibility::compiled(core.path()));
    std::fs::create_dir(core.path().join("rust-core-dynamic")).unwrap();
    assert!(super::compatibility::first_compile(&report, core.path()).is_none());
    assert!(super::compatibility::compiled(core.path()));
}

/// What an author is likely to add in an afternoon (LLP 1172.008.002 D1).
#[test]
fn the_shared_host_opens_an_app_with_app_ts_copied_text_and_sounds() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let write = |file: &str, text: &str| std::fs::write(dir.join(file), text).unwrap();
    std::fs::create_dir(dir.join("assets")).unwrap();
    std::fs::copy(
        super::root().join("semantics/corpus/actions/assets/tick.wav"),
        dir.join("assets/chime.wav"),
    )
    .unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.trial","name":"Trial"},"grants":["clipboard.write"]}"#,
    );
    write("app.ts", "export const shout = (word: string) => word;");
    write(
        "app.contract",
        "sound \"assets/chime.wav\"
component App:
  resource loud = shout(\"a\") as shape string else empty()
  action go:
    copyText(\"a\")
    playSound(\"assets/chime.wav\")
  view:
    button `${loud}` press=go
",
    );
    let app = super::compile_presented_app(dir, None, false).unwrap();
    let config = MacosAppConfig::defaults_for("trial");
    let (compatible, report) = super::compatibility::requirements(&app, &config, dir, false);
    let needs: Vec<_> = report["required"].as_array().unwrap().iter().collect();
    for need in ["core.ibex_carrier", "core.clipboard_writer", "core.sounds"] {
        assert!(needs.iter().any(|name| *name == need), "{need}");
    }
    assert!(compatible, "{}", report["missing"]);
    // Its worker and player find out from the bundle whether the app has code and sounds.
    let (_, swift) = emit_links(&dynamic_dev_selection(&config.minimum_os));
    assert!(swift.contains("macDeliveryIbc == nil && !hasAppCode { return true }"));
    assert!(swift.contains("macDeliveryIbc == nil && !hasAppCode { return macEditsSettled(host) }"));
    assert!(swift.contains("forResource: \"sounds\""));
    let (_, release) = emit_links(&select_for_plan(&app.plan, &config, true));
    assert!(!release.contains("macDeliveryIbc == nil") && !release.contains("\"sounds\""));
}

/// `exact build macos` then links the archive that `exact dev macos` has compiled.
#[test]
fn an_app_that_the_shared_host_can_open_has_the_archive_of_that_host() {
    let config = MacosAppConfig::defaults_for("trial");
    let host = dynamic_dev_selection(&config.minimum_os);
    for view in ["text \"{n}\"", "input aria-label=\"Name\" value=\"\""] {
        let mut app = select("", view);
        assert!(app.widen(&config));
        let recipe = |app| recipe_args(app, None).unwrap();
        assert_eq!(recipe(&app), recipe(&host), "{view}");
    }
}

fn edits_keep_the_host(needs: &str, add: impl Fn(&mut SelectedPlan)) {
    let config = MacosAppConfig::defaults_for("trial");
    let build = |view: &str| {
        let mut app = select("", view);
        add(&mut app);
        let narrow = recipe_args(&app, None).unwrap();
        assert!(app.widen(&config), "{needs} compiles for its plan");
        let recipe = recipe_args(&app, None).unwrap();
        assert!(recipe.iter().any(|arg| arg.contains(needs)));
        (narrow, (recipe, emit_links(&app)))
    };
    let (narrow, wide) = build("text \"{n}\"");
    let mut changed = false;
    for view in [
        "text \"{n}\" opacity=(n > 3 ? 0.5 : 1)",
        "image \"https://example.org/a.png\" width=20 height=20 aria-label=\"A\"",
        "input type=\"date\" aria-label=\"Day\" value=\"2026-12-24\"",
        "input aria-label=\"Name\" value=\"\"",
        "select aria-label=\"Size\" value=\"a\":\n        option \"A\" value=\"a\"",
    ] {
        let (other, host) = build(view);
        changed |= other != narrow;
        assert!(host == wide, "{view} changes the host");
    }
    assert!(changed, "no edit asks for another archive");
}

#[test]
fn a_bundled_svg_is_drawn_for_the_image_loader() {
    let app = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    std::fs::create_dir_all(app.path().join("assets")).unwrap();
    std::fs::create_dir_all(app.path().join("Contents/Resources")).unwrap();
    for path in ["assets/mark.svg", "assets/work.svg"] {
        file(
            path,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><path d="M0 0h8v8z"/></svg>"#,
        );
    }
    file(
        "app.contract",
        r#"component App:
  state picked = "symbol:star"
  action pick(path: string):
    picked = path
  view:
    column:
      image "assets/mark.svg" width=8 height=8 alt="Mark"
      image picked width=8 height=8 alt="Selected account"
      button "Work" press=pick("assets/work.svg")
"#,
    );
    let compiled = super::compile_presented_app(app.path(), None, false)
        .map_err(|e| e.to_string())
        .unwrap();
    let contents = app.path().join("Contents");
    let config = MacosAppConfig::defaults_for("Mark");
    compiled.stage(app.path(), &contents, &config).unwrap();
    for name in ["mark", "work"] {
        let drawn = contents.join(format!("Resources/ExactImages/assets/{name}.svg.3x.png"));
        assert!(drawn.is_file(), "missing {}", drawn.display());
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles the module SDK and an app's Swift provider"]
fn a_mistake_in_a_provider_is_reported_before_the_archive_builds() {
    let app = tempfile::tempdir().unwrap();
    let file = |name: &str, text: &str| {
        let path = app.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    file(
        "app.json",
        r#"{"app":{"id":"dev.exact.gauge","name":"Gauge"},"packages":["local/gauge"]}"#,
    );
    file(
        "app.contract",
        "use read from \"local/gauge\"\ncomponent App:\n  mutation answer as shape string\n  action start:\n    send answer = read()\n  view:\n    button \"Read\" press=start\n",
    );
    file(
        "modules/gauge/module.contract",
        "module:\n  async read() -> string\n",
    );
    file(
        "modules/gauge/macos/Gauge.swift",
        "import ExactAppModules\nlet level: Int = \"high\"\nlet other = missing\n",
    );
    let out = app.path().join("out");
    let options = super::MacosBuildOptions {
        unsigned: true,
        out_dir: Some(out.clone()),
        ..Default::default()
    };
    let error = super::build_app(app.path(), &options).unwrap_err();
    let lines: Vec<_> = error.lines().collect();
    let place = "modules/gauge/macos/Gauge.swift";
    assert!(
        lines[0].starts_with(&format!("{place}:2:18: error: ")),
        "{error}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with(&format!("{place}:3:13: error: "))),
        "{error}"
    );
    assert!(!error.contains("swiftc"), "{error}");
    let work = super::publish::locked_work(out).unwrap().1;
    assert!(work.join("ExactAppModules.swiftmodule").is_file());
    assert!(
        !work.join("core-links.rs").exists(),
        "the archive was built first"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds a development app with Xcode"]
fn a_passkey_app_runs_in_development_without_its_entitlement() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/passkeys/tests/account");
    let cache = tempfile::tempdir().unwrap();
    let product = super::build_dev_generation_observing(&app, cache.path(), Some(1), None).unwrap();
    assert!(product.signed && product.entitlements_path.is_none());
}

/// The widened host takes its links from no plan, so only a launch shows that they serve the text.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds and opens a development app with Xcode"]
fn a_widened_host_opens_text_that_wraps_anywhere() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("wrap");
    std::fs::create_dir(&app).unwrap();
    let view = "text \"unbreakable\" overflow-wrap=\"anywhere\" width=40";
    let source = format!("component App:\n  view:\n    {view}\n");
    std::fs::write(app.join("app.contract"), source).unwrap();
    let product =
        super::build_dev_generation_observing(&app, &dir.path().join("out"), Some(1), None)
            .unwrap();
    let report = dir.path().join("report.json");
    let run = std::process::Command::new(&product.executable)
        .args(["--exact-background", "--exact-exit-after-probe"])
        .arg("--exact-probe")
        .arg(&report)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{stderr}");
    assert!(std::fs::read_to_string(report)
        .unwrap()
        .contains("unbreakable"));
}

/// The text needs a host of its own, which `exact dev` compiles without the shared host's check.
#[cfg(target_os = "macos")]
#[test]
fn a_development_host_of_its_own_refuses_what_check_refuses() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("own");
    std::fs::create_dir(&app).unwrap();
    let source = "component App:\n  view:\n    column:\n      text \"unbreakable\" overflow-wrap=\"anywhere\"\n      view filter=\"hue-rotate(20deg)\"\n";
    std::fs::write(app.join("app.contract"), source).unwrap();
    let refused =
        super::build_dev_generation_observing(&app, &dir.path().join("out"), Some(1), None)
            .unwrap_err()
            .to_string();
    assert!(refused.contains("style.filter"), "{refused}");
}

/// The shared host links more of the Swift than any app here, so no build of an app checks it.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "typechecks all the Swift of the shared development host"]
fn the_shared_host_typechecks() {
    typechecks(&dynamic_dev_selection(crate::DEFAULT_MIN_OS), true);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "typechecks all the Swift of the development host with the full text engine"]
fn the_host_of_an_app_with_the_full_text_engine_typechecks() {
    let view = "text \"unbreakable\" overflow-wrap=\"anywhere\" width=40";
    let mut host = select("", view);
    assert!(host.tier2 && host.widen(&MacosAppConfig::defaults_for("trial")));
    typechecks(&host, true);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "typechecks all the Swift of a small app that the uniform renderer draws"]
fn the_host_of_a_small_app_with_the_uniform_renderer_typechecks() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let mut config = MacosAppConfig::defaults_for("trial");
    config.uniform = true;
    typechecks(&select_for_plan(&plan, &config, true), false);
}

#[cfg(target_os = "macos")]
fn typechecks(host: &SelectedPlan, calls: bool) {
    let work = tempfile::tempdir().unwrap();
    let work = work.path();
    super::write_host_headers(work, host, emit_links(host), true).unwrap();
    let sdk = super::strings(&["--sdk", "macosx", "--show-sdk-path"]);
    let sdk = super::sdk_tool("xcrun", &sdk).unwrap();
    let triple = super::swift_target_triple(crate::DEFAULT_MIN_OS);
    let mut args = super::swift_driver(&triple, &sdk);
    if host.archive_plan.clipboard_writer {
        super::clipboard::attach(work, &sdk, &triple, work, &mut args, None).unwrap();
        args.extend(super::path_args([
            super::root().join("apple/clipboard/ClipboardCommands.swift")
        ]));
    }
    args.extend(super::swift_imports(work));
    args.extend(super::strings(&["-typecheck", "-suppress-warnings"]));
    args.extend(super::swift_defines(host));
    args.extend(super::path_args(super::host_sources(host, work, calls)));
    super::run_swift(&args, work).unwrap();
}

#[test]
fn the_shared_host_of_this_mac_skips_whole_program_optimization() {
    let host = dynamic_dev_selection(crate::DEFAULT_MIN_OS);
    assert!(host.archive_plan.development && host.archive_plan.quick);
}

#[cfg(target_os = "macos")]
#[test]
fn a_kept_app_with_beforeunload_typechecks() {
    let source = include_str!("../tests/mail/unload.contract").replace(
        "component App:",
        "component App:\n  mutation bought as shape string keep 5m",
    );
    let plan = contract::compile(&source).unwrap();
    crate::admit::admit_plan(&plan, std::path::Path::new("."), false).unwrap();
    let host = select_for_plan(&plan, &MacosAppConfig::defaults_for("orders"), true);
    assert!(host.shared_app && !host.multi_window);
    typechecks(&host, false);
}

#[test]
fn only_an_app_with_a_glass_union_links_the_shared_glass() {
    let source = include_str!("../../../apple/tool/tests/scene_admission/glass-union.contract");
    let plain = include_str!("../../../apple/tool/tests/scene_admission/glass-pair.contract");
    for (source, expected) in [(source, true), (plain, false)] {
        let plan = contract::compile(source).unwrap();
        let app = select_for_plan(&plan, &MacosAppConfig::defaults_for("Pages"), true);
        assert_eq!(app.archive_plan.glass_unions, expected);
        assert_eq!(
            emit_links(&app).1.contains("class MacGlassUnionView"),
            expected
        );
    }
}

#[test]
fn only_lists_with_rotors_link_the_appkit_search_delegate() {
    let source = include_str!("../../../apps/apple-list/a-rotor.contract");
    let plain = source.replace(
        r#" -exact-rotor=Rotor(name="Missed answers", keys=missedIds)"#,
        "",
    );
    let large = include_str!("../../../apple/tool/tests/accessibility/a-rotor-window.contract");
    let mixed = large.replace(
        r#" -exact-rotor=Rotor(name="Missed answers", keys=missedIds)"#,
        "",
    );
    for (source, expected, window) in [
        (source, true, false),
        (plain.as_str(), false, false),
        (large, true, true),
        (mixed.as_str(), true, false),
    ] {
        let plan = contract::compile(source).unwrap();
        let app = select_for_plan(&plan, &MacosAppConfig::defaults_for("trial"), true);
        assert_eq!(app.archive_plan.list_rotors, expected);
        let flags = app.archive_plan.product_rustflags();
        assert_eq!(flags.contains(&"exact_window_rotors"), window);
        assert_eq!(emit_links(&app).1.contains("struct RotorWindow"), window);
        assert_eq!(
            emit_links(&app)
                .1
                .contains("NSAccessibilityCustomRotorItemSearchDelegate"),
            expected
        );
    }
}

#[test]
fn a_view_timeline_waits_for_a_scroller_in_a_dedicated_host() {
    let config = MacosAppConfig::defaults_for("Cards");
    let source = r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    box height=100 animation="fade 1s linear both" animation-timeline="view()"
"#;
    let plan = contract::compile(source).unwrap();
    for release in [true, false] {
        let mut host = select_for_plan(&plan, &config, release);
        if !release {
            // Widening adds scroll views, but the plan still has no scroll clock.
            assert!(host.widen(&config));
        }
        let swift = emit_links(&host).1;
        assert!(!host.scroll_timelines);
        assert!(!swift.contains("struct ViewTimeline {"));
        assert!(!swift.contains("view = MotionViewSource("));
    }
}

#[test]
fn shared_host_restores_only_windows_of_plans_with_restore_state() {
    let config = MacosAppConfig::defaults_for("library");
    let (_, swift) = emit_links(&dynamic_dev_selection(&config.minimum_os));
    for marker in ["", " restore"] {
        let plan = contract::compile(&format!(
            "component App:\n  state selection = 0{marker}\n  view:\n    text selection\n"
        ))
        .unwrap();
        let plist = crate::plist::render_plan_plist(
            &config,
            false,
            &plan,
            &Default::default(),
            None,
            false,
            &[],
        )
        .unwrap();
        assert_eq!(
            plist.contains("<key>ExactRestoreWindows</key>"),
            !marker.is_empty()
        );
    }
    assert!(swift.contains("object(forInfoDictionaryKey: \"ExactRestoreWindows\")"));
    assert!(swift.contains(
        "waitsForMacRestoration(_ app: ExactMacAppDelegate) -> Bool { macRestoreWindows }"
    ));
    let (_, enable) = swift.split_once("func enableMacRestoration(").unwrap();
    assert!(enable
        .lines()
        .nth(1)
        .unwrap()
        .contains("guard macRestoreWindows"));
}

#[test]
fn menu_edits_invalidate_the_development_host() {
    let swift = tempfile::tempdir().unwrap();
    let key = |edit: &str| {
        super::dev::host_key("14.0", swift.path(), |path| {
            Ok(vec![u8::from(path.ends_with(edit))])
        })
        .unwrap()
    };
    let original = key("unrelated");
    for source in ["MenuImage.swift", "MenuLabels.swift", "MenuPicture.swift"] {
        assert_ne!(key(source), original, "{source}");
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_missing_drag_timeline_typechecks_without_gestures() {
    let config = super::MacosAppConfig::defaults_for("Cards");
    let plan = contract::compile(
        r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    column -exact-drag-timeline="none":
      text "Card" animation="fade 1s" animation-timeline="--missing"
"#,
    )
    .unwrap();
    let selected = super::select_for_plan(&plan, &config, true);
    assert!(!selected.swipes);
    typechecks(&selected, false);
}
