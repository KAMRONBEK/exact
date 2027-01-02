//! Mac desktop opt-ins, LLP 1115.002.
use exact_macos::{plist::render_info_plist, MacosAppConfig};
use serde_json::{json, Value};

fn config(workspace: Value) -> Result<MacosAppConfig, String> {
    MacosAppConfig::parse_json(
        &json!({"host":{"macos":{"workspace":workspace}}}).to_string(),
        "sample",
    )
}

fn workspace() -> Value {
    json!({
      "panes": ["source", "items", "detail"],
      "dividers": ["source-width", "items-width"],
      "documentField": "body",
      "documentTitle": "title",
      "rows": "rows"
    })
}

#[test]
fn seeded_workspace_requires_one_unique_binding_per_divider() {
    for (key, bad) in [
        ("dividers", json!(["only"])),
        ("panes", json!(["source", "source", "detail"])),
        ("rows", json!("body")),
        ("documentTitle", json!(" ")),
        ("documentField", json!(false)),
        ("unknown", json!(1)),
    ] {
        let mut input = workspace();
        input[key] = bad;
        assert!(config(input).is_err(), "accepted malformed {key}");
    }
}

fn document(value: Value) -> Result<MacosAppConfig, String> {
    let input = json!({"app":{"id":"org.example.lesson"},"host":{"macos":{"document":value}}});
    MacosAppConfig::parse_json(&input.to_string(), "sample")
}

fn lesson() -> Value {
    json!({"name":"Lesson & notes", "type":"org.example.lesson.document", "extension":"lesson"})
}

#[test]
fn seeded_document_declares_one_package_type_that_the_app_owns() {
    let xml = render_info_plist(&document(lesson()).unwrap()).unwrap();
    for part in [
        "<key>UTExportedTypeDeclarations</key>",
        "<string>org.example.lesson.document</string>",
        "<string>Lesson &amp; notes</string>",
        "<string>com.apple.package</string>",
        "<key>public.filename-extension</key><array><string>lesson</string>",
    ] {
        assert!(xml.contains(part), "{part}: {xml}");
    }
    for (key, bad) in [
        ("name", json!(" ")),
        ("type", json!("lesson")),
        ("type", json!("org..lesson")),
        ("type", json!("public.folder")),
        ("type", json!("com.apple.package")),
        ("extension", json!(".lesson")),
        ("extension", json!("")),
        ("extension", json!(null)),
        ("unknown", json!(1)),
    ] {
        let mut input = lesson();
        input[key] = bad.clone();
        assert!(document(input).is_err(), "accepted {key} {bad}");
    }
}

#[test]
fn seeded_document_needs_swift_and_links_only_when_declared() {
    use exact_macos::build::{emit_links, select_for_plan};

    let dir = tempfile::tempdir().unwrap();
    let manifest = json!({"app":{"id":"org.example.lesson","name":"Lesson"},"host":{"macos":{"document":lesson()}}});
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Lesson\"\n").unwrap();
    let refusals = exact_macos::admit_plan(&plan, dir.path(), false).unwrap_err();
    let refusal = &refusals[0].message;
    assert!(
        refusal.contains("host.macos.document needs a Swift module"),
        "{refusals:?}"
    );
    std::fs::write(
        dir.path().join("app.contract"),
        "component App:\n  view:\n    text \"Lesson\"\n",
    )
    .unwrap();
    let options = exact_macos::MacosBuildOptions {
        unsigned: true,
        out_dir: Some(dir.path().join("out")),
        ..Default::default()
    };
    let error = exact_macos::build_app(dir.path(), &options).unwrap_err();
    assert!(format!("{error:?}").contains(refusal), "{error:?}");

    let plain = MacosAppConfig::defaults_for("plain");
    let (header, swift) = emit_links(&select_for_plan(&plan, &plain, true));
    assert!(swift.contains("func installMacDocuments() {}"));
    assert!(!swift.contains("macModulesSettled") && !swift.contains("NSDocument.save"));
    assert!(!header.contains("exact_app_modules_settled"));
    let selected = select_for_plan(&plan, &document(lesson()).unwrap(), true);
    assert!(selected.multi_window);
    let (_, swift) = emit_links(&selected);
    assert!(swift.contains("#selector(NSDocument.saveAs(_:))"));
}

#[test]
fn window_flags_are_independent_and_opt_in() {
    use exact_macos::build::{emit_links, select_for_plan};

    let plan = contract::compile("component App:\n  view:\n    text \"Window\"\n").unwrap();
    let viewer = contract::compile(include_str!("mail/screen.contract")).unwrap();
    let hover = "willUseFullScreenPresentationOptions";
    let parse = |window: &Value| {
        let input = json!({"host":{"macos":{"window":window}}});
        MacosAppConfig::parse_json(&input.to_string(), "sample")
    };
    for window in [
        json!({}),
        json!({"keepRunning":false, "compactToolbar":false, "hiddenTitle":false}),
        json!({"keepRunning":true}),
        json!({"hiddenTitle":true}),
        json!({"trafficLights":false}),
        json!({"trafficLights":false,"hiddenTitle":true}),
        json!({"trafficLights":true}),
        json!({"background":{"light":"#ff0011","dark":"#02040a"}}),
        json!({"compactToolbar":true}),
        json!({"autoHideToolbar":true}),
        json!({"autoHideToolbar":false}),
        json!({"keepRunning":true, "compactToolbar":true, "autoHideToolbar":true}),
    ] {
        let config = parse(&window).unwrap();
        let hidden = window["trafficLights"] == false;
        assert_eq!(config.window.traffic_lights, !hidden);
        let keep = window["keepRunning"] == true;
        assert_eq!(config.window.keep_running, keep);
        let xml = render_info_plist(&config).unwrap();
        assert_eq!(xml.contains("<key>trafficLights</key><false/>"), hidden);
        for key in [
            "keepRunning",
            "compactToolbar",
            "autoHideToolbar",
            "hiddenTitle",
        ] {
            let tag = format!("<key>{key}</key>");
            assert_eq!(xml.contains(&tag), window[key] == true);
        }
        assert_eq!(
            xml.contains("<key>background</key>"),
            config.window.background.is_some()
        );
        let (_, links) = emit_links(&select_for_plan(&plan, &config, true));
        assert_eq!(links.contains("applicationShouldHandleReopen"), keep);
        assert_eq!(links.contains("scheme.display |="), hidden);
        for (flag, enabled) in [
            ("macosCanHideButtons", hidden),
            ("macosHasHiddenTitle", window["hiddenTitle"] == true),
            (
                "macosHasWindowBackground",
                window.get("background").is_some(),
            ),
        ] {
            assert!(
                links.contains(&format!("let {flag}: Bool = {enabled}")),
                "{flag} for {window}"
            );
        }
        assert!(!links.contains("unifiedCompact"));
        assert!(!links.contains(hover));
        let (_, links) = emit_links(&select_for_plan(&viewer, &config, true));
        assert_eq!(links.contains(hover), window["autoHideToolbar"] == true);
    }
    let shared = exact_macos::select::dynamic_dev_selection(exact_macos::DEFAULT_MIN_OS);
    assert!(shared.hidden_title && shared.window_background);
    assert!(emit_links(&shared).1.contains(hover));
    let colors = |dark: &str| parse(&json!({"background": {"light":"#ffffff", "dark":dark}}));
    let xml = render_info_plist(&colors("#00000A").unwrap()).unwrap();
    assert!(xml.contains("<array><integer>16777215</integer><integer>10</integer></array>"));
    for invalid in [json!(null), json!("#fff")] {
        assert!(parse(&json!({"background":invalid}))
            .unwrap_err()
            .contains("window.background must be an object"));
    }
    assert!(parse(&json!({"background":{"dark":"#000000"}}))
        .unwrap_err()
        .contains("window.background.light"));
    let extra = json!({"light":"#ffffff", "dark":"#000000", "typo":"#111111"});
    assert!(parse(&json!({"background":extra}))
        .unwrap_err()
        .contains("window.background.typo"));
    for invalid in ["blue", "#000", "#+12345", "#ff0011ff"] {
        assert!(colors(invalid)
            .unwrap_err()
            .contains("window.background.dark"));
    }
    for key in [
        "keepRunning",
        "compactToolbar",
        "autoHideToolbar",
        "hiddenTitle",
        "trafficLights",
    ] {
        for bad in [json!(null), json!(1), json!("true")] {
            assert!(parse(&json!({(key):bad}))
                .unwrap_err()
                .contains(&format!("window.{key}")));
        }
    }
}

#[test]
fn ideal_window_size_is_optional_and_inherits_by_dimension() {
    use exact_macos::build::{emit_links, select_for_plan};

    let parse = |window: Value| {
        let input = json!({"host":{"macos":{"window":window}}});
        MacosAppConfig::parse_json(&input.to_string(), "sample")
    };
    for (window, key) in [
        (json!({"width":"wide"}), "width"),
        (json!({"idealWidth":900}), "idealHeight"),
        (json!({"idealHeight":700}), "idealWidth"),
        (json!({"idealWidth":"900","idealHeight":700}), "idealWidth"),
        (json!({"idealWidth":900,"idealHeight":null}), "idealHeight"),
        (json!({"idealWidth":319,"idealHeight":700}), "idealWidth"),
        (
            json!({"named":{"settings":{"idealWidth":640,"idealHeight":580}}}),
            "named.settings",
        ),
        (json!({"idealWidth":900,"idealHeight":0}), "idealHeight"),
        (
            json!({"idealWidth":900,"idealHeight":500,"named":{"draft":{"minHeight":501}}}),
            "named.draft",
        ),
    ] {
        let error = parse(window).unwrap_err();
        assert!(
            error.contains("host.macos.window") && error.contains(key),
            "{error}"
        );
    }

    let plan = contract::compile("component App:\n  view:\n    text \"Document\"\n").unwrap();
    let links = |config| emit_links(&select_for_plan(&plan, config, true)).1;
    let plain = parse(json!({})).unwrap();
    assert!(!render_info_plist(&plain).unwrap().contains("idealWidth"));
    assert!(!links(&plain).contains("windowWillUseStandardFrame"));
    let custom =
        parse(json!({"idealWidth":900,"idealHeight":700,"named":{"draft":{"idealWidth":720}}}))
            .unwrap();
    let draft = &custom.named_windows["draft"];
    assert_eq!(draft.ideal_width, Some(720.0));
    assert_eq!(draft.ideal_height, Some(700.0));
    assert!(links(&custom).contains("windowWillUseStandardFrame"));
    let settings = parse(json!({
        "idealWidth":600,"idealHeight":500,"named":{"settings":{"minHeight":520}}
    }))
    .unwrap();
    assert_eq!(settings.named_windows["settings"].ideal_height, None);
    let shared = exact_macos::select::dynamic_dev_selection(exact_macos::DEFAULT_MIN_OS);
    assert!(emit_links(&shared).1.contains("windowWillUseStandardFrame"));
}

#[test]
fn a_window_without_buttons_needs_a_drag_strip() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.json"),
        r#"{"app":{"name":"Player","id":"org.example.player"},"host":{"macos":{"window":{"trafficLights":false}}}}"#).unwrap();
    for strip in [
        r#"row display="none" app-region="drag""#,
        "if false:\n        row app-region=\"drag\"",
        "button \"Play\" app-region=\"drag\"",
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column:\n      {strip}\n"
        ))
        .unwrap();
        assert!(
            exact_macos::admit::check_macos_plan(&plan, dir.path(), None, false, false).is_err(),
            "{strip}"
        );
    }
    for (other, allowed) in [("text \"Clip\"", false), ("row app-region=\"drag\"", true)] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
  clip "/clip" window=new
component App:
  view:
    main:
      if top(nav).name == "clip":
        row app-region="drag"
      else:
        {other}
"#
        ))
        .unwrap();
        let check = exact_macos::admit::check_macos_plan(&plan, dir.path(), None, false, false);
        assert_eq!(check.is_ok(), allowed, "{check:?}");
    }
    let hidden = contract::compile(
        r#"component App:
  state playing = false
  view:
    column display="none":
      if playing:
        row app-region="drag"
      else:
        row app-region="drag"
"#,
    )
    .unwrap();
    assert!(exact_macos::admit::check_macos_plan(&hidden, dir.path(), None, false, false).is_err());
    for region in ["", r#"app-region="no-drag""#, r#"app-region="drag""#] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    column {region}:\n      text \"Clip\"\n"
        ))
        .unwrap();
        let check = exact_macos::admit::check_macos_plan(&plan, dir.path(), None, false, false);
        if region == r#"app-region="drag""# {
            check.unwrap();
        } else {
            assert!(check.unwrap_err()[0]
                .message
                .contains(r#"app-region="drag""#));
        }
    }
}

#[test]
fn accessory_launch_is_explicit_and_excludes_document_windows() {
    let parse = |macos, mode| {
        MacosAppConfig::parse_json(
            &json!({"host":{"macos":macos},"launch_handler":{"client_mode":mode}}).to_string(),
            "sample",
        )
    };
    for (policy, expected) in [
        (json!({}), false),
        (json!({"activationPolicy":"regular"}), false),
        (json!({"activationPolicy":"accessory"}), true),
        (json!({"activationPolicy":"automatic"}), true),
    ] {
        let config = parse(policy, json!(["navigate-existing", "navigate-new"])).unwrap();
        assert_eq!(
            render_info_plist(&config)
                .unwrap()
                .contains("<key>LSUIElement</key>\n  <true/>"),
            expected
        );
    }
    for bad in [json!(null), json!(true), json!("hidden")] {
        assert!(parse(json!({"activationPolicy":bad}), json!("auto"))
            .unwrap_err()
            .contains("activationPolicy"));
    }
    for new in [json!("navigate-new"), json!(["unknown", "navigate-new"])] {
        assert!(parse(json!({"activationPolicy":"accessory"}), new.clone())
            .unwrap_err()
            .contains("manifest-accessory-documents"));
        assert!(parse(json!({"activationPolicy":"automatic"}), new.clone()).is_ok());
        assert!(parse(json!({}), new).is_ok());
    }
}

#[test]
fn only_workspace_apps_declare_the_document_class() {
    let standard = render_info_plist(&MacosAppConfig::defaults_for("hello")).unwrap();
    assert!(!standard.contains("CFBundleDocumentTypes"));
    assert!(!standard.contains("ExactWorkspace"));
    let mut input = workspace();
    input["documentTitle"] = json!("file&title");
    let desktop = render_info_plist(&config(input).unwrap()).unwrap();
    assert!(desktop.contains("ExactTextDocument"));
    assert!(desktop.contains("file&amp;title"));
}

#[test]
fn macos_scroll_selection_preserves_workspace_panes_and_matches_full_check() {
    use exact_schema::NodeType;

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("app.json"),
        json!({
            "app": {"name": "Sample", "id": "com.example.sample"},
            "host": {"macos": {"workspace": workspace()}}
        })
        .to_string(),
    )
    .unwrap();
    let contract_path = dir.path().join("app.contract");
    let source = r#"component App:
  state s = 180
  state i = 220
  state title = "Note"
  state body = "Hello"
  view:
    row:
      column testId="source" width=s overflow-y="auto":
        view height=80
      input type="range" testId="source-width" aria-label="Source width" value=s
      column testId="items" width=i:
        scroll testId="rows" height=100:
          text "Row"
      input type="range" testId="items-width" aria-label="Items width" value=i
      column testId="detail" flex=1:
        input type="text" testId="title" aria-label="Title" value=title
        textarea testId="body" aria-label="Body" value=body
        column testId="notes" height=40 overflow-y="auto":
          view height=80
        column testId="reversed" height=40 overflow-y="auto" flex-direction="column-reverse":
          view height=80
"#;
    std::fs::write(&contract_path, source).unwrap();
    let (mut fast, map) = contract::compile_path_mapped(&contract_path).unwrap();
    let mut full = fast.clone();
    exact_macos::admit::select_scroll_views(&mut fast, &map);
    map.select_native_scroll_views(&mut full, "macos", |p, linked| {
        exact_macos::admit::check_macos_plan(p, map.compiled_app_root(), Some(&map), false, linked)
    });
    let kinds = |p: &exact_plan::Plan| p.nodes.iter().map(|n| n.node_type).collect::<Vec<_>>();
    assert_eq!(kinds(&fast), kinds(&full));
    let kind_of = |p: &exact_plan::Plan, target: &str| {
        p.nodes
            .iter()
            .find(|node| {
                node.bindings.iter().any(|id| {
                    let b = p.binding(id);
                    b.kind == exact_plan::BindingKind::Prop
                        && b.id == exact_schema::PropId::TestId as u16
                        && exact_apple_tool::selection::literal_string(p, b.expr) == Some(target)
                })
            })
            .unwrap()
            .node_type
    };
    assert_eq!(kind_of(&fast, "source"), NodeType::View as u8);
    assert_eq!(kind_of(&fast, "notes"), NodeType::ScrollView as u8);
    assert_eq!(kind_of(&fast, "reversed"), NodeType::View as u8);
    assert!(
        exact_macos::admit::check_macos_plan(&fast, dir.path(), Some(&map), false, true).is_ok()
    );
}

#[cfg(target_os = "macos")]
fn run_swift(dir: &std::path::Path, sources: &[&str]) {
    use std::process::Command;
    let bin = dir.join("check");
    let status = Command::new("xcrun")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["swiftc", "-o"])
        .arg(&bin)
        .args(sources)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(Command::new(bin).status().unwrap().success());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "opens an AppKit window and reads the selected row's accessibility cells"]
fn workspace_count_has_one_accessible_value() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    std::fs::write(
        &main,
        [
            include_str!("WorkspaceCount.swift"),
            include_str!("../swift/WorkspaceList.swift"),
            include_str!("../swift/WorkspaceCount.swift"),
        ]
        .concat(),
    )
    .unwrap();
    run_swift(dir.path(), &[main.to_str().unwrap()]);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "executes the native Swift rules without a window server"]
fn seeded_workspace_native_rules() {
    let dir = tempfile::tempdir().unwrap();
    let rules = "swift/WorkspaceRules.swift";
    run_swift(dir.path(), &[rules, "tests/WorkspaceRulesTests.swift"]);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "executes native AppKit layer, placement, key-listener and scroll-extent parity"]
fn appkit_hot_path_layer_placement_keys_and_scroll_extent_parity() {
    use exact_macos::build::{emit_links, select_for_plan};
    // Exercise the generated fallbacks for a plain scroll without placement rows or pins.
    let plan =
        contract::compile("component App:\n  view:\n    scroll height=180:\n      text \"Row\"\n")
            .unwrap();
    let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("plain"), true);
    assert!(selected.scroll && !selected.native_hints && !selected.pinned_headers);
    let (_, plain) = emit_links(&selected);
    let start = plain.find("struct MacHeaderFace").unwrap();
    let end = plain.find("func applyMacSectionHeaders(").unwrap();
    let headers = &plain[start..end + plain[end..].find('\n').unwrap()];
    let swipe = &plain[plain.find("struct MacSwipe").unwrap()..];
    let snap = &plain[plain.find("struct SnapRests").unwrap()..];
    let last = snap.find("func snapMacScrollTarget(").unwrap();
    let snap = &snap[..last + snap[last..].find('\n').unwrap()];
    let scroll_links = plain
        .lines()
        .filter(|line| {
            line.contains("func appList")
                || line.contains("func captureAppListRows(")
                || line.contains("func setAppScrollActive(")
                || line.contains("typealias ListPlacementRow")
                || line.contains("func macReadingOrder(")
                || line.contains("func followAppNamedBoxes(")
                || line.contains("func carryMacReveal(")
                || line.contains("func pruneMacURLQueries(")
                || line.contains("func hearMacReader(")
                || line.contains("func macDrawsTextAlone(")
                || line.contains("func macDrawsBoxAlone(")
                || line.contains("func macDrawsImageAlone(")
                || line.contains("func loadMacPicture(")
                || line.contains("func addMacParagraphs(")
                || line.contains("func mountedMacView(")
                || line.contains("func macChildViews(")
                || line.contains("func macAudioView(")
                || line.contains("func retireMacAudio(")
                || line.contains("func configureMacAudio(")
                || line.contains("MacSpinbutton")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let materials = include_str!("../swift/Materials.swift");
    let membership = &materials[materials
        .find("@available(macOS 26.0, *)\n@MainActor private func mountGlassContent")
        .unwrap()
        ..materials.find("private func inGlassGroup").unwrap()];
    let host = include_str!("../swift/SessionView.swift");
    let glass = &host[host
        .find("@inline(__always) func settleMacGlassUnions")
        .unwrap()
        ..host
            .find("@inline(__always) private func canvasCommand")
            .unwrap()];
    let focus = &host[host.find("  func acceptsMacEditor(").unwrap()
        ..host.find("  func responderChanged(").unwrap()];
    let text = include_str!("../swift/Text.swift");
    let appearance = &text[text.find("func macViewAppearance(").unwrap()..];
    let links = concat!(
        include_str!("../src/links_optional.rs"),
        include_str!("../src/links_toolbar.rs")
    );
    let alias = "typealias MacKeyListeners = MacProjectionIndex<UInt32>";
    let keys = &links[links.find(alias).unwrap()..];
    let (key_sync, _) = keys.split_once("\n\"#").unwrap();
    use exact_scene::shadow::{encode_base64_wire, ShadowLayer};
    let outer = ShadowLayer {
        inset: false,
        drop: false,
        glyph: false,
        offset_x: 1.,
        offset_y: 2.,
        blur: 8.,
        spread: 1.5,
        light_rgba: 0x28,
        dark_rgba: 0x55,
    };
    let wire = encode_base64_wire(&[outer]).unwrap();
    let inset = ShadowLayer {
        inset: true,
        ..outer
    };
    let layered = encode_base64_wire(&[
        inset,
        outer,
        ShadowLayer {
            offset_x: -3.,
            ..inset
        },
    ])
    .unwrap();
    let edge = |inset, offset_y, blur, spread| {
        encode_base64_wire(&[ShadowLayer {
            inset,
            offset_x: 0.,
            offset_y,
            blur,
            spread,
            light_rgba: 0xff00_0080,
            dark_rgba: 0xff00_0080,
            ..outer
        }])
        .unwrap()
    };
    let (line, ring) = (edge(true, 2., 0., 0.), edge(true, 0., 0., 2.));
    let (soft, halo) = (edge(true, 8., 12., 5.), edge(false, 0., 0., 4.));
    let hair = edge(true, 1., 0., 0.);
    let (dim, glow) = (edge(false, 0., 0., 9999.), edge(false, 0., 800., 9999.));
    let moved = edge(false, 3000., 20., 3000.);
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("main.swift");
    std::fs::write(
        &source,
        [
            include_str!("../swift/PageZoom.swift"),
            include_str!("../swift/NoAccessSets.swift"),
            include_str!("../swift/IdentifiedView.swift"),
            include_str!("../swift/AccessibilityRoles.swift"),
            include_str!("../swift/Borders.swift"),
            include_str!("../swift/Controls.swift"),
            include_str!("../swift/Segments.swift"),
            include_str!("../swift/TabStrip.swift"),
            include_str!("../swift/WorkspaceRules.swift"),
            &swipe[..swipe.find("\n}").unwrap() + 2],
            snap,
            &scroll_links,
            // The clip only reports what this test does not read.
            "typealias MacGeometryClip = NSClipView",
            include_str!("../swift/Scroll.swift"),
            include_str!("../swift/ScrollReports.swift"),
            include_str!("../swift/NoScrollDrag.swift"),
            include_str!("../swift/ListPlacement.swift"),
            include_str!("../swift/WheelDelta.swift"),
            include_str!("../swift/LineWheel.swift"),
            include_str!("../../../apple/list-placement/AppliedPlacement.swift"),
            include_str!("../swift/StripReader.swift"),
            include_str!("../swift/DeferredDisplays.swift"),
            include_str!("../swift/NoInspectorReader.swift"),
            headers,
            include_str!("../../../apple/list-placement/GroupedTitle.swift"),
            include_str!("../swift/GroupedLines.swift"),
            include_str!("../swift/DocumentMotion.swift"),
            include_str!("../../../apple/fonts/FaceOptionsStub.swift"),
            // `Controls.swift` and `Hover.swift` have the same private stubs, and one file takes
            // only one of each.
            &include_str!("../swift/Applier.swift")
                // Exercise a valid Set order with one child on each side of its moving parent.
                .replace(
                    "append(contentsOf: placementSet)",
                    "append(contentsOf: placementSet.sorted())",
                )
                .replace(
                    "private func applyBoxEdges(_: some NSView, _: UInt32) {}\n",
                    "",
                )
                .replace(
                    "private func hasHoverLook<T>(_: T, _: UInt32) -> Bool { false }\n",
                    "",
                ),
            include_str!("../swift/Hover.swift"),
            membership,
            glass,
            include_str!("../swift/SectionDisclosure.swift"),
            include_str!("../swift/Placement.swift"),
            include_str!("../swift/ViewRecycling.swift"),
            appearance,
            key_sync,
            "extension SessionView {",
            focus,
            "}",
            include_str!("../swift/Router.swift"),
            include_str!("../swift/ScaleFactors.swift"),
            include_str!("../swift/Transform.swift"),
            include_str!("../swift/BitmapCache.swift"),
            include_str!("../swift/BoxShadow.swift"),
            exact_scene::SHADOW_SWIFT,
            &format!("let shadowWire = {wire:?}, layeredWire = {layered:?}"),
            &format!("let lineWire = {line:?}, ringWire = {ring:?}, softWire = {soft:?}"),
            &format!("let haloWire = {halo:?}, hairWire = {hair:?}"),
            &format!("let dimWire = {dim:?}, glowWire = {glow:?}, movedWire = {moved:?}"),
            &format!(
                "let macDisplayNoneMask: UInt32 = {}\n\
                 let macSelectedMask: UInt32 = {}\n\
                 let macCheckedMask: UInt32 = {}\n\
                 let macCustomSegmentsMask: UInt32 = {}",
                exact_scene::state::DISPLAYNONE,
                exact_scene::state::SELECTED,
                exact_scene::state::CHECKED,
                exact_scene::state::CUSTOMSEGMENTS
            ),
            include_str!("HiddenViews.swift"),
            include_str!("HotPathReuse.swift"),
            include_str!("PaintFixture.swift"),
            include_str!("SceneFixture.swift"),
            include_str!("HotPathParity.swift"),
        ]
        .join("\n"),
    )
    .unwrap();
    run_swift(dir.path(), &[source.to_str().unwrap()]);
}

fn workspace_plan() -> exact_plan::Plan {
    contract::compile(r#"
component App:
  mutation saved as shape bool
  action save:
    send saved = writeNote()
  state primary = 216
  state secondary = 280
  state body = ""
  state title = ""
  view:
    row:
      box(testId="source"):
        input(type="range", min=128, max=420, bind=primary, aria-label="primary", testId="source-width")
        input(type="range", min=160, max=520, bind=secondary, aria-label="secondary", testId="items-width")
      box(testId="items"):
        scroll(testId="rows", height=180):
          text "Empty"
      box(testId="detail"):
        input(testId="title", bind=title, aria-label="title")
        textarea(testId="body", bind=body, aria-label="body")
        text "Edited" testId="dirty"
        button "Save" testId="save" press=save
"#).unwrap()
}

#[test]
fn seeded_embedded_workspace_refuses_save_without_a_call_worker() {
    let app = tempfile::tempdir().unwrap();
    let mut options = workspace();
    options["unsavedIndicator"] = "dirty".into();
    options["saveButton"] = "save".into();
    let json = json!({"host":{"macos":{"workerEngine":false,"workspace":options}}});
    std::fs::write(app.path().join("app.json"), json.to_string()).unwrap();
    let out = app.path().join("host");
    let why = exact_macos::build::embedded_swift(app.path(), &workspace_plan(), &out).unwrap_err();
    assert!(
        why.contains("workspace.saveButton") && why.contains("standalone"),
        "{why}"
    );
    assert!(!out.exists());
}

#[test]
fn seeded_workspace_requires_mounted_control_kinds() {
    let plan = workspace_plan();
    config(workspace())
        .unwrap()
        .validate_workspace(&plan)
        .unwrap();
    for (a, b) in [
        ("/dividers/0", "/panes/0"),
        ("/rows", "/documentField"),
        ("/documentTitle", "/panes/2"),
    ] {
        let mut wrong = workspace();
        let first = wrong.pointer(a).unwrap().clone();
        let second = wrong.pointer(b).unwrap().clone();
        *wrong.pointer_mut(a).unwrap() = second;
        *wrong.pointer_mut(b).unwrap() = first;
        assert!(
            config(wrong).unwrap().validate_workspace(&plan).is_err(),
            "accepted swapped {a} and {b}"
        );
    }
    let mut missing = workspace();
    missing["rows"] = json!("absent");
    assert!(config(missing).unwrap().validate_workspace(&plan).is_err());
}

#[test]
fn seeded_workspace_table_requires_a_rectangular_keyed_page() {
    use exact_macos::build::{emit_links, preview_recipe_args};
    let source = include_str!("words/app.contract");
    let plan = contract::compile(source).unwrap();
    let mut config = MacosAppConfig::parse_json(include_str!("words/app.json"), "Words").unwrap();
    for (old, new) in [
        (" id=\"caf\u{e9}\"", ""),
        ("id=\"cafe\u{301}\"", "id=\"reads\""),
        ("thead:", "thead:\n                  tr:\n                    th id=\"extra\":\n                      text \"Second\""),
        ("                      td:\n                        text w.last\n", ""),
        ("text \"Meaning\"", "button press=sort(\"reads\"):\n                        text \"A\"\n                      button press=sort(\"last\"):\n                        text \"B\""),
        ("text w.meaning", "button press=select(w.id, w.meaning):\n                          text w.meaning"),
        ("button press=select(w.id, w.meaning)", "column"),
        ("td display=(oneLevel ? \"none\" : \"flex\"):", "td:"),
        ("td:\n                        button", "td display=\"none\":\n                        button"),
    ] {
        let bad = source.replacen(old, new, 1);
        assert_ne!(bad, source);
        let mutated = contract::compile(&bad).unwrap();
        let error = config.validate_workspace(&mutated).unwrap_err();
        assert!(error.contains("workspace.rows"), "{error}");
    }
    let without_reading =
        contract::compile(&source.replace(" -exact-type-select=w.reading", "")).unwrap();
    for root in [Some("vocabulary"), Some("words"), None] {
        if let Some(id) = root {
            config.workspace.as_mut().unwrap().rows = id.into();
        } else {
            config.workspace = None;
        }
        let plan = if root == Some("vocabulary") {
            &plan
        } else {
            assert!(config
                .validate_workspace(&plan)
                .unwrap_err()
                .contains("-exact-type-select"));
            &without_reading
        };
        config.validate_workspace(plan).unwrap();
        for release in [true, false] {
            let (selected, args) = preview_recipe_args(plan, &config, release).unwrap();
            let (_, swift) = emit_links(&selected);
            let explicit = root == Some("vocabulary");
            assert_eq!(selected.workspace, root.is_some());
            assert_eq!(args.iter().any(|s| s.contains("exact_mac_table")), explicit);
            assert_eq!(swift.contains("macAscending"), explicit);
            assert_eq!(selected.workspace_activation, explicit);
            assert_eq!(
                args.iter().any(|s| s.contains("exact_mac_type_select")),
                explicit
            );
            assert_eq!(
                swift.contains("[\"caf\u{e9}\",\"cafe\u{301}\",\"reads\",\"last\",\"level\"]"),
                explicit
            );
        }
    }
}

#[test]
fn workspace_row_features_require_a_button_without_href() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/words");
    let words = include_str!("words/app.contract");
    for (tag, omit, feature) in [
        (
            "link href=\"/\"",
            " -exact-type-select=w.reading",
            "dblclick",
        ),
        (
            "button href=w.id",
            " dblclick=edit(w.id)",
            "-exact-type-select",
        ),
    ] {
        let source = words
            .replace("button press=select", &format!("{tag} press=select"))
            .replace(omit, "");
        let plan = contract::compile(&source).unwrap();
        let errors = exact_macos::admit_plan(&plan, &dir, false).unwrap_err();
        assert!(
            errors.iter().any(|e| e.message.contains(feature)
                && e.guidance
                    .as_deref()
                    .is_some_and(|fix| fix.contains("without `href`"))),
            "{errors:?}"
        );
    }
}

#[test]
fn seeded_workspace_activation_requires_the_selection_button() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/words");
    let source = include_str!("words/app.contract").replace(" -exact-type-select=w.reading", "");
    let plan = contract::compile(&source).unwrap();
    exact_macos::admit_plan(&plan, &dir, false).unwrap();
    let bare = tempfile::tempdir().unwrap();
    let header =
        contract::compile(&source.replace("button press=sort", "button dblclick=lock press=sort"))
            .unwrap();
    exact_macos::admit_plan(&header, bare.path(), false).unwrap();
    let errors = exact_macos::admit_plan(&header, &dir, false).unwrap_err();
    assert!(
        errors.iter().any(|e| e.message.contains("dblclick")
            && e.guidance
                .as_deref()
                .is_some_and(|fix| fix.contains("Open"))
            && !e.sites.is_empty()),
        "{errors:?}"
    );
}

#[test]
fn seeded_workspace_type_selection_belongs_to_the_appkit_row() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/words");
    let words = include_str!("words/app.contract").replace(" dblclick=edit(w.id)", "");
    let plan = contract::compile(&words).unwrap();
    exact_macos::admit_plan(&plan, &dir, false).unwrap();
    let misplaced = words.replace(
        "button press=sort",
        r#"button -exact-type-select="bad" press=sort"#,
    );
    let header = contract::compile(&misplaced).unwrap();
    let errors = exact_macos::admit_plan(&header, &dir, false).unwrap_err();
    assert!(
        errors
            .iter()
            .any(|e| e.message.contains("-exact-type-select")
                && e.guidance.is_some()
                && !e.sites.is_empty()),
        "{errors:?}"
    );

    let source = "component App:\n  view:\n    button \"Word\" -exact-type-select=\"kyou\"\n";
    let simple = contract::compile(source).unwrap();
    for error in [
        exact_core_link::admit_ios(&simple, false).err().unwrap(),
        exact_core_link::emit_android(&simple).unwrap_err(),
    ] {
        assert!(error.contains("Remove `-exact-type-select`"), "{error}");
    }
    let retired = source.replace("-exact-type-select", "swipeIndicator");
    let error = contract::compile(&retired).err().unwrap().to_string();
    assert!(error.contains("Remove `swipeIndicator`"), "{error}");
}

#[test]
fn only_bounded_routes_link_a_divider() {
    use exact_macos::build::{emit_links, select_for_plan};
    for (bounds, draggable) in [("", false), (" minPane=390 maxPane=610", true)] {
        let source = |body: &str| {
            format!(
                r#"routes nav:
  library "/" split Library width=440{bounds} empty=Empty:
    article "/article" Article
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet
component Library:
  view:
    {body}
component Empty:
  view:
    text "Choose an article"
component Article:
  view:
    text "Reading"
"#
            )
        };
        let config = MacosAppConfig::defaults_for("Library");
        let plain = source(r#"text "Article""#);
        let unhandled = select_for_plan(&contract::compile(&plain).unwrap(), &config, true);
        assert!(unhandled.captured.is_none());
        assert_eq!(unhandled.no_std, !draggable);

        let linked = source("link href=\"/article\":\n      text \"Article\"");
        let plan = contract::compile(&linked).unwrap();
        for emit in [exact_core_link::emit_appkit, exact_core_link::emit_uikit] {
            let links = emit(&plan, false, false, true, false).unwrap();
            assert!(
                links.contains("flex: true"),
                "empty detail needs the flex solver"
            );
        }
        let selected = select_for_plan(&plan, &config, true);
        let (header, swift) = emit_links(&selected);
        assert_eq!(header.contains("set_split_width"), draggable);
        assert_eq!(swift.contains("class MacRouteDivider"), draggable);
        assert_eq!(swift.contains("ExactSplit."), draggable);
    }
}

#[test]
fn only_mac_splits_get_an_implicit_sidebar() {
    use exact_macos::build::{emit_links, select_for_plan};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    let fixed = include_str!("panes/book/app.contract").replace(" minPane=200 maxPane=360", "");
    let stack = fixed.replace("split Library width=240", "Library");
    for (source, target, sidebar) in [
        (&fixed, "macos", true),
        (&stack, "macos", false),
        (&fixed, "ios", false),
    ] {
        std::fs::write(&path, source).unwrap();
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&path, target).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(plan.pane_slots().count(), usize::from(sidebar));
        let selected = select_for_plan(&plan, &MacosAppConfig::defaults_for("Library"), true);
        let (_, swift) = emit_links(&selected);
        assert_eq!(swift.contains("class RouteHeader"), sidebar);
        assert!(!swift.contains("class MacRouteDivider"));
    }
}

#[test]
fn a_portable_plan_links_the_choice_only_when_it_names_a_pane() {
    use exact_macos::build::{emit_links, select_for_plan};
    let (asks, plain) = (
        r#"paneHidden(nav, "library")"#,
        r#"splitCollapsed(nav, "library")"#,
    );
    for (command, read, choice) in [
        ("chosen = true", plain, false),
        (r#"hidePane("library")"#, plain, true),
        (r#"showPane("library")"#, plain, true),
        ("chosen = true", asks, true),
    ] {
        let source = format!(
            r#"routes nav:
  library "/" split Library:
    article "/article" Article
component App:
  view:
    main navigationKey=`${{top(nav).id}}`:
      outlet
component Library:
  state chosen = false
  action choose:
    {command}
  view:
    button "Choose" press=choose
component Article:
  view:
    text `${{{read}}}`
"#
        );
        let config = MacosAppConfig::defaults_for("Library");
        let selected = select_for_plan(&contract::compile(&source).unwrap(), &config, true);
        let (header, swift) = emit_links(&selected);
        assert_eq!(
            header.contains("set_split_width"),
            choice,
            "{command} {read}"
        );
        for name in [
            "func addMacSidebarCommand",
            "func toggleSidebar",
            "ExactSplit.",
        ] {
            assert_eq!(swift.contains(name), choice, "{name}: {command} {read}");
        }
    }
}

#[test]
fn only_a_sidebar_list_links_its_selection_and_keys() {
    use exact_macos::build::{emit_links, select_for_plan};
    let sidebar = include_str!("mail/sidebar-list.contract");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    for (style, linked) in [("sidebar", true), ("inset-grouped", false)] {
        let source = sidebar.replace("listStyle=\"sidebar\"", &format!("listStyle=\"{style}\""));
        std::fs::write(&path, source).unwrap();
        let plan = contract::compile_path(&path).unwrap();
        let config = MacosAppConfig::defaults_for("Library");
        let selected = select_for_plan(&plan, &config, true);
        assert_eq!(selected.archive_plan.mac_sidebar_list, linked, "{style}");
        let (_, swift) = emit_links(&selected);
        for name in [
            "class MacSidebarLists",
            "var acceptsFirstResponder: Bool { selects || hearsPaste }",
        ] {
            assert_eq!(swift.contains(name), linked, "{style}: {name}");
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "exercises a divider in an offscreen AppKit window"]
fn route_divider_tracks_mouse_keyboard_and_accessibility() {
    let dir = tempfile::tempdir().unwrap();
    run_swift(
        dir.path(),
        &[
            "swift/WorkspaceRules.swift",
            "swift/Dividers.swift",
            "swift/SplitStore.swift",
            "swift/RouteDivider.swift",
            "tests/RouteDividerTests.swift",
        ],
    );
}

fn reader() -> Value {
    json!({
        "app":{"id":"org.example.reader","name":"Reader"},
        "file_handlers":[{"action":"/read","accept":{"application/epub+zip":[".epub"]}}],
        "launch_handler":{"client_mode":"navigate-new"},
        "grants":["fs.read doc:/"]
    })
}

#[test]
fn finder_viewer_keeps_the_workspace_editor_and_selects_windows() {
    let plan = contract::compile(include_str!("package/routed/app.contract")).unwrap();
    let mut input = reader();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("app.json"), input.to_string()).unwrap();
    exact_macos::admit_plan(&plan, dir.path(), false).unwrap();
    let config = MacosAppConfig::load(dir.path()).unwrap();
    let select = |config| exact_macos::select::select_for_plan(&plan, config, true);
    let selected = select(&config);
    assert!(selected.multi_window && selected.mac_file_open);
    let library = select(&MacosAppConfig::defaults_for("Library"));
    assert!(!library.multi_window && !library.mac_file_open);
    input["host"]["macos"]["workspace"] = workspace();
    input["host"]["macos"]["document"] = lesson();
    input["file_handlers"][0]["name"] = json!("Book & notes");
    let xml = render_info_plist(&MacosAppConfig::parse_json(&input.to_string(), "reader").unwrap())
        .unwrap();
    assert_eq!(xml.matches("CFBundleDocumentTypes").count(), 1);
    let entries = xml.split("</dict>").collect::<Vec<_>>();
    let entry = |kind: &str| *entries.iter().find(|e| e.contains(kind)).unwrap();
    let viewer = entry("org.idpf.epub-container");
    assert!(viewer.contains("<string>Viewer</string>") && viewer.contains("Book &amp; notes"));
    assert!(!viewer.contains("NSDocumentClass"));
    assert!(viewer.contains("<string>/read</string>"));
    let editor = entry("ExactTextDocument");
    assert!(
        editor.contains("<string>Editor</string>")
            && editor.contains("public.plain-text")
            && editor.contains("net.daringfireball.markdown")
    );
    assert!(xml.contains("org.example.lesson.document"));
}

#[test]
fn seeded_finder_viewer_requires_one_local_destination_per_type() {
    let plan = contract::compile(include_str!("package/routed/app.contract")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let refuse = |input: Value, origin, reason: &str| {
        std::fs::write(dir.path().join("app.json"), input.to_string()).unwrap();
        let errors = exact_macos::admit_plan(&plan, dir.path(), origin).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|r| r.key.as_deref() == Some("file_handlers") && r.message.contains(reason)),
            "{input}: {errors:?}"
        );
    };
    refuse(reader(), true, "standalone");
    for action in [
        "read",
        "//read",
        "/missing",
        "/read/",
        "/read?book=1",
        "/read#page",
        "file:///read",
    ] {
        let mut input = reader();
        input["file_handlers"][0]["action"] = json!(action);
        refuse(input, false, "action");
    }
    for (key, bad, reason) in [
        (
            "grants",
            json!(["fs.write doc:/", "fs.read app:/tmp"]),
            "fs.read doc:/",
        ),
        (
            "launch_handler",
            json!({"client_mode":["auto","navigate-new"]}),
            "navigate-new",
        ),
        (
            "file_handlers",
            json!([reader()["file_handlers"][0], reader()["file_handlers"][0]]),
            "epub",
        ),
        (
            "host",
            json!({"macos":{"document":{"name":"Book","type":"org.example.book","extension":"EPUB"}}}),
            "document",
        ),
    ] {
        let mut input = reader();
        input[key] = bad;
        refuse(input, false, reason);
    }
    for accept in [
        json!({}),
        json!({"application/epub+zip":[".txt"]}),
        json!({"*/*":[".epub"]}),
        json!({"application/epub+zip":[".epub",".zip"]}),
    ] {
        let mut input = reader();
        input["file_handlers"][0]["accept"] = accept;
        refuse(input, false, "accept");
    }
    let mut input = reader();
    input["host"]["macos"]["workspace"] = workspace();
    input["file_handlers"][0]["accept"] = json!({"text/plain":[".txt"]});
    refuse(input, false, "workspace");
}

#[test]
fn package_types_have_distinct_identifiers_and_extensions() {
    let book = json!({"name":"Book","type":"org.example.book","extension":"book"});
    let config = document(json!([lesson(), book])).unwrap();
    let xml = render_info_plist(&config).unwrap();
    assert_eq!(
        xml.matches("<key>UTExportedTypeDeclarations</key>").count(),
        1
    );
    assert_eq!(xml.matches("<key>UTTypeIdentifier</key>").count(), 2);
    for kind in [lesson(), book.clone()] {
        for key in ["type", "extension"] {
            assert!(xml.contains(&format!("<string>{}</string>", kind[key].as_str().unwrap())));
        }
    }
    for key in ["type", "extension"] {
        let mut other = book.clone();
        other[key] = json!(lesson()[key].as_str().unwrap().to_uppercase());
        assert!(document(json!([lesson(), other]))
            .unwrap_err()
            .contains(key));
    }
    assert!(document(json!([])).is_err());
}
