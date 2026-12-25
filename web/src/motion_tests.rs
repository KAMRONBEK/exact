use crate::{build_unmeasured, regressions_tests::fixture};
use std::fs;

const EXIT: &str = "-exact-exit-animation";
const LAYOUT: &str = "-exact-layout-transition";

fn compare_pages(name: &str, value: &str) {
    let live = r#"component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        text "First" height=32@exit
      text "Row" height=32@layout"#;
    let literal = "component App:\n  view:\n    text \"Row\" height=32";
    let publish = |body: &str, declared: bool| {
        let source = format!("keyframes leave:\n  to opacity=0\n{body}\n");
        let (_dir, mut request) = fixture(&source);
        request.development = false;
        let page = crate::prepare(&request).unwrap();
        let check = crate::check_source(&request.app.join("app.contract"), &source);
        for findings in [check, page.warnings] {
            if declared && name == LAYOUT {
                assert_eq!(findings.len(), 1, "{findings:?}");
                let note = &findings[0];
                assert_eq!(note.id, "web.motion-ignored");
                assert!(note.message.contains(&format!("1 {LAYOUT}")), "{note:?}");
                assert!(!note.message.contains(EXIT), "{note:?}");
            } else {
                assert!(findings.is_empty(), "{findings:?}");
            }
        }
        page.files
    };
    let plain = publish(literal, false);
    let commented =
        format!("{literal}\n    // {name}={value:?}\n    /- text \"Off\" {name}={value:?}");
    assert!(plain == publish(&commented, false));
    assert!(plain == publish(&format!("{literal} {name}={value:?}"), true));

    let row = |declaration: &str| {
        live.replace("@exit", if name == EXIT { declaration } else { "" })
            .replace("@layout", if name == LAYOUT { declaration } else { "" })
    };
    let bound = format!(r#" {name}=(shown ? "{value}" : "none")"#);
    let unchanged = publish(&row(""), false) == publish(&row(&bound), true);
    assert_eq!(unchanged, name == LAYOUT);
}

#[test]
fn only_interactive_pages_with_a_departing_element_pay_for_exits() {
    compare_pages(EXIT, "leave 2s");
}

#[test]
fn ignored_motion_layout_leaves_static_and_interactive_pages_unchanged() {
    compare_pages(LAYOUT, "2s ease");
}

#[test]
fn ignored_motion_counts_declarations_in_the_checked_sources() {
    let source = r#"use Row from "./row.contract"
type Media = { prefersReducedMotion: bool }
fn motion(media: Media, glide: string) -> string = media.prefersReducedMotion ? "none" : glide
component App:
  resource media = exactViewport() as shape Media
  state shown = true
  derive glide = shown ? "1s ease" : "none"
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        text "First" -exact-layout-transition=motion(media, glide)
      Row(on=shown)
      Row(on=shown)
"#;
    let row = r#"keyframes leave:
  to opacity=0
style Slide:
  -exact-layout-transition="1s ease"
component Row(on: bool):
  view:
    column class=Slide:
      // -exact-exit-animation="leave 1s"
      /- text "Disabled" -exact-layout-transition="2s linear"
      text "-exact-layout-transition=" -exact-exit-animation=(on ? "leave 2s" : "none")
      text "Row" -exact-layout-transition=(on ? "300ms ease" : "none")
"#;
    let (_dir, mut request) = fixture(source);
    request.development = false;
    fs::write(request.app.join("row.contract"), row).unwrap();
    let check = crate::check_source(&request.app.join("app.contract"), source);
    let result = build_unmeasured(&request);
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    for findings in [check, result.findings] {
        assert_eq!(findings.len(), 1, "{findings:?}");
        let note = &findings[0];
        assert_eq!(note.id, "web.motion-ignored");
        assert_eq!(note.severity, exact_diag::Severity::Warning);
        for words in ["3 -exact-layout-transition", "layout changes are immediate"] {
            assert!(note.message.contains(words), "{note:?}");
        }
    }
}

fn refuses_motion(source: &str, name: &str) {
    let (_dir, mut request) = fixture(source);
    request.development = false;
    let check = crate::check_source(&request.app.join("app.contract"), source);
    let result = build_unmeasured(&request);
    assert_eq!(result.exit_code, 1, "{source} {:?}", result.findings);
    assert!(!request.out.exists());
    for findings in [check, result.findings] {
        let error = &findings[0];
        assert_eq!(error.severity, exact_diag::Severity::Error);
        assert!(error.message.contains(name), "{error:?}");
    }
}

fn rejects_invalid_motion(name: &str, bad: &str) {
    let constant = format!(
        r#"keyframes leave:
  to opacity=0
component App:
  view:
    text "Row" {name}="{bad}" + ""
"#
    );
    refuses_motion(&constant, name);
    for value in [
        format!(r#"(shown ? "none" : "{bad}")"#),
        "effect".into(),
        "motion(shown, effect)".into(),
        format!(r#"motion(shown, "{bad}")"#),
    ] {
        let source = format!(
            r#"keyframes leave:
  to opacity=0
fn motion(on: bool, value: string) -> string = on ? value : "none"
component App:
  state shown = true
  state effect = "none"
  action toggle:
    shown = !shown
    effect = "{bad}"
  view:
    column:
      button "Toggle" press=toggle
      if shown:
        text "Row" {name}={value}
"#
        );
        refuses_motion(&source, name);
    }
}

#[test]
fn ignored_motion_rejects_missing_exit_keyframes() {
    refuses_motion(
        r#"component App:
  view:
    text "Row" -exact-exit-animation="absent " + "1s"
"#,
        EXIT,
    );
}

#[test]
fn ignored_motion_rejects_endless_exits() {
    rejects_invalid_motion(EXIT, "leave 1s infinite");
}

#[test]
fn ignored_motion_rejects_invalid_layout_timing() {
    rejects_invalid_motion(LAYOUT, "bogus");
}

fn motion_pages(source: &str) -> [(String, bool); 3] {
    [
        "",
        r#" -exact-exit-animation="leave 1s""#,
        r#" -exact-layout-transition="1s ease""#,
    ]
    .map(|declaration| {
        let (_dir, mut request) = fixture(&source.replace("@motion", declaration));
        request.development = false;
        let mut page = crate::prepare(&request).unwrap();
        let html = String::from_utf8(page.files.remove("index.html").unwrap()).unwrap();
        (html, !declaration.is_empty())
    })
}

#[test]
fn ignored_motion_keeps_the_badge_relative_to_the_declaring_column() {
    let pages = motion_pages(
        r#"keyframes leave:
  to opacity=0
component App:
  view:
    column position="relative":
      box height=80
      column#card height=40@motion:
        text "Badge" position="absolute" top=0 left=0
"#,
    );
    for (page, positioned) in pages {
        let card = page
            .split('<')
            .find(|tag| tag.contains(r#"id="card""#))
            .unwrap();
        assert_eq!(card.contains("position:relative;"), positioned, "{page}");
        assert!(page.contains("position:absolute;"), "{page}");
    }
}

#[test]
fn ignored_motion_keeps_the_custom_button_reset() {
    let pages = motion_pages(
        r##"keyframes leave:
  to background-color="#333"
component App:
  view:
    button "Save"@motion
"##,
    );
    for (page, custom) in pages {
        let button = page
            .split('<')
            .find(|tag| tag.starts_with("button "))
            .unwrap();
        assert_eq!(button.contains("appearance:none;"), custom, "{page}");
        assert_eq!(button.contains("appearance:auto;"), !custom, "{page}");
        for reset in ["background:none;", "border:0;", "padding:0;"] {
            assert_eq!(button.contains(reset), custom, "{page}");
        }
    }
}

const FOLD: &str = r#"keyframes fold:
  to scale="0.5 0" opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column:
      button "Hide" press=hide
      if shown:
        box -exact-exit-animation="fold 200ms linear"
"#;

#[test]
fn web_scale_exit_overrides_a_uniform_class_exit_without_a_warning() {
    let source = format!(
        "keyframes fade:\n  to opacity=0\nstyle Fade:\n  {EXIT}=\"fade 1s\"\n{}",
        FOLD.replace("box ", "box class=Fade ")
    );
    let (_dir, request) = fixture(&source);
    let check = crate::check_source(&request.app.join("app.contract"), &source);
    for findings in [check, crate::prepare(&request).unwrap().warnings] {
        assert!(findings.is_empty(), "{findings:?}");
    }
}

#[test]
fn seeded_unavailable_exit_warns_only_at_the_affected_binding() {
    let parents = [
        "scale=2",
        r#"backgroundMaterial="regular""#,
        r#"mask-image="linear-gradient(#000, transparent)""#,
        r#"filter="blur(4px)""#,
        r#"backdrop-filter="blur(4px)""#,
    ];
    let cases = parents.map(|style| {
        FOLD.replace(
            "        box",
            &format!("        column {style}:\n          if shown:\n            box"),
        )
    });
    let surfaces = [
        r#"video src="/movie.mp4""#,
        r#"canvas surface=world() width=80 height=48 aria-label="World""#,
        r#"iframe src="https://example.com/a" sandbox="" title="Preview""#,
        r#"demo-map width=80 height=48"#,
    ]
    .map(|tag| {
        format!(
            "{}:\n          if shown:\n            {tag}\n",
            FOLD.trim_end()
        )
    });
    for case in cases.into_iter().chain(surfaces) {
        let source = case.replacen(
            "      if shown:",
            &format!("      if shown:\n        box {EXIT}=\"fold 1s\"\n      if shown:"),
            1,
        );
        let (_dir, request) = fixture(&source);
        if source.contains("canvas ") {
            fs::write(request.app.join("app.json"), r#"{"app":{"id":"dev.exact.test","name":"Test"},"worlds":{"world":"exact-game-plant-life"}}"#).unwrap();
        }
        if source.contains("demo-map") {
            fs::write(
                request.app.join("app.json"),
                r#"{"app":{"id":"dev.exact.test","name":"Test"},"modules":["demo-map"]}"#,
            )
            .unwrap();
            fs::create_dir_all(request.app.join("modules/web")).unwrap();
            fs::write(
                request.app.join("modules/web/index.js"),
                "export const abi=1; export const roster={'demo-map':{}};",
            )
            .unwrap();
        }
        let check = crate::check_source(&request.app.join("app.contract"), &source);
        for findings in [check, crate::prepare(&request).unwrap().warnings] {
            assert_eq!(findings.len(), 1, "{findings:?}");
            let note = &findings[0];
            assert_eq!(note.id, "web.motion-ignored");
            assert!(note.message.contains(EXIT));
            let range = note.range.as_ref().unwrap();
            assert!(range.start >= source.rfind(EXIT).unwrap(), "{range:?}");
        }
    }
}

#[test]
fn shared_exits_check_the_callers_and_slot_fills() {
    let source = r#"keyframes fade:
  to opacity=0
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column:
      button "Hide" press=hide
      scroll height=120:
        column:
          if shown:
            Field(label="Banner"):
              input aria-label="Draft"
            Field(label="Second"):
              text "Second"
            Field(label="Third"):
              text "Third"

component Field:
  props:
    label: string
  slot
  view:
    column height=48 -exact-exit-animation="fade 200ms linear both":
      text label
      children
"#;
    let (_dir, request) = fixture(source);
    let path = request.app.join("app.contract");
    let (raw, _) = contract::compile_path_mapped_with_omissions(&path, false).unwrap();
    assert_eq!(raw.component_defs.len(), 1);
    let plan = crate::plan::Plan::new(&raw);
    let site = plan
        .nodes
        .iter()
        .position(|n| {
            crate::mode::style_binding(&plan, &n, exact_kernel_style::StyleId::ExitAnimation)
                .is_some()
        })
        .unwrap();
    assert_eq!(crate::keyframes::check_exit(&plan, site), Ok((true, true)));
    for bad in [
        source.replace("column:", "column filter=\"blur(4px)\":"),
        source.replace("input aria-label=\"Draft\"", "video src=\"/movie.mp4\""),
    ] {
        let findings = crate::check_source(&path, &bad);
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert_eq!(findings[0].id, "web.motion-ignored");
        assert_eq!(findings[0].range.as_ref().unwrap().file, "app.contract");
    }
}

#[test]
fn identical_exits_share_their_keyframes() {
    let source = format!("{FOLD}        text \"Next\" {EXIT}=\"fold 200ms linear\"\n");
    let (_dir, mut request) = fixture(&source);
    request.development = false;
    let page = crate::prepare(&request).unwrap();
    let html = std::str::from_utf8(&page.files["index.html"]).unwrap();
    assert_eq!(html.matches("0.5 0").count(), 1);
}

#[test]
fn seeded_gesture_handlers_need_a_gesture_on_the_same_element() {
    for (event, gesture) in [
        ("dblclick", "tap(taps=2)"),
        ("longpress", "long-press"),
        ("swipeleft", "swipe(left)"),
        ("swiperight", "swipe(right)"),
        ("detentrelease", "detents(translate, 0, 200)"),
    ] {
        let values = match event {
            "detentrelease" => "(target: number, velocity: number)",
            _ => "",
        };
        let source = |attrs: &str| {
            format!(
                r#"component App:
  state count = 0
  action tap:
    count = 0
  action hit{values}:
    count = count + 1
  view:
    column gesture="tap(taps=2)":
      button "Hold" press=tap {attrs}testId="target"
      text `${{count}}`
"#
            )
        };
        let bare = source(&format!("{event}=hit "));
        let (_dir, request) = fixture(&bare);
        let check = crate::check_source(&request.app.join("app.contract"), &bare);
        let built = build_unmeasured(&request);
        assert_eq!(built.exit_code, 1, "{event} {:?}", built.findings);
        assert!(!request.out.exists());
        for findings in [check, built.findings] {
            assert_eq!(findings.len(), 1, "{findings:?}");
            let error = &findings[0];
            assert_eq!(error.id, "web.static-required");
            assert!(error.message.contains(&format!("`{event}`")), "{error:?}");
            let range = error.range.as_ref().unwrap();
            assert!(bare[range.start..range.end].contains(event), "{error:?}");
            assert!(error.fixes[0].title.contains(gesture), "{error:?}");
        }
        let fixed = source(&format!("gesture=\"{gesture}\" {event}=hit "));
        let findings = crate::check_source(&request.app.join("app.contract"), &fixed);
        assert!(findings.is_empty(), "{event} {findings:?}");
    }
}

#[test]
fn a_gesture_handler_in_an_arm_the_web_never_shows_is_accepted() {
    let source = |held: &str, shown: &str| {
        format!(
            r#"type Window = {{ arrangementAvailable: bool }}
component App:
  resource window = exactViewport() as shape Window
  state count = 0
  action hit:
    count = count + 1
  view:
    column:
      if window.arrangementAvailable:
        button "Arrange" {held}=hit
      else:
        button "Count" {shown}=hit
      text `${{count}}`
"#
        )
    };
    let (_dir, request) = fixture(&source(r#"gesture="long-press" longpress"#, "press"));
    let entry = request.app.join("app.contract");
    let shown = crate::check_source(&entry, &source("press", "longpress"));
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].message.contains("`longpress`"), "{shown:?}");
    let hidden = crate::check_source(&entry, &source("longpress", "press"));
    assert!(hidden.is_empty(), "{hidden:?}");
    let page = crate::prepare(&request).unwrap();
    assert!(!page.files.keys().any(|file| file.starts_with("motion.")));
}

#[test]
fn seeded_transform_geometry_needs_a_drag_handle() {
    let source = |attrs: &str| {
        format!(
            r#"component App:
  state width = 0
  state x = 0
  action measure(bw: number, bh: number, pw: number, ph: number):
    width = bw
  action place(px: number, py: number, scale: number, vx: number, vy: number, vscale: number):
    x = px
  view:
    column width=200 height=200 overflow="hidden":
      column id="photo" width="100%" height="100%" box-sizing="border-box" translate=`${{x}}px 0px`:
        column {attrs}transformgeometry=measure transformrelease=place width="100%" height="100%":
          text `${{width}}`
"#
        )
    };
    let findings = |attrs: &str| {
        let source = source(attrs);
        let (_dir, request) = fixture(&source);
        crate::check_source(&request.app.join("app.contract"), &source)
    };
    // The gesture sends the release, but nothing measures the box.
    for attrs in ["", "gesture=\"photo-transform()\" "] {
        let findings = findings(attrs);
        assert_eq!(findings.len(), 1, "{findings:?}");
        let error = &findings[0];
        assert!(error.message.contains("`transformgeometry`"), "{error:?}");
        assert!(
            error.fixes[0].title.contains("transformDragFor"),
            "{error:?}"
        );
    }
    let both = findings(r#"transformDragFor="photo" gesture="photo-transform()" "#);
    assert_eq!(both.len(), 1, "{both:?}");
    assert!(both[0].message.contains("transformrelease"), "{both:?}");
    let handle = findings("transformDragFor=\"photo\" ");
    assert!(handle.is_empty(), "{handle:?}");
}

#[test]
fn seeded_gesture_key_is_distinct_from_an_ordinary_data_value() {
    let source = r#"component App:
  state count = 0
  action hit:
    count = count + 1
  view:
    column:
      button "Count" data-title="exact-gesture" press=hit
      text count.toString()
"#;
    let (_dir, request) = fixture(source);
    fs::write(
        request.app.join("app.json"),
        r#"{"name":"Test","app":{"id":"dev.exact.test","name":"Test"},"data":["title"]}"#,
    )
    .unwrap();
    let entry = request.app.join("app.contract");
    let missing = source.replace("press=hit", "longpress=hit dblclick=hit");
    let errors = crate::check_source(&entry, &missing);
    assert_eq!(errors.len(), 2, "{errors:?}");
    for event in ["longpress", "dblclick"] {
        assert!(
            errors.iter().any(|e| e.message.contains(event)),
            "{errors:?}"
        );
    }
    let fixed = missing.replace(
        "longpress=hit",
        r#"gesture=(count > 0 ? "long-press; tap(taps=2)" : "tap(taps=2); long-press") longpress=hit"#,
    );
    let errors = crate::check_source(&entry, &fixed);
    assert!(errors.is_empty(), "{errors:?}");
    let page = crate::prepare(&request).unwrap();
    assert!(!page.files.keys().any(|file| file.starts_with("motion.")));
}

#[test]
fn a_dialog_or_popover_plays_its_exit_in_place_without_a_warning() {
    let head = "keyframes fade:\n  to opacity=0\ncomponent App:\n  state plays = true\n  action still:\n    plays = false\n  view:\n    column scale=2:\n      button \"Still\" press=still\n";
    let exits = format!(r#"{EXIT}=(plays ? "fade 100ms, fade 200ms 50ms" : "none")"#);
    let place = "      if plays:\n        column:\n          ";
    for (element, rule) in [
        (
            r#"dialog id="panel" aria-label="Panel""#,
            "[data-exact-closing=play]::backdrop{animation:exact-dim 0.25s both!important}",
        ),
        (
            r#"box id="tip" popover="auto""#,
            "[data-exact-closing=play]:not(:popover-open){",
        ),
    ] {
        let source = format!("{head}{place}{element} {exits}:\n            text \"Shown\"\n");
        let (_dir, request) = fixture(&source);
        let checked = crate::check_source(&request.app.join("app.contract"), &source);
        assert!(checked.is_empty(), "{checked:?}");
        let [(static_page, _), ..] = motion_pages(&source);
        for part in [rule, "@keyframes fade{", "data-exact-exit", "beforetoggle"] {
            let popover_only = part == "beforetoggle" && element.starts_with("dialog");
            assert_eq!(
                static_page.contains(part),
                !popover_only,
                "{element}: {part}"
            );
        }
        // The same element without the exit pays for none of it.
        let (plain, _) = &motion_pages(&source.replace(&exits, ""))[0];
        assert!(
            !plain.contains("exact-exit") && !plain.contains("exact-closing"),
            "{plain}"
        );
    }
}

#[test]
fn only_the_route_that_shows_a_dialog_pays_for_its_exit() {
    let source = format!(
        r#"routes nav:
  home "/" render=build
  about "/about" render=build
keyframes fade:
  to opacity=0
component App:
  view:
    column:
      if top(nav).name == "about":
        dialog id="panel" aria-label="Panel" {EXIT}="fade 200ms":
          text "Shown"
      else:
        text "Home"
"#
    );
    let (_dir, mut request) = fixture(&source);
    request.development = false;
    let page = crate::prepare(&request).unwrap();
    for (file, pays) in [("index.html", false), ("about/index.html", true)] {
        let html = std::str::from_utf8(&page.files[file]).unwrap();
        for part in ["<script", "@keyframes fade", "data-exact-exit"] {
            assert_eq!(html.contains(part), pays, "{file}: {part}");
        }
    }
}
