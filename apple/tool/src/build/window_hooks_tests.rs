use super::*;
use exact_core_plan::BindingKey;

#[path = "sheet_hooks_tests.rs"]
mod sheets;

#[test]
fn only_a_stack_with_shared_elements_links_the_flight() {
    for (attr, shared) in [("", false), (r#"sharedElement="photo""#, true)] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    box {attr} width=40 height=40\n"
        ))
        .unwrap();
        for (navigation, reloadable) in [(false, false), (true, false), (true, true)] {
            let mut hooks = super::super::SwiftHooks::default();
            hooks.configure_window_hosts(&plan, navigation, false, false, false, reloadable);
            let mut source = String::new();
            emit_owner_hooks(&mut source, &hooks);
            assert_eq!(
                source.contains("class SharedElements"),
                navigation && (shared || reloadable)
            );
        }
    }
}

#[test]
fn placed_buttons_select_menu_commands_independently_of_shortcuts() {
    let app = |attr: &str| {
        contract::compile(&format!(
            "component App:\n  state count = 0\n  action share:\n    count = count + 1\n  view:\n    button \"Share\" {attr} press=share\n"
        )).unwrap()
    };
    let plain = app("");
    let keys = app(r#"aria-keyshortcuts="Meta+Shift+S""#);
    let only = app(r#"-exact-menu="shortcut only" aria-keyshortcuts="Meta+Shift+S""#);
    let study = app(r#"-exact-menu="menu(Study)""#);
    let links = |plan: &exact_plan::Plan, navigation, reloadable| {
        let mut hooks = super::super::SwiftHooks::default();
        hooks.field = true;
        hooks.configure_window_hosts(plan, navigation, false, false, false, reloadable);
        let mut source = String::new();
        hooks.emit(&mut source);
        let commands = source.contains("override var keyCommands");
        assert_eq!(
            source.contains("soleSession?.modals.presentedWindow"),
            navigation && commands
        );
        assert_eq!(
            source.contains("host.window ?? host.modals.presentedWindow"),
            navigation && commands
        );
        assert_eq!(
            source.contains("UIMenuSystem.main.setNeedsRebuild()"),
            commands
        );
        assert_eq!(
            source.contains("class IconMenu") && source.contains("updateIconMenu(self"),
            reloadable || crate::selection::icon_rows(plan)
        );
        (commands, source.contains("class MenuBindings"))
    };
    assert!(!crate::selection::native_hints(&keys));
    assert!(!crate::selection::window_keys(&keys));
    let native = crate::selection::native_hints(&study);
    let (header, _) = crate::build::scene_headers(false, false, native, native, false, false);
    assert!(header.contains("ExactSceneMenuCommand"));
    for placement in ["none", "dock", "none dock", "status", "separator search"] {
        let ignored = app(&format!(r#"-exact-menu="{placement}""#));
        assert_eq!(links(&ignored, false, false), (false, false));
        let keys = app(&format!(
            r#"-exact-menu="{placement}" aria-keyshortcuts="Meta+Shift+S""#
        ));
        assert_eq!(links(&keys, false, false), (true, false));
    }
    let named = app(r#"-exact-menu="menu(dock) separator""#);
    assert_eq!(links(&named, false, false), (true, true));
    for navigation in [false, true] {
        assert_eq!(links(&plain, navigation, false), (false, false));
        assert_eq!(links(&keys, navigation, false), (true, false));
        assert_eq!(links(&only, navigation, false), (true, false));
        assert_eq!(links(&study, navigation, false), (true, true));
        assert_eq!(links(&plain, navigation, true), (true, true));
    }
}

#[test]
fn find_and_undo_buttons_link_only_their_own_menu_actions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    std::fs::write(&path, "component App:\n  view:\n    button \"Find\" aria-keyshortcuts=\"Physical+Mod+F Physical+Mod+Z\"\n").unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&path, "ios").unwrap()
    else {
        panic!()
    };
    assert!(crate::selection::find_button(&plan));
    assert!(crate::selection::undo_button(&plan));
    let links = |keys: &str, reloadable| {
        let plan = contract::compile(&format!(
            "component App:\n  state keys = \"\"\n  action press:\n    keys = \"\"\n  view:\n    button \"Action\" {keys} press=press\n"
        ))
        .unwrap();
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&plan, true, false, false, false, reloadable);
        let mut source = String::new();
        hooks.emit(&mut source);
        let find = source.contains("override func find(");
        let undo = source.contains("class UndoButtons: UndoManager");
        assert_eq!(
            source.matches("override func canPerformAction(").count(),
            usize::from(find || undo),
            "{keys}"
        );
        (find, undo)
    };
    for (keys, find, undo) in [
        ("", false, false),
        (r#"aria-keyshortcuts="Meta+s""#, false, false),
        (
            r#"aria-keyshortcuts="Control+f Meta+Shift+f""#,
            false,
            false,
        ),
        (r#"aria-keyshortcuts="Control+f Meta+F""#, true, false),
        (
            r#"aria-keyshortcuts="z Control+z Meta+Alt+z""#,
            false,
            false,
        ),
        (r#"aria-keyshortcuts="Control+z Meta+z""#, false, true),
        (r#"aria-keyshortcuts="Meta+Shift+Z""#, false, true),
        ("aria-keyshortcuts=keys", true, true),
    ] {
        assert_eq!(links(keys, false), (find, undo), "{keys}");
    }
    assert_eq!(links("", true), (true, true));
}

#[test]
fn only_a_button_that_names_a_controller_links_its_reader() {
    let links = |init: &str, keys: &str, reloadable| {
        let plan = contract::compile(&format!(
            "component App:\n  state keys = \"{init}\"\n  action press:\n    keys = \"\"\n  view:\n    button \"Gamepad settings\" {keys} press=press\n"
        ))
        .unwrap();
        let mut hooks = super::super::SwiftHooks::default();
        hooks.configure_window_hosts(&plan, false, false, false, false, reloadable);
        hooks.window_host = true;
        let mut source = String::new();
        hooks.emit(&mut source);
        let linked = source.contains("class PadKeys");
        assert!(!source.contains("sendPadKey"));
        assert!(!source.contains("ExactPadChanged"));
        hooks.field_keys = true;
        source.clear();
        hooks.emit(&mut source);
        assert_eq!(source.contains("sendPadKey"), linked);
        // A fullscreen route covers the first page.
        let above = source.contains("soleSession?.modals.presentedWindow");
        assert!(above || !linked, "{keys}");
        linked
    };
    for (init, keys, linked) in [
        ("GamepadA", "", false),
        ("GamepadA", r#"aria-keyshortcuts="3""#, false),
        ("", r#"aria-keyshortcuts="3""#, false),
        ("", "aria-keyshortcuts=keys", false),
        ("", r#"aria-keyshortcuts="3 GamepadA""#, true),
        ("GamepadA", "aria-keyshortcuts=keys", true),
    ] {
        assert_eq!(links(init, keys, false), linked, "{init} {keys}");
    }
    assert!(links("", "", true));
}

#[test]
fn select_chrome_extras_links_readouts_only_for_status_or_reloadable_chrome_plans() {
    use super::super::SwiftHooks;

    let plain_src = r#"
routes nav:
  home "/"
component App:
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` navigationBar="auto":
            header:
              h1 "Home"
            text "Body"
"#;
    let status_src = plain_src.replace(
        "              h1 \"Home\"",
        "              h1 \"Home\"\n              text \"Live\" role=\"status\"",
    );
    let dynamic_no_literal_src = r#"
routes nav:
  home "/"
component App:
  state kind = "none"
  view:
    main width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` navigationBar="auto":
            header:
              h1 "Home"
              text "Live" role=kind
            text "Body"
"#;
    let plain = contract::compile(plain_src).unwrap();
    let status = contract::compile(&status_src).unwrap();
    let dynamic = contract::compile(dynamic_no_literal_src).unwrap();
    let app_nav =
        contract::compile_path(&crate::root().join("apps/apple-navigation/app.contract")).unwrap();

    let count = |chrome: bool, plan: &exact_plan::Plan, reloadable: bool| -> (bool, usize) {
        let mut hooks = SwiftHooks::default();
        let mut sources = Vec::new();
        hooks.select_chrome_extras(chrome, plan, reloadable, &mut sources);
        let n = sources
            .iter()
            .filter(|p| p.ends_with("ChromeReadout.swift"))
            .count();
        (hooks.chrome_readouts, n)
    };

    assert_eq!(count(true, &plain, false), (false, 0));
    assert_eq!(count(true, &status, false), (true, 1));
    assert_eq!(count(true, &dynamic, false), (true, 1));
    assert_eq!(count(true, &app_nav, false), (true, 1));
    assert_eq!(count(true, &plain, true), (true, 1));
    assert_eq!(count(false, &status, false), (false, 0));
}

#[test]
fn header_prominence_links_only_for_actions_that_can_request_it() {
    let src = r#"
routes nav:
  home "/"
component App:
  state active = false
  state label = "hello"
  action toggle:
    active = !active
    label = label + "x"
  view:
    main:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="auto":
          header:
            h1 "Edit"
            button press=toggle buttonStyle="plain":
              text "Done"
          button press=toggle buttonStyle="bordered-prominent":
            text "Continue"
"#;
    let linked = |style: &str, reloadable| {
        let plan = contract::compile(&src.replace(r#""plain""#, style)).unwrap();
        let mut hooks = super::super::SwiftHooks {
            button: true,
            native_hints: true,
            ..Default::default()
        };
        hooks.select_chrome_extras(true, &plan, reloadable, &mut Vec::new());
        let mut links = String::new();
        hooks.emit(&mut links);
        links.contains("ButtonFaceOverride.borderedProminent")
    };
    for (style, expected) in [
        (r#""plain""#, false),
        (r#""bordered-prominent""#, true),
        (r#"(active ? "plain" : "bordered-prominent")"#, true),
        (r#"(active ? "plain" : "filled")"#, false),
        (
            r#"(label.trim() == "" ? "plain" : "bordered-prominent")"#,
            true,
        ),
        (r#"(label.trim() == "" ? "plain" : "filled")"#, false),
        (
            r#"(label.trim() == "bordered-prominent" ? "plain" : "filled")"#,
            false,
        ),
    ] {
        assert_eq!(linked(style, false), expected, "{style}");
    }
    assert!(linked(r#""plain""#, true));
}

#[test]
fn bar_prominence_follows_match_results_including_an_open_arm() {
    for (some, expected) in [
        (r#""filled""#, false),
        (r#""bordered-prominent""#, true),
        ("label.trim()", true),
    ] {
        // Compile the match as text because buttonStyle only admits literal choices.
        let plan = contract::compile(&format!(
            r#"component App:
  state label = "hello"
  view:
    text (match parseNumber(label) {{ case some(n) => {some}, case none => "plain" }})
"#
        ))
        .unwrap();
        let text = plan
            .bindings
            .iter()
            .find(|b| b.is_prop(exact_schema::PropId::Text))
            .unwrap();
        assert_eq!(
            selection::may_return_word(&plan, &text, "bordered-prominent"),
            expected,
            "{some}"
        );
    }
}

#[test]
fn fold_env_hooks_are_absent_by_default_and_emitted_when_selected_1245() {
    use super::super::SwiftHooks;

    let mut plain = String::new();
    SwiftHooks::default().emit(&mut plain);
    assert!(
        !plain.contains("FoldHost"),
        "P9: default Links.swift must not mention FoldHost"
    );
    for hook in [
        "sendViewportSample",
        "prepareFoldHost",
        "closeFoldHost",
        "applyFoldLayout",
        "captureFoldPaint",
        "settleFoldDisplay",
        "foldInstantFrame",
        "foldFrameView",
        "cancelFoldAnimations",
        "cancelFoldViewAnimations",
        "cancelFoldPaintTree",
        "syncFoldGestureDrag",
        "cancelFoldGestureHeight",
        "clearFoldGestureDrag",
        "syncFoldHeightDrag",
    ] {
        assert!(!plain.contains(hook), "non-fold Links.swift leaked {hook}");
    }

    let mut wired = String::new();
    SwiftHooks {
        viewport: true,
        fold_env: true,
        gestures: true,
        ..SwiftHooks::default()
    }
    .emit(&mut wired);
    assert!(
        wired.contains("func prepareFoldHost(_ view: SessionView) { FoldHost.ensure(on: view) }")
    );
    assert!(wired.contains("insets: insets, changed: changed)"));
    assert!(wired.contains("func sendViewportSample(_ view: SessionView"));
    assert!(wired.contains("func engineSplitColumnFrames(_ view: SessionView"));
    assert!(wired.contains("func settleFoldDisplay(_ view: SessionView)"));
    assert!(wired.contains("func applyFoldLayout(_ view: SessionView"));
    assert!(wired.contains("func foldInstantFrame(_ view: SessionView"));
    assert!(wired.contains("func foldFrameView(_ view: SessionView"));
    assert!(wired.contains("func cancelFoldAnimations(_ host: SessionView"));
    assert!(wired.contains("func cancelFoldViewAnimations(_ host: SessionView"));
    assert!(wired.contains("func cancelFoldPaintTree(_ host: SessionView"));
    assert!(wired.contains("func syncFoldGestureDrag(_ session: GestureSessionHost"));
    assert!(wired.contains("func cancelFoldGestureHeight(_ session: GestureSessionHost"));
    assert!(wired.contains("func clearFoldGestureDrag(_ session: GestureSessionHost"));
    assert!(wired.contains("func syncFoldHeightDrag(_ recognizer: ExactHeightDrag"));
    assert!(wired.contains("func captureFoldPaint(_ view: SessionView, enabled: Bool)"));
    assert!(
        wired.contains("func closeFoldHost(_ view: SessionView) { FoldHost.detach(from: view) }")
    );

    assert!(!wired.contains("heightPolicy:"));

    let mut styled = String::new();
    SwiftHooks {
        viewport: true,
        fold_env: true,
        appearance: true,
        transform: true,
        ..SwiftHooks::default()
    }
    .emit(&mut styled);
    assert!(styled.contains("func captureFoldPaint(_ view: SessionView, enabled: Bool)"));
    assert!(styled.contains("view.layers[id]"));
    assert!(styled.contains("heightPolicy:"));
    assert!(styled.contains("($0.transitions & 16) == 0 && ($0.transitions & 8) != 0"));
}

#[cfg(target_os = "macos")]
#[test]
fn routed_haptic_update_selects_one_release_for_every_window() {
    use super::super::{DeliveryHooks, SwiftHooks};
    use std::process::Command;

    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("Launch.swift");
    let header = temp.path().join("App.h");
    let bin = temp.path().join("Launch");
    // Each release is represented by its cue byte. The app handle exposes the selected byte.
    std::fs::write(
        &header,
        r#"#include <stdint.h>
#include <stddef.h>
static inline void *exact_app_create(const uint8_t *bytes, size_t count) {
    return count == 1 ? (void *)(uintptr_t)*bytes : NULL;
}
static inline void exact_app_destroy(void *app) {}
"#,
    )
    .unwrap();
    let fixture = include_str!("../../tests/haptics/Routed.swift");
    let checks = include_str!("../../../delivery/swift/Checks.swift");
    for ibex_carrier in [false, true] {
        let mut links = String::new();
        SwiftHooks {
            window_host: true,
            in_app_abi: true,
            delivery: DeliveryHooks::View,
            ibex_carrier,
            ..Default::default()
        }
        .emit(&mut links);
        let mut hooks = String::new();
        emit_app_hooks(&mut hooks, true, ibex_carrier);
        assert!(links.contains(&hooks));
        assert!(!links.contains("DeliveryHost.transfer(from: screen"));
        let prepare = links
            .lines()
            .find(|line| line.contains("func prepareIbexCarrier("))
            .unwrap();
        let screen = format!("extension ScreenController {{\n{prepare}\n}}");
        std::fs::write(&source, format!("{fixture}\n{checks}\n{hooks}\n{screen}")).unwrap();
        let mut build = Command::new("xcrun");
        build.args(["swiftc", "-parse-as-library", "-warnings-as-errors"]);
        build.arg("-import-objc-header").arg(&header);
        if ibex_carrier {
            build.args(["-D", "CARRIER"]);
        }
        let output = build.arg(&source).arg("-o").arg(&bin).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(Command::new(&bin).status().unwrap().success());
    }
}

#[test]
fn split_routes_select_fold_geometry_and_link_only_the_selected_window_hosts() {
    let split_plan = contract::compile(
        "routes nav\n  inbox \"/\" split Inbox width=240 minWidth=600 empty=Empty\n    item \"/item/:id: uint\" Item\n  notfound NotFound\ncomponent App\n  view\n    main\n      outlet\ncomponent Inbox\n  view\n    text \"Inbox\"\ncomponent Empty\n  view\n    text \"Empty\"\ncomponent Item\n  props\n    id: number\n  view\n    text `${id}`\ncomponent NotFound\n  props\n    url: string\n  view\n    text url\n",
    )
    .unwrap();
    assert!(crate::selection::fold_env(&split_plan));
    for (navigation, development, account_view) in [
        (false, true, false),
        (true, false, false),
        (true, true, false),
        (true, true, true),
    ] {
        let mut hooks = super::super::SwiftHooks {
            account_view,
            ..Default::default()
        };
        hooks.configure_window_hosts(&split_plan, navigation, false, false, development, false);
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let linked = |name: &str| sources.iter().any(|path| path.ends_with(name));
        assert_eq!(linked("SplitHost.swift"), navigation);
        assert_eq!(
            linked("WindowSplitChecks.swift"),
            navigation && development && !account_view
        );
        let mut swift = String::new();
        hooks.emit(&mut swift);
        assert_eq!(swift.contains("ensureSplitHost()"), navigation);
        assert_eq!(swift.matches("func syncSplitColumns(").count(), 1);
    }
}

#[test]
fn notes_acceptance_links_one_pattern_reader_for_fixture_revisions() {
    let root = crate::root();
    let reader = root.join("apple/border/BorderPatterns.swift");
    for (notes, selected, expected) in [(false, false, 0), (true, false, 1), (true, true, 1)] {
        let mut sources = Vec::new();
        if selected {
            sources.push(reader.clone());
        }
        super::super::SwiftHooks {
            notes_acceptance: notes,
            ..Default::default()
        }
        .attach_window_sources(&mut sources);
        assert_eq!(sources.iter().filter(|p| **p == reader).count(), expected);
    }
}

#[test]
fn development_templates_link_the_native_effects_a_stamped_plan_can_use() {
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let selectable =
        contract::compile("component App:\n  view:\n    text \"Entry\" user-select=\"text\"\n")
            .unwrap();
    let grouped = contract::compile(
        "component App:\n  view:\n    column user-select=\"text\":\n      text \"One\"\n      text \"Two\"\n",
    )
    .unwrap();
    let painted = contract::compile(r#"component App:
  view:
    column border-top-style="dashed" rotate="45deg" background-image="linear-gradient(to top, #000000 0%, #ffffff 100%)" box-shadow="0px 2px 3px #000000":
      text "Entry"
"#).unwrap();
    let files = [
        "SelectableParagraph.swift",
        "ParagraphLinks.swift",
        "TextSelection.swift",
        "TextSelectionLayout.swift",
        "NativeGradient.swift",
        "UIKitGradient.swift",
        "BorderPatterns.swift",
        "BoxShadowHost.swift",
        "TransformHost.swift",
        "TransitionTiming.swift",
        "SystemBackground.swift",
        "AccentPaint.swift",
        "ParagraphSelection.swift",
        "ParagraphMenu.swift",
    ];
    let readers = |plan: &exact_plan::Plan, canvas, resident, dynamic_core| {
        let mut sources = Vec::new();
        let mut hooks = super::super::SwiftHooks {
            uses_transform: crate::selection::uses_box_transforms(plan),
            ..Default::default()
        };
        attach_effect_hosts(
            &mut hooks,
            plan,
            canvas,
            resident || dynamic_core,
            &mut sources,
        );
        files
            .into_iter()
            .filter(|file| sources.iter().any(|p| p.ends_with(file)))
            .collect::<Vec<_>>()
    };
    for (edge, expected) in [
        (r#"border-style="solid""#, false),
        (r#"border-left-style="inset""#, false),
        (r#"border-top-style="dashed""#, true),
        (r#"border-right-style="dotted""#, true),
        (r#"border-bottom-style=(on ? "dashed" : "none")"#, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    view {edge}\n"
        ))
        .unwrap();
        assert_eq!(
            readers(&plan, false, false, false).contains(&"BorderPatterns.swift"),
            expected,
            "{edge}"
        );
    }
    assert!(readers(&plain, false, false, false).is_empty());
    let linked = contract::compile(
        r#"component App:
  state on = true
  view:
    text "Read" markup="markdown" user-select="text" data-markdown-links=(on ? "true" : "false")
"#,
    )
    .unwrap();
    let observed =
        contract::compile(include_str!("../../tests/fields/paragraph.contract")).unwrap();
    assert!(readers(&observed, false, false, false).contains(&"ParagraphSelection.swift"));
    assert!(readers(&observed, false, false, false).contains(&"ParagraphMenu.swift"));
    let excluded = contract::compile(
        r#"component App:
  state word = ""
  action capture(e: Selection):
    word = e.text
  view:
    column:
      text "Read" user-select="text"
      text "Skip" user-select="none" selectionchange=capture
"#,
    )
    .unwrap();
    assert!(!readers(&excluded, false, false, false).contains(&"ParagraphSelection.swift"));
    for app in ["hello", "shop"] {
        let plan = contract::compile_path(&crate::root().join(format!("apps/{app}/app.contract")))
            .unwrap();
        for reloadable in [false, true] {
            let linked = readers(&plan, false, reloadable, false);
            for file in ["ParagraphSelection.swift", "ParagraphMenu.swift"] {
                assert_eq!(linked.contains(&file), reloadable, "{app} {file}");
            }
        }
    }
    assert_eq!(readers(&selectable, false, false, false), files[..1]);
    assert_eq!(readers(&linked, false, false, false), files[..2]);
    let article = contract::compile(
        "component App:\n  view:\n    article user-select=\"text\":\n      text \"One\"\n      text \"Two\"\n",
    )
    .unwrap();
    assert_eq!(readers(&article, false, false, false), files[..1]);
    assert_eq!(readers(&grouped, false, false, false), files[2..4]);
    assert!(readers(&grouped, true, false, false).is_empty());
    assert_eq!(readers(&painted, false, false, false), files[4..10]);
    // A role drawn in the accent links the reader. The same pair as a literal links nothing.
    for (colour, expected) in [
        (r##"background-color="AccentColor""##, true),
        (r##"border="2px solid AccentColor""##, true),
        (
            r##"background-color=(on ? "AccentColor" : "#ffffff")"##,
            true,
        ),
        (
            r##"background-color="light-dark(#0088ff, #0091ff)""##,
            false,
        ),
        (r##"border="2px solid #0088ff""##, false),
        (r##"background-color="Canvas""##, false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    column:\n      dialog id=\"sheet\":\n        text \"Details\"\n      view {colour}\n"
        ))
        .unwrap();
        assert_eq!(
            readers(&plan, false, false, false).contains(&"AccentPaint.swift"),
            expected,
            "{colour}"
        );
        assert!(!readers(&plan, true, false, false).contains(&"AccentPaint.swift"));
        let plain = contract::compile(&format!(
            "component App:\n  state on = false\n  view:\n    view {colour}\n"
        ))
        .unwrap();
        assert!(!readers(&plain, false, false, false).contains(&"AccentPaint.swift"));
        assert!(!crate::selection::native_hints(&plain), "{colour}");
        if expected {
            assert!(crate::selection::native_hints(&plan), "{colour}");
        }
    }
    assert_eq!(readers(&plain, false, true, false), files);
    assert_eq!(readers(&plain, false, false, true), files);
    let inset = contract::compile(
        "component App:\n  view:\n    list listStyle=\"inset-grouped\":\n      section:\n        text \"Entry\"\n",
    )
    .unwrap();
    assert!(!readers(&inset, false, false, false).contains(&"BorderPatterns.swift"));
    let mixed = contract::compile(
        r##"component App:
  view:
    column:
      canvas surface=world() width=100 height=40
      view width=100 height=1 border-top="1px dashed #112233"
"##,
    )
    .unwrap();
    assert!(crate::selection::style_refusals_for_product(&mixed, false, true).is_empty());
    assert_eq!(
        readers(&mixed, true, false, false),
        ["BorderPatterns.swift"]
    );
    // A replacement plan can add a gradient or a border pattern to a Canvas product.
    let replaceable = [
        "NativeGradient.swift",
        "UIKitGradient.swift",
        "BorderPatterns.swift",
    ];
    assert_eq!(readers(&plain, true, true, false), replaceable);
    assert_eq!(readers(&plain, true, false, true), replaceable);
    assert!(readers(&plain, true, false, false).is_empty());
    assert!(readers(&selectable, true, false, false).is_empty());
}

#[test]
fn a_clear_navigation_bar_tracks_the_scroll_even_without_inset_reads() {
    let source = include_str!("../../tests/navigation/window_padding.contract").replace(
        r#"padding-top="max(140px, env(safe-area-inset-top))" padding-bottom="max(90px, env(safe-area-inset-bottom))""#,
        "padding=0",
    );
    let named = r#" navigationScroll="places""#;
    for (text, expected) in [
        (source.clone(), true),
        (source.replace("transparent", "auto"), false),
        (source.replace("transparent", "none"), false),
        (source.replace(named, ""), false),
        // The scroll and the clear bar must belong to the same route.
        (
            source
                .replace("auto", "transparent")
                .replacen("transparent", "auto", 1),
            false,
        ),
        (
            source.replace(
                r#"navigationBar="transparent""#,
                r#"navigationBar=(e.name == "home" ? "transparent" : "auto")"#,
            ),
            true,
        ),
    ] {
        let plan = contract::compile(&text).unwrap();
        let fixed = owner_policy(&plan);
        let loaded = exact_apple_session::inset_readers::inset_readers(&plan);
        assert!(!fixed.insets.padding && !loaded.padding && !loaded.regions && !fixed.chain);
        assert_eq!(fixed.enabled, expected, "{text}");
        assert_eq!(fixed.insets.scroll_credit, expected, "{text}");
        assert_eq!(loaded.controller, expected, "{text}");
        assert_eq!(loaded.scroll_credit, expected, "{text}");
    }
}

#[test]
fn signed_margins_and_clear_bars_preserve_clearance_for_scroll_consumers() {
    let source = r#"routes nav:
  home "/"
component App:
  state cards = [1, 2]
  view:
    main navigationBack="back" viewport-fit="cover":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}` navigationBar="transparent" navigationScroll="places":
          header:
            h1 "Places"
          list id="places" virtualized=true estimated-item-height=40 height=200 padding=0:
            for card in cards key=card:
              box reorderFor="places" height=40
"#;
    for (mode, property, needed) in [
        ("transparent", "padding=0", true),
        ("auto", "padding=0", false),
        ("auto", r#"-exact-scroll-content-inset="-14px""#, true),
        (
            "auto",
            r#"-exact-scroll-vertical-indicator-insets="-14px""#,
            false,
        ),
    ] {
        let source = source
            .replace("transparent", mode)
            .replace("padding=0", property);
        let plan = contract::compile(&source).unwrap();
        let owner = owner_policy(&plan);
        assert!(!owner.insets.padding);
        for (gestures, snap, reveal) in [
            (true, false, false),
            (false, true, false),
            (false, false, true),
        ] {
            let mut out = String::new();
            super::super::SwiftHooks {
                owner: OwnerPolicy {
                    element_scroll: reveal,
                    ..owner
                },
                gestures,
                snap,
                scroll: true,
                viewport: true,
                ..Default::default()
            }
            .emit(&mut out);
            assert_eq!(out.contains("scrollInsets.applied["), needed, "{property}");
        }
    }
}

#[test]
fn uikit_list_reveal_selects_the_window_and_acknowledged_scroll_together() {
    let source = r#"component App
  state count = 0
  action load
    count = 200
    scrollIntoView("feed", 199, block="end")
  view
    column
      button "Load" press=load
      list id="feed" listStyle="none" virtualized=true estimated-item-height=36 width=320 height=180
        for i in range(count) key=i
          text `Item ${i}` height=36
"#;
    let plain = source.replace("    scrollIntoView(\"feed\", 199, block=\"end\")\n", "");
    for (src, window, reveal) in [
        (source, true, true),
        (plain.as_str(), true, false),
        (
            include_str!("../../../../apps/hello/app.contract"),
            false,
            false,
        ),
    ] {
        let plan = contract::compile(src).unwrap();
        let product = exact_core_link::emit_uikit(&plan, false, false, true, false).unwrap();
        let mask: u32 = product
            .split_once("property_mask: ")
            .unwrap()
            .1
            .split(',')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(mask & exact_core_plan::WINDOWS != 0, window);
        assert_eq!(mask & exact_core_plan::HOST_COMMANDS != 0, reveal);
        let mut sources = Vec::new();
        let mut header = String::new();
        let mut registry = String::new();
        let inputs = crate::build::CapturedInputs::for_plan(&plan, false, window, false, false);
        crate::build::sharing::emit(
            inputs,
            crate::build::sharing::Commands {
                reveal: owner_policy(&plan).element_scroll,
                ..Default::default()
            },
            &mut sources,
            &mut header,
            &mut registry,
        );
        for name in ["FieldCommands.swift", "Reveal.swift"] {
            assert_eq!(sources.iter().any(|path| path.ends_with(name)), reveal);
        }
        for entry in ["take_host_commands", "acknowledge_host_commands"] {
            assert_eq!(
                registry.contains(&format!("exact_clock_shown_{entry}")),
                reveal
            );
        }
    }
}

#[test]
fn a_strip_shares_the_padding_reader_selection() {
    use super::super::SwiftHooks;

    let source = include_str!("../../tests/navigation/window_padding.contract");
    let owner = owner_policy(&contract::compile(source).unwrap());
    for (scroll, viewport, padding) in [
        (true, true, true),
        (true, true, false),
        (false, true, true),
        (true, false, true),
    ] {
        let mut out = String::new();
        SwiftHooks {
            owner: OwnerPolicy {
                insets: selection::inset_readers::InsetReaders {
                    padding,
                    ..owner.insets
                },
                ..owner
            },
            scroll,
            viewport,
            ..Default::default()
        }
        .emit(&mut out);
        for name in ["stripBacking", "stripClipWidth"] {
            assert_eq!(out.contains(name), scroll && viewport && padding, "{name}");
        }
    }
}

#[test]
fn editor_padding_queries_its_own_edge_without_a_page_scroll() {
    use super::super::SwiftHooks;

    for (padding, reads) in [
        ("12px", false),
        ("calc(12px + var(--exact-safe-area-inset-bottom))", true),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    textarea aria-label="Note" padding-bottom="{padding}"
"#
        ))
        .unwrap();
        let mut links = String::new();
        SwiftHooks {
            owner: owner_policy(&plan),
            field: true,
            textarea: true,
            padded_fields: true,
            native_hints: true,
            window_host: true,
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(links.contains("func creditTextPadding("), reads);
        assert_eq!(links.contains("exact_session_scroll_clearance("), reads);
        assert!(!links.contains("func stripBacking("));
    }
}

#[test]
fn document_region_padding_selects_scroll_clearance_without_owner_regions() {
    use super::super::SwiftHooks;

    let plan = contract::compile(
        r#"component App
  view
    scroll width="100%" height="100%" padding-left="env(-exact-layout-margins-inset-left)" padding-right="env(-exact-layout-margins-inset-right)"
      column height=900
"#,
    )
    .unwrap();
    assert!(crate::selection::fold_env(&plan));
    let mut links = String::new();
    SwiftHooks {
        owner: owner_policy(&plan),
        viewport: true,
        fold_env: true,
        window_host: true,
        scroll: true,
        ..Default::default()
    }
    .emit(&mut links);
    assert!(links.contains("func usesScrollPadding("));
    assert!(links.contains("exact_session_scroll_clearance("));
    assert!(links.contains("func usesDocumentRegions("));
    assert!(!links.contains("func usesOwnerRegions("));
    assert!(!links.contains("exact_session_next_view_geometry("));
}

#[test]
fn document_regions_follow_readers_even_without_a_mounted_controller() {
    for (padding, expected) in [
        ("var(--exact-safe-area-inset-top)", false),
        ("env(safe-area-inset-top)", false),
        ("var(--exact-layout-margins-inset-top)", true),
        ("max(12px, env(-exact-readable-content-inset-top))", true),
        ("var(--exact-container-margins-inset-start, 16px)", true),
    ] {
        let plan = contract::compile(&format!(
            "component App\n  view\n    main padding-top=\"{padding}\"\n      text \"Body\"\n"
        ))
        .unwrap();
        let mut links = String::new();
        super::super::SwiftHooks {
            owner: owner_policy(&plan),
            viewport: true,
            fold_env: true,
            ..Default::default()
        }
        .emit(&mut links);
        assert_eq!(
            links.contains("func usesDocumentRegions("),
            expected,
            "{padding}"
        );
        assert!(!links.contains("func usesOwnerRegions("));
    }
}

#[test]
fn loaded_insets_follow_style_bindings_without_a_native_chain() {
    let source = include_str!("../../tests/navigation/window_padding.contract")
        .replace(r#" navigationScroll="places""#, "")
        .replace(
            r#"padding-bottom="max(90px, env(safe-area-inset-bottom))""#,
            "",
        )
        .replace("Back to map", "var(--exact-safe-area-inset-top)");
    for (value, local, regions, padding) in [
        ("12px", false, false, false),
        ("env(safe-area-inset-top)", false, false, true),
        ("var(--exact-safe-area-inset-top, 100px)", true, false, true),
        ("var(--exact-layout-margins-inset-top)", true, true, true),
        (
            "var(--exact-container-margins-inset-end, 16px)",
            true,
            true,
            true,
        ),
    ] {
        let plan =
            contract::compile(&source.replace("max(140px, env(safe-area-inset-top))", value))
                .unwrap();
        let readers = exact_apple_session::inset_readers::inset_readers(&plan);
        let fixed = owner_policy(&plan);
        assert!(!fixed.chain && readers.routed && fixed.insets.routed);
        assert_eq!(
            (readers.controller, readers.regions, readers.padding),
            (local, regions, padding),
            "{value}"
        );
        assert_eq!(
            (fixed.enabled, fixed.insets.regions, fixed.insets.padding),
            (local, regions, padding),
            "{value}"
        );
        assert_eq!(readers.scroll_credit, padding);
        assert!(!readers.dynamic_padding);
    }
    let plan = contract::compile(
        r#"component App
  state paid = false
  action toggle
    paid = !paid
  view
    scroll height=120 padding-top=(paid ? "var(--exact-safe-area-inset-top)" : "50px")
      button press=toggle
        text "Toggle"
"#,
    )
    .unwrap();
    let readers = exact_apple_session::inset_readers::inset_readers(&plan);
    assert!(readers.controller && readers.dynamic_padding && !readers.routed);
}

#[test]
fn a_box_beside_the_pages_keeps_the_document_below_the_bar() {
    let source = r#"routes nav:
  home "/" Home
  notfound render=build
component App:
  state news = true
  view:
    main width="100%" height="100%":
      BESIDE
component Banner:
  view:
    text "News" padding=10
component Home:
  view:
    column:
      header:
        text "Home"
      FIRST
"#;
    let inset = r#"padding-top="var(--exact-safe-area-inset-top)""#;
    let padded = format!("text \"First\" {inset}");
    let grouped = r#"list listStyle="inset-grouped":
        section:
          row:
            text "First""#;
    for (beside, below) in [
        ("outlet", false),
        ("head title=\"Library\"\n      outlet", false),
        ("Banner()\n      outlet", true),
        ("if news:\n        Banner()\n      outlet", true),
        ("outlet\n      Banner()", true),
        (
            "row role=\"tablist\":\n        Banner()\n      outlet",
            false,
        ),
        ("text \"News\" position=\"absolute\"\n      outlet", false),
        ("box INSET:\n        Banner()\n      outlet", false),
    ] {
        for first in [&padded, grouped] {
            let text = source.replace("BESIDE", beside).replace("FIRST", first);
            let plan = contract::compile(&text.replace("INSET", inset)).unwrap();
            let loaded = exact_apple_session::inset_readers::inset_readers(&plan);
            assert!(loaded.routed && loaded.controller, "{text}");
            assert_eq!(loaded.below_bar, below, "{text}");
            let hooks = super::super::SwiftHooks {
                owner: owner_policy(&plan),
                viewport: true,
                window_host: true,
                ..Default::default()
            };
            let mut out = String::new();
            hooks.emit(&mut out);
            let whole = "func usesOwnerViewport(_ view: SessionView) -> Bool { true }";
            assert_eq!(out.contains(whole), !below, "{text}");
            assert_eq!(out.contains("{ route != 0 }"), !below, "{text}");
        }
    }
}

#[test]
fn a_routed_account_does_not_export_navigation_or_read_an_ordinary_session() {
    use super::super::SwiftHooks;

    for account_view in [true, false] {
        let hooks = SwiftHooks {
            window_host: true,
            account_view,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let mut code = String::new();
        emit_session_hooks(&mut code, &hooks);
        assert!(sources
            .iter()
            .any(|file| file.ends_with("Navigation.swift")));
        assert_eq!(
            sources
                .iter()
                .any(|file| file.ends_with("WindowHost.swift")),
            !account_view
        );
        assert_eq!(code.contains("ensureWindowHost()"), !account_view);
    }
}

#[test]
fn the_scenes_of_an_account_open_the_windows_that_it_asks_for() {
    use super::super::SwiftHooks;

    for (account_view, account_windows, drains) in [
        (false, false, "ensureWindowHost().drainIntents(self)"),
        (true, false, "drainWindowIntents() {}"),
        (true, true, "AccountScenes.open(askedBy: self)"),
    ] {
        let hooks = SwiftHooks {
            window_host: true,
            account_view,
            account_windows,
            ..Default::default()
        };
        let mut code = String::new();
        emit_session_hooks(&mut code, &hooks);
        let drain = code
            .lines()
            .find(|line| line.contains("func drainWindowIntents()"));
        assert!(drain.is_some_and(|line| line.contains(drains)), "{drain:?}");
    }
}

#[test]
fn an_instant_element_reveal_links_resize_with_or_without_viewport_features() {
    use super::super::SwiftHooks;
    for (action, follows) in [
        (
            r#"scrollIntoView("feed", block="end", behavior="instant")"#,
            true,
        ),
        (r#"scrollBy("feed", 0, 16)"#, false),
    ] {
        let plan = contract::compile(&format!(
            r#"component App:
  action move():
    {action}
  view:
    list id="feed" height=180:
      button "Move" press=move
"#
        ))
        .unwrap();
        for viewport in [false, true] {
            let mut links = String::new();
            SwiftHooks {
                owner: owner_policy(&plan),
                scroll: true,
                viewport,
                ..Default::default()
            }
            .emit(&mut links);
            let base = if viewport {
                "ViewportScroll"
            } else {
                "UIScrollView"
            };
            assert_eq!(
                links.contains(&format!("typealias ResizeScrollBase = {base}")),
                follows
            );
            let class = if follows { "ResizeScroll" } else { base };
            assert!(links.contains(&format!("typealias PlatformScroll = {class}")));
            if follows {
                for phase in [false, true] {
                    for reveal in [false, true] {
                        let mut hooks = SwiftHooks {
                            owner: owner_policy(&plan),
                            scroll: true,
                            viewport,
                            ..Default::default()
                        };
                        hooks.owner.scroll_geometry = true;
                        hooks.owner.scroll_phase = phase;
                        hooks.owner.smooth_end = reveal;
                        links.clear();
                        hooks.emit(&mut links);
                        assert_eq!(
                            links.matches("func endRevealActive(").count(),
                            1,
                            "phase={phase} reveal={reveal}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn shared_labels_need_both_a_name_and_a_layout_transition() {
    for name in ["", r#"sharedElement="label""#] {
        for timing in ["", r#"-exact-layout-transition="300ms ease""#] {
            for (element, images) in [
                (r#"text "Find""#, false),
                (r#"image "assets/photo.png" alt="Photo""#, true),
            ] {
                let plan = contract::compile(&format!(
                    "component Search:\n  view:\n    {element} {name} {timing}\n"
                ))
                .unwrap();
                let mut hooks = super::super::SwiftHooks {
                    uses_transform: crate::selection::uses_box_transforms(&plan),
                    ..Default::default()
                };
                let mut sources = Vec::new();
                attach_effect_hosts(&mut hooks, &plan, false, false, &mut sources);
                assert_eq!(
                    sources.iter().any(|p| p.ends_with("SharedLabels.swift")),
                    !name.is_empty() && !timing.is_empty()
                );
                assert_eq!(
                    sources.iter().any(|p| p.ends_with("SharedPictures.swift")),
                    images && !name.is_empty() && !timing.is_empty()
                );
            }
        }
    }
}

#[test]
fn only_an_accent_that_follows_a_dial_links_the_windows_accent() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app.contract");
    let links = |accent: &str, reloadable| {
        let design = format!("forma t\n\ndials\n  hue: number = 295  in 0..360  step=1  runtime\n\ntheme\n  AccentColor = {accent}\n  page = oklch(0.5 0.1 hue)  scheme=fixed\n");
        std::fs::write(dir.path().join("app.forma"), design).unwrap();
        let source = "component App:\n  view:\n    column background-color=\"page\"\n";
        let plan = contract::compile_path_source(&app, source).unwrap();
        let mut sources = Vec::new();
        attach_effect_hosts(
            &mut Default::default(),
            &plan,
            false,
            reloadable,
            &mut sources,
        );
        sources.iter().any(|p| p.ends_with("WindowAccent.swift"))
    };
    let follows = "light-dark(oklch(0.54 0.15 hue), oklch(0.8 0.15 hue))";
    assert!(links(follows, false));
    assert!(!links("light-dark(#0088ff, #0091ff)", false));
    assert!(links("light-dark(#0088ff, #0091ff)", true));
}

#[cfg(target_os = "macos")]
#[test]
fn edit_reply_waits_for_its_frame_and_belongs_to_its_client() {
    let source = include_str!("../../../development/Listener.swift");
    let location = &source[source.find("  var interactiveLocation:").unwrap()
        ..source.find("  func openInteractive(").unwrap()];
    let method = &source
        [source.find("  func receive()").unwrap()..source.find("  func disconnect()").unwrap()];
    let probe = include_str!("../../tests/EditReply.swift")
        .replace("// receiveEdit", &format!("{location}{method}"));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.swift");
    std::fs::write(&file, probe).unwrap();
    assert!(std::process::Command::new("swift")
        .arg(file)
        .status()
        .unwrap()
        .success());
}

#[test]
fn only_a_restorable_window_with_a_lookup_links_the_interval() {
    use crate::build::{CapturedInputs, LinkSelection};
    let mut plan = contract::compile("component App:\n  resource position = lookup() as shape number\n  view:\n    text position.toString()\n").unwrap();
    let name = plan.resources[0].name.0 as usize;
    for (account_view, restoration_lookup) in [(false, false), (true, true), (false, true)] {
        plan.strings.set(
            name,
            if restoration_lookup {
                "position#restore"
            } else {
                "position"
            },
        );
        let mut hooks = super::super::SwiftHooks {
            account_view,
            ..Default::default()
        };
        hooks.configure_window_hosts(&plan, true, false, false, false, false);
        let selected = restoration_lookup && !account_view;
        let (mut header, mut swift) = (String::new(), String::new());
        CapturedInputs::CLOCK_SHOWN.emit(
            &mut header,
            &mut swift,
            LinkSelection {
                navigation: true,
                native: true,
                restoration_lookup: hooks.restoration_lookup,
                ..Default::default()
            },
        );
        assert_eq!(header.contains("restoration_ticket"), selected);
        assert_eq!(swift.contains("restoration_ticket"), selected);
        let mut sources = Vec::new();
        hooks.attach_window_sources(&mut sources);
        let mut code = String::new();
        emit_session_hooks(&mut code, &hooks);
        assert_eq!(code.contains("RestoringWindowHost()"), selected);
        for name in ["RestorationInterval.swift", "RestoringWindowHost.swift"] {
            assert_eq!(sources.iter().any(|path| path.ends_with(name)), selected);
        }
    }
}

#[test]
fn route_motion_only_links_for_a_stack_with_blocks_or_reload() {
    let app = include_str!("../../tests/navigation/route_motion.contract");
    let plain = include_str!("../../tests/navigation/page_ground.contract");
    use crate::build::{
        core_archive,
        core_product::{Own, Selected},
        prebuilt::{registry, Recipe, ResidentKind},
        session_archive::SessionArchive,
        BuildAction,
    };
    let flag = "exact_route_motion";
    let (_, resident_router) = registry(true, true, &[]).unwrap();
    for (source, blocks) in [(plain, false), (app, true)] {
        let plan = contract::compile(source).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(
            core_archive::plan_cfgs(&own.config).any(|arg| arg.contains(flag)),
            blocks
        );
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        let (_, _, args) = archive.recipe("out", "aarch64-apple-ios", "rust-native", "session");
        assert_eq!(args.iter().any(|arg| arg.contains(flag)), blocks);
        for (resident, dynamic, canvas) in [
            (false, false, false),
            (false, true, false),
            (true, false, false),
            (true, false, true),
            (false, false, true),
        ] {
            let mut hooks = crate::build::swift_link::select_opt_in_hosts(
                &plan,
                std::path::Path::new(""),
                canvas,
                resident,
                dynamic,
                &mut Vec::new(),
                &own,
            )
            .unwrap();
            if canvas {
                assert_eq!(hooks.motion, resident);
            }
            if canvas && !resident {
                let host = crate::build::canvas::Host::Standalone {
                    declares_activities: false,
                    ibex_carrier: false,
                    app_code: false,
                    app_direct: false,
                    app_http: false,
                    app_upload: false,
                    app_download: false,
                    app_secrets: false,
                };
                let config = crate::build::canvas::Configuration::for_host(&plan, host);
                assert!(!config.rust_flags(host, false).contains(flag));
            }
            let router = if resident {
                resident_router
            } else {
                plan.router.is_some()
            };
            hooks.configure_window_hosts(&plan, router || dynamic, false, false, false, dynamic);
            let (mut header, mut swift) = (String::new(), String::new());
            hooks.emit_field_strings(false, &mut header, &mut swift);
            emit_owner_hooks(&mut swift, &hooks);
            let enabled = if resident {
                let kind = if canvas {
                    ResidentKind::Canvas
                } else {
                    ResidentKind::Core
                };
                Recipe::new(kind).rust_flags(false, None).contains(flag)
            } else {
                !canvas && (dynamic || blocks)
            };
            assert_eq!(swift.contains("class RouteAnimator"), enabled);
            assert_eq!(header.contains("exact_snapshot_route_motion"), enabled);
        }
    }
}

#[test]
fn embedded_route_motion_names_both_blocks_and_the_standalone_host() {
    let plan =
        contract::compile(include_str!("../../tests/navigation/route_motion.contract")).unwrap();
    let error = crate::build::native_session::Host::default()
        .navigation()
        .emit(&plan)
        .err()
        .unwrap()
        .to_string();
    for part in [
        "::view-transition-new",
        "::view-transition-old",
        "standalone",
    ] {
        assert!(error.contains(part), "{error}");
    }
}

#[path = "window_record_tests.rs"]
mod records;

#[test]
fn bottom_action_links_a_visible_title_only_with_an_image_and_text() {
    use super::super::SwiftHooks;

    let verb = "\n          text \"Archive\"";
    let action = "button press=archive";
    let hold = r#"button press=archive contextPopover="m""#;
    for (bar, child, text, reloadable, expected) in [
        ("", action, "", false, false),
        ("", action, "", true, true),
        ("", action, verb, false, true),
        (r#" appearance="none""#, action, verb, false, false),
        ("", "view", verb, false, false),
        ("", r#"button popovertarget="m""#, verb, false, false),
        ("", hold, verb, false, false),
    ] {
        let plan = contract::compile(&format!(
            r#"routes nav:
  home "/"
component App:
  state saved = false
  action archive:
    saved = true
  view:
    main navigationBack="back":
      column id="m" popover="auto" role="menu":
        button "Save" role="menuitem" press=archive popovertarget="m" popovertargetaction="hide"
      row role="toolbar" toolbarPlacement="bottom"{bar}:
        {child} aria-label="Archive":
          image "symbol:sf/archivebox" aria-hidden=true{text}
        button "Done"
"#
        ))
        .unwrap();
        let mut sources = Vec::new();
        SwiftHooks::default().select_chrome_extras(true, &plan, reloadable, &mut sources);
        let linked = sources.iter().any(|p| p.ends_with("BottomAction.swift"));
        assert_eq!(
            linked, expected,
            "{bar} {child} {text} reloadable={reloadable}"
        );
    }
}
