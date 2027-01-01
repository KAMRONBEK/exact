use super::{finding, finding_sites, run};

#[path = "android/heard.rs"]
mod heard;
#[path = "android/keys.rs"]
mod keys;

#[test]
fn android_check_locates_rotation_outside_the_canvas_presenter() {
    let source = br#"component App:
  state on = false
  state angle = "45deg"
  state distance = 1
  view:
    column:
      text "Turn" rotate="45deg"
      text "Reverse" rotate="0 0 -1 30deg"
      text "Turn" rotate=(on ? "180deg" : "0deg")
      text "Tilt" rotate=(on ? "x 30deg" : "0deg")
      input aria-label="Name" rotate=(on ? "45deg" : "none")
      text "Unbounded" rotate=angle
      text "Tilt" rotate="x 30deg"
      input aria-label="Title" rotate="45deg"
      column rotate=(on ? "90deg" : "none"):
        text "Child"
      text "Photo" rotate=(distance * 5)
      column rotate=(distance * 5):
        text "Child"
      column rotate="90deg":
        input aria-label="Inside"
      row rotate="90deg":
        text "Details"
        button "Turn" rotate="-90deg"
        progress
      row rotate="90deg":
        input type="checkbox" aria-label="Kept"
      text rotate="90deg":
        strong "Bold"
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    for key in ["style.rotate", "style.rotate_axis"] {
        assert!(finding(&out, key).is_none(), "{:?}", out.findings);
    }
    assert_eq!(
        finding_sites(&out, "value.style.rotate"),
        [10, 11, 12, 13, 14, 20, 26, 28].map(|line| ("app.contract", line))
    );
    let hint = finding(&out, "value.style.rotate")
        .unwrap()
        .expected
        .as_deref()
        .unwrap();
    assert!(
        hint.contains("z axis")
            && hint.contains("text field")
            && hint.contains("styled parts")
            && hint.contains("choose")
            && hint.contains("degrees"),
        "{hint}"
    );
}

/// The canvas keeps the pivot still with a translation, which a turn, a slide or a gesture also needs.
#[test]
fn android_scales_from_a_pivot_that_nothing_else_moves() {
    let source = br#"keyframes grow:
  from scale="0.4 1"
  to scale="1 1"
keyframes turn:
  from rotate="0deg"
  to rotate="90deg"
component App:
  state on = false
  view:
    column:
      column transform-origin="top left" scale=(on ? "0.5 0.25" : "1 1") transition="scale 200ms":
        input aria-label="Name"
      column transform-origin="100% 8px" animation=(on ? "grow 1s" : "grow 2s") -exact-exit-animation=(on ? "grow 2s" : "grow 1s")
      column transform-origin="top left" animation=(on ? "grow 1s" : "turn 1s")
      column transform-origin="top left" rotate="45deg"
      column transform-origin="top left" translate="4px 0px" scale=2
      column transform-origin="top left" gesture="pan" scale=2
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert!(finding(&out, "style.transform_origin").is_none());
    assert!(finding(&out, "host.android.animation").is_none());
    for (key, lines) in [
        ("value.style.transform_origin", vec![15, 16, 17]),
        ("host.android.animation.transform-origin", vec![14]),
    ] {
        let sites: Vec<_> = lines
            .into_iter()
            .map(|line| ("app.contract", line))
            .collect();
        assert_eq!(finding_sites(&out, key), sites, "{key}: {:?}", out.findings);
    }
}

#[test]
fn android_checks_only_selected_module_manifests() {
    let mut files: [(&str, &[u8]); 5] = [
        (
            "app.json",
            br#"{"app":{"id":"example.recorder","name":"Recorder"},"packages":["local/recorder"]}"#,
        ),
        (
            "app.contract",
            br#"use start from "local/recorder"
component App:
  mutation started as shape string
  action record:
    send started = start()
  view:
    button "Record" press=record
"#,
        ),
        (
            "modules/recorder/module.contract",
            b"module:\n  present start() -> string\n",
        ),
        (
            "modules/recorder/android/Recorder.kt",
            b"package exact.local.recorder\n",
        ),
        (
            "modules/recorder/android/AndroidManifest.xml",
            br#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
            <application><service android:name="example.RecorderService"/></application>
        </manifest>"#,
        ),
    ];
    for command in [
        "exact check android",
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &files);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        let message = &out.findings[0].message;
        for detail in [
            "local/recorder -> AndroidManifest.xml",
            "the service example.RecorderService in the module's package",
            "LLP 1172.008.003 D2–D3",
        ] {
            assert!(message.contains(detail), "{command}: {message}");
        }
    }
    let mut unused = files;
    unused[1].1 = b"component App:\n  view:\n    text \"Ready\"\n";
    let (out, _) = run("exact check android --strict", &unused);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);

    // A source check must also work on a machine without the packaging tools.
    files[4].1 = b"<manifest><application/></manifest>";
    let app = super::Scratch::new(&files);
    let check = std::process::Command::new(env!("CARGO_BIN_EXE_exact"))
        .current_dir(&app.0)
        .env("PATH", &app.0)
        .args(["check", "android", "--strict"])
        .output()
        .unwrap();
    assert!(check.status.success(), "{check:?}");
}

#[test]
fn android_check_admits_dialog_detents_and_refuses_non_dialog_targets() {
    let valid = br#"component App:
  state compact = false
  view:
    column:
      dialog id="sheet" aria-label="Sheet" closedby="any" navigationDetent=(compact ? "240" : "medium large") navigationGrabber=(compact ? "visible" : "auto"):
        text "Sheet"
"#;
    let (ok, _) = run(
        "exact check android app.contract",
        &[("app.contract", valid)],
    );
    assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
    assert!(ok.findings.is_empty(), "{:?}", ok.findings);

    let non_dialog = br#"component App:
  view:
    column navigationDetent="medium large" navigationGrabber="hidden":
      text "Not a dialog"
"#;
    let (bad, _) = run(
        "exact check android app.contract",
        &[("app.contract", non_dialog)],
    );
    assert_ne!(bad.exit_code, 0, "{:?}", bad.findings);
    for key in ["prop.navigationDetent", "prop.navigationGrabber"] {
        assert!(
            finding(&bad, key).is_some(),
            "missing {key}: {:?}",
            bad.findings
        );
    }
}

const ROUTED: &str = r#"routes nav:
  home "/" render=build:
    sheet "/sheet" modal render=build
  notfound render=build
component App:
  view:
    main navigationKey=`${top(nav).id}`:
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          text e.name
"#;

pub(super) fn run_app(command: &str, source: &str) -> exact_op::Envelope {
    run(
        command,
        &[
            ("app.contract", source.as_bytes()),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.test","name":"Test"}}"#,
            ),
        ],
    )
    .0
}

#[test]
fn android_accepts_sliders_and_a_label_around_one() {
    let source = r#"component App:
  state level = 3
  action update(value: number):
    level = value
  view:
    column:
      text `Level ${level}`
      input type="range" min=0 max=10 step=1 value=level input=update aria-label="Level"
      label:
        text "Other level"
        input type="range" bind=level
"#;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
        "exact check ios",
        "exact check web",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn android_locates_radio_inputs_and_accepts_the_choices_it_can_show() {
    let source = r#"component App:
  state size = "s"
  state many = false
  action pick(value: string):
    size = value
  view:
    column:
      text size
      input type="radio" value="s" checked=(size == "s") change=pick aria-label="Small"
      if many:
        input type="radio" value="l" change=pick aria-label="Large"
"#;
    let (shown, _) = source.split_once("      input").unwrap();
    let choices = r#"      select value=size change=pick aria-label="Size":
        option "Small" value="s"
      row role="radiogroup" aria-label="Size":
        button "Small" role="radio" aria-checked=(size == "s") press=pick("s")
      input type="checkbox" checked=many aria-label="Many"
"#;
    let key = "host.android.unpresented-control.radio";
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, key),
            [("app.contract", 9), ("app.contract", 11)]
        );
        let issue = finding(&out, key).unwrap();
        assert!(issue.expected.as_deref().unwrap().contains("select"));
        let fixed = run_app(command, &(shown.to_owned() + choices));
        assert_eq!(fixed.exit_code, 0, "{command}: {:?}", fixed.findings);
    }
}

#[test]
fn android_locates_each_input_type_it_cannot_draw() {
    let types = ["color", "month", "week"];
    let app = |types: &[&str]| {
        let mut app = String::from(
            "component App:\n  state v = \"\"\n  action edit(text: string):\n    v = text\n  view:\n    column:\n",
        );
        for ty in types {
            app += &format!("      input type=\"{ty}\" value=v change=edit aria-label=\"Value\"\n");
        }
        app
    };
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, &app(&types));
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        for (i, ty) in types.iter().enumerate() {
            let key = format!("host.android.unpresented-control.{ty}");
            assert_eq!(finding_sites(&out, &key), [("app.contract", 7 + i)]);
        }
        let drawn = run_app(
            command,
            &app(&["date", "time", "datetime-local", "text", "number"]),
        );
        assert_eq!(drawn.exit_code, 0, "{command}: {:?}", drawn.findings);
    }
}

#[test]
fn android_locates_each_date_step_its_calendar_cannot_keep() {
    let source = r#"component App:
  state gap = "1"
  action widen:
    gap = "7"
  view:
    column:
      input type="date" min="2026-12-07" step="7" aria-label="Week starting"
      input type="date" step=gap aria-label="Day"
      input type="date" min="2026-12-07" aria-label="Any day"
      input type="time" min="09:00" step="900" aria-label="Time"
      button "Widen" press=widen
"#;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 1, "{command}: {:?}", out.findings);
        assert_eq!(
            finding_sites(&out, "host.android.date-step"),
            [("app.contract", 7), ("app.contract", 8)]
        );
    }
}

#[test]
fn android_takes_both_refresh_attributes() {
    let source = r#"component App:
  state loading = false
  action reload:
    loading = true
  view:
    column:
      list refresh=reload refreshing=loading height=200:
        text "Deck 1"
      scroll refreshing=true height=200:
        text "Deck 2"
"#;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn route_detent_refusal_gives_a_working_android_repair() {
    let attr = r#"navigationDetent="medium large" "#;
    let source = ROUTED.replace("column ", &format!("column {attr}"));
    let key = "prop.navigationDetent";
    let bad = run_app("exact check android", &source);
    assert_eq!(bad.exit_code, 1);
    assert_eq!(finding_sites(&bad, key), [("app.contract", 9)]);
    let issue = finding(&bad, key).unwrap();
    let hint = issue.expected.as_deref().unwrap();
    assert!(
        hint.contains("Remove `navigationDetent`") && hint.contains("`detents="),
        "{hint}"
    );
    assert!(!issue.message.contains("`detents`"), "{}", issue.message);

    let fixed = source.replace(attr, "");
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let ok = run_app(command, &fixed);
        assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
        assert!(ok.findings.is_empty(), "{:?}", ok.findings);
    }
    let ios = run_app("exact check ios", &source);
    assert!(finding(&ios, key)
        .unwrap()
        .message
        .contains("declare the heights of a sheet route"));
    assert!(run_app("exact check web", &source).findings.is_empty());
}

#[test]
fn a_routed_page_limits_the_heights_of_its_sheet() {
    let app = r#"routes nav:
  reader "/":
    lookup "/lookup" modal detents="120 medium large" undimmed="120"
component App:
  state editing = false
  action lookupWord:
    nav = push(nav, "/lookup")
  action edit:
    editing = !editing
  view:
    main navigationKey=`${top(nav).id}` width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "reader":
          column navigationKey=`${e.id}` position="absolute" inset=0:
            button "Look up" press=lookupWord
        else:
          column navigationKey=`${e.id}` navigationPresentation="modal" position="absolute" inset=0 navigationDetent=(editing ? "medium large" : "120 medium large"):
            button "Edit note" press=edit
            text "Definition"
"#;
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let ok = run_app(command, app);
        assert_eq!(ok.exit_code, 0, "{command}: {:?}", ok.findings);
    }
    let wrong = app.replace(r#"? "medium large""#, r#"? "300 large""#);
    let bad = run_app("exact check android", &wrong);
    let key = "value.prop.navigationDetent-stops";
    let hint = finding(&bad, key).unwrap().expected.as_deref().unwrap();
    assert!(
        hint.contains("stops of the route's `detents` line"),
        "{hint}"
    );
    for host in ["macos", "linux"] {
        let refused = run_app(&format!("exact check {host}"), app);
        assert!(
            finding(&refused, "prop.navigationDetent").is_some(),
            "{host}"
        );
    }
}

#[test]
fn route_detents_are_clean_on_every_host() {
    let source = ROUTED.replace("modal", r#"modal detents="medium large""#);
    let shared = source.replace("modal", r#"modal android.detents="50%,large""#);
    for source in [&source, &shared] {
        for command in [
            "exact check android",
            "exact build android --profile app-drop --plan --strict",
            "exact check ios",
            "exact check web",
        ] {
            let run = run_app(command, source);
            assert_eq!(run.exit_code, 0, "{command}: {:?}", run.findings);
            assert!(run.findings.is_empty(), "{command}: {:?}", run.findings);
        }
    }
}

#[test]
fn check_and_build_locate_unplayed_transitions() {
    let source = r##"component App:
  state on = false
  action flip:
    on = !on
  action fit(cw: number, ch: number, w: number, h: number):
    on = false
  action place(x: number, y: number, s: number, vx: number, vy: number, vs: number):
    on = false
  view:
    column:
      button "Flip" press=flip
      view gesture="pan" translate=(on ? "240px 0px" : "0px 0px") transition="translate 3000ms linear"
      view gesture="pan" opacity=(on ? 0.1 : 1) transition="opacity 3000ms linear"
      view scale=1.25 transition="scale 150ms ease"
      view gesture="pan" transition="scale 150ms ease, opacity 1s linear"
      view gesture="pan" rotate=(on ? "180deg" : "0deg") transition="rotate 200ms ease"
      view transform-origin="top left" scale=(on ? 1.2 : 1) transition="translate 300ms"
      view transform-origin="left top" scale=1.25 transition="scale 200ms, translate 300ms"
      view:
        view id="photo" transition="translate 1s, scale 1s, rotate 1s, opacity 1s":
          view transformDragFor="photo" transformgeometry=fit transformrelease=place
      view:
        view id="shifted" translate=(on ? "50% 0px" : "0px 0px") transition="translate 1s":
          view transformDragFor="shifted" transformgeometry=fit transformrelease=place
"##;
    let files = [("app.contract", source.as_bytes())];
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let (out, _) = run(command, &files);
        assert_eq!(out.exit_code, 1, "{command}");
        let check = |key, lines: &[usize], attr, fix: &str| {
            let sites = finding_sites(&out, key);
            assert_eq!(
                sites.iter().map(|s| s.1).collect::<Vec<_>>(),
                lines,
                "{key}"
            );
            let issue = finding(&out, key).unwrap();
            let range = issue.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], attr);
            assert!(issue.expected.as_deref().unwrap().contains(fix));
        };
        check(
            "host.android.transition.translate",
            &[17, 18, 23],
            "transition",
            "in px, not as a percentage",
        );
        check(
            "host.android.transition.opacity",
            &[13, 15, 20],
            "transition",
            "opacity",
        );
        check(
            "host.android.transition.rotate",
            &[20],
            "transition",
            "rotate",
        );
    }
    let (ios, _) = run("exact check ios", &files);
    assert_eq!(ios.exit_code, 0, "{:?}", ios.findings);
}

#[test]
fn an_easing_that_android_lacks_is_named_for_scale() {
    let source = r#"component App:
  state on = false
  view:
    column:
      view scale=(on ? 2 : 1) transition="scale 1s steps(2)"
      view gesture="pan" scale=(on ? 2 : 1) transition="scale 1s steps(2)"
      view gesture="pan" scale=(on ? 2 : 1) transition="translate 1s linear, scale 1s steps(2)"
      view gesture="pan" scale=(on ? 2 : 1) transition="translate 1s linear, scale 1s linear"
"#;
    let (out, _) = run(
        "exact check android",
        &[("app.contract", source.as_bytes())],
    );
    assert_eq!(out.exit_code, 1);
    let key = "host.android.transition.scale";
    let lines: Vec<_> = finding_sites(&out, key).iter().map(|s| s.1).collect();
    assert_eq!(lines, [5, 6, 7]);
    let fix = finding(&out, key).unwrap().expected.as_deref().unwrap();
    assert!(fix.contains("a keyword such as `linear`"), "{fix}");
}

#[test]
fn a_visibility_in_a_transition_is_named() {
    let source = r#"component App:
  state on = false
  view:
    column:
      view transition="visibility 0s 600ms"
      view translate=(on ? "9px" : "0px") transition=(on ? "translate 1s" : "translate 1s, visibility 0s 1s")
"#;
    let (out, _) = run(
        "exact check android",
        &[("app.contract", source.as_bytes())],
    );
    assert_eq!(out.exit_code, 1);
    let sites = finding_sites(&out, "host.android.transition.visibility");
    assert_eq!(sites.iter().map(|s| s.1).collect::<Vec<_>>(), [5, 6]);
}

#[test]
fn immediate_changes_and_played_timings_pass() {
    let source = br##"component App:
  state on = false
  view:
    column:
      view translate=(on ? "240px 0px" : "0px 0px") opacity=(on ? 0.1 : 1)
      view translate=(on ? "50% 0px" : "0px 0px") opacity=(on ? 0.1 : 1) transition="opacity 1s, translate -exact-spring()"
      view scale=1.25 transition="scale 150ms ease" -exact-layout-transition="200ms linear"
      view transition="opacity 1s, opacity 0s, translate 0s"
      view gesture="pan" translate=(on ? "9px 0px" : "0px 0px") scale=(on ? 2 : 1) rotate=(on ? "9deg" : "0deg") transition="translate 1s, scale 1s, rotate 1s, opacity 0s"
      view gesture="pan" translate=(on ? "50% 3px" : "0px 0px") transition="translate 1s linear"
      view scale=(on ? 2 : 1) transition="scale 1s linear"
      view gesture="pan" scale=(on ? 2 : 1) transition="scale 1s linear"
      text "Turn" rotate=(on ? "180deg" : "0deg") transition="rotate 200ms ease"
      text "Spin" rotate=(on ? "360deg" : "0deg") scale=(on ? 1.2 : 1) transition="scale 1s, rotate -exact-spring()"
      view transition="none" border-style=(on ? "solid" : "none") border-color="#ffffff"
      view border-width=3 border-style="dashed" border-color="#ffffff"
      view border-top-style=(on ? "dotted" : "solid") border-top-color="#ffffff"
"##;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn android_and_preview_admit_open_url_without_a_reply() {
    let check = |host: &str, args: &str, manifest: &[u8]| {
        let source = format!(
            "component App:\n  action go:\n    openURL(\"https://example.org\")\n    openURL({args})\n  view:\n    button id=\"status\" press=go:\n      text \"Settings\"\n"
        );
        run(
            &format!("exact check {host}"),
            &[("app.contract", source.as_bytes()), ("app.json", manifest)],
        )
        .0
    };
    let app = br#"{"app":{"id":"org.exact.settings","name":"Settings"}}"#;
    for host in ["android", "--strict"] {
        let open = check(host, "\"app-settings:\"", app);
        assert_eq!(open.verdict, super::Verdict::Pass, "{:?}", open.findings);
        let reply = check(host, "\"https://example.com\", \"status\"", app);
        let key = "command.openURL.reply";
        assert_eq!(finding_sites(&reply, key), [("app.contract", 4)]);
        assert!(
            finding(&reply, key)
                .and_then(|d| d.expected.as_deref())
                .is_some_and(|hint| hint.contains("Call openURL(url)")),
            "{:?}",
            reply.findings
        );
    }
    let world = check(
        "android",
        "\"app-settings:\"",
        br#"{"app":{"id":"org.exact.game","name":"Game"},"worlds":{"world":"game"}}"#,
    );
    assert!(
        finding(&world, "command.openURL").is_some(),
        "{:?}",
        world.findings
    );
    // The build looks the package up before it compiles anything.
    let missing = "\"game\" was not found in app Cargo.toml";
    assert!(world.findings.iter().any(|f| f.message.contains(missing)));
}

#[test]
fn native_hosts_read_and_move_a_scroller() {
    let (page, element) = ("scrollBy(0, 200)", "scrollBy(\"feed\", 0, 200)");
    let read =
        r#"top = (match scrollMetrics("feed") { case some(m) => m.scrollTop, case none => 0 })"#;
    for (first, second) in [(page, element), (element, page)] {
        let source = format!(
            "component App:\n  state top = 0\n  action go:\n    {first}\n    {second}\n    {read}\n  view:\n    scroll id=\"feed\" height=200:\n      button \"Go\" press=go\n      text `${{top}}`\n"
        );
        for host in ["ios", "macos", "android", "linux", "windows"] {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
    }
}

#[test]
fn android_accepts_an_http_import_through_a_package() {
    let source = br#"component App:
  mutation saved as shape string
  action persist:
    send saved = save()
  view:
    button "Save" press=persist
"#;
    let files: super::Files = &[
        ("app.contract", source),
        (
            "app.ts",
            br#"import { fetch } from "save";
export const grants = "net.fetch https://api.example.test";
export function save() { return fetch("https://api.example.test", "POST"); }"#,
        ),
        (
            "node_modules/save/package.json",
            br#"{"name":"save","exports":"./index.ts"}"#,
        ),
        (
            "node_modules/save/index.ts",
            br#"export { fetch } from "exact:http";"#,
        ),
    ];
    let (out, _) = run("exact check android", files);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn check_accepts_a_list_that_opens_at_its_end_with_and_without_a_collection() {
    let source =
        include_bytes!("../../../android/hybrid/tests/fixtures/list-placement/app.contract");
    let (checked, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(checked.exit_code, 0, "{:?}", checked.findings);
    let origin = include_str!("../../../contract/corpus/origin-collection.contract")
        .replace("virtualized=true", "virtualized=true scroll-start=\"end\"");
    let (kept, _) = run(
        "exact check android",
        &[
            ("app.contract", origin.as_bytes()),
            (
                "app.json",
                br#"{"app":{"id":"com.example.notes","name":"Notes"}}"#,
            ),
        ],
    );
    assert_eq!(kept.exit_code, 0, "{:?}", kept.findings);
}

#[test]
fn show_modal_needs_a_dialog_even_beside_a_valid_panel_opener() {
    for role in ["", r#" role="dialog""#] {
        let app = format!(
            r#"component App
  action open
    showModal("m")
  view
    column
      button "Open" press=open
      button "Panel" popovertarget="m"
      column id="m" popover="auto"{role} aria-label="Choices"
        text "Item"
"#
        );
        for host in ["android", "ios", "macos"] {
            let (out, _) = run(
                &format!("exact check {host}"),
                &[("app.contract", app.as_bytes())],
            );
            let key = "command.showModal.target";
            assert_eq!(
                finding_sites(&out, key),
                [("app.contract", 8)],
                "{host} {role}: {:?}",
                out.findings
            );
            assert!(finding(&out, key)
                .unwrap()
                .expected
                .as_deref()
                .unwrap()
                .contains("dialog"));
        }
    }
}

#[test]
fn inactive_dialog_cannot_mask_an_ordinary_popover() {
    let source = br#"component App:
  action go:
    showModal("m")
  state show = false
  view:
    main:
      button "Go" press=go
      if show:
        dialog id="m" aria-label="Dialog":
          text "Dialog"
      else:
        column id="m" popover="auto":
          text "X"
"#;
    for host in ["android", "macos", "ios"] {
        let (out, _) = run(&format!("exact check {host}"), &[("app.contract", source)]);
        assert_eq!(
            finding_sites(&out, "command.showModal.target"),
            [("app.contract", 12)],
            "{host}"
        );
    }
}

#[test]
fn android_paint_diagnostics_point_to_the_literal_and_leave_open_values_to_the_reader() {
    for (property, fix, expected) in [
        ("border-width", "0.5px", "border-width=0.5"),
        ("z-index", "1", "integer"),
    ] {
        let source = |value: &str| {
            format!("component App:\n  state n = 1\n  view:\n    view {property}={value}\n")
        };
        for value in [r#""0.5""#, r#"(n == 1 ? "0.5" : "0")"#] {
            let source = source(value);
            let out = run_app("exact check android", &source);
            let issue = finding(&out, "[lower-attr-value]").unwrap();
            let range = issue.range.as_ref().unwrap();
            assert_eq!(&source[range.start..range.end], r#""0.5""#);
            assert!(issue.message.contains(expected), "{}", issue.message);
            let repaired = source.replace("0.5", fix);
            let ok = run_app("exact check android", &repaired);
            assert_eq!(ok.exit_code, 0, "{:?}", ok.findings);
        }
        let open = if property == "z-index" {
            "`${n}`"
        } else {
            "`0.${n}`"
        };
        let open = run_app("exact check android", &source(open));
        assert_eq!(open.exit_code, 0, "{:?}", open.findings);
    }
}

#[test]
fn android_check_and_build_admit_field_caret_colours() {
    let source = r##"component App:
  view:
    column caret-color="light-dark(#123456, #abcdef)":
      input aria-label="Name"
      textarea aria-label="Body" caret-color="transparent"
      input aria-label="City" caret-color="-exact-platform-color(ios systemMintColor, #123456)"
"##;
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn android_checks_the_initial_colour_field_of_a_record() {
    let source = r#"type Palette = { ink: string, title: string }
component App:
  state palette = Palette(ink="bad-ink", title="Not a colour")
  view:
    input aria-label=palette.title caret-color=palette.ink
"#;
    let out = run_app("exact check android", source);
    assert_eq!(
        finding_sites(&out, "host.android.initial-colour"),
        [("app.contract", 5)]
    );
    let fixed = source.replace("bad-ink", "#123456");
    assert_eq!(run_app("exact check android", &fixed).exit_code, 0);
}

#[test]
fn android_checks_system_colours_in_caret_color_and_reads_open_values() {
    let app = |theme: &str, caret: &str| {
        format!(
            r##"{theme}component App:
  state ink = "#abc"
  action set(next: string):
    ink = next
  view:
    column accent-color="#a92d21":
      input aria-label="Name" value=ink change=set caret-color={caret}
"##
        )
    };
    let role = "theme:\n  brand = \"AccentColor\"\n\n";
    let fixed = "theme:\n  AccentColor = \"#a92d21\"\n\n";
    let kept = r#"  let colour = next == "auto" ? "auto" : "AccentColor"
    ink = colour"#;
    let choose = "fn choose(s: string, other: string) -> string = s == \"\" ? other : s\n\n";
    let press = "      button press=set(\"AccentColor\"):\n        text \"Tint\"\n";
    let canvas = "theme:\n  CanvasText = \"#a92d21\"\n\n";
    let alias = "theme:\n  brand = \"AccentColor\"\n  AccentColor = \"#a92d21\"\n\n";
    let settled =
        app(fixed, "tint").replace("  action", "  derive tint = \"accentcolor\"\n  action");
    // Product themes still require fixed tokens, even on a field with a role-aware caret.
    let contextual = run_app("exact check android", &app(role, r#""brand""#));
    assert!(finding(&contextual, "theme.contextual").is_some());
    let admitted = [
        settled,
        app(choose, r#"(choose(ink, "AccentColor"))"#),
        app(canvas, "ink").replace("#abc", "canvastext"),
        app("", "ink").replace("      input", &format!("{press}      input")),
        app("", r#""AccentColor""#),
        app("", r#"(ink == "" ? "auto" : "CanvasText")"#),
        app("", r#"(ink == "" ? "AccentColor" : ink)"#),
        app("", r#"(ink == "" ? none : "AccentColor")"#),
        app("", "ink").replace("\"#abc\"", "\"AccentColor\""),
        app("", "ink").replace("= next", r#"= next == "auto" ? "auto" : "AccentColor""#),
        app("", "ink").replace("  ink = next", kept),
        app(fixed, "ink").replace("#abc", "accentcolor"),
        app("", "ink"),
        app(fixed, r#""AccentColor""#),
        app(alias, "ink").replace("#abc", "brand"),
        app("", "ink").replace("= next", r##"= next == "AccentColor" ? "#a92d21" : next"##),
    ];
    for source in admitted {
        let out = run_app("exact check android", &source);
        assert_eq!(out.exit_code, 0, "{source}: {:?}", out.findings);
    }
}

#[test]
fn native_checks_explain_how_to_float_a_video_or_omit_it() {
    let source = r#"component App:
  state status = "Inline"
  action start:
    requestPictureInPicture("clip")
  action stop:
    exitPictureInPicture()
  action entered:
    status = "Floating"
  action left:
    status = "Inline"
  action refused(reason: string):
    status = reason
  view:
    column:
      video "/clip.mp4" id="clip" playsinline=true enterpictureinpicture=entered leavepictureinpicture=left pictureinpictureerror=refused
      button "Start" press=start
      button "Stop" press=stop
      text status
"#;
    let floats = br#"{"app":{"id":"org.example.film","name":"Film"},"host":{"ios":{"backgroundModes":["audio"]}}}"#;
    let app: (&str, &[u8]) = ("app.contract", source.as_bytes());
    let (out, _) = run("exact check ios", &[app, ("app.json", floats)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    let (out, _) = run("exact check ios", &[app]);
    assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
    let error = finding(&out, "host.ios.backgroundModes").unwrap();
    assert!(error.message.contains(r#""backgroundModes": ["audio"]"#));
    for host in ["macos", "android"] {
        let (out, _) = run(&format!("exact check {host}"), &[app]);
        assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
    }
    let lone = source.replace("video \"/clip.mp4\" id=\"clip\" playsinline=true enterpictureinpicture=entered leavepictureinpicture=left pictureinpictureerror=refused", "text \"No film\"");
    let (out, _) = run("exact check android", &[("app.contract", lone.as_bytes())]);
    let error = finding(&out, "command.requestPictureInPicture").unwrap();
    assert!(error.message.contains("needs a `video`"), "{error:?}");
    let (out, _) = run("exact check linux", &[app]);
    let own = finding(&out, "node.video").unwrap();
    assert!(own.range.is_some() && own.message.contains("assets/clip.mp4"));
    for key in [
        "command.requestPictureInPicture",
        "handlers.event.enterpictureinpicture",
    ] {
        let floats = finding(&out, key).unwrap();
        let repair = "Remove the picture-in-picture commands and listeners.";
        assert!(floats.range.is_some() && floats.message.contains(repair));
    }
}

#[test]
fn android_takes_the_time_of_an_audio() {
    let source = b"component App:\n  view:\n    audio \"/song.mp3\" paused=true currentTime=3\n";
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(out.exit_code, 0, "{:?}", out.findings);
}

#[test]
fn linux_reports_only_the_failed_admission_step_for_video() {
    let source = b"component App:\n  view:\n    video \"/clip.mp4\"\n";
    let manifest = br#"{"app":{"id":"org.Test.Movie","name":"Movie"}}"#;
    let (out, _) = run(
        "exact check linux",
        &[("app.contract", source), ("app.json", manifest)],
    );
    assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
    assert!(out.findings[0].message.contains("lowercase"));
    let (plain, _) = run("exact check linux", &[("app.contract", source)]);
    assert_eq!(plain.findings.len(), 1, "{:?}", plain.findings);
    assert!(finding(&plain, "node.video").unwrap().range.is_some());
    let mixed = br#"component App:
  view:
    column:
      audio "/song.mp3"
      video "/clip.mp4"
"#;
    let (out, _) = run("exact check linux", &[("app.contract", mixed)]);
    assert_eq!(finding_sites(&out, "node.video"), [("app.contract", 5)]);
}

#[test]
fn mobile_paragraphs_admit_text_runs_and_locate_a_non_text_arm() {
    let source = r#"component App:
  state names = ["Hel", "Bay"]
  state edited = true
  view:
    column:
      text line-clamp=2:
        for name in names key=name:
          text name href=("https://example.com/" + name)
        if edited:
          text "(edited)" font-weight=700
"#;
    let bad = format!(
        r#"{source}        else:
          image "https://example.com/icon.png" alt="" width=16 height=16
          image "https://example.com/flag.png" alt="" width=16 height=16
"#
    );
    for command in ["exact check ios", "exact check android"] {
        let check = |src: &str| run(command, &[("app.contract", src.as_bytes())]).0;
        let rejected = check(&bad);
        let key = "regions.container";
        assert_eq!(
            finding_sites(&rejected, key),
            [("app.contract", 12), ("app.contract", 13)]
        );
        let issue = finding(&rejected, key).unwrap();
        assert!(issue.message.contains("2 occurrences"), "{issue:?}");
        assert!(issue.message.contains("paragraph"));
        let accepted = check(source);
        assert_eq!(accepted.exit_code, 0, "{accepted:?}");
    }
}

#[test]
fn a_refused_paragraph_run_keeps_the_sibling_region_binding_error() {
    let source = br#"component App:
  state on = false
  view:
    column:
      text:
        if on:
          image "https://example.com/icon.png" alt="" width=16 height=16
      if on:
        text "Lake" filter=(on ? "none" : "blur(65px)")
"#;
    let (out, _) = run("exact check android", &[("app.contract", source)]);
    assert_eq!(
        finding_sites(&out, "regions.container"),
        [("app.contract", 7)]
    );
    assert!(
        finding(&out, "regions.style-binding.computed").is_some(),
        "{out:?}"
    );
}

#[test]
fn android_text_shadow_needs_a_label_with_visible_overflow() {
    for command in [
        "exact check android --strict",
        "exact build android --profile app-drop --plan",
    ] {
        let check = |node: &str| {
            let source = format!(
                r##"component App:
  view:
    {node} text-shadow="0 1px 3px #000000CC"
"##
            );
            run(command, &[("app.contract", source.as_bytes())]).0
        };
        let out = check(r#"text "78" font-size=26"#);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        for (node, key) in [
            ("column", "value.style.text_shadow"),
            (r#"text "78" overflow="hidden""#, "value.style.shadow_clip"),
        ] {
            let out = check(node);
            assert_eq!(finding_sites(&out, key), [("app.contract", 3)], "{out:?}");
            assert!(finding(&out, key)
                .unwrap()
                .message
                .contains("visible overflow"));
        }
    }
}

#[test]
fn a_line_colour_is_admitted_or_refused_by_host() {
    for line in [
        r##"text-decoration="#245c46 underline""##,
        r##"text-decoration-line="underline" text-decoration-color=(on ? "#245c46" : "currentcolor")"##,
    ] {
        let source =
            format!("component App:\n  state on = false\n  view:\n    text \"Sale\" {line}\n");
        for host in ["web", "android", "linux", "ios", "macos"] {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host}: {:?}", out.findings);
        }
        for host in ["windows"] {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_ne!(out.exit_code, 0, "{host}");
            let repair = "the line in the text's own colour";
            assert!(
                (out.findings.iter()).any(|f| format!("{f:?}").contains(repair)),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn a_line_colour_token_follows_a_mode_or_a_dial_unless_it_names_a_role() {
    let check = |host: &str, token: &str| {
        let source = format!(
            "component App:\n  view:\n    text \"Sale\" color=\"plain\" text-decoration=\"underline {token}\"\n"
        );
        let design = "forma lines\n\ndials\n  hue: number = 295  in 0..360  step=1  runtime\n\naxes\n  dark-style = black | dim  under scheme=dark\n  tone = calm | loud\n\ntheme\n  plain = light-dark(#245c46, #7fd1ae)\n  moded = light-dark(#245c46, #7fd1ae)\n    when dark-style=dim: light-dark(#245c46, #40a0ff)\n  dialled = light-dark(oklch(0.5 0.1 hue), #7fd1ae)\n  system = light-dark(#245c46, #7fd1ae)\n    when tone=loud: -exact-label\n";
        run(
            &format!("exact check {host}"),
            &[
                ("app.contract", source.as_bytes()),
                ("app.forma", design.as_bytes()),
                (
                    "app.json",
                    br#"{"app":{"id":"org.exact.test","name":"Test"}}"#,
                ),
            ],
        )
        .0
    };
    for host in ["android", "linux", "web", "ios", "macos"] {
        for token in ["plain", "moded", "dialled"] {
            let out = check(host, token);
            assert_eq!(out.exit_code, 0, "{host} {token}: {:?}", out.findings);
        }
        if host != "web" {
            let out = check(host, "system");
            let sites = finding_sites(&out, "value.style.text_decoration_color");
            assert_eq!(sites, [("app.contract", 3)], "{host}");
        }
    }
}

#[test]
fn an_underline_distance_is_admitted_or_refused_by_host() {
    for offset in ["4", "\"0.2em\"", "\"-10%\"", "(on ? \"4px\" : \"auto\")"] {
        let source = format!(
            "component App:\n  state on = false\n  view:\n    text \"Sale\" text-decoration=\"underline\" text-underline-offset={offset}\n"
        );
        for host in ["web", "android", "ios", "macos"] {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_eq!(out.exit_code, 0, "{host} {offset}: {:?}", out.findings);
        }
        for host in ["linux", "windows"] {
            let out = run_app(&format!("exact check {host}"), &source);
            assert_ne!(out.exit_code, 0, "{host}");
            let repair = "where the font puts it";
            assert!(
                (out.findings.iter()).any(|f| format!("{f:?}").contains(repair)),
                "{host}: {:?}",
                out.findings
            );
        }
    }
}

#[test]
fn an_underline_distance_that_android_cannot_measure_is_refused() {
    let check = |offset: &str| {
        let source = format!(
            r#"component App:
  state on = false
  state far = "1vw"
  state n = 2
  view:
    column:
      text "Sale" text-decoration="underline" text-underline-offset={offset}
      Line(at="0")

component Line(at: string):
  view:
    text "Sale" text-decoration="underline" text-underline-offset=at
"#
        );
        run_app("exact check android", &source)
    };
    for offset in [
        "\"0\"",
        "\"1vw\"",
        "\"min(4px, 10%)\"",
        "\"max(0.2rem, 1vh)\"",
        "\"clamp(1px, 1cqw, 9px)\"",
        "\"calc(10% - 0.3px)\"",
        "(on ? \"1vw\" : \"auto\")",
        "far",
    ] {
        let out = check(offset);
        assert_eq!(out.exit_code, 0, "{offset}: {:?}", out.findings);
    }
    for offset in [
        "\"env(safe-area-inset-top)\"",
        "\"max(4px, env(safe-area-inset-top))\"",
        "\"min(4px, 0.2em)\"",
        "`calc(${n}px + 1vw)`",
        "`${n}vw`",
        "(on ? \"env(safe-area-inset-top)\" : \"auto\")",
    ] {
        let out = check(offset);
        assert_ne!(out.exit_code, 0, "{offset}");
    }
}

#[test]
fn a_filter_is_one_blur_on_a_picture() {
    let check = |command: &str, node: &str| {
        let source =
            format!("component App:\n  state on = false\n  state size = 4\n  view:\n    column:\n      {node}\n");
        run(command, &[("app.contract", source.as_bytes())]).0
    };
    let photo = r#"image "https://example.com/a.png" alt="A" width=40 height=40"#;
    for command in [
        "exact check android",
        "exact build android --profile app-drop --plan",
    ] {
        let choice = format!(r#"{photo} filter=(on ? "none" : "blur(64px)")"#);
        let out = check(command, &choice);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        for node in [
            r#"text "Lake" filter="blur(4px)""#,
            r#"view width=40 height=40 filter="blur(4px)""#,
            r#"image "symbol:heart" alt="A" width=40 height=40 filter="blur(4px)""#,
            &format!(r#"{photo} filter="drop-shadow(0 1px 2px red)""#),
            &format!(r#"{photo} filter=(on ? "none" : "blur(65px)")"#),
            &format!(r#"{photo} filter=`blur(${{size}}px)`"#),
        ] {
            let out = check(command, node);
            assert_eq!(out.findings.len(), 1, "{node}: {:?}", out.findings);
            let key = if node.contains("filter=\"") {
                "value.style.filter"
            } else {
                "style-binding.computed"
            };
            assert_eq!(finding_sites(&out, key), [("app.contract", 6)], "{node}");
            let error = finding(&out, key).unwrap();
            assert!(error.message.contains("only on an `image`"), "{error:?}");
        }
    }
}

#[test]
fn android_checks_animation_strings_before_a_hidden_view_can_mount() {
    let source = r#"keyframes wiggle:
  from rotate="0deg"
  to rotate="10deg"

component App:
  state open = false
  state delay = 1200
  action show:
    open = true
  view:
    main:
      button "Show" press=show
      if open:
        view animation=VALUE
"#;
    let focus = source.replace("component App:", "type Page = { hasFocus: bool }\ncomponent App:\n  resource page = exactPage() as shape Page");
    for guard in ["page.hasFocus", "!page.hasFocus"] {
        let src = focus.replace("VALUE", &format!(r#"({guard} ? "wiggle 5s" : "none")"#));
        let out = run_app("exact check android", &src);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
    }
    for parent in ["main:", "main opacity=(delay / 2000):"] {
        let source = source.replace("main:", parent);
        for command in [
            "exact check android",
            "exact build android --profile app-drop --plan",
        ] {
            for value in [
                "`wiggle 5s ${delay}ms infinite`",
                r#"(open ? `wiggle 5s ${delay}ms` : "none")"#,
            ] {
                let src = source.replace("VALUE", value);
                let out = run_app(command, &src);
                assert_eq!(out.exit_code, 1, "{command} {src}");
                let issue = finding(&out, "host.android.animation").unwrap();
                let site = issue.range.as_ref().unwrap();
                assert_eq!(&src[site.start..site.end], "animation");
                assert!(issue.expected.as_deref().unwrap().contains("literal"));
            }
            for value in [
                r#""wiggle 5s 1200ms infinite""#,
                r#"(open ? "wiggle 5s 1200ms infinite" : "wiggle 5s 1200ms infinite")"#,
                r#"(delay == 1200 ? "wiggle 5s 1200ms" : "none")"#,
            ] {
                let out = run_app(command, &source.replace("VALUE", value));
                assert_eq!(out.exit_code, 0, "{:?}", out.findings);
            }
        }
    }
}

#[test]
fn a_check_names_each_widget_attribute_that_its_screen_reader_does_not_get() {
    let source = r#"component App:
  view:
    column role="grid" aria-label="Month" aria-rowcount=6 aria-readonly=true:
      row role="row" aria-rowindex=2:
        text "4" role="gridcell"
"#;
    let warned = |target: &str| {
        let out = run_app(&format!("exact check {target}"), source);
        assert_eq!(out.exit_code, 0, "{target}: {:?}", out.findings);
        let about = |f: &&exact_diag::Diagnostic| f.message.contains("its screen reader");
        let read = |f: &exact_diag::Diagnostic| {
            assert_eq!(f.id, "check.warning", "{f:?}");
            assert!(f.message.contains("`aria-label`"), "{f:?}");
            let attribute = f.message.split('`').nth(1).unwrap().to_owned();
            (f.range.as_ref().unwrap().line, attribute)
        };
        out.findings
            .iter()
            .filter(about)
            .map(read)
            .collect::<Vec<_>>()
    };
    let named = |uses: &[(usize, &str)]| {
        Vec::from_iter(uses.iter().map(|(line, name)| (*line, name.to_string())))
    };
    let readonly = (3, "aria-readonly");
    let numbers = [(3, "aria-rowcount"), (4, "aria-rowindex")];
    assert_eq!(warned("macos"), named(&[readonly]));
    assert_eq!(warned("android"), named(&[readonly]));
    assert_eq!(warned("linux"), named(&numbers));
}

#[test]
fn android_check_warns_about_each_animation_it_does_not_play_as_written() {
    let source = r#"keyframes pulse:
  from opacity=0.4 scale="0.5 1"
  to opacity=1

keyframes glow:
  to background-color="red"

component App:
  state busy = false
  action flip:
    busy = !busy
  view:
    main:
      button "Flip" press=flip
      text "Busy" animation=(busy ? "pulse 1s" : "none")
      text "Glow" animation="glow 1s, pulse 1s"
      box animation="pulse 1s" gesture="pan"
      box animation="pulse 1s"
      box animation="none" gesture="pan"
      if busy:
        text "Leaving" -exact-exit-animation="pulse 200ms"
        box -exact-exit-animation="pulse 200ms" gesture="pan"
        text "Red" -exact-exit-animation=(busy ? "glow 200ms" : "none")
"#;
    let warned = |command| {
        let out = run_app(command, source);
        assert_eq!(out.exit_code, 0, "{:?}", out.findings);
        let lines = |f: &exact_diag::Diagnostic| {
            assert_eq!(f.id, "check.warning", "{f:?}");
            let places = f.range.iter().chain(f.related.iter().map(|loc| &loc.range));
            places.map(|range| range.line).collect::<Vec<_>>()
        };
        out.findings.iter().map(lines).collect::<Vec<_>>()
    };
    assert_eq!(warned("exact check android"), [[17], [23]]);
    assert!(warned("exact check ios").is_empty());
}

#[test]
fn linux_locates_independent_refusals_beside_a_video() {
    let source = br#"component App:
  state draft = ""
  action done(value: string):
    draft = value
  action send:
    share(text="Hi")
  action full:
    requestFullscreen("player")
  view:
    column:
      video "/clip.mp4" id="player"
      input bind=draft compositionend=done aria-label="Draft"
      button "Send" press=send
      button "Full" press=full
"#;
    let (out, _) = run("exact check linux", &[("app.contract", source)]);
    assert_eq!(out.findings.len(), 4, "{:?}", out.findings);
    for (key, line) in [
        ("command.share", 6),
        ("command.requestFullscreen", 8),
        ("node.video", 11),
        ("handlers.event.compositionend", 12),
    ] {
        assert_eq!(finding_sites(&out, key), [("app.contract", line)]);
    }
}

#[test]
fn android_abis_require_a_direct_source_build() {
    for args in [
        "ios --abis arm64-v8a",
        "android --abis x86",
        "android --abis arm64-v8a,arm64-v8a",
        "android --abis armeabi-v7a --store-input module",
        "android --abis armeabi-v7a --expect digest",
        "android --abis armeabi-v7a --profile play",
    ] {
        let (out, _) = run(&format!("exact build {args} --plan"), &[]);
        assert!(
            out.exit_code != 0
                && out
                    .findings
                    .iter()
                    .any(|d| d.message.contains("--abis") || d.message.contains("Android ABIs")),
            "{args}: {:?}",
            out.findings
        );
    }
}
