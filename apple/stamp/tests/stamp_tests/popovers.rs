use super::*;

fn inspect_app(sdk: SdkTarget) -> impl Fn(&str) -> exact_apple_stamp::classify::PlanClassification {
    let app = TempDir::new().unwrap();
    write_hello_app(
        app.path(),
        serde_json::json!({"app":{"id":"com.example.menu","name":"Menu"}}),
    );
    let manifest = HostPackManifest::default_for(sdk);
    move |source| {
        fs::write(app.path().join("app.contract"), source).unwrap();
        classify(&ClassifyRequest {
            app_dir: app.path(),
            overrides: Default::default(),
            sdk,
            host_target: Target::LinuxX64,
            host_env: HostEnvironment::default(),
            development_host: Some(DevelopmentHost {
                manifest: &manifest,
                part_pin: None,
            }),
            keeps_secrets: false,
        })
        .unwrap()
    }
}

#[test]
fn seeded_popover_needs_a_supported_invoker_before_stamping() {
    let menu = r#"routes nav:
  home "/"
component App:
  state picked = false
  action pick:
    picked = true
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            h2 "Page"
            row role="group":
              button "Add" popovertarget="picker"
          column id="picker" popover="auto" role="menu" position-area="right span-bottom":
            button "Photo" press=pick popovertarget="picker" popovertargetaction="hide"
"#;
    let panel = r#"component App:
  view:
    main:
      button "Open" popovertarget="details"
      column id="details" popover="auto" role="group" position-area="bottom span-right":
        text "Details"
"#;
    for sdk in [SdkTarget::Simulator, SdkTarget::Device] {
        let inspect = inspect_app(sdk);
        let body = menu.replace("header:", "column:");
        let show = menu.replace(
            r#"button "Add""#,
            r#"button "Add" popovertargetaction="show""#,
        );
        for source in [menu, panel, &body, &show] {
            let valid = inspect(source);
            assert!(valid.stampable, "{sdk:?} {:?}", valid.native_reasons);
        }
        for invalid in [
            r#"component App:
  state value = 0
  action add:
    value = value + 1
  view:
    button "Add" contextPreview=true press=add
"#
            .to_owned(),
            body.replace(
                "button \"Add\" popovertarget",
                "button \"Add\" press=pick contextmenu=pick contextPopover",
            ),
            menu.replace("action=\"hide\"", "action=\"show\""),
        ] {
            let result = inspect(&invalid);
            if invalid.contains("action=\"show\"") {
                let reason = result
                    .native_reasons
                    .iter()
                    .find(|r| r.kind == "uikit_popover_unsupported")
                    .unwrap();
                for token in [
                    "app.contract:16",
                    "App button",
                    "cannot show its own menu",
                    "hide",
                ] {
                    assert!(reason.detail.contains(token), "{reason:?}");
                }
            }
            assert!(
                !result.stampable && !result.module_link,
                "{sdk:?} {invalid}"
            );
            assert!(
                result
                    .native_reasons
                    .iter()
                    .any(|r| r.kind == "uikit_popover_unsupported"),
                "{:?}",
                result.native_reasons
            );
        }
    }
}

#[test]
fn a_page_button_with_its_own_face_opens_a_menu() {
    let page = r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    main:
      row:
        button "Add" FACE popovertarget="picker"
        column id="picker" popover="auto" role="menu":
          button "Photo" press=pick popovertarget="picker" popovertargetaction="hide"
"#;
    let inspect = inspect_app(SdkTarget::Simulator);
    for face in [
        "appearance=\"none\"",
        "background-color=\"#eee\" border-radius=12",
        "backgroundMaterial=\"glass\"",
    ] {
        let source = page.replace("FACE", face);
        let another = source.replace(
            "        column id=",
            "        button \"More\" popovertarget=\"picker\"\n        column id=",
        );
        for source in [&source, &another] {
            let valid = inspect(source);
            assert!(valid.stampable, "{source} {:?}", valid.native_reasons);
        }
        let invalid = source.replace("button \"Add\"", "button \"Add\" press=pick");
        assert!(!inspect(&invalid).stampable, "{invalid}");
    }
}

#[test]
fn a_native_bar_refuses_a_menu_button_with_its_own_face() {
    let page = r#"routes nav:
  home "/"
component App:
  state picked = false
  action pick:
    picked = true
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`BAR:
          text "Lake"
          OUTER:
            INNER:
              h1 "Trips"
              button "Add" appearance="none" popovertarget="picker"
              column id="picker" popover="auto" role="menu":
                button "Photo" press=pick popovertarget="picker" popovertargetaction="hide"
"#;
    let inspect = inspect_app(SdkTarget::Simulator);
    let hidden = " navigationBar=\"none\"";
    let toolbar = "row role=\"toolbar\" toolbarPlacement=\"bottom\"";
    for (bar, outer, inner, stampable) in [
        ("", "header", "row", false),
        (hidden, "header", "row", true),
        ("", "header appearance=\"none\"", "row", true),
        ("", "column", "header", true),
        ("", toolbar, "row", false),
    ] {
        let page = page
            .replace("BAR", bar)
            .replace("OUTER", outer)
            .replace("INNER", inner);
        let found = inspect(&page);
        assert_eq!(
            found.stampable, stampable,
            "{page} {:?}",
            found.native_reasons
        );
    }
}

#[test]
fn an_action_shows_and_hides_a_unique_popover_from_its_source() {
    let tooltip = r#"component App:
  action showA:
    showPopover("tip", source="a")
  action showB:
    showPopover("tip", source="b")
  action hide:
    hidePopover("tip")
  view:
    main:
      button "A" id="a" press=showA
      button "B" id="b" press=showB
      button "Hide" press=hide
      column id="tip" popover="manual":
        text "Tooltip"
"#;
    let inspect = inspect_app(SdkTarget::Simulator);
    for source in [
        tooltip.to_owned(),
        tooltip.replace(", source=\"a\"", ""),
        tooltip.replace(
            "press=hide",
            "popovertarget=\"tip\" popovertargetaction=\"hide\"",
        ),
        tooltip.replace(
            "press=hide",
            "popovertarget=\"tip\" popovertargetaction=\"Hide\"",
        ),
        tooltip.replace(
            "popover=\"manual\"",
            "popover=\"manual\" position-area=\"bottom\"",
        ),
    ] {
        let valid = inspect(&source);
        assert!(valid.stampable, "{source}: {:?}", valid.native_reasons);
    }
    let repeated = tooltip.replace(
        "      column id=\"tip\" popover=\"manual\":\n        text \"Tooltip\"\n",
        "      for n in [1, 2] key=n:\n        column id=\"tip\" popover=\"manual\":\n          text \"Tooltip\"\n",
    );
    for invalid in [
        repeated,
        tooltip.replace(
            "button \"A\"",
            "for n in [1, 2] key=n:\n        button \"A\"",
        ),
        tooltip.replace("id=\"b\"", "id=\"a\""),
        tooltip.replace("source=\"a\"", "source=\"tip\""),
        tooltip.replace("popover=\"manual\"", "popover=\"manual\" role=\"menu\""),
        tooltip
            .replace("showPopover(\"tip\", source=\"a\")", "hidePopover(\"tip\")")
            .replace("showPopover(\"tip\", source=\"b\")", "hidePopover(\"tip\")"),
        // No button or action opens it.
        r#"component App:
  view:
    main:
      button "Close" popovertarget="tip" popovertargetaction="Hide"
      column id="tip" popover="manual":
        text "Tooltip"
"#
        .to_owned(),
    ] {
        assert_ne!(invalid, tooltip);
        let result = inspect(&invalid);
        assert!(!result.stampable, "{invalid}");
        assert!(
            result
                .native_reasons
                .iter()
                .any(|r| r.kind == "uikit_popover_unsupported"),
            "{invalid}: {:?}",
            result.native_reasons
        );
    }
}

#[test]
fn dynamic_ids_without_popover_commands_do_not_require_a_native_build() {
    let inspect = inspect_app(SdkTarget::Simulator);
    let result = inspect(
        r#"component App:
  view:
    main:
      for n in [1, 2] key=n:
        button "Row" id=`row-${n}`
"#,
    );
    assert!(result.stampable, "{:?}", result.native_reasons);
}

#[test]
fn only_the_targets_popovers_and_their_placement_enter_the_stamp() {
    let inspect = inspect_app(SdkTarget::Simulator);
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  view:
    column:
      text "Home"
      if page.platform == "android":
        column id="android-panel" popover="manual" position-area="bottom":
          text "Android"
      if page.platform == "web":
        column id="web-panel" popover="manual" position-area="top":
          text "Web"
"#;
    let hidden = inspect(source);
    assert!(hidden.stampable, "{:?}", hidden.native_reasons);
    let visible = inspect(&source.replace("\"web\"", "\"ios\""));
    assert!(!visible.stampable);
    assert!(
        visible
            .native_reasons
            .iter()
            .any(|r| r.kind == "uikit_popover_unsupported"),
        "{:?}",
        visible.native_reasons
    );
}

#[test]
fn a_named_header_symbol_opens_a_menu() {
    let source = r#"routes nav:
  home "/"
component App:
  state favorite = false
  action toggle:
    favorite = !favorite
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          header:
            button press=toggle aria-label="Favorite":
              image "symbol:star" width=16 height=16 aria-hidden=true
            h2 "Event"
            button popovertarget="actions" popovertargetaction="show" aria-label="More":
              image "symbol:ellipsis" width=24 height=24 aria-hidden=true
          column id="actions" popover="auto" role="menu":
            button "Favorite" role="menuitem" press=toggle popovertarget="actions" popovertargetaction="hide"
"#;
    for sdk in [SdkTarget::Simulator, SdkTarget::Device] {
        let inspect = inspect_app(sdk);
        let result = inspect(source);
        assert!(result.stampable, "{:?}", result.native_reasons);
        let grouped = source.replace(
            r#"button "Favorite""#,
            r#"column role="group":
              button "Favorite""#,
        );
        assert!(inspect(&grouped).stampable);
        let panel = source
            .split_once(r#"role="menu""#)
            .unwrap()
            .0
            .replace(r#"action="show""#, r#"action="show" press=toggle"#)
            + "role=\"group\":\n            text \"Panel\"\n";
        let panel = inspect(&panel);
        assert!(
            !panel.stampable
                && !panel
                    .native_reasons
                    .iter()
                    .any(|r| r.detail.contains("Remove `press`")),
            "{:?}",
            panel.native_reasons
        );
        let nested = source.replace(
            r#"button "Favorite" role="menuitem" press=toggle popovertarget="actions""#,
            r#"button "More" role="menuitem" popovertarget="sub"
          column id="sub" popover="auto" role="menu":
            button "Favorite" role="menuitem" press=toggle popovertarget="sub""#,
        );
        assert!(inspect(&nested).stampable);
        let boxed = inspect(&nested.replace("width=24", "width=20"));
        assert!(
            boxed
                .native_reasons
                .iter()
                .any(|r| r.detail.contains("`width`")),
            "{:?}",
            boxed.native_reasons
        );
        for action in ["", r#" popovertargetaction="toggle""#] {
            let result = inspect(&grouped.replace(r#" popovertargetaction="hide""#, action));
            assert!(
                result
                    .native_reasons
                    .iter()
                    .any(|r| r.detail.contains(r#"Set `popovertargetaction="hide"`"#)),
                "{action}: {:?}",
                result.native_reasons
            );
        }
        for (from, to, token) in [
            ("height=24", "height=20", "width"),
            ("width=24 height=24", "color=\"red\"", "color"),
            (
                "height=24 aria-hidden=true",
                "height=24 aria-hidden=false alt=\"Menu\"",
                "aria-hidden",
            ),
            ("press=toggle popovertarget", "popovertarget", "press"),
            (
                r#"button "Favorite" role="menuitem" press=toggle"#,
                r#"column role="group":
              button "Favorite" role="menuitem""#,
                "press",
            ),
            ("action=\"show\"", "action=\"hide\"", "popovertargetaction"),
            ("action=\"show\"", "action=\"show\" press=toggle", "press"),
        ] {
            let result = inspect(&source.replace(from, to));
            assert!(
                !result.stampable
                    && result
                        .native_reasons
                        .iter()
                        .any(|r| r.detail.contains(&format!("`{token}`"))),
                "{to}: {:?}",
                result.native_reasons
            );
        }
    }
}
