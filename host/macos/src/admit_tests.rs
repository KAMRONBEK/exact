use crate::admit::*;

#[test]
fn appkit_admits_escape_and_refuses_ios_actions() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"component App:
  state on = true
  action stop:
    on = false
  view:
    button "Stop" press=stop -exact-accessibility-action="escape"
"#;
    let check = |s: &str| admit_plan(&contract::compile(s).unwrap(), dir.path(), false);
    check(source).unwrap();
    for (action, name) in [("magic-tap", "Magic Tap"), ("page-next", "page")] {
        let errors = check(&source.replace("escape", action)).unwrap_err();
        assert!(errors
            .iter()
            .any(|e| e.message.contains(name)
                && e.guidance.as_ref().is_some_and(|s| s.contains(action))));
    }
}

#[test]
fn macos_refuses_a_canvas_that_nothing_draws() {
    let dir = tempfile::tempdir().unwrap();
    let check = |canvas: &str| {
        let source = format!("component App:\n  view:\n    column:\n      {canvas}\n");
        admit_plan(&contract::compile(&source).unwrap(), dir.path(), false)
    };
    for canvas in [
        "canvas width=100 height=40",
        "canvas surface=meter width=100 height=40",
    ] {
        let errors = check(canvas).unwrap_err();
        assert_eq!(errors[0].key.as_deref(), Some("host.macos.undrawn-canvas"));
        assert!(errors[0].guidance.as_ref().unwrap().contains("surfaces"));
    }
    std::fs::write(
        dir.path().join("app.json"),
        r#"{"surfaces":{"meter":"meter_view::Meter"}}"#,
    )
    .unwrap();
    let drawn = check("canvas surface=meter width=100 height=40");
    let key = Some("host.macos.undrawn-canvas");
    assert!(!drawn.is_err_and(|e| e.iter().any(|e| e.key.as_deref() == key)));
}

#[test]
fn macos_refuses_a_dblclick_position_after_bound_arguments() {
    let src = r#"component App:
  state x = 0
  action zoom(n: number, e: TapEvent):
    x = n + e.offsetX
  view:
    box gesture="tap(taps=2)" dblclick=zoom(1)
"#;
    let dir = tempfile::tempdir().unwrap();
    let check = |s: &str| admit_plan(&contract::compile(s).unwrap(), dir.path(), false);
    let photos = include_str!("../../../contract/tests/fixtures/tap-positions.contract");
    for source in [src, photos] {
        let errors = check(source).unwrap_err();
        assert!(errors.iter().any(|e| e.message.contains("dblclick")
            && e.guidance.as_deref().is_some_and(|g| g.contains("press"))));
    }
    check(&src.replace(", e: TapEvent", "").replace(" + e.offsetX", "")).unwrap();
}

#[test]
fn macos_refuses_dblclick_where_a_native_view_keeps_the_mouse() {
    let dir = tempfile::tempdir().unwrap();
    let check = |element: &str| {
        let source = format!(
            "component App:\n  state on = false\n  state words = \"\"\n  action edit:\n    on = true\n  view:\n    column:\n      {element}\n"
        );
        admit_plan(&contract::compile(&source).unwrap(), dir.path(), false)
    };
    for element in [
        r#"button "Travel" press=edit dblclick=edit aria-pressed=on"#,
        "box dblclick=edit",
        r#"text "Travel" dblclick=edit"#,
        r#"image "symbol:star" alt="Star" dblclick=edit"#,
    ] {
        check(element).unwrap_or_else(|e| panic!("{element}: {e:?}"));
    }
    for element in [
        r#"input bind=words aria-label="Name" dblclick=edit"#,
        r#"input type="range" min=0 max=9 value=3 aria-label="Size" dblclick=edit"#,
        "scroll height=80 dblclick=edit",
    ] {
        let errors = check(element).unwrap_err();
        let error = errors
            .iter()
            .find(|e| e.key.as_deref() == Some("host.macos.dblclick-target"))
            .unwrap_or_else(|| panic!("{element}: {errors:?}"));
        assert!(!error.sites.is_empty() && error.guidance.is_some());
    }
}

#[test]
fn macos_refuses_an_image_role_where_the_native_view_keeps_its_role() {
    let dir = tempfile::tempdir().unwrap();
    for element in ["scroll height=40", r#"text "★""#] {
        let source =
            format!("component App:\n  view:\n    {element} role=\"img\" aria-label=\"Rating\"\n");
        let errors =
            admit_plan(&contract::compile(&source).unwrap(), dir.path(), false).unwrap_err();
        assert!(
            errors.iter().any(|r| {
                r.key.as_deref() == Some("host.macos.unpresented-role.image")
                    && r.guidance
                        .as_deref()
                        .is_some_and(|hint| hint.contains("box"))
            }),
            "{element}: {errors:?}"
        );
    }
}

#[test]
fn macos_presents_an_own_spinbutton_that_hears_the_arrow_keys() {
    let dir = tempfile::tempdir().unwrap();
    for (attributes, admitted) in [
        ("tabindex=0 keydown=adjust", true),
        ("keydown=adjust", false),
        ("tabindex=0", false),
    ] {
        let source = format!(
            "component App:\n  state n = 1\n  action adjust(key: string):\n    n = key == \"ArrowUp\" ? n + 1 : n - 1\n  view:\n    column role=\"spinbutton\" {attributes} aria-label=\"Boxes\" aria-valuenow=n:\n      text `${{n}}`\n"
        );
        let plan = contract::compile(&source).unwrap();
        let refused = admit_plan(&plan, dir.path(), false)
            .err()
            .unwrap_or_default();
        assert_eq!(refused.is_empty(), admitted, "{attributes}: {refused:?}");
        let cfg = crate::MacosAppConfig::defaults_for("boxes");
        let group = contract::compile(&source.replace("spinbutton", "group")).unwrap();
        for (plan, linked) in [(&plan, admitted), (&group, false)] {
            let selected = crate::build::select_for_plan(plan, &cfg, true);
            let (_, links) = crate::build::emit_links(&selected);
            assert_eq!(links.contains("class MacSpinbuttonBox"), linked);
        }
        for refusal in refused {
            let key = refusal.key.as_deref();
            assert_eq!(key, Some("host.macos.unpresented-role.spinbutton"));
            assert!(refusal
                .guidance
                .unwrap()
                .contains("`ArrowUp` and `ArrowDown`"));
        }
    }
}

#[test]
fn macos_accepts_a_pan_event_after_bound_arguments() {
    let src = r#"component App:
  state x = 0
  action settle(n: number, vx: number, vy: number, e: PanEvent):
    x = n + e.dx
  view:
    box gesture="pan(x)" panrelease=settle(1)
"#;
    let dir = tempfile::tempdir().unwrap();
    let check = |s: &str| admit_plan(&contract::compile(s).unwrap(), dir.path(), false);
    check(src).unwrap();
    check(&src.replace(", e: PanEvent", "").replace("e.dx", "vx")).unwrap();
}

#[test]
fn macos_links_scroll_drags_for_either_listener() {
    let dir = tempfile::tempdir().unwrap();
    let config = crate::MacosAppConfig::defaults_for("drag");
    for binding in ["", "scrolldragstart=tick", "scrolldragend=tick"] {
        let plan = contract::compile(&format!(
            "component App\n  state n = 0\n  action tick\n    n = n + 1\n  view\n    scroll height=120 {binding}\n      text `${{n}}` height=300\n"
        )).unwrap();
        admit_plan(&plan, dir.path(), false).unwrap();
        let (selected, args) = crate::build::preview_recipe_args(&plan, &config, true).unwrap();
        let (_, links) = crate::build::emit_links(&selected);
        let hears = !binding.is_empty();
        assert_eq!(selected.native_events, hears);
        assert_eq!(args.join(" ").contains("exact_scroll_drags"), hears);
        assert_eq!(links.contains("SceneNativeEvent.scrolldragstart"), hears);
        assert_eq!(links.contains("SceneNativeEvent.scrolldragend"), hears);
        let mask = links
            .lines()
            .find(|line| line.starts_with("let macInputEvents:"))
            .unwrap();
        assert_eq!(mask.contains(".scrollWheel"), hears);
    }
}

#[test]
fn macos_presents_refresh_with_and_without_other_native_hints() {
    let source = r#"component App
  state count = 0
  action tick
    count = count + 1
  view
    scroll refresh=tick opacity=0.9 height=200
      text `${count}`
"#;
    for view in [source.to_string(), source.replace(" opacity=0.9", "")] {
        let plan = contract::compile(&view).unwrap();
        let dir = tempfile::tempdir().unwrap();
        admit_plan(&plan, dir.path(), false).unwrap();
        let config = crate::MacosAppConfig::defaults_for("refresh");
        let selected = crate::build::select_for_plan(&plan, &config, true);
        assert!(selected.native_hints && selected.native_events && selected.scroll);
        let (_, links) = crate::build::emit_links(&selected);
        assert!(links.contains("class MacRefreshControl"));
        assert!(!links.contains("postAppNativeEvent(_ session: UnsafeMutableRawPointer, _ target: ExactSceneTarget, _ kind: UInt32, _ value: String, _ snapshot: Snapshot) -> Bool { false }"));
    }
    let plain = contract::compile("component App\n  view\n    scroll height=120\n").unwrap();
    let cfg = crate::MacosAppConfig::defaults_for("scroll");
    let (_, links) = crate::build::emit_links(&crate::build::select_for_plan(&plain, &cfg, true));
    assert!(!links.contains("class MacRefreshControl"));
}

/// A shared host takes no host commands, so the result of a reveal would never come.
#[test]
fn macos_reports_the_end_of_a_reveal_only_in_a_standalone_app() {
    let source = |then: &str| {
        let source = r#"component App
  state log = ""
  action finished(outcome: string)
    log = outcome
  action go
    scrollIntoView("end"THEN)
  view
    scroll height=100
      button "Go" press=go
      text log id="end"
"#;
        contract::compile(&source.replace("THEN", then)).unwrap()
    };
    let dir = tempfile::tempdir().unwrap();
    let refused = |plan: &exact_plan::Plan, origin: bool| {
        admit_plan(plan, dir.path(), origin).is_err_and(|refusals| {
            refusals
                .iter()
                .any(|r| r.key.as_deref() == Some("command.scrollIntoView.then"))
        })
    };
    let then = source(", then=finished");
    assert!(refused(&then, true));
    assert!(!refused(&then, false));
    assert!(!refused(&source(""), true));
}

#[test]
fn a_strip_needs_the_appkit_placement_consumer() {
    let dir = tempfile::tempdir().unwrap();
    let plan = contract::compile(
        r#"component App:
  state w = 100
  view:
    list virtualized=true display="flex" height=(w * 1.3) gap=14 estimated-item-width=w:
      for i in range(1000) key=i:
        text `${i}` width=w
"#,
    )
    .unwrap();
    let shared = admit_plan(&plan, dir.path(), true).unwrap_err();
    assert!(
        shared
            .iter()
            .any(|r| r.key.as_deref() == Some("list.window-axis")
                && r.message.contains("estimated-item-width")),
        "{shared:?}"
    );
    admit_plan(&plan, dir.path(), false).unwrap();
}

/// An app with or without a collection links the placement consumer, follows a list's end and
/// opens a list there (LLP 1172.002.001). Only the session without a collection windows a strip.
#[test]
fn macos_places_the_lists_of_an_app_with_a_collection() {
    let source = |option: &str| {
        format!(
            "component App\n  view\n    list virtualized=true listStyle=\"none\" height=200 {option}\n      for i in range(40) key=i\n        row height=40\n          text `Row ${{i}}`\n"
        )
    };
    let dir = tempfile::tempdir().expect("tempdir");
    let end = contract::compile(&source("scroll-start=\"end\" scrollFollowEnd=true")).unwrap();
    for origin in [false, true] {
        admit_plan(&end, dir.path(), origin).unwrap();
        for release in [false, true] {
            let config = crate::MacosAppConfig::defaults_for("End");
            let mut selected = crate::build::select_for_plan(&end, &config, release);
            selected.origin = origin;
            let prefix = crate::links_optional::list_placement_prefix(&selected);
            assert_eq!(prefix, Some(selected.view_prefix()));
        }
    }
    let strip =
        source("display=\"flex\" estimated-item-width=40").replace("row height", "row width");
    let strip = contract::compile(&strip).unwrap();
    assert!(check_list_strip(&strip, true).is_ok());
    assert!(check_list_strip(&strip, false).is_err());
}

#[test]
fn appkit_accent_paint_uses_the_same_catalogue_as_a_literal() {
    let cfg = crate::MacosAppConfig::defaults_for("hello");
    let catalogue = |colour: &str| {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    view background-color=\"{colour}\"\n"
        ))
        .unwrap();
        crate::build::select_for_plan(&plan, &cfg, true)
            .archive_plan
            .catalogue
    };
    assert_eq!(catalogue("AccentColor"), catalogue("#0088ff"));
}

#[test]
fn seeded_text_export_needs_a_document_grant_and_a_standalone_window() {
    let dir = tempfile::tempdir().unwrap();
    let plan = |args: &str| {
        contract::compile(&format!(
            "component App:\n  action save:\n    saveFile(\"export\", {args})\n  view:\n    button \"Export\" press=save\n"
        ))
        .unwrap()
    };
    let text = plan(r#"text="茶", suggestedName="Tea.tsv""#);
    let manifest = |grant: &str| {
        let value = serde_json::json!({
            "app": {"id":"org.example.export","name":"Export"}, "grants":[grant]
        });
        std::fs::write(dir.path().join("app.json"), value.to_string()).unwrap();
    };
    let missing = admit_plan(&text, dir.path(), false).unwrap_err();
    assert!(missing.iter().any(|r| r.message.contains("fs.write doc:/")));
    manifest("fs.write doc:/");
    admit_plan(&text, dir.path(), false).unwrap();
    for (plan, shared) in [
        (&plan(r#""app:/data/tea.tsv", "Tea.tsv""#), false),
        (&text, true),
    ] {
        let refusals = admit_plan(plan, dir.path(), shared).unwrap_err();
        assert!(
            refusals.iter().any(|r| r.message.contains("saveFile")),
            "{refusals:?}"
        );
    }
    for grant in ["fs.write app:/", "fs.read doc:/", "fs.write doc:/nested"] {
        manifest(grant);
        let refusals = admit_plan(&text, dir.path(), false).unwrap_err();
        assert!(
            refusals
                .iter()
                .any(|r| r.message.contains("fs.write doc:/")),
            "{refusals:?}"
        );
    }
}

#[test]
fn a_drawing_admits_a_keyed_loop_of_paths() {
    let chart = "component App:\n  view:\n    svg width=24 height=24:\n      for k in range(2) key=k:\n        path d=\"M0 0L10 10\" stroke=\"red\"\n";
    let plan = contract::compile(chart).unwrap();
    let dir = tempfile::tempdir().unwrap();
    admit_plan(&plan, dir.path(), false).unwrap();
}

#[test]
fn atom_faces_need_a_standalone_app_without_tier2_text() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"atom who link="who:"
component App:
  view:
    column:
      text "[Sam](who:1)" markup="markdown" atoms="who" atomFaces=[]
"#;
    let balanced = format!("{source}      text \"A title\" text-wrap=\"balance\"\n");
    let outlined = source.replace("\"who:\"", "\"who:\" outline=\"1px solid #777777\"");
    let plain = source.replace(
        "text \"[Sam](who:1)\" markup=\"markdown\"",
        "textarea value=\"[Sam](who:1)\" aria-label=\"To\"",
    );
    let [plan, tier2, outlined, plain] =
        [source, &balanced, &outlined, &plain].map(|s| contract::compile(s).unwrap());
    admit_plan(&plan, dir.path(), false).unwrap();
    admit_plan(&plain, dir.path(), false).unwrap();
    for (plan, shared, repair) in [
        (&plan, true, "build a standalone app"),
        (&tier2, false, "the styles that need Tier-2 text"),
        (&outlined, false, "`outline`"),
    ] {
        let refusals = admit_plan(plan, dir.path(), shared).unwrap_err();
        assert!(
            refusals.iter().any(|r| r.message.contains(repair)),
            "{refusals:?}"
        );
    }
}

/// A development build asks this before it opens the plan in its host, as a release does.
#[test]
fn an_atom_cannot_use_a_colour_that_a_mode_changes() {
    let source = r#"atom who link="who:" color="ink"
component App:
  view:
    text "[Sam](who:1)" markup="markdown" atoms="who" atomFaces=[]
"#;
    let check = |when: &str| {
        let dir = tempfile::tempdir().unwrap();
        let design = format!(
            "forma atoms\n\naxes\n  brand = blue | green\n\ntheme\n  ink = #1d9bf0\n{when}"
        );
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let app = dir.path().join("app.contract");
        std::fs::write(&app, source).unwrap();
        admit_plan(&contract::compile_path(&app).unwrap(), dir.path(), false)
    };
    check("").unwrap();
    let refusals = check("    when brand=green: #00ba7c\n").unwrap_err();
    let named = "A mode changes `ink`, and a native `atom` keeps one colour.";
    assert!(
        refusals.iter().any(|r| r.message.contains(named)),
        "{refusals:?}"
    );
}

#[test]
fn macos_links_the_snap_receiver_only_for_a_listener() {
    let config = crate::MacosAppConfig::defaults_for("shelf");
    let source = include_str!("../../../apple/tool/tests/list/shelf.contract");
    for binding in ["", "scrollsnapchange=settled"] {
        let plan = contract::compile(&source.replace("scrollsnapchange=settled", binding)).unwrap();
        let (selected, args) = crate::build::preview_recipe_args(&plan, &config, true).unwrap();
        let (_, links) = crate::build::emit_links(&selected);
        let hears = !binding.is_empty();
        assert_eq!(args.join(" ").contains("exact_snap_changes"), hears);
        assert_eq!(links.contains("SceneNativeEvent.scrollsnapchange"), hears);
    }
}

#[test]
fn only_native_menus_require_checkable_actions_to_dismiss() {
    let dir = tempfile::tempdir().unwrap();
    let check = |s: &str| admit_plan(&contract::compile(s).unwrap(), dir.path(), false);
    let source = r#"component App:
  state unseen = false
  action toggle:
    unseen = !unseen
  view:
    column:
      button "Filters" popovertarget="filters"
      column id="filters" popover="auto" role="menu":
        button "Unseen" role="menuitemcheckbox" aria-checked=unseen press=toggle
"#;
    check(source).unwrap();
    let status = source.replace("popovertarget=", r#"-exact-menu="status" popovertarget="#);
    let context = source.replace("popovertarget=", "contextmenu=toggle contextPopover=");
    let computed = context.replace(r#""filters""#, "`menu-${unseen}`");
    let nested = context
        .replace(
            "      column id=",
            r#"      column id="outer" popover="auto" role="menu":
        button "More" popovertarget="filters"
      column id="#,
        )
        .replace(r#"contextPopover="filters""#, r#"contextPopover="outer""#);
    let mut accepted = vec![];
    for (name, case) in [
        ("context", context),
        ("computed", computed),
        ("nested", nested),
    ] {
        if check(&case).is_ok() {
            accepted.push(name);
        }
    }
    assert!(accepted.is_empty(), "{accepted:?}");
    let errors = check(&status).unwrap_err();
    assert!(errors
        .iter()
        .any(|error| error.message.contains("menuitemcheckbox")
            && error.guidance.as_ref().is_some_and(|s| s.contains("hide"))));
    check(&status.replace(
        "press=toggle",
        r#"press=toggle popovertarget="filters" popovertargetaction="hide""#,
    ))
    .unwrap();
}

#[test]
fn spotlight_opens_a_local_mac_collection_but_keeps_account_data_private() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apple/tool/tests/fixtures/spotlight");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    check_macos_plan(&plan, &app, None, true, false).unwrap();
    let errors = check_macos_product(&plan, &app, None, true, true, false, false).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.message.contains("app.spotlight") && e.message.contains("account")));
}

#[test]
fn development_accepts_view_timelines_and_guides_anonymous_scroll() {
    let source = r#"keyframes fade:
  from opacity=0
  to opacity=1
component App:
  view:
    scroll height=100:
      text "Good" animation="fade 1s linear both" animation-timeline="view()"
"#;
    development(&contract::compile(source).unwrap()).unwrap();
    let plan = contract::compile(&source.replace("view()", "scroll()")).unwrap();
    let errors = development(&plan).unwrap_err();
    assert!(errors.iter().any(|r| {
        r.key.as_deref() == Some("value.style.animation_timeline")
            && r.guidance
                .as_deref()
                .is_some_and(|s| s.contains("scroll-timeline"))
    }));
}

#[test]
fn companion_url_results_need_a_standalone_mac_app() {
    let app =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apple/tool/tests/companion");
    let plan = contract::compile_path(&app.join("app.contract")).unwrap();
    admit_plan(&plan, &app, false).unwrap();
    let errors = admit_plan(&plan, &app, true).unwrap_err();
    for key in ["command.canOpenURL", "command.openURL.reply"] {
        assert!(
            errors
                .iter()
                .any(|e| e.key.as_deref() == Some(key) && e.message.contains("web link")),
            "{errors:?}"
        );
    }
}

#[test]
fn origin_refuses_inspector_widths() {
    let source = r#"routes nav:
  home "/" split:
    detail "/detail":
      info "/info" inspector width=320
component App:
  view:
    text "Home"
"#;
    let plan = contract::compile(source).unwrap();
    let sheet = contract::compile(&source.replace(" split:", ":")).unwrap();
    let dir = tempfile::tempdir().unwrap();
    admit_plan(&plan, dir.path(), false).unwrap();
    let results = [false, true]
        .map(|account| check_macos_product(&plan, dir.path(), None, true, account, true, false));
    for result in results {
        let errors = result.unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| e.key.as_deref() == Some("table.route_inspector_widths")),
            "{errors:?}"
        );
    }
    check_macos_product(&sheet, dir.path(), None, true, false, true, false).unwrap();
}

#[test]
fn combobox_needs_a_single_line_text_field() {
    let dir = tempfile::tempdir().unwrap();
    for (tag, ok) in [
        ("input", true),
        (r#"input type="text""#, true),
        ("textarea", false),
        ("box", false),
        (r#"input type="password""#, false),
    ] {
        let source =
            format!("component App:\n  view:\n    {tag} role=\"combobox\" aria-label=\"Fruit\"\n");
        let plan = contract::compile(&source).unwrap();
        let result = admit_plan(&plan, dir.path(), false);
        if ok {
            result.unwrap();
        } else {
            assert!(
                result.unwrap_err().iter().any(|error| {
                    error.key.as_deref() == Some("host.macos.unpresented-role.combobox")
                        && error
                            .guidance
                            .as_deref()
                            .is_some_and(|hint| hint.contains("input"))
                }),
                "{tag}"
            );
        }
    }
}

#[test]
fn a_native_select_keeps_its_implicit_combobox_role_without_the_suggestion_reader() {
    let plan = contract::compile(
        r#"component App:
  view:
    select aria-label="Folder":
      option "Inbox" value="in"
      option "Sent" value="out"
"#,
    )
    .unwrap();
    admit_plan(&plan, tempfile::tempdir().unwrap().path(), false).unwrap();
    assert!(!crate::select::mac_combobox(&plan));
}
