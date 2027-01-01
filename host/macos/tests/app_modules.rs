use exact_macos::{admit_plan, build::emit_links, select::select_for_plan, MacosAppConfig};
use std::{fs, path::Path};

fn panel(app: &Path) -> exact_plan::Plan {
    fs::write(
        app.join("app.json"),
        r#"{"name":"Panel","app":{"id":"test.native.panel","name":"Panel"},"modules":["sample-panel","route-panel"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        include_str!("package/Panel.contract"),
    )
    .unwrap();
    exact_macos::build::compile_app_plan(app).unwrap().0
}

#[test]
fn macos_quit_drains_only_rust_streams_after_session_teardown() {
    let app = include_str!("../swift/App.swift");
    let quit = app
        .split_once("func applicationWillTerminate(")
        .unwrap()
        .1
        .split_once("\n  }")
        .unwrap()
        .0;
    assert!(quit.contains("launchParts.stop()\n    finishMacStreams()"));
    let mut selected = exact_macos::select::dynamic_dev_selection("14.0");
    selected.archive_plan.app_modules = true;
    let links = emit_links(&selected).1;
    assert!(links.contains("func finishMacStreams() {}"));
    assert!(!links.contains("ExactMacClosingStreams"));
    assert!(
        !include_str!("../../../apple/native-views/NativeProviders.swift")
            .contains("ExactMacClosingStreams")
    );
}

#[test]
fn seeded_macos_native_view_requires_swift_and_selects_only_its_own_host() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path();
    let plan = panel(app);
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let missing = admit_plan(&plan, app, false).unwrap_err();
    assert!(
        missing
            .iter()
            .any(|r| r.message.contains("modules/apple/*.swift")),
        "{missing:?}"
    );
    let modules = app.join("modules/apple");
    fs::create_dir_all(&modules).unwrap();
    let source = modules.join("Panel.swift");
    #[cfg(unix)]
    {
        fs::write(app.join("outside.swift"), "").unwrap();
        std::os::unix::fs::symlink("../../outside.swift", &source).unwrap();
        let invalid = admit_plan(&plan, app, false).unwrap_err();
        assert!(
            invalid
                .iter()
                .any(|r| r.message.contains("escapes modules/apple")),
            "{invalid:?}"
        );
        fs::remove_file(&source).unwrap();
        let cycle = modules.join("again");
        std::os::unix::fs::symlink(".", &cycle).unwrap();
        let invalid = admit_plan(&plan, app, false).unwrap_err();
        assert!(
            invalid.iter().any(|r| r.message.contains("cycle")),
            "{invalid:?}"
        );
        admit_plan(&plain, app, false).unwrap();
        fs::remove_file(cycle).unwrap();
    }
    let launch = modules.join("apple/launch");
    fs::create_dir_all(&launch).unwrap();
    fs::write(launch.join("AppleLaunch.swift"), "import AppKit").unwrap();
    assert!(admit_plan(&plan, app, false).is_err());
    fs::write(&source, include_str!("NativePanel.swift")).unwrap();
    assert_eq!(
        exact_apple_tool::build::native_views::discover_swift_sources(app).unwrap(),
        [source.canonicalize().unwrap()]
    );
    admit_plan(&plan, app, false).unwrap();
    let origin = admit_plan(&plan, app, true).unwrap_err();
    let panel = origin
        .iter()
        .find(|r| r.key.as_deref() == Some("host.macos.route-panel"))
        .unwrap();
    assert_eq!(panel.sites.len(), 1);
    assert!(panel.guidance.as_deref().unwrap().contains("route-panel"));
    // Registration is generated separately from the host's scene hooks.
    let out = tempfile::tempdir().unwrap();
    let build = exact_apple_tool::build::native_views::local::Build {
        out: out.path(),
        cache: out.path(),
        resources: out.path(),
        sdk: "",
        sdk_name: "macosx",
        triple: "arm64-apple-macos14.0",
        has_exact_modules: false,
    };
    let mut sources = Vec::new();
    exact_apple_tool::build::native_views::local::macos(&plan, app)
        .unwrap()
        .attach(&build, &mut sources)
        .unwrap();
    assert!(sources.contains(&source.canonicalize().unwrap()));
    assert!(fs::read_to_string(out.path().join("AppModules.swift"))
        .unwrap()
        .contains("exactModule"));
    let source = include_str!("mail/unload.contract").replace(
        "      input value=draft",
        "      route-panel width=24 height=24\n      input value=draft",
    );
    fs::write(app.join("app.contract"), source).unwrap();
    let guarded = exact_macos::build::compile_app_plan(app).unwrap().0;
    let errors = admit_plan(&guarded, app, false).unwrap_err();
    assert!(
        errors.iter().any(
            |error| error.key.as_deref() == Some("handlers.event.beforeunload")
                && error.message.contains("route-panel")
        ),
        "{errors:?}"
    );
    let contract_source = include_str!("package/Panel.contract")
        .replace("        route-panel width=24 height=24", "");
    fs::write(app.join("app.contract"), contract_source).unwrap();
    let unrelated = exact_macos::build::compile_app_plan(app).unwrap().0;
    let cfg = MacosAppConfig::load(app).unwrap();
    for release in [false, true] {
        let selected = select_for_plan(&plan, &cfg, release);
        assert!(selected.native_hints && selected.captured.is_some_and(|c| c.shown));
        let (_, swift) = emit_links(&selected);
        assert!(swift.contains("SceneNativeViewContainer"));
        assert!(swift.contains("MacNativePictures"));
        assert_eq!(swift.contains("captureControlPage"), !release);
        assert!(selected.multi_window && swift.contains("extension SessionView: ExactRouteHost"));
        let (_, unrelated_swift) = emit_links(&select_for_plan(&unrelated, &cfg, release));
        assert!(!unrelated_swift.contains("extension SessionView: ExactRouteHost"));
        let (_, plain_swift) = emit_links(&select_for_plan(&plain, &cfg, release));
        assert!(!plain_swift.contains("ExactRouteHost"));
        assert!(!plain_swift.contains("MacNativePictures"));
        assert_eq!(plain_swift.contains("captureControlPage"), !release);
        assert!(!plain_swift.contains("exactModule") && !plain_swift.contains("NativeViewHost"));
    }
}

#[test]
fn seeded_launch_requires_declared_local_sources_and_preserves_order() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let check = |names: &str| {
        fs::write(app.join("app.json"), format!(r#"{{"launch":{names}}}"#)).unwrap();
        admit_plan(&plan, app, false)
    };
    for names in [
        r#"["first","first"]"#,
        r#"["../path"]"#,
        r#"[""]"#,
        r#"["A"]"#,
        r#"["2a"]"#,
        "null",
    ] {
        assert!(check(names).is_err(), "{names}");
    }
    let both = r#"["ti-mer","cache2"]"#;
    let timer = app.join("modules/ti-mer/apple/launch");
    let cache = app.join("modules/cache2/apple/launch");
    fs::create_dir_all(&timer).unwrap();
    fs::write(timer.join("Timer.swift"), "").unwrap();
    assert!(check(both).unwrap_err()[0]
        .message
        .contains("modules/cache2/apple/launch"));
    #[cfg(unix)]
    {
        fs::create_dir_all(cache.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&timer, &cache).unwrap();
        assert!(check(both).is_err());
        fs::remove_file(&cache).unwrap();
        fs::create_dir(&cache).unwrap();
        let alias = cache.join("Alias.swift");
        std::os::unix::fs::symlink(timer.join("Timer.swift"), &alias).unwrap();
        assert!(check(both).is_err());
        fs::remove_file(alias).unwrap();
    }
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("Cache.swift"), "").unwrap();
    check(both).unwrap();
    let links = || {
        let config = MacosAppConfig::load(app).unwrap();
        emit_links(&select_for_plan(&plan, &config, true)).1
    };
    let active = links();
    assert!(active.find("TiMerLaunch.self").unwrap() < active.find("Cache2Launch.self").unwrap());
    let split = r#"{"launch":["cache2"],"host":{"macos":{"launch":["ti-mer"]}}}"#;
    fs::write(app.join("app.json"), split).unwrap();
    admit_plan(&plan, app, false).unwrap();
    let own = links();
    assert!(own.find("Cache2Launch.self").unwrap() < own.find("TiMerLaunch.self").unwrap());
    check("[]").unwrap();
    let plain = links();
    assert!(!plain.contains("ExactLaunchPart"));
    assert!(!plain.contains("ExactSceneCovered"));
}

#[test]
fn origin_does_not_link_the_core_text_scale_entry() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let config = MacosAppConfig::defaults_for("demo");
    let mut selected = select_for_plan(&plan, &config, false);
    assert!(emit_links(&selected).0.contains("exact_mac_text_scale"));
    selected.origin = true;
    selected.captured = None;
    assert!(!emit_links(&selected).0.contains("text_scale"));
}

#[test]
fn macos_original_bytes_require_images_and_a_module() {
    let cfg = MacosAppConfig::defaults_for("demo");
    for (body, images) in [
        (r#"text "Hello""#, false),
        (r#"image "assets/p.png""#, true),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {body}\n")).unwrap();
        for (modules, views) in [(false, false), (true, false), (false, true)] {
            let mut selected = select_for_plan(&plan, &cfg, true);
            (selected.archive_plan.app_modules, selected.native_views) = (modules, views);
            assert_eq!(
                emit_links(&selected)
                    .1
                    .contains("SceneImageView: ExactImageSource"),
                images && (modules || views)
            );
        }
    }
}

#[test]
fn text_marks_require_a_module_and_shaped_text() {
    let cfg = MacosAppConfig::defaults_for("labels");
    // One balanced text and the engine shapes the text of the whole app.
    for (label, other, eligible) in [
        (r#"user-select="text""#, "", false),
        ("", r#"text-wrap="balance""#, false),
        (r#"user-select="text""#, r#"text-wrap="balance""#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column:\n      text \"A short headline\" {label}\n      text \"Its deck\" {other}\n"
        ))
        .unwrap();
        let mut selected = select_for_plan(&plan, &cfg, true);
        assert!(!emit_links(&selected).1.contains("ExactTextMark"));
        selected.archive_plan.app_modules = true;
        assert_eq!(emit_links(&selected).1.contains("ExactTextMark"), eligible);
    }
}

#[test]
fn menu_presentation_requires_a_module_and_an_authored_menu_or_control() {
    let cfg = MacosAppConfig::defaults_for("demo");
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let choices = contract::compile(include_str!("select/app.contract")).unwrap();
    let menu = contract::compile(include_str!("menus/context.contract")).unwrap();
    let page = contract::compile(include_str!("menus/page.contract")).unwrap();
    for (plan, eligible) in [
        (&plain, false),
        (&choices, true),
        (&menu, true),
        (&page, true),
    ] {
        let mut selected = select_for_plan(plan, &cfg, true);
        assert!(!emit_links(&selected).1.contains("ExactMenuPresenter"));
        selected.archive_plan.app_modules = true;
        assert_eq!(
            emit_links(&selected).1.contains("ExactMenuPresenter"),
            eligible
        );
    }
}

#[test]
fn a_browser_tab_requires_an_app_without_collections() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let package = exact_pkg_webview::PACKAGE_ID;
    fs::write(
        app.join("app.json"),
        format!(r#"{{"app":{{"id":"test.tabs","name":"Tabs"}},"packages":["{package}"]}}"#),
    )
    .unwrap();
    let tab = format!("use Browser as browser-tab from \"{package}\"\n");
    let notes = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
"#;
    let view = r#"component App:
  view:
    column:
      browser-tab src="https://example.org/" height=120
"#;
    let list = r#"      list virtualized=true height=160 estimated-item-height=40:
        for n in notes:
          row height=40:
            text n.id
"#;
    let check = |source: String| {
        let entry = app.join("app.contract");
        fs::write(&entry, source).unwrap();
        match contract::compile_path_ported_for_target(&entry, "macos").unwrap() {
            contract::PortCompiled::Ordinary(plan, _) => admit_plan(&plan, app, false),
            contract::PortCompiled::Collection(it) => admit_plan(it.plan.plan(), app, true),
        }
    };
    check(format!("{tab}{view}")).unwrap();
    let refused = check(format!("{tab}{notes}{view}{list}")).unwrap_err();
    assert!(
        refused[0].message.contains("Browser")
            && refused[0].message.contains("without collections"),
        "{refused:?}"
    );
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds local Swift providers and opens an AppKit window"]
fn form_controls() -> exact_apple_tool::Result<()> {
    forms::probe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/forms"),
        &["ImportBar", "DeckPopup"],
        &[
            "modules/import-bar/macos/ImportBar.swift",
            "modules/deck-popup/macos/DeckPopup.swift",
            "Probe.swift",
        ],
    )
}

#[cfg(target_os = "macos")]
mod forms;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs named Undo in two AppKit windows"]
fn review_undo() -> exact_apple_tool::Result<()> {
    forms::probe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apple/tool/tests/native_views/review"),
        &["Review"],
        &[
            "modules/review/apple/Registration.swift",
            "modules/review/macos/Review.swift",
            "Check.swift",
        ],
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "runs TipKit in an AppKit window"]
fn inline_tip() -> exact_apple_tool::Result<()> {
    forms::probe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/apple-alerts/inline-tip"),
        &["InlineTip"],
        &[
            "modules/inline-tip/apple/Lesson.swift",
            "modules/inline-tip/macos/Tip.swift",
            "Check.swift",
        ],
    )
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compares the daily goal with SwiftUI gauges in an AppKit window"]
fn goal_gauge() -> exact_apple_tool::Result<()> {
    forms::probe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apple/tool/tests/native_views/gauge"),
        &["GoalGauge"],
        &[
            "modules/goal-gauge/apple/GoalGauge.swift",
            "modules/goal-gauge/macos/Face.swift",
            "../MacGoal.swift",
        ],
    )
}

#[test]
fn finder_read_access_does_not_grant_temporary_files() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package/books");
    contract::preflight(&app, Some("macos")).unwrap();
    let plan = exact_macos::build::compile_app_plan(&app).unwrap().0;
    let reader = exact_apple_tool::build::native_views::local::macos(&plan, &app).unwrap();
    assert!(reader.calls && !reader.picked_files);
    assert!(!reader.can_reuse_host());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles the selected Swift reader and opens two coordinated snapshots"]
fn finder_books_belong_to_the_receiving_session() -> exact_apple_tool::Result<()> {
    forms::probe(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package/books"),
        &["Book"],
        &["modules/book/macos/Book.swift", "Probe.swift"],
    )
}

#[test]
fn swift_preview_setup_is_for_mac_and_simulator_launches() {
    let app = tempfile::tempdir().unwrap();
    let entry = app.path().join("app.contract");
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"name":"Words","id":"org.example.words"}}"#,
    )
    .unwrap();
    let sample = r#"component App:
  view:
    Words()

component Words:
  view:
    text "Words"

preview "Three words"(setup="words/threeWords"):
  Words()
"#;
    let compile =
        |target| contract::CompileSession::new().compile_dev_preview(&entry, target, "Three words");
    for setup in ["words/threeWords", "words/threeWords:memory"] {
        fs::write(&entry, sample.replace("words/threeWords", setup)).unwrap();
        compile("macos").unwrap();
        compile("ios").unwrap();
        assert!(compile("android").err().unwrap()[0]
            .to_string()
            .contains("exact dev ios"));
    }
    for invalid in [
        "../threeWords",
        "../threeWords:memory",
        "words/threeWords:disk",
    ] {
        fs::write(&entry, sample.replace("words/threeWords", invalid)).unwrap();
        for host in ["macos", "ios"] {
            assert!(compile(host).err().unwrap()[0]
                .to_string()
                .contains("setup"));
        }
    }
}
