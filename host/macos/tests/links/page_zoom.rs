use exact_macos::{
    admit::admit_plan,
    build::{emit_links, select_for_plan},
    MacosAppConfig,
};
use std::path::Path;

#[test]
fn only_window_commands_select_customization_even_without_a_router() {
    let config = MacosAppConfig::defaults_for("toolbar");
    let source = r#"component App:
  state count = 0
  action report(value: string):
    count = count + 1
  action archive:
    count = count + 1
  view:
    main:
      row role="toolbar" toolbarPlacement="window" id="mail":
        button "Archive" id="archive" press=archive
"#;
    for (attrs, window, reports) in [
        ("", false, false),
        (r#"toolbarPlacement="window""#, true, false),
        (r#"toolbarPlacement="window" change=report"#, true, true),
    ] {
        let plan =
            contract::compile(&source.replace(r#"toolbarPlacement="window""#, attrs)).unwrap();
        let selected = select_for_plan(&plan, &config, true);
        let (_, swift) = emit_links(&selected);
        assert_eq!(selected.archive_plan.bar_placement, window);
        assert_eq!(swift.contains("bar.autosavesConfiguration = true"), window);
        assert_eq!(selected.archive_plan.toolbar_changes, reports);
        assert_eq!(swift.contains("class MacToolbarDisplay"), reports);
        assert_eq!(swift.contains(".reportChanges("), reports);
    }
}

#[test]
fn bar_priority_selects_chrome_without_uikit_placement() {
    let config = MacosAppConfig::defaults_for("toolbar");
    for priority in [false, true] {
        let attr = if priority {
            r#"-exact-visibility-priority="high""#
        } else {
            ""
        };
        let source = r#"routes nav:
  home "/"
component App:
  state count = 0
  action undo:
    count = count + 1
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Edit"
            button "Undo" ATTR press=undo
"#
        .replace("ATTR", attr);
        let selected = select_for_plan(&contract::compile(&source).unwrap(), &config, true);
        assert!(selected.nav_chrome);
        assert_eq!(selected.archive_plan.bar_priority, priority);
        assert!(!selected.archive_plan.bar_placement);
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("item.visibilityPriority ="), priority);
        assert!(!swift.contains("installBarPlacements"));
    }
}

#[test]
fn page_zoom_selects_only_the_window_that_can_present_it() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hello");
    let config = MacosAppConfig::load(&app).unwrap();
    let plan = contract::compile(
        "component App\n  action zoom(n: number)\n    setPageZoom(n)\n  view\n    button press=zoom(1.25)\n      text \"Zoom\"\n",
    ).unwrap();
    admit_plan(&plan, &app, false).unwrap();
    assert!(exact_core_link::admit_ios(&plan, false).is_err());
    assert!(admit_plan(&plan, &app, true)
        .unwrap_err()
        .iter()
        .any(|r| r.key.as_deref() == Some("command.setPageZoom")));
    let selected = select_for_plan(&plan, &config, true);
    assert!(selected.host_commands && selected.window_commands && selected.viewport);
    assert!(!selected.no_std);
    let (_, swift) = emit_links(&selected);
    let projection = include_str!("../../swift/PageZoom.swift");
    assert!(swift.contains(projection));
    let routed = contract::compile(include_str!("../mail/zoom-scroll.contract")).unwrap();
    for worker in [false, true] {
        let mut options = MacosAppConfig::defaults_for("zoom-list");
        options.worker_engine = worker;
        let selected = select_for_plan(&routed, &options, true);
        assert_eq!(selected.worker_engine, worker);
        assert!(emit_links(&selected).1.contains(projection));
    }
    for plain in [
        contract::compile_path(&app.join("app.contract")).unwrap(),
        contract::compile("component App\n  action dim\n    setWindowOpacity(0.75)\n  view\n    button press=dim\n      text \"Dim\"\n").unwrap(),
    ] {
        let (_, swift) = emit_links(&select_for_plan(&plain, &config, true));
        assert!(!swift.contains(projection));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn page_zoom_preserves_the_scroll_anchor_native_geometry_and_window_insets() {
    let cfg = MacosAppConfig::defaults_for("page-zoom");
    let plan = contract::compile("component App\n  view\n    text \"App\"\n").unwrap();
    let mut selected = select_for_plan(&plan, &cfg, true);
    selected.nav_chrome = true;
    selected.native_hints = true;
    selected.multi_window = true;
    selected.page_zoom = true;
    let (_, links) = emit_links(&selected);
    let toolbar = &links[links.find("    let toolbar: NSToolbar?").unwrap()..];
    let toolbar = &toolbar[..toolbar.find("\n}").unwrap()];
    let auxiliary = include_str!("../../swift/Chrome.swift")
        .split_once("_ = openAuxiliaryWindow(")
        .unwrap()
        .1
        .split_once("size: ")
        .unwrap()
        .1
        .split_once(",\n")
        .unwrap()
        .0;
    let applier = include_str!("../../swift/Applier.swift");
    let placed = include_str!("../../swift/Placement.swift");
    let grid = &placed
        [placed.find("struct PixelGrid").unwrap()..placed.find("extension SessionView {").unwrap()];
    let (document_grid, _) = include_str!("../../swift/DocumentMotion.swift")
        .split_once("@MainActor struct MacDocumentMotion")
        .unwrap();
    let surfaces = applier
        .lines()
        .find(|line| line.contains("let hasSurfaces ="))
        .unwrap();
    let placement = &placed[placed.find("  func placement(").unwrap()
        ..placed
            .find("  @discardableResult\n  func reorderSubviews")
            .unwrap()];
    // An app without slots takes this fallback.
    let slot = placed
        .lines()
        .find(|line| line.contains("func nativeSlot<T>("))
        .unwrap();
    let route = include_str!("../../swift/RoutePlacement.swift");
    let attach = &route[route.find("  func attachRoute(").unwrap()..];
    let cached = &applier[applier.find("    var parentCache:").unwrap()
        ..applier.find("    rememberPhotoZoom(").unwrap()];
    let snapping = &applier[applier
        .find("      let (targetParent, frame, absOrigin")
        .unwrap()..];
    let snapping = &snapping[..snapping.find("      if !whole").unwrap()];
    // Run the container's placement check up to the point where the factory mounts its child.
    let native = include_str!("../../../../apple/native-views/NativeViewHost.swift");
    let prepare = &native[native.find("  func configure(").unwrap()
        ..native.find("    try mount.configure(").unwrap()];
    // Exercise the native sample before it is rounded to the wire format.
    let sheet = include_str!("../../swift/SheetChain.swift");
    let fields = &sheet[..sheet.find("    @MainActor func submit(").unwrap()];
    let sample = &sheet[sheet.find("  func sample(").unwrap()..];
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    std::fs::write(&source, [
        include_str!("../../../../apple/selection/TextReplacement.swift"),
        include_str!("../../swift/PageZoom.swift"),
        include_str!("../../swift/PagePopovers.swift"),
        include_str!("../../swift/WindowCommands.swift"),
        include_str!("../../swift/WindowInsets.swift"),
        include_str!("../../swift/GeometryOnly.swift"),
        fields, "  }", sample,
        include_str!("../PageZoom.swift"),
        grid, document_grid, slot,
        "extension SessionView { func swiped(_ frame: CGRect, _: UInt32, _: Snapshot) -> CGRect { frame } }",
        "extension SessionView {", placement, attach,
        "extension SessionView { func appliedFrame(_ id: UInt32, _ snapshot: Snapshot) -> CGRect {",
        "let grid = PixelGrid(scale: textScale); let node = snapshot.node(id)", surfaces, cached, snapping,
        "_ = targetParent", "return snapped", "}", "}",
        "@MainActor func auxiliarySize(_ host: SessionView) -> NSSize {", auxiliary, "}",
        "extension NSWindow {",
        "  var reservesWindowButtons: Bool { false }",
        "  func keepTop(of _: NSRect) {}",
        "}",
        "@MainActor func toolbar(_ win: NSWindow, _ th: Toolbar, showBack: Bool) {",
        "let items: [Int] = [], segments: [Int] = [], search: Int? = nil, snapshot = 0",
        "func installHeaderDefault(_: NSWindow, _: NSToolbar?, _: Int) {}",
        "func macSidebarItems(_: Toolbar) -> [Int]? { nil }", toolbar, "}",
        include_str!("../../swift/ToolbarFrame.swift"),
        "extension SceneNativeViewContainer {", prepare, "_ = (generation, deferMount)", "}", "}",
        include_str!("../PageSurfaces.swift"),
    ].join("\n")).unwrap();
    let output = std::process::Command::new("xcrun")
        .arg("swift")
        .arg(source)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn toolbar_scopes_follow_the_value_and_replacement_generation() {
    let plan = contract::compile_path(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mail/search.contract"),
    )
    .unwrap();
    let config = MacosAppConfig::defaults_for("Mail");
    let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
    let factory = &links[links.find("@MainActor func macToolbarScopes(").unwrap()..];
    let factory = &factory[..factory.find("\n}").unwrap() + 2];
    let points = links
        .lines()
        .find(|line| line.contains("let points = symbol."))
        .unwrap();
    let spec = &links[links.find("    let states = (scopes ?").unwrap()..];
    let spec = &spec[..spec.find("    return MacToolbarHost.Action(").unwrap()];
    let chrome = include_str!("../../swift/Chrome.swift");
    let rules = include_str!("../../swift/WorkspaceRules.swift");
    let icon = &chrome[chrome.find("extension MacToolbarHost.ItemSpec {").unwrap()..];
    let icon = &icon[..icon.find("\n}").unwrap() + 2];
    let probe = include_str!("../ToolbarScopes.swift")
        .replace("// Project the item.", &format!("{points}\n{spec}"));
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    std::fs::write(
        &source,
        [
            &rules[rules.find("struct MacProjectionIndex").unwrap()..],
            &chrome[..chrome.find("    configureAction(item, spec)").unwrap()],
            "return nil\n}\n@objc func handleBack(_ sender: Any?) {}\n}",
            factory,
            icon,
            include_str!("../../../../apple/scene/SearchOptions.swift"),
            include_str!("../../swift/SearchScopes.swift"),
            &probe,
        ]
        .join("\n"),
    )
    .unwrap();
    assert!(std::process::Command::new("xcrun")
        .arg("swift")
        .arg(source)
        .status()
        .unwrap()
        .success());
}
